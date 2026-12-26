//! Chop's factory Multi instruments (design `chop.md` §8, the Multi row of "Start here"): the
//! recordings the Felt Keys, Choir Ahh and Dusty Keys presets play, made inside StinStudio, so
//! nothing is downloaded and nothing third-party ships.
//!
//! - **Felt Keys:** the built-in Resonator (`resonator.rs`, a struck string) voiced as a felt
//!   piano (a soft hammer of felt, low brightness, the key bed's felt thump, bass that rings
//!   longer than treble), auto-sampled as Chop auto-samples any instrument
//!   ([`super::autosample`]): every minor third from C1 to C7 at three velocities, plus the soft
//!   probe that measures its velocity law, trimmed and levelled by the same code. The zones pan
//!   by key (the player's seat: bass left, treble right), release like a piano's dampers, and
//!   two damper recordings play on key up (`trigger=release`).
//! - **Choir Ahh:** the engine's own choir "ah" (`poly/textures.rs`' Choir Ah formants, the
//!   singer's formant of `singer.rs`) sung by a small section across E2 to C6, every minor
//!   third, at two dynamics (soft and breathy, full and bright), four round robins each with its
//!   own tuning, timing, vibrato and formant, each take looped in its sustain with a long baked
//!   crossfade.
//! - **Dusty Keys** plays Felt Keys through Chop's Era (12-bit 26 kHz).
//!
//! Everything here is deterministic (fixed seeds, no clock, no threads in the maths), so the
//! same kit renders the same bytes on every run: the engine renders a kit once into its cache
//! (`engine/chop_kits.rs`) and a project that uses it carries the files as its own media.
//! Off the audio thread only.

use std::f32::consts::{PI, TAU};

use super::autosample::{self as asmp, Placed, Spec, Take};
use crate::resonator::{Params as ResParams, ResVoice};

/// The rate every kit is rendered at (Chop's auto-sampling rate).
pub const SR: u32 = 48_000;

/// A factory instrument.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kit {
    /// Stable id ("felt-keys"): what the app asks for.
    pub id: &'static str,
    /// Its name as the channel and the cache folder show it.
    pub name: &'static str,
    /// Bumped whenever the recordings change, so an old cache is never mixed with a new map.
    pub version: u32,
    /// What is sampled (keys, velocities, round robins).
    pub spec: Spec,
    /// The takes are mono (written as mono files; the zones pan them).
    pub mono: bool,
}

pub const FELT_KEYS: Kit = Kit {
    id: "felt-keys",
    name: "Felt Keys",
    version: 2,
    spec: Spec { lo: 24, hi: 96, step: 3, layers: 3, rr: 1, hold: 9.0, tail: 0.5 },
    mono: true,
};

pub const CHOIR_AHH: Kit = Kit {
    id: "choir-ahh",
    name: "Choir Ahh",
    version: 2,
    spec: Spec { lo: 40, hi: 85, step: 3, layers: 2, rr: 4, hold: 2.4, tail: 0.0 },
    mono: false,
};

pub const KITS: &[Kit] = &[FELT_KEYS, CHOIR_AHH];

pub fn kit(id: &str) -> Option<&'static Kit> {
    KITS.iter().find(|k| k.id == id)
}

/// One recording of a kit.
#[derive(Clone, Debug, PartialEq)]
pub struct KitFile {
    /// File name in the kit's folder (no spaces: SFZ `sample=` takes it as it is).
    pub file: String,
    /// Interleaved stereo (both channels equal for a mono kit), exact 16-bit steps.
    pub data: Vec<f32>,
}

/// A rendered kit: its recordings and its zone map as a portable `.sfz` naming them.
#[derive(Clone, Debug, PartialEq)]
pub struct Rendered {
    pub files: Vec<KitFile>,
    pub sfz: String,
}

impl Kit {
    /// The kit's folder name in the cache ("Felt Keys v1").
    pub fn folder(&self) -> String {
        format!("{} v{}", self.name, self.version)
    }

    /// The `.sfz` file name in that folder.
    pub fn sfz_name(&self) -> String {
        format!("{}.sfz", self.id)
    }

    /// Renders every recording and the map. `progress(done, total)` counts keys (from several
    /// threads' work, reported on the caller's thread); `cancel` stops between keys.
    pub fn render(&self, cancel: &std::sync::atomic::AtomicBool, progress: &mut dyn FnMut(usize, usize)) -> Result<Rendered, String> {
        let roots = self.spec.roots();
        let keys = render_keys(self, &roots, cancel, progress)?;
        match self.id {
            "felt-keys" => Ok(felt_kit(self, keys)),
            "choir-ahh" => Ok(choir_kit(self, keys)),
            _ => Err(format!("no kit `{}`", self.id)),
        }
    }
}

/// Every key's takes, rendered on a few threads (each key on its own: the result does not
/// depend on how many threads ran), in key order.
fn render_keys(
    kit: &Kit,
    roots: &[u8],
    cancel: &std::sync::atomic::AtomicBool,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Vec<(u8, Vec<Take>)>, String> {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use std::sync::Mutex;
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 8);
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<Vec<Take>>>> = roots.iter().map(|_| Mutex::new(None)).collect();
    let total = roots.len();
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                if cancel.load(Relaxed) {
                    break;
                }
                let i = next.fetch_add(1, Relaxed);
                let Some(&root) = roots.get(i) else { break };
                let takes = match kit.id {
                    "felt-keys" => felt_key(kit, root),
                    _ => choir_key(kit, root),
                };
                if let Ok(mut s) = slots[i].lock() {
                    *s = Some(takes);
                }
                done.fetch_add(1, Relaxed);
            });
        }
        let mut last = usize::MAX;
        loop {
            let d = done.load(Relaxed);
            if d != last {
                progress(d, total);
                last = d;
            }
            if d >= total || cancel.load(Relaxed) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    });
    if cancel.load(Relaxed) {
        return Err("cancelled".into());
    }
    let mut out = Vec::with_capacity(total);
    for (slot, &root) in slots.into_iter().zip(roots) {
        let takes = slot.into_inner().ok().flatten().ok_or("a key was not rendered")?;
        out.push((root, takes));
    }
    Ok(out)
}

// ------------------------------------------------------------------ small tools

/// xorshift32, −1..1 and 0..1.
struct Rng(u32);

impl Rng {
    fn new(seed: u32) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9).max(1))
    }
    fn bi(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
    fn uni(&mut self) -> f32 {
        self.bi() * 0.5 + 0.5
    }
}

fn seed_of(kit: u32, root: u8, vel: u8, rr: u8) -> u32 {
    kit.wrapping_mul(0x0100_0193) ^ (u32::from(root) << 16) ^ (u32::from(vel) << 8) ^ u32::from(rr)
}

fn lp_coef(hz: f32) -> f32 {
    1.0 - (-TAU * hz / SR as f32).exp()
}

/// Rounds to an exact 16-bit step (what the `.wav` stores), so the cached file reads back as
/// exactly these values.
fn to_16bit(x: f32) -> f32 {
    ((x * 32768.0).round().clamp(-32768.0, 32767.0)) / 32768.0
}

fn peak(d: &[f32]) -> f32 {
    d.iter().fold(0f32, |m, x| m.max(x.abs()))
}

fn midi_hz(k: f32) -> f32 {
    440.0 * ((k - 69.0) / 12.0).exp2()
}

/// A two-pole resonator ringing at `hz` (Q from its decay `t60`), normalised gain.
#[derive(Clone, Copy)]
struct Reso {
    a1: f32,
    a2: f32,
    g: f32,
    y1: f32,
    y2: f32,
}

impl Reso {
    fn new(hz: f32, t60: f32) -> Self {
        let w = TAU * hz / SR as f32;
        let r = (-6.91 / (t60.max(1e-4) * SR as f32)).exp();
        Reso { a1: 2.0 * r * w.cos(), a2: -r * r, g: (1.0 - r * r) * 0.5, y1: 0.0, y2: 0.0 }
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let y = self.g * x + self.a1 * self.y1 + self.a2 * self.y2;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Replaces `sample=src<i>` with file `names[i]` in an auto-sampler map.
fn name_samples(text: &str, names: &[String]) -> String {
    let mut out = String::with_capacity(text.len() + names.len() * 24);
    for line in text.lines() {
        let mut first = true;
        for tok in line.split(' ') {
            if !first {
                out.push(' ');
            }
            first = false;
            match tok.strip_prefix("sample=src").and_then(|i| i.parse::<usize>().ok()).and_then(|i| names.get(i)) {
                Some(n) => {
                    out.push_str("sample=");
                    out.push_str(n);
                }
                None => out.push_str(tok),
            }
        }
        out.push('\n');
    }
    out
}

// ------------------------------------------------------------------ Felt Keys

/// The felt piano patch on the Resonator at key `root`: a soft felt hammer (long, soft contact,
/// little hardness), the String material with a little stiffness, low brightness, two unison
/// strings beating gently (Life), velocity opening the tone (Dynamics); the decay key-tracked as a
/// piano's (about 8.6 s at C1, 4.9 s at C4, 2.8 s at C7). No motion, no effects: Chop adds its
/// own.
fn felt_patch(root: u8) -> ResParams {
    let decay = (9.0 * (-(f32::from(root) - 21.0) / 44.0).exp2()).clamp(2.0, 9.5);
    ResParams {
        exciter: 0,
        hardness: 0.12,
        grit: 0.05,
        sustain: 0.4,
        material: 0.03,
        structure: 0.24,
        position: 0.3,
        brightness: 0.34,
        decay,
        dynamics: 0.92,
        motion: 0.0,
        motion_target: 1,
        life: 0.3,
        ensemble: 0.0,
        space: 0.0,
    }
}

/// How long a Felt Keys zone sounds on after key up (a felt damper: about 0.55 s low, 0.28 s high).
fn felt_release(root: u8) -> f32 {
    let t = ((f32::from(root) - 21.0) / 87.0).clamp(0.0, 1.0);
    0.55 + (0.28 - 0.55) * t
}

/// The zone's place in the stereo field: the player's seat (bass left, treble right).
fn felt_pan(root: u8) -> f32 {
    ((f32::from(root) - 60.0) / 36.0).clamp(-1.0, 1.0) * 30.0
}

/// One felt hit: the Resonator note (held `hold` seconds, then released), through the felt's
/// mellow low pass (opening with velocity and up the keys), with the key bed's thump under it.
/// Interleaved stereo (both channels equal), `hold + tail` seconds or until it has died away.
fn felt_hit(root: u8, vel: u8, hold: f32, tail: f32) -> Vec<f32> {
    let sr = SR as f32;
    let p = felt_patch(root);
    let v = f32::from(vel) / 127.0;
    let mut voice = ResVoice::new(sr);
    voice.note_on(root, v, &p, seed_of(1, root, vel, 0));
    let hold_n = (hold * sr) as usize;
    let n = ((hold + tail) * sr) as usize;
    let fc = ((700.0 + 4200.0 * v.powf(1.4)) * ((f32::from(root) - 60.0) / 40.0).exp2()).clamp(600.0, 7500.0);
    let a = lp_coef(fc);
    let (mut l1, mut l2) = (0f32, 0f32);
    let mut tone = Vec::with_capacity(n);
    for i in 0..n {
        if i == hold_n {
            voice.release();
        }
        let y = voice.sample(&p, 1.0);
        l1 += (y - l1) * a;
        l2 += (l1 - l2) * a;
        // felt meets the string over a few milliseconds: no click at the front
        let f = (i as f32 / (0.004 * sr)).min(1.0);
        tone.push(l2 * (0.5 - 0.5 * (PI * f).cos()));
        if i > (0.2 * sr) as usize && i % 256 == 0 && voice.spent() {
            break;
        }
    }
    // the key bed's felt thump: a short low thud and a puff of dull noise, relatively louder
    // when played softly (the felt is heard before the string)
    let tp = peak(&tone).max(1e-9);
    let amt = tp * 10f32.powf(-(24.0 - 7.0 * (1.0 - v)) / 20.0);
    let mut rng = Rng::new(seed_of(2, root, vel, 0));
    let thud_hz = 82.0 + 0.25 * (f32::from(root) - 60.0);
    let mut nlp = 0f32;
    let na = lp_coef(650.0);
    for (i, s) in tone.iter_mut().enumerate().take((0.15 * sr) as usize) {
        let t = i as f32 / sr;
        let att = (t / 0.0015).min(1.0);
        let body = (TAU * thud_hz * t).sin() * (-t / 0.028).exp();
        nlp += (rng.bi() - nlp) * na;
        let puff = nlp * 3.0 * (-t / 0.007).exp();
        *s += amt * att * (0.75 * body + 0.6 * puff);
    }
    tone.iter().flat_map(|&x| [x, x]).collect()
}

/// A felt damper landing on the strings at key up (two variants): a dull low thud and a short
/// muted rattle, about 0.3 s.
fn damper(variant: u32) -> Vec<f32> {
    let sr = SR as f32;
    let n = (0.3 * sr) as usize;
    let mut rng = Rng::new(0xDA3F ^ variant);
    let hz = [74.0, 91.0][variant as usize % 2];
    let mut band = [Reso::new(330.0 + 60.0 * variant as f32, 0.05), Reso::new(780.0, 0.04)];
    let mut out = Vec::with_capacity(2 * n);
    for i in 0..n {
        let t = i as f32 / sr;
        let att = (t / 0.003).min(1.0);
        let thud = (TAU * hz * t).sin() * (-t / 0.04).exp();
        let x = rng.bi() * (-t / 0.05).exp();
        let rattle = band[0].tick(x) * 6.0 + band[1].tick(x) * 3.0;
        let y = att * (0.8 * thud + 0.5 * rattle);
        out.extend([y, y]);
    }
    let f = (0.01 * sr) as usize;
    for k in 0..f {
        let g = k as f32 / f as f32;
        let i = n - 1 - k;
        out[2 * i] *= g;
        out[2 * i + 1] *= g;
    }
    out
}

/// One key of Felt Keys: its three velocities (and the probe on the middle key) rendered and
/// cut by the auto-sampler, the release set to the felt damper's. The key's takes are levelled
/// together (the hardest take's first 0.4 s to −18 dBFS RMS, a little lower at the ends of the
/// keyboard, as a player hears a piano), so the velocity layers keep their own levels.
fn felt_key(kit: &Kit, root: u8) -> Vec<Take> {
    let s = &kit.spec;
    let mut hits: Vec<(u8, u8, Vec<f32>)> = s.hits(root).into_iter().map(|(v, r)| (v, r, felt_hit(root, v, s.hold, s.tail))).collect();
    let top_vel = s.velocities().last().copied().unwrap_or(127);
    let loud = hits.iter().find(|h| h.0 == top_vel && h.1 == 0).map_or(0.0, |h| rms(&h.2, 0, (0.4 * SR as f32) as usize)).max(1e-9);
    let edge = ((f32::from(root) - 60.0).abs() / 36.0).clamp(0.0, 1.0);
    let g = 10f32.powf((-18.0 - 1.5 * edge * edge) / 20.0) / loud;
    for h in hits.iter_mut() {
        h.2.iter_mut().for_each(|x| *x *= g);
    }
    let mut takes = asmp::process_key(hits, SR, s.hold);
    for t in takes.iter_mut() {
        t.release = felt_release(root);
    }
    takes
}

/// The Felt Keys kit: the auto-sampler's map (its velocity law from the probe), the zones panned
/// by key, two damper recordings on key up.
fn felt_kit(kit: &Kit, keys: Vec<(u8, Vec<Take>)>) -> Rendered {
    let s = &kit.spec;
    let (pk, _) = s.probe();
    let v0 = s.velocities()[0];
    let k = keys
        .iter()
        .find(|(r, _)| *r == pk)
        .and_then(|(_, t)| Some((t.iter().find(|x| x.vel == v0 && x.rr == 0)?, t.iter().find(|x| x.rr == u8::MAX)?)))
        .map_or(1.0, |(a, p)| asmp::velocity_law(a, p));
    // the files peak at −1 dBFS; the map's volume plays them back at the level they were made
    let norm = asmp::norm_factor(keys.iter().flat_map(|(_, t)| t.iter()).filter(|t| t.rr != u8::MAX)).min(1.0);
    let mut files = vec![];
    let mut placed_ix: Vec<(u8, usize)> = vec![];
    for (root, takes) in &keys {
        for t in takes.iter().filter(|t| t.rr != u8::MAX) {
            placed_ix.push((*root, files.len()));
            files.push(KitFile {
                file: format!("{}_{}_v{}.wav", kit.id, root, t.vel),
                data: t.data.iter().map(|&x| to_16bit(x * norm)).collect(),
            });
        }
    }
    let flat: Vec<&Take> = keys.iter().flat_map(|(_, t)| t.iter().filter(|t| t.rr != u8::MAX)).collect();
    let placed: Vec<Placed> = placed_ix.iter().zip(&flat).map(|(&(root, i), take)| Placed { root, source: i as u64, take }).collect();
    let map = asmp::map_text(s, &placed, k, norm, SR);
    let names: Vec<String> = files.iter().map(|f| f.file.clone()).collect();
    let mut sfz = String::new();
    for line in name_samples(&map, &names).lines() {
        sfz.push_str(line);
        if let Some(rest) = line.strip_prefix("<group> ") {
            let key = rest.split(' ').find_map(|t| t.strip_prefix("pitch_keycenter=")).and_then(|x| x.parse::<u8>().ok());
            if let Some(key) = key {
                sfz.push_str(&format!(" pan={:.1}", felt_pan(key)));
            }
        }
        sfz.push('\n');
    }
    // key up: a felt damper on the strings (softer after a long note), at the level the key was played
    let top = flat.iter().map(|t| peak(&t.data)).fold(0f32, f32::max).max(1e-9) * norm;
    sfz.push_str(
        "<group> trigger=release lokey=0 hikey=127 pitch_keycenter=60 pitch_keytrack=0 amp_veltrack=100 rt_decay=3 loop_mode=one_shot\n",
    );
    for variant in 0..2u32 {
        let d = damper(variant);
        let g = top * 10f32.powf(-36.0 / 20.0) / peak(&d).max(1e-9);
        let file = format!("{}_damper_{}.wav", kit.id, variant + 1);
        sfz.push_str(&format!("<region> sample={file} seq_length=2 seq_position={}\n", variant + 1));
        files.push(KitFile { file, data: d.iter().map(|&x| to_16bit(x * g)).collect() });
    }
    let header = format!(
        "// {} (StinStudio factory instrument, v{}): the built-in Resonator voiced as a felt piano, auto-sampled by Chop\n",
        kit.name, kit.version
    );
    Rendered { files, sfz: header + &sfz }
}

// ------------------------------------------------------------------ Choir Ahh

/// "Ah" (F, bandwidth, level): the engine's Choir Ah (`textures.rs`) with the singer's formant.
const AH: [(f32, f32, f32); 5] =
    [(750.0, 90.0, 1.0), (1180.0, 110.0, 0.55), (2600.0, 160.0, 0.22), (2950.0, 380.0, 0.14), (3300.0, 200.0, 0.1)];

fn formant_env(f: f32, fm: &[(f32, f32, f32)], scale: f32, soft: bool) -> f32 {
    fm.iter()
        .enumerate()
        .map(|(i, &(c, b, a))| {
            // soft singing loses the upper formants (and the singer's formant most)
            let a = if soft && i >= 2 { a * if i == 3 { 0.25 } else { 0.5 } } else { a };
            let c = c * scale;
            a / (1.0 + ((f - c) / (b * scale * 0.5)).powi(2))
        })
        .sum::<f32>()
        + 0.004
}

/// One cycle of a voice singing "ah" at `f0` (formants fixed in Hz: the throat, not the note),
/// band-limited for a pitch up to `f0 · 1.03`, peak 1.
fn ah_cycle(f0: f32, scale: f32, soft: bool) -> Vec<f32> {
    const LEN: usize = 2048;
    let tilt = if soft { 1.15 } else { 0.85 };
    let top = ((SR as f32 * 0.45) / (f0 * 1.03)).floor().max(1.0) as usize;
    let mut t = vec![0f64; LEN + 1];
    for k in 1..=top {
        let a = f64::from(formant_env(f0 * k as f32, &AH, scale, soft) / (k as f32).powf(tilt));
        if a < 1e-6 {
            continue;
        }
        // the sine by rotation (exact enough over one cycle, far cheaper than sin per sample)
        let w = std::f64::consts::TAU * k as f64 / LEN as f64;
        let (c, s) = (w.cos(), w.sin());
        let (mut re, mut im) = (1.0f64, 0.0f64);
        for x in t.iter_mut().take(LEN) {
            *x += a * im;
            let r = re * c - im * s;
            im = re * s + im * c;
            re = r;
        }
    }
    t[LEN] = t[0];
    let pk = t.iter().fold(0f64, |m, &x| m.max(x.abs())).max(1e-12);
    t.iter().map(|&x| (x / pk) as f32).collect()
}

#[inline]
fn read(t: &[f32], ph: f32) -> f32 {
    let len = t.len() - 1;
    let x = ph * len as f32;
    let i = (x as usize).min(len - 1);
    let f = x - i as f32;
    t[i] + (t[i + 1] - t[i]) * f
}

/// A slow random wander in −1..1.
struct Wander {
    v: f32,
    to: f32,
    left: u32,
    period: u32,
    a: f32,
    rng: Rng,
}

impl Wander {
    fn new(seed: u32, period_s: f32) -> Self {
        Wander { v: 0.0, to: 0.0, left: 0, period: (period_s * SR as f32) as u32, a: lp_coef(1.0 / period_s), rng: Rng::new(seed) }
    }
    #[inline]
    fn tick(&mut self) -> f32 {
        if self.left == 0 {
            self.to = self.rng.bi();
            self.left = self.period.max(1);
        }
        self.left -= 1;
        self.v += (self.to - self.v) * self.a;
        self.v
    }
}

/// The section's formant scale at key `root`: low voices' "ah" at the bottom, higher voices'
/// (brighter, about 12 % up) at the top.
fn choir_scale(root: u8) -> f32 {
    0.93 + 0.19 * ((f32::from(root) - 40.0) / 45.0).clamp(0.0, 1.0)
}

/// One take of the section singing "ah" on `root`: soft (`vel` < 100: breathy, darker, slower
/// to speak) or full. Round robin `rr` is its own performance: the section's tuning (a few
/// cents), each singer's entry (up to 30 ms apart), vibrato and drift, and the formants
/// (about ±2 %). `n` frames of interleaved stereo.
fn choir_hit(root: u8, vel: u8, rr: u8, n: usize) -> Vec<f32> {
    let sr = SR as f32;
    let soft = vel < 100;
    let mut rng = Rng::new(seed_of(3, root, vel, rr));
    let voices = if root <= 72 { 6 } else { 5 };
    let f0 = midi_hz(f32::from(root));
    let rr_cents = [0.0, 3.0, -2.5, 1.5][rr as usize % 4] + rng.bi();
    let rr_formant = 1.0 + [0.0, 0.018, -0.015, 0.008][rr as usize % 4];
    let attack = if soft { 0.2 } else { 0.12 };
    let (mut l, mut r) = (vec![0f32; n], vec![0f32; n]);
    for v in 0..voices {
        let scale = choir_scale(root) * rr_formant * (1.0 + 0.02 * rng.bi());
        let table = ah_cycle(f0, scale, soft);
        let det = (rr_cents + 7.0 * rng.bi()) / 100.0;
        let vib_hz = 4.7 + 0.9 * rng.uni();
        let vib_d = 0.05 + 0.05 * rng.uni();
        let vib_ph = rng.uni() * TAU;
        let vib_in = 0.25 + 0.2 * rng.uni();
        let entry = (0.03 * rng.uni() * sr) as usize;
        let pan = if voices > 1 { (v as f32 / (voices - 1) as f32) * 2.0 - 1.0 } else { 0.0 };
        let (gl, gr) = (((pan * 0.65 + 1.0) * PI * 0.25).cos(), ((pan * 0.65 + 1.0) * PI * 0.25).sin());
        let mut drift = Wander::new(seed_of(4, root, vel, rr) ^ (v as u32 * 101), 0.9);
        let mut swell = Wander::new(seed_of(5, root, vel, rr) ^ (v as u32 * 211), 1.4);
        let mut ph = rng.uni();
        let a_n = (attack * (0.85 + 0.3 * rng.uni()) * sr).max(1.0);
        for i in entry..n {
            let t = (i - entry) as f32 / sr;
            let vib_amt = ((t - vib_in) / 0.35).clamp(0.0, 1.0);
            let st = det + vib_d * vib_amt * (TAU * vib_hz * t + vib_ph).sin() + 0.05 * drift.tick();
            ph += f0 * (st / 12.0).exp2() / sr;
            ph -= ph.floor();
            let x = (i - entry) as f32 / a_n;
            let env = if x < 1.0 { x * x * (3.0 - 2.0 * x) } else { 1.0 };
            let s = read(&table, ph) * env * (0.85 + 0.15 * swell.tick());
            l[i] += s * gl;
            r[i] += s * gr;
        }
    }
    // breath through the vowel's formants: more when singing softly, most on the entry
    let breath = if soft { 0.06 } else { 0.03 };
    for (side, out) in [&mut l, &mut r].into_iter().enumerate() {
        let mut nr = Rng::new(seed_of(6, root, vel, rr) ^ side as u32);
        let sc = choir_scale(root) * rr_formant;
        let mut bands: Vec<(Reso, f32)> = AH.iter().map(|&(c, b, a)| (Reso::new(c * sc, 2.2 / b), a)).collect();
        for (i, o) in out.iter_mut().enumerate() {
            let t = i as f32 / sr;
            let onset = 1.0 + 1.5 * (-t / 0.12).exp();
            let x = nr.bi();
            let s: f32 = bands.iter_mut().map(|(f, a)| f.tick(x) * *a).sum();
            *o += s * breath * onset * (t / 0.05).min(1.0) * voices as f32 * 0.25;
        }
    }
    l.iter().zip(&r).flat_map(|(&a, &b)| [a, b]).collect()
}

/// RMS of frames `a..b` of interleaved stereo.
fn rms(d: &[f32], a: usize, b: usize) -> f32 {
    let b = b.min(d.len() / 2);
    if b <= a {
        return 0.0;
    }
    let s: f64 = d[2 * a..2 * b].iter().map(|&x| f64::from(x) * f64::from(x)).sum();
    (s / (2 * (b - a)) as f64).sqrt() as f32
}

/// One key of Choir Ahh: every dynamic and round robin, each looped from 1.0 s to its end with
/// a 0.4 s equal-power crossfade baked in (an ensemble never repeats exactly, so it is crossfaded
/// as uncorrelated sound), levelled to the dynamic's sustain level.
fn choir_key(kit: &Kit, root: u8) -> Vec<Take> {
    let s = &kit.spec;
    let sr = SR as usize;
    let le = (f64::from(s.hold) * SR as f64) as usize;
    let ls = sr;
    let x = (0.4 * SR as f32) as usize;
    let mut out = vec![];
    for (vel, rr) in s.velocities().into_iter().flat_map(|v| (0..s.rr).map(move |r| (v, r))) {
        let mut d = choir_hit(root, vel, rr, le + 8);
        // the sustain to −24 dBFS RMS (full) or −31 dBFS (soft), the same at every key (a
        // four-note chord stays clear of clipping)
        let target = if vel < 100 { 10f32.powf(-31.0 / 20.0) } else { 10f32.powf(-24.0 / 20.0) };
        let g = target / rms(&d, ls, le).max(1e-9);
        d.iter_mut().for_each(|v| *v *= g);
        let held = rms(&d, 0, le);
        for j in 0..x {
            let t = (j as f32 + 0.5) / x as f32;
            let (ga, gb) = ((t * PI * 0.5).cos(), (t * PI * 0.5).sin());
            let f = le - x + j;
            for c in 0..2 {
                d[2 * f + c] = d[2 * f + c] * ga + d[2 * (ls - x + j) + c] * gb;
            }
        }
        let head: Vec<f32> = d[2 * ls..2 * (ls + 4)].to_vec();
        d.truncate(2 * le);
        d.extend_from_slice(&head);
        let release = if vel < 100 { 0.42 } else { 0.34 };
        out.push(Take { vel, rr, data: d, looped: Some((ls, le)), release, rms: held });
    }
    out
}

/// The Choir Ahh kit: two dynamics crossfading, four round robins, its level below the soft
/// layer falling as the square root of velocity.
fn choir_kit(kit: &Kit, keys: Vec<(u8, Vec<Take>)>) -> Rendered {
    let s = &kit.spec;
    let norm = asmp::norm_factor(keys.iter().flat_map(|(_, t)| t.iter())).min(1.0);
    let mut files = vec![];
    let mut placed_ix: Vec<(u8, usize)> = vec![];
    for (root, takes) in &keys {
        for t in takes {
            placed_ix.push((*root, files.len()));
            files.push(KitFile {
                file: format!("{}_{}_v{}_rr{}.wav", kit.id, root, t.vel, t.rr + 1),
                data: t.data.iter().map(|&x| to_16bit(x * norm)).collect(),
            });
        }
    }
    let flat: Vec<&Take> = keys.iter().flat_map(|(_, t)| t.iter()).collect();
    let placed: Vec<Placed> = placed_ix.iter().zip(&flat).map(|(&(root, i), take)| Placed { root, source: i as u64, take }).collect();
    let map = asmp::map_text(s, &placed, 0.5, norm, SR);
    let names: Vec<String> = files.iter().map(|f| f.file.clone()).collect();
    let header = format!(
        "// {} (StinStudio factory instrument, v{}): the engine's choir singing \"ah\", two dynamics, four round robins\n",
        kit.name, kit.version
    );
    Rendered { files, sfz: header + &name_samples(&map, &names) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_names_replace_only_source_tokens() {
        let t = "<group> lokey=0\n<region> sample=src1 lovel=1 hivel=42\n<region> sample=src0 x=src1\n";
        let out = name_samples(t, &["a.wav".into(), "b.wav".into()]);
        assert_eq!(out, "<group> lokey=0\n<region> sample=b.wav lovel=1 hivel=42\n<region> sample=a.wav x=src1\n");
    }

    #[test]
    fn a_choir_cycle_is_band_limited_and_peaks_at_one() {
        let t = ah_cycle(midi_hz(84.0), 1.1, false);
        assert!((peak(&t) - 1.0).abs() < 1e-4);
        assert!((t[0] - t[t.len() - 1]).abs() < 1e-6);
    }
}
