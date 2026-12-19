//! Width: the suite's one owner of stereo width and bass mono (Carve, Crest's Image module and
//! Lens's Health fixes call this file). Two public pieces any device can hold:
//!
//! - [`BassMono`]: everything below a frequency to mono, through a Linkwitz-Riley 8th-order
//!   crossover (48 dB/oct, its two bands sum to an all-pass, so nothing notches); off, it is an
//!   exact pass-through, and switching fades the crossover path in or out over 10 ms.
//! - [`WidthCore`] with [`WidthSettings`]: width (0–200 %), up to 4 bands of width (the side is
//!   split coherently, the mid runs through the same all-passes, so both stay in phase), mono-safe
//!   spread (Velvet or Comb pair: a decorrelated copy of the mid added to the side only, so the
//!   mono sum is untouched), Haas (Safe: an all-pass copy into the side, mono-safe; Plain: one
//!   channel delayed, combs in mono), mid and side gain, side low cut, bass mono, balance on a
//!   −3 dB sine law, polarity and swap (5 ms crossfades), gain.
//!
//! Every control is smoothed per sample; [`WidthSettings::mono_safe`] says whether a setting keeps
//! the mono sum exactly (the face's Mono-safe badge: a promise from the settings, not a meter).
//! Nothing allocates after `prepare`.

use std::f32::consts::FRAC_PI_2;

use super::super::super::shared::bands::{Crossover, DryMatch, Splitter, Topology, MAX_BANDS};
use super::super::super::shared::svf::Svf;
use super::super::super::{db_to_gain, flush, Biquad, FilterType};
use super::super::kit::Smooth;
use super::util::{Coefs, Line};

/// Bass mono's crossover: Linkwitz-Riley 48 dB/oct (index into `bands::SLOPES`).
const LR8: usize = 7;
/// Multiband width's crossovers: Linkwitz-Riley 24 dB/oct.
const LR4: usize = 3;
/// Below this, bass mono is off.
pub const BASS_OFF_HZ: f32 = 20.0;
const VELVET_TAPS: usize = 48;
const SPAN_LO: f32 = 0.0008;
const SPAN_HI: f32 = 0.012;
const SPAN_DECAY: f32 = 0.005;
const SPREAD_HP: f32 = 250.0;
const SPREAD_LP: f32 = 9000.0;
/// Comb pair: the copy's delay (s).
const COMB_S: f32 = 0.0071;
/// Longest Haas time (s).
pub const HAAS_MAX_S: f32 = 0.03;

/// One channel of glide: frequencies move a little every 16 samples, never jump.
#[inline]
fn glide_log(cur: f32, target: f32, a: f32) -> f32 {
    if (cur - target).abs() < 0.05 {
        target
    } else {
        (cur.ln() + (target.ln() - cur.ln()) * a).exp()
    }
}

/// Everything below a frequency to mono (see the module docs).
#[derive(Clone, Debug, Default)]
pub struct BassMono {
    split: [Crossover; 2],
    sr: f32,
    target_hz: f32,
    hz: f32,
    on: Smooth,
    count: u32,
    glide: f32,
}

impl BassMono {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.on = Smooth::new(10.0, sr);
        self.glide = 1.0 - (-16.0 / (0.03 * sr)).exp();
        if self.target_hz < BASS_OFF_HZ {
            self.target_hz = 120.0;
        }
        self.hz = self.target_hz;
        for s in &mut self.split {
            s.set(self.hz as f64, LR8, sr as f64);
        }
        self.reset();
    }

    /// The frequency below which the sound goes mono; below 20 Hz = off.
    pub fn set(&mut self, hz: f32) {
        if hz >= BASS_OFF_HZ {
            self.target_hz = hz.min(0.45 * self.sr.max(1.0)).max(BASS_OFF_HZ);
            self.on.set(1.0);
        } else {
            self.on.set(0.0);
        }
    }

    /// Jump to the current settings (prepare, preset load before audio).
    pub fn snap(&mut self) {
        self.on.snap(self.on.target());
        self.hz = self.target_hz;
        for s in &mut self.split {
            s.set(self.hz as f64, LR8, self.sr as f64);
        }
    }

    pub fn is_on(&self) -> bool {
        self.on.target() > 0.5
    }

    #[inline]
    pub fn tick(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.sr <= 0.0 {
            return (l, r);
        }
        self.count = self.count.wrapping_add(1);
        if self.count & 15 == 0 && self.hz != self.target_hz {
            self.hz = glide_log(self.hz, self.target_hz, self.glide);
            for s in &mut self.split {
                s.set(self.hz as f64, LR8, self.sr as f64);
            }
        }
        let on = self.on.next();
        // the crossovers keep running, so the path fades in from a settled state
        let (lo_l, hi_l) = self.split[0].split(l as f64);
        let (lo_r, hi_r) = self.split[1].split(r as f64);
        if on <= 0.0 {
            return (l, r);
        }
        let m = 0.5 * (lo_l + lo_r);
        let (yl, yr) = ((m + hi_l) as f32, (m + hi_r) as f32);
        (l + (yl - l) * on, r + (yr - r) * on)
    }

    pub fn reset(&mut self) {
        for s in &mut self.split {
            s.reset();
        }
        self.on.snap(self.on.target());
        self.count = 0;
    }
}

/// How Spread decorrelates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SpreadMethod {
    /// A short velvet-noise FIR (dense, no audible echo).
    #[default]
    Velvet,
    /// One delayed copy: complementary combs in left and right.
    CombPair,
}

/// Haas: off, Safe (all-pass copy into the side, mono-safe) or Plain (one side delayed).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Haas {
    #[default]
    Off,
    Safe,
    Plain,
}

/// Every Width control, in plain units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidthSettings {
    /// 0 = mono, 1 = unchanged, 2 = side doubled.
    pub width: f32,
    /// 0..1 knob travel (squared inside: the first half is subtle).
    pub spread: f32,
    pub method: SpreadMethod,
    /// Below `BASS_OFF_HZ` = off.
    pub bass_hz: f32,
    /// 1..=4
    pub bands: usize,
    /// Per-band width (lowest first), multiplies `width`.
    pub band_width: [f32; 4],
    pub xovers: [f32; 3],
    pub mid_db: f32,
    pub side_db: f32,
    /// -1 (left) .. 1 (right)
    pub pan: f32,
    pub haas: Haas,
    pub haas_ms: f32,
    pub haas_right: bool,
    /// 0..1
    pub haas_mix: f32,
    /// At or below 20 Hz = off.
    pub side_cut_hz: f32,
    pub invert_l: bool,
    pub invert_r: bool,
    pub swap: bool,
    pub gain_db: f32,
    /// Eco: half the spread's taps.
    pub eco: bool,
}

impl Default for WidthSettings {
    fn default() -> Self {
        WidthSettings::neutral()
    }
}

impl WidthSettings {
    /// Settings that change nothing.
    pub const fn neutral() -> Self {
        WidthSettings {
            width: 1.0,
            spread: 0.0,
            method: SpreadMethod::Velvet,
            bass_hz: 0.0,
            bands: 1,
            band_width: [1.0; 4],
            xovers: [200.0, 2000.0, 8000.0],
            mid_db: 0.0,
            side_db: 0.0,
            pan: 0.0,
            haas: Haas::Off,
            haas_ms: 8.0,
            haas_right: true,
            haas_mix: 0.5,
            side_cut_hz: 20.0,
            invert_l: false,
            invert_r: false,
            swap: false,
            gain_db: 0.0,
            eco: false,
        }
    }

    /// True when `L + R` stays exactly what it was (up to the all-pass phase of bands and bass
    /// mono): only the side is touched. Width, spread, side gain and cut, Safe Haas, swap and bass
    /// mono qualify; mid gain, pan, polarity, gain and Plain Haas do not.
    pub fn mono_safe(&self) -> bool {
        self.mid_db.abs() < 1e-3
            && self.pan.abs() < 1e-3
            && self.invert_l == self.invert_r
            && !self.invert_l
            && self.haas != Haas::Plain
            && self.gain_db.abs() < 1e-3
    }
}

/// A short Schroeder all-pass (Safe Haas's decorrelation).
#[derive(Clone, Debug, Default)]
struct Ap {
    line: Line,
}

impl Ap {
    #[inline]
    fn tick(&mut self, x: f32, d: f32, g: f32) -> f32 {
        let z = self.line.read_lin(d);
        let w = flush(x + g * z);
        self.line.push(w);
        z - g * w
    }
}

/// Width, bands, spread, Haas and bass mono (see the module docs).
#[derive(Clone, Debug, Default)]
pub struct WidthCore {
    sr: f32,
    s: WidthSettings,
    width: Smooth,
    spread: Smooth,
    mid: Smooth,
    side: Smooth,
    pan: Smooth,
    gain: Smooth,
    pol_l: Smooth,
    pol_r: Smooth,
    swap: Smooth,
    band_w: [Smooth; 4],
    /// 1 = the multiband path is heard
    mb: Smooth,
    /// 1 = velvet, 0 = comb pair
    method: Smooth,
    haas_safe: Smooth,
    haas_plain: Smooth,
    haas_ms: Smooth,
    side_cut: Smooth,
    cut_hz: f32,
    cut: Svf,
    cut_c: Coefs,
    split: Splitter,
    mid_ap: DryMatch,
    xo_cur: [f32; 3],
    bands_cur: usize,
    // spread
    hp: Biquad,
    lp: Biquad,
    line: Line,
    taps: Vec<usize>,
    tap_g: Vec<f32>,
    taps_eco: Vec<usize>,
    tap_g_eco: Vec<f32>,
    // Safe Haas
    haas_hp: Biquad,
    aps: [Ap; 3],
    // Plain Haas
    delay: [Line; 2],
    bass: BassMono,
    count: u32,
}

/// Log-spaced velvet taps (fixed jitter and signs, the same every session), normalised to unity
/// power.
fn velvet<const N: usize>(sr: f32, seed: u32) -> ([usize; N], [f32; N]) {
    let mut s = seed;
    let mut rnd = || {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        s as f32 / u32::MAX as f32
    };
    let mut pos = [0usize; N];
    let mut g = [0f32; N];
    let ratio = SPAN_HI / SPAN_LO;
    let mut e = 0.0;
    for i in 0..N {
        let u = (i as f32 + 0.5 + 0.8 * (rnd() - 0.5)) / N as f32;
        let t = SPAN_LO * ratio.powf(u.clamp(0.0, 1.0));
        pos[i] = ((t * sr) as usize).max(1);
        let amp = (-(t - SPAN_LO) / SPAN_DECAY).exp();
        g[i] = if rnd() < 0.5 { amp } else { -amp };
        e += amp * amp;
    }
    let norm = 1.0 / e.sqrt();
    for x in &mut g {
        *x *= norm;
    }
    (pos, g)
}

impl WidthCore {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        for s in [&mut self.width, &mut self.spread, &mut self.mid, &mut self.side, &mut self.pan, &mut self.gain] {
            *s = Smooth::new(10.0, sr);
        }
        for s in [&mut self.pol_l, &mut self.pol_r, &mut self.swap] {
            *s = Smooth::new(5.0, sr);
        }
        for s in self.band_w.iter_mut() {
            *s = Smooth::new(10.0, sr);
        }
        for s in [&mut self.mb, &mut self.method, &mut self.haas_safe, &mut self.haas_plain, &mut self.side_cut] {
            *s = Smooth::new(15.0, sr);
        }
        self.haas_ms = Smooth::new(40.0, sr);
        self.line = Line::new((SPAN_HI.max(COMB_S) * sr) as usize + 8);
        let (p, g) = velvet::<VELVET_TAPS>(sr, 0x2545_f491);
        self.taps = p.to_vec();
        self.tap_g = g.to_vec();
        let (p, g) = velvet::<{ VELVET_TAPS / 2 }>(sr, 0x1234_5679);
        self.taps_eco = p.to_vec();
        self.tap_g_eco = g.to_vec();
        self.hp.set(FilterType::Highpass, sr, SPREAD_HP, 0.707, 0.0);
        self.lp.set(FilterType::Lowpass, sr, SPREAD_LP, 0.707, 0.0);
        self.haas_hp.set(FilterType::Highpass, sr, 150.0, 0.707, 0.0);
        for a in &mut self.aps {
            a.line = Line::new((HAAS_MAX_S * sr) as usize + 8);
        }
        self.delay = [Line::new((HAAS_MAX_S * sr) as usize + 8), Line::new((HAAS_MAX_S * sr) as usize + 8)];
        self.bass.prepare(sr);
        let s = self.s;
        self.xo_cur = s.xovers;
        self.bands_cur = 0;
        self.cut_hz = s.side_cut_hz.max(20.0);
        self.cut_c = Coefs::new(self.cut_hz, 0.707, sr);
        self.set(&s);
        self.snap();
        self.reset();
    }

    /// New settings (audio-thread safe: targets only).
    pub fn set(&mut self, s: &WidthSettings) {
        self.s = *s;
        self.width.set(s.width.clamp(0.0, 2.0));
        let sp = s.spread.clamp(0.0, 1.0);
        self.spread.set(sp * sp);
        self.mid.set(if s.mid_db <= -23.9 { 0.0 } else { db_to_gain(s.mid_db.clamp(-24.0, 12.0)) });
        self.side.set(if s.side_db <= -23.9 { 0.0 } else { db_to_gain(s.side_db.clamp(-24.0, 12.0)) });
        self.pan.set(s.pan.clamp(-1.0, 1.0));
        self.gain.set(db_to_gain(s.gain_db.clamp(-24.0, 24.0)));
        self.pol_l.set(if s.invert_l { -1.0 } else { 1.0 });
        self.pol_r.set(if s.invert_r { -1.0 } else { 1.0 });
        self.swap.set(if s.swap { 1.0 } else { 0.0 });
        let bands = s.bands.clamp(1, 4);
        for (b, w) in self.band_w.iter_mut().zip(s.band_width) {
            b.set(w.clamp(0.0, 2.0));
        }
        self.mb.set(if bands > 1 { 1.0 } else { 0.0 });
        self.method.set(if s.method == SpreadMethod::Velvet { 1.0 } else { 0.0 });
        self.haas_safe.set(if s.haas == Haas::Safe { s.haas_mix.clamp(0.0, 1.0) } else { 0.0 });
        self.haas_plain.set(if s.haas == Haas::Plain { 1.0 } else { 0.0 });
        self.haas_ms.set(s.haas_ms.clamp(0.5, HAAS_MAX_S * 1000.0 - 1.0));
        self.side_cut.set(if s.side_cut_hz > 20.5 { 1.0 } else { 0.0 });
        self.bass.set(s.bass_hz);
    }

    pub fn settings(&self) -> &WidthSettings {
        &self.s
    }

    /// Jump every glide to its target.
    pub fn snap(&mut self) {
        for s in [
            &mut self.width,
            &mut self.spread,
            &mut self.mid,
            &mut self.side,
            &mut self.pan,
            &mut self.gain,
            &mut self.pol_l,
            &mut self.pol_r,
            &mut self.swap,
            &mut self.mb,
            &mut self.method,
            &mut self.haas_safe,
            &mut self.haas_plain,
            &mut self.haas_ms,
            &mut self.side_cut,
        ] {
            s.snap(s.target());
        }
        for b in self.band_w.iter_mut() {
            b.snap(b.target());
        }
        self.xo_cur = self.s.xovers;
        self.cut_hz = self.s.side_cut_hz.max(20.0);
        self.bass.snap();
        self.bands_cur = 0;
    }

    fn control(&mut self) {
        let sr = self.sr;
        let a = 1.0 - (-16.0 / (0.03 * sr)).exp();
        let bands = self.s.bands.clamp(1, 4);
        let mut changed = bands != self.bands_cur;
        let mut want = self.s.xovers;
        // keep the crossovers ascending and an octave apart at least
        want[0] = want[0].clamp(40.0, 0.4 * sr);
        want[1] = want[1].max(want[0] * 2.0).min(0.42 * sr);
        want[2] = want[2].max(want[1] * 2.0).min(0.45 * sr);
        for (c, w) in self.xo_cur.iter_mut().zip(want) {
            if *c != w {
                *c = glide_log(*c, w, a);
                changed = true;
            }
        }
        if changed {
            let n = if bands > 1 { bands } else { 2 };
            let f = [self.xo_cur[0] as f64, self.xo_cur[1] as f64, self.xo_cur[2] as f64];
            self.split.set(n, &f[..n - 1], LR4, Topology::Coherent, sr as f64);
            self.mid_ap.set(n, &f[..n - 1], LR4, Topology::Coherent, sr as f64);
            self.bands_cur = bands;
        }
        let want_cut = self.s.side_cut_hz.max(20.0).min(0.45 * sr);
        if self.cut_hz != want_cut {
            self.cut_hz = glide_log(self.cut_hz, want_cut, a);
        }
        self.cut_c = Coefs::new(self.cut_hz, 0.707, sr);
    }

    /// One frame.
    #[inline]
    pub fn tick(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.sr <= 0.0 {
            return (l, r);
        }
        if self.count & 15 == 0 {
            self.control();
        }
        self.count = self.count.wrapping_add(1);
        let a = l * self.pol_l.next();
        let b = r * self.pol_r.next();
        let sw = self.swap.next();
        let (a, b) = (a + (b - a) * sw, b + (a - b) * sw);
        let mut m = 0.5 * (a + b);
        let mut s = 0.5 * (a - b);
        let w = self.width.next();
        // multiband: the side split coherently, the mid through the same all-passes
        let mb = self.mb.next();
        let mut bw = [0.0f32; 4];
        for (o, b) in bw.iter_mut().zip(self.band_w.iter_mut()) {
            *o = b.next();
        }
        let mut side_out = s * w;
        if mb > 0.0 || self.bands_cur > 1 {
            let mut out = [0.0f64; MAX_BANDS];
            self.split.split(s as f64, &mut out);
            let n = self.split.bands();
            let mut sb = 0.0f32;
            for k in 0..n {
                sb += out[k] as f32 * bw[k.min(3)];
            }
            let m_ap = self.mid_ap.run(m as f64) as f32;
            if mb > 0.0 {
                side_out += (sb * w - side_out) * mb;
                m += (m_ap - m) * mb;
            }
        }
        s = side_out;
        // spread: a decorrelated copy of the mid, into the side only
        let sp = self.spread.next();
        let mh = self.lp.tick(self.hp.tick(m));
        let meth = self.method.next();
        let mut d = 0.0;
        if sp > 0.0 {
            let mut v = 0.0;
            let (taps, gains) = if self.s.eco { (&self.taps_eco, &self.tap_g_eco) } else { (&self.taps, &self.tap_g) };
            for (t, g) in taps.iter().zip(gains.iter()) {
                v += self.line.tap(*t) * g;
            }
            let c = 0.8 * self.line.tap(((COMB_S * self.sr) as usize).max(1));
            d = sp * (c + (v - c) * meth);
        }
        self.line.push(mh);
        s += d;
        // Safe Haas: an all-pass copy of the mid (above 150 Hz) into the side
        let hs = self.haas_safe.next();
        let hms = self.haas_ms.next() * 0.001 * self.sr;
        let hx = self.haas_hp.tick(m);
        let mut ap = hx;
        for (k, a) in self.aps.iter_mut().enumerate() {
            let dk = (hms * [1.0, 0.618, 0.382][k]).max(1.0);
            ap = a.tick(ap, dk, 0.5);
        }
        if hs > 0.0 {
            s += hs * ap * if self.s.haas_right { -1.0 } else { 1.0 };
        }
        // side low cut
        let sc = self.side_cut.next();
        let (_, _, hp) = self.cut.tick(&self.cut_c.0, s);
        s += (hp - s) * sc;
        let mg = self.mid.next();
        let sg = self.side.next();
        let (m, s) = (m * mg, s * sg);
        let (mut yl, mut yr) = (m + s, m - s);
        // Plain Haas: the chosen side late
        let hp_g = self.haas_plain.next();
        let dl = self.delay[0].read_cubic(hms.max(2.0));
        let dr = self.delay[1].read_cubic(hms.max(2.0));
        self.delay[0].push(yl);
        self.delay[1].push(yr);
        if hp_g > 0.0 {
            if self.s.haas_right {
                yr += (dr - yr) * hp_g;
            } else {
                yl += (dl - yl) * hp_g;
            }
        }
        let (yl, yr) = self.bass.tick(yl, yr);
        let p = self.pan.next();
        let gl = if p > 0.0 { (p * FRAC_PI_2).cos() } else { 1.0 };
        let gr = if p < 0.0 { (-p * FRAC_PI_2).cos() } else { 1.0 };
        let g = self.gain.next();
        (flush(yl * gl * g), flush(yr * gr * g))
    }

    pub fn reset(&mut self) {
        self.line.clear();
        self.hp.reset();
        self.lp.reset();
        self.haas_hp.reset();
        for a in &mut self.aps {
            a.line.clear();
        }
        for d in &mut self.delay {
            d.clear();
        }
        self.split.reset();
        self.mid_ap.reset();
        self.cut.reset();
        self.bass.reset();
        self.count = 0;
        self.snap();
    }
}
