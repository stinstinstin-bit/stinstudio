//! Auto-sampling: any instrument channel (a Vertex patch, a plugin, the built-in synth) played
//! note by note offline and turned into a Multi map (design `chop.md` §5, `chop/autosample.rs`).
//!
//! The engine renders the channel through its offline render path (a projection of the project
//! with one pattern of the planned notes; `engine/autosample.rs`), one render per sampled key
//! holding every velocity layer and round robin of that key, [`Spec::slot`] seconds apart, plus
//! one soft probe hit on the middle key. This module does the rest, off the audio thread:
//!
//! - **Trim:** every take of a key starts at the key's first sound (the same cut for all its
//!   layers, so layers that crossfade stay in phase), 2 ms early.
//! - **Loop:** a take that still sounds at its note-off gets a loop in its sustain: the loop end
//!   sits just before the note-off, the start is searched over the last seconds for the best
//!   match (normalised correlation of the two crossfade windows, level difference counted
//!   against it, longer loops preferred), and a crossfade is baked into the recording before the
//!   loop end (equal gain when the windows correlate, equal power when not), so the wrap is
//!   seamless in any player. A take that has died away by its note-off plays once.
//! - **Release:** the source's own release is measured (note-off to −60 dB) and becomes the
//!   zone's release; a one-shot take keeps its recorded tail up to there.
//! - **Velocity:** layers crossfade from one recorded velocity to the next (each recorded
//!   velocity plays its own take exactly); below the softest layer the level follows the
//!   source's own velocity law, measured from the probe (`(v / v0)^k`).
//! - **Level:** all takes are scaled by one factor (peaks at −1 dBFS for the 16-bit voice) and
//!   the zones' volume undoes it, so the Multi plays as loud as the source did (the map plays at
//!   its recordings' level, [`crate::model::ChopMulti::unity`], as any SFZ player would).

use super::multi::sample_name;

/// Where the takes' loudest peak lands.
const PEAK: f32 = 0.891;

/// What to sample.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spec {
    /// Lowest and highest key (MIDI).
    pub lo: u8,
    pub hi: u8,
    /// Semitones between sampled keys (1..=12).
    pub step: u8,
    /// Velocity layers (1..=8).
    pub layers: u8,
    /// Round robins per key and layer (1..=4).
    pub rr: u8,
    /// Seconds each note is held.
    pub hold: f32,
    /// Most seconds of release recorded after each note.
    pub tail: f32,
}

impl Default for Spec {
    fn default() -> Self {
        Spec { lo: 36, hi: 96, step: 3, layers: 3, rr: 1, hold: 3.0, tail: 2.0 }
    }
}

/// Most takes one auto-sampling makes.
pub const MAX_TAKES: usize = 1024;

impl Spec {
    pub fn check(&self) -> Result<(), String> {
        if self.lo > self.hi || self.hi > 127 {
            return Err("the lowest key must be at or below the highest".into());
        }
        if !(1..=12).contains(&self.step) {
            return Err("the key step is 1 to 12 semitones".into());
        }
        if !(1..=8).contains(&self.layers) {
            return Err("1 to 8 velocity layers".into());
        }
        if !(1..=4).contains(&self.rr) {
            return Err("1 to 4 round robins".into());
        }
        if !(self.hold.is_finite() && (0.1..=20.0).contains(&self.hold)) {
            return Err("each note is held 0.1 to 20 seconds".into());
        }
        if !(self.tail.is_finite() && (0.0..=10.0).contains(&self.tail)) {
            return Err("the release tail is 0 to 10 seconds".into());
        }
        if self.takes() > MAX_TAKES {
            return Err(format!("{} takes (most {MAX_TAKES}): fewer keys, layers or round robins", self.takes()));
        }
        Ok(())
    }

    /// The keys sampled, lowest first.
    pub fn roots(&self) -> Vec<u8> {
        (self.lo..=self.hi).step_by(self.step.max(1) as usize).collect()
    }

    /// The velocity of each layer, softest first (the loudest is 127).
    pub fn velocities(&self) -> Vec<u8> {
        let n = self.layers.max(1) as u32;
        (1..=n).map(|j| ((127 * j) as f32 / n as f32).round() as u8).collect()
    }

    /// The probe: a soft hit on the middle key that measures the source's velocity law.
    pub fn probe(&self) -> (u8, u8) {
        let roots = self.roots();
        let mid = roots[roots.len() / 2];
        (mid, (self.velocities()[0] / 2).max(8))
    }

    /// Seconds between hits in a key's render (the hold, the tail and a short gap).
    pub fn slot(&self) -> f64 {
        f64::from(self.hold) + f64::from(self.tail) + 0.05
    }

    /// Takes in all (the probe left out).
    pub fn takes(&self) -> usize {
        self.roots().len() * self.layers as usize * self.rr as usize
    }

    /// The hits of key `root`'s render in order: (velocity, round robin); the probe's round
    /// robin is `u8::MAX`.
    pub fn hits(&self, root: u8) -> Vec<(u8, u8)> {
        let mut h: Vec<(u8, u8)> = self.velocities().into_iter().flat_map(|v| (0..self.rr).map(move |r| (v, r))).collect();
        let (pk, pv) = self.probe();
        if pk == root {
            h.push((pv, u8::MAX));
        }
        h
    }
}

/// One finished recording of a key.
#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    pub vel: u8,
    /// Round robin (0-based); `u8::MAX` for the probe.
    pub rr: u8,
    /// Interleaved stereo, trimmed, crossfade baked in.
    pub data: Vec<f32>,
    /// Loop start and end (frames, end exclusive); `None`: plays once.
    pub looped: Option<(usize, usize)>,
    /// The source's release, seconds (note-off to −60 dB).
    pub release: f32,
    /// RMS while held (both channels), for the velocity law.
    pub rms: f32,
}

fn frames(d: &[f32]) -> usize {
    d.len() / 2
}

#[inline]
fn mono(d: &[f32], i: usize) -> f32 {
    0.5 * (d[2 * i] + d[2 * i + 1])
}

/// RMS of frames `a..b` (both channels).
fn rms(d: &[f32], a: usize, b: usize) -> f32 {
    let b = b.min(frames(d));
    if b <= a {
        return 0.0;
    }
    let s: f64 = d[2 * a..2 * b].iter().map(|&x| f64::from(x) * f64::from(x)).sum();
    (s / (2 * (b - a)) as f64).sqrt() as f32
}

/// Normalised correlation of mono windows `a..a+n` and `b..b+n`, reading every `stride`th frame,
/// and the windows' levels.
fn ncorr(d: &[f32], a: usize, b: usize, n: usize, stride: usize) -> (f32, f32, f32) {
    let (mut xy, mut xx, mut yy) = (0f64, 0f64, 0f64);
    let mut i = 0;
    while i < n {
        let (x, y) = (f64::from(mono(d, a + i)), f64::from(mono(d, b + i)));
        xy += x * y;
        xx += x * x;
        yy += y * y;
        i += stride;
    }
    let c = if xx > 1e-20 && yy > 1e-20 { (xy / (xx * yy).sqrt()) as f32 } else { 0.0 };
    (c, xx as f32, yy as f32)
}

/// The best loop start for loop end `le` with crossfade windows of `x` frames, searched over
/// `lo..=hi`: (start, correlation).
fn find_start(d: &[f32], le: usize, x: usize, lo: usize, hi: usize, sr: u32) -> (usize, f32) {
    let coarse = (sr as usize / 1500).max(1);
    let stride = (x / 512).max(1);
    let span = (hi - lo).max(1) as f32;
    let score = |ls: usize, stride: usize| {
        let (c, ea, eb) = ncorr(d, ls - x, le - x, x, stride);
        let lvl = if ea > 0.0 && eb > 0.0 { (0.5 * (ea / eb).ln()).abs() } else { 4.0 };
        c - 0.5 * lvl + 0.05 * (le - ls) as f32 / span
    };
    let mut best = (lo, f32::MIN);
    let mut ls = lo;
    while ls <= hi {
        let s = score(ls, stride);
        if s > best.1 {
            best = (ls, s);
        }
        ls += coarse;
    }
    let (a, b) = (best.0.saturating_sub(coarse).max(lo), (best.0 + coarse).min(hi));
    for ls in a..=b {
        let s = score(ls, 1);
        if s > best.1 {
            best = (ls, s);
        }
    }
    (best.0, ncorr(d, best.0 - x, le - x, x, 1).0)
}

/// Bakes a crossfade into `d` so that playing on from frame `le - 1` to frame `ls` is seamless,
/// and cuts the recording there (plus 4 frames of the loop start for interpolation).
fn bake_loop(d: &mut Vec<f32>, ls: usize, le: usize, x: usize, corr: f32) {
    let src: Vec<f32> = d[2 * (ls - x)..2 * ls].to_vec();
    for j in 0..x {
        let t = (j as f32 + 0.5) / x as f32;
        let (ga, gb) = if corr >= 0.5 { (1.0 - t, t) } else { ((1.0 - t).sqrt(), t.sqrt()) };
        let f = le - x + j;
        for c in 0..2 {
            d[2 * f + c] = d[2 * f + c] * ga + src[2 * j + c] * gb;
        }
    }
    let head: Vec<f32> = d[2 * ls..2 * (ls + 4)].to_vec();
    d.truncate(2 * le);
    d.extend_from_slice(&head);
}

/// The takes of one key: `hits` as rendered (velocity, round robin, interleaved stereo from the
/// note-on), each held `hold` seconds. Empty when the key made no sound.
pub fn process_key(hits: Vec<(u8, u8, Vec<f32>)>, sr: u32, hold: f32) -> Vec<Take> {
    let srf = sr as f32;
    let peak = hits.iter().flat_map(|h| h.2.iter()).fold(0f32, |m, x| m.max(x.abs()));
    if peak.is_nan() || peak <= 1e-5 {
        return vec![];
    }
    // one cut for the key: its first sound, 2 ms early
    let thr = peak * 1e-3;
    let onset = hits.iter().filter_map(|h| h.2.as_chunks::<2>().0.iter().position(|f| f[0].abs().max(f[1].abs()) > thr)).min().unwrap_or(0);
    let cut = onset.saturating_sub((0.002 * srf) as usize);
    let win = ((0.01 * srf) as usize).max(1);
    let mut out = Vec::with_capacity(hits.len());
    for (vel, rr, raw) in hits {
        let mut d: Vec<f32> = raw.get(2 * cut..).unwrap_or(&[]).to_vec();
        let n = frames(&d);
        let h = ((f64::from(hold) * f64::from(sr)) as usize).saturating_sub(cut).min(n);
        let held_rms = rms(&d, 0, h);
        // the release: note-off to 60 dB below the level at note-off
        let at_off = rms(&d, h.saturating_sub(2 * win), h);
        let mut end = n;
        let mut release = (n - h) as f32 / srf;
        if at_off > 1e-7 {
            let mut i = h;
            while i + win <= n {
                if rms(&d, i, i + win) < at_off * 1e-3 {
                    release = (i - h) as f32 / srf;
                    end = i + win;
                    break;
                }
                i += win;
            }
        } else {
            release = 0.05;
        }
        // nothing past the take's last sound (60 dB under its own peak)
        let tp = d.iter().fold(0f32, |m, x| m.max(x.abs()));
        let last = d.as_chunks::<2>().0.iter().rposition(|f| f[0].abs().max(f[1].abs()) > tp * 1e-3).map_or(0, |i| i + 1);
        end = end.min(last + win).min(n);
        let release = release.clamp(0.01, 30.0);
        // a take still sounding at its note-off loops in its sustain
        let max_rms = (0..h / win).map(|k| rms(&d, k * win, (k + 1) * win)).fold(0f32, f32::max);
        let guard = (0.005 * srf) as usize;
        let le = h.saturating_sub(guard);
        let mut looped = None;
        if at_off > max_rms * 0.03 && le > 0 {
            let attack_end = (0..h / win).position(|k| rms(&d, k * win, (k + 1) * win) >= 0.5 * max_rms).map_or(0, |k| (k + 1) * win);
            let min_len = ((0.15 * srf) as usize).min(le / 3).max(64);
            let x0 = ((0.1 * srf) as usize).min(min_len / 2).max(16);
            let lo = (attack_end + x0).max((0.2 * le as f32) as usize).max(le.saturating_sub((4.0 * srf) as usize)).max(x0);
            if le > min_len && lo + 1 < le - min_len {
                let hi = le - min_len;
                let (ls, corr) = find_start(&d, le, x0, lo, hi, sr);
                let x = (((le - ls) as f32 * 0.25) as usize).clamp(((0.01 * srf) as usize).max(16), (0.25 * srf) as usize).min(ls);
                bake_loop(&mut d, ls, le, x, corr);
                looped = Some((ls, le));
            }
        }
        if looped.is_none() {
            // plays once: up to the end of its release, the last 10 ms faded
            let end = end.min(frames(&d)).max(1);
            d.truncate(2 * end);
            let f = win.min(end);
            for k in 0..f {
                let g = (f - k) as f32 / f as f32;
                let i = end - f + k;
                d[2 * i] *= g;
                d[2 * i + 1] *= g;
            }
        }
        out.push(Take { vel, rr, data: d, looped, release, rms: held_rms });
    }
    out
}

/// The source's velocity law `k` (level ∝ velocity^k) from a take and a softer probe of the
/// same key; 1 when it cannot be told.
pub fn velocity_law(take: &Take, probe: &Take) -> f32 {
    if take.rms <= 1e-9 || probe.rms <= 1e-9 || take.vel <= probe.vel {
        return 1.0;
    }
    let k = (take.rms / probe.rms).ln() / (f32::from(take.vel) / f32::from(probe.vel)).ln();
    if k.is_finite() {
        k.clamp(0.0, 3.0)
    } else {
        1.0
    }
}

/// The one factor every take is scaled by (the loudest peak to −1 dBFS).
pub fn norm_factor<'a>(takes: impl Iterator<Item = &'a Take>) -> f32 {
    let p = takes.flat_map(|t| t.data.iter()).fold(0f32, |m, x| m.max(x.abs()));
    if p > 1e-9 {
        PEAK / p
    } else {
        1.0
    }
}

/// A take as placed in the map: its key and the project source holding it.
pub struct Placed<'a> {
    pub root: u8,
    pub source: u64,
    pub take: &'a Take,
}

/// Whether two layers of a key are alike enough (correlated over their first half second) to
/// crossfade at equal gain; otherwise equal power.
fn alike(a: &Take, b: &Take, sr: u32) -> bool {
    let n = frames(&a.data).min(frames(&b.data)).min(sr as usize / 2);
    if n < 64 {
        return false;
    }
    let (mut xy, mut xx, mut yy) = (0f64, 0f64, 0f64);
    for i in 0..n {
        let (x, y) = (f64::from(mono(&a.data, i)), f64::from(mono(&b.data, i)));
        xy += x * y;
        xx += x * x;
        yy += y * y;
    }
    xx > 0.0 && yy > 0.0 && xy / (xx * yy).sqrt() >= 0.7
}

/// The map as SFZ text: key zones around each sampled key, velocity layers crossfading from
/// one recorded velocity to the next, round robins, loops, releases; `k` the velocity law
/// below the softest layer, `norm` the factor the takes were scaled by. The map is for a Multi
/// that plays at its recordings' level ([`crate::model::ChopMulti::unity`]).
pub fn map_text(spec: &Spec, placed: &[Placed], k: f32, norm: f32, sr: u32) -> String {
    use std::fmt::Write;
    let vels = spec.velocities();
    let step = spec.step.max(1);
    let mut roots: Vec<u8> = placed.iter().map(|p| p.root).collect();
    roots.sort_unstable();
    roots.dedup();
    let volume = -20.0 * norm.log10();
    let mut s = String::new();
    let _ = writeln!(s, "// Chop Multi, auto-sampled: {} keys, {} layers, {} round robins", roots.len(), vels.len(), spec.rr);
    let _ = writeln!(s, "<global> amp_veltrack=0 volume={volume:.3}");
    for (ri, &root) in roots.iter().enumerate() {
        let lokey = if ri == 0 { 0 } else { root.saturating_sub((step - 1) / 2) };
        let hikey = if ri + 1 == roots.len() { 127 } else { root.saturating_add(step / 2).min(127) };
        let of_key: Vec<&Placed> = placed.iter().filter(|p| p.root == root && p.take.rr != u8::MAX).collect();
        let layer = |v: u8| of_key.iter().find(|p| p.take.vel == v && p.take.rr == 0).map(|p| p.take);
        let gain = vels.windows(2).all(|w| match (layer(w[0]), layer(w[1])) {
            (Some(a), Some(b)) => alike(a, b, sr),
            _ => true,
        });
        let _ = writeln!(s, "<group> lokey={lokey} hikey={hikey} pitch_keycenter={root}{}", if gain { " xf_velcurve=gain" } else { "" });
        for p in &of_key {
            let t = p.take;
            let Some(j) = vels.iter().position(|&v| v == t.vel) else { continue };
            let lovel = if j == 0 { 1 } else { vels[j - 1] };
            let hivel = vels.get(j + 1).copied().unwrap_or(127);
            let _ = write!(s, "<region> sample={} lovel={lovel} hivel={hivel}", sample_name(p.source));
            if j > 0 {
                let _ = write!(s, " xfin_lovel={} xfin_hivel={}", vels[j - 1], vels[j]);
            }
            if j + 1 < vels.len() {
                let _ = write!(s, " xfout_lovel={} xfout_hivel={}", vels[j], vels[j + 1]);
            }
            if j == 0 && k > 0.01 {
                // the softest layer fades down by the source's own law below its velocity
                let v0 = f32::from(vels[0]);
                for i in 1..=8u32 {
                    let v = (v0 * i as f32 / 8.0).round().max(1.0);
                    let _ = write!(s, " amp_velcurve_{}={:.5}", v as u8, (v / v0).powf(k));
                }
            }
            if spec.rr > 1 {
                let _ = write!(s, " seq_length={} seq_position={}", spec.rr, t.rr + 1);
            }
            match t.looped {
                Some((ls, le)) => {
                    let _ = write!(s, " loop_mode=loop_continuous loop_start={ls} loop_end={}", le - 1);
                }
                None => {
                    let _ = write!(s, " loop_mode=no_loop");
                }
            }
            let _ = writeln!(s, " ampeg_release={:.4}", t.release);
        }
    }
    s
}
