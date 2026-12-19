//! Grove's **Found** library: sources made in code, in the design's seven groups. Two origins:
//! the Hybrid's built-in textures (`poly::textures`, reused as the library's start, mixed to
//! mono) and Grove's own procedural renders (modal hits, plucked strings, noise-driven
//! resonator banks, formant voices, weather and room beds). Every source renders off the audio
//! thread with a fixed seed (the same samples everywhere), at 44.1 kHz, stored as 16-bit, and
//! is levelled: one-shots to the same RMS over their first half second, held sources to the
//! same RMS over the loop (unpitched beds 10 dB lower), peaks under −1 dBFS. Held sources are
//! seamless loops; pitched sources sound C4.
//!
//! [`library`] renders everything once per process (about 18 MB) and hands out `&'static`
//! buffers, so the audio thread only ever reads; [`SourceBuf::from_f32`] makes the same kind
//! of buffer from any recording (a Sample layer, a Capture, Grow from audio).

use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

use super::super::super::shared::delayline::hermite;
use super::super::super::shared::grain::GrainSource;
use super::super::super::shared::noise::Rng;

/// Render rate of the library.
pub const SR: f32 = 44_100.0;
/// C4, the pitch of every pitched source.
const F0: f32 = 261.625_58;
const RMS: f32 = 0.126;
const BED_GAIN: f32 = 0.316;
const PEAK: f32 = 0.891;
const HELD_S: f32 = 4.0;
const XF_S: f32 = 1.0;
const SHOT_S: f32 = 2.5;

pub const GROUPS: [&str; 7] =
    ["Tap & Knock", "Pluck & Tine", "Bowed & Rubbed", "Breath & Voice", "Air & Weather", "Room & Crackle", "Tuned Foley"];

/// Where a source comes from.
#[derive(Clone, Copy, Debug)]
pub enum Origin {
    /// A `poly::textures` id.
    Tex(&'static str),
    /// One of Grove's own recipes.
    Gen,
}

#[derive(Clone, Copy, Debug)]
pub struct FoundInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub group: u8,
    /// Loops while held (a bed or a sustained sound); false for a one-shot.
    pub held: bool,
    pub pitched: bool,
    pub origin: Origin,
}

const fn tex(id: &'static str, name: &'static str, group: u8, held: bool, pitched: bool) -> FoundInfo {
    FoundInfo { id, name, group, held, pitched, origin: Origin::Tex(id) }
}
const fn gen(id: &'static str, name: &'static str, group: u8, held: bool, pitched: bool) -> FoundInfo {
    FoundInfo { id, name, group, held, pitched, origin: Origin::Gen }
}

/// The library, in a fixed order (presets store the index).
pub const FOUND: [FoundInfo; 46] = [
    gen("knuckle-wood", "Knuckle on Wood", 0, false, true),
    tex("wood", "Wood Knock", 0, false, true),
    gen("table-tap", "Table Tap", 0, false, true),
    gen("box-thump", "Cardboard Thump", 0, false, true),
    tex("felt", "Felt Thump", 0, false, true),
    tex("glass-tap", "Glass Tap", 0, false, true),
    gen("stone-click", "Stone Click", 0, false, true),
    gen("kalimba", "Kalimba", 1, false, true),
    gen("music-box", "Music Box Tine", 1, false, true),
    gen("rubber-band", "Rubber Band", 1, false, true),
    gen("nylon", "Nylon Pluck", 1, false, true),
    tex("pluck", "String Pluck", 1, false, true),
    tex("tine", "Tine", 1, false, true),
    gen("felt-wood", "Felt Wood Pluck", 1, false, true),
    tex("glass-rim", "Glass Rim", 2, true, true),
    tex("bowed-bowl", "Bowed Bowl", 2, true, true),
    tex("bowed-metal", "Bowed Metal", 2, true, true),
    gen("bowed-cymbal", "Bowed Cymbal", 2, true, true),
    gen("wine-glass", "Wine Glass", 2, true, true),
    tex("bowed-strings", "Bowed Strings", 2, true, true),
    tex("choir-oo", "Choir Oo", 3, true, true),
    tex("choir-ah", "Choir Ah", 3, true, true),
    tex("hum", "Hum", 3, true, true),
    gen("hum-mm", "Hummed Mm", 3, true, true),
    gen("whisper-ah", "Whisper Ah", 3, true, true),
    tex("breath-flute", "Breath Flute", 3, true, true),
    gen("bottle-blow", "Bottle Blow", 3, true, true),
    tex("breath-puff", "Breath Puff", 3, false, true),
    tex("wind", "Wind", 4, true, false),
    tex("hollow-air", "Hollow Air", 4, true, true),
    gen("rain-roof", "Rain on Roof", 4, true, false),
    gen("thunder", "Far Thunder", 4, true, false),
    gen("gusts", "Gusts", 4, true, false),
    tex("vinyl", "Vinyl Dust", 5, true, false),
    gen("fire", "Fire Crackle", 5, true, false),
    gen("tape-hiss", "Tape Hiss", 5, true, false),
    gen("room-tone", "Room Tone", 5, true, false),
    gen("bowl-ring", "Kitchen Bowl", 6, false, true),
    gen("pan-lid", "Pan Lid", 6, false, true),
    gen("steel-bowl", "Steel Bowl Drum", 6, false, true),
    tex("crystal", "Crystal Dust", 6, true, true),
    tex("metal-ping", "Metal Ping", 6, false, true),
    tex("fm-glass", "FM Glass", 6, true, true),
    tex("gong-wash", "Gong Wash", 6, true, true),
    gen("log-drum", "Log Drum", 6, false, true),
    gen("marimba", "Wood Marimba", 6, false, true),
];

/// Display names in library order (the `src` rows' options).
pub const NAMES: [&str; 46] = {
    let mut n = [""; 46];
    let mut i = 0;
    while i < 46 {
        n[i] = FOUND[i].name;
        i += 1;
    }
    n
};

/// A source as the audio thread reads it: mono 16-bit at `sr`, sounding `root` (MIDI).
#[derive(Clone, Debug)]
pub struct SourceBuf {
    pub data: Vec<i16>,
    pub sr: f32,
    pub root: f32,
    /// A seamless loop (held while the key is down).
    pub held: bool,
}

const I16_TO_F: f32 = 1.0 / 32_767.0;

impl SourceBuf {
    /// A buffer from any mono recording (off the audio thread).
    pub fn from_f32(mono: &[f32], sr: f32, root: f32, held: bool) -> Self {
        let data = mono.iter().map(|&x| (x.clamp(-1.0, 1.0) * 32_767.0).round() as i16).collect();
        SourceBuf { data, sr, root, held }
    }

    #[inline]
    pub fn frames(&self) -> usize {
        self.data.len()
    }

    #[inline]
    fn at(&self, i: usize) -> f32 {
        self.data[i] as f32 * I16_TO_F
    }

    /// A Hermite read at `pos`; outside the buffer it is silent, unless `wrap` (a loop).
    #[inline]
    pub fn read(&self, pos: f64, wrap: bool) -> f32 {
        let n = self.data.len();
        if n < 4 {
            return 0.0;
        }
        if wrap {
            let p = pos.rem_euclid(n as f64);
            let i = p as usize;
            let f = (p - i as f64) as f32;
            let w = |k: isize| self.at((i as isize + k).rem_euclid(n as isize) as usize);
            return hermite(f, w(-1), w(0), w(1), w(2));
        }
        if !(0.0..(n - 2) as f64).contains(&pos) {
            return 0.0;
        }
        let i = pos as usize;
        let f = (pos - i as f64) as f32;
        let xm1 = if i > 0 { self.at(i - 1) } else { self.at(0) };
        hermite(f, xm1, self.at(i), self.at(i + 1), self.at(i + 2))
    }
}

impl GrainSource for SourceBuf {
    fn len(&self) -> f64 {
        self.data.len() as f64
    }
    #[inline]
    fn read(&self, pos: f64, _inc: f32) -> f32 {
        SourceBuf::read(self, pos, self.held)
    }
}

/// The whole library, rendered on first use (call it off the audio thread: `prepare` does).
pub fn library() -> &'static [SourceBuf] {
    static L: OnceLock<Vec<SourceBuf>> = OnceLock::new();
    L.get_or_init(|| FOUND.iter().map(render).collect())
}

/// Renders one source (deterministic).
pub fn render(info: &FoundInfo) -> SourceBuf {
    let seed = info.id.bytes().fold(2_166_136_261u32, |h, b| (h ^ b as u32).wrapping_mul(16_777_619));
    let mut x = match info.origin {
        Origin::Tex(id) => {
            let a = crate::poly::textures::render(id).expect("texture id");
            let d = a.content();
            let sr = a.sr as f32;
            let mono: Vec<f32> = d.chunks(2).map(|c| 0.5 * (c[0] + c.get(1).copied().unwrap_or(c[0]))).collect();
            debug_assert_eq!(sr, SR);
            mono
        }
        Origin::Gen => {
            let len = if info.held { HELD_S + XF_S } else { SHOT_S };
            let n = (len * SR) as usize;
            let raw = gen_raw(info.id, n, seed);
            if info.held {
                seamless(raw, (HELD_S * SR) as usize)
            } else {
                raw
            }
        }
    };
    level(&mut x, info.held, if info.held && !info.pitched { BED_GAIN } else { 1.0 });
    SourceBuf::from_f32(&x, SR, 60.0, info.held)
}

/// Crossfades the tail past `n` into the start (equal power): a loop with no seam.
fn seamless(x: Vec<f32>, n: usize) -> Vec<f32> {
    let xf = x.len().saturating_sub(n).min(n);
    let mut y = x[..n].to_vec();
    for i in 0..xf {
        let t = i as f32 / xf as f32;
        let (a, b) = ((t * PI * 0.5).sin(), (t * PI * 0.5).cos());
        y[i] = x[i] * a + x[n + i] * b;
    }
    y
}

fn level(x: &mut [f32], held: bool, gain: f32) {
    let m = if held { x.len() } else { x.len().min((0.5 * SR) as usize) };
    let rms = (x[..m].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / m.max(1) as f64).sqrt() as f32;
    if rms < 1e-9 {
        return;
    }
    let mut g = RMS * gain / rms;
    let pk = x.iter().fold(0f32, |a, v| a.max(v.abs())) * g;
    if pk > PEAK {
        g *= PEAK / pk;
    }
    x.iter_mut().for_each(|v| *v *= g);
}

// ------------------------------------------------------------------ recipes

/// A struck modal body: Σ amp·e^(−t/τ)·sin(2π·f·t) over `modes` (ratio, amp, t60 s), with a
/// short mallet noise of `click` level and `soft` (0 hard … 1 felt) attack.
fn struck(n: usize, f0: f32, modes: &[(f32, f32, f32)], click: f32, soft: f32, rng: &mut Rng) -> Vec<f32> {
    let mut y = vec![0.0f32; n];
    let att = (0.0005 + soft * 0.006) * SR;
    for &(ratio, amp, t60) in modes {
        let f = f0 * ratio;
        if f >= 0.45 * SR {
            continue;
        }
        let k = 6.9078 / (t60 * SR);
        let ph = rng.white() * 0.3;
        let (w, decay) = (TAU * f / SR, (-k).exp());
        let mut e = amp;
        for (i, v) in y.iter_mut().enumerate() {
            let a = (i as f32 / att).min(1.0);
            *v += e * a * (w * i as f32 + ph).sin();
            e *= decay;
            if e < 1e-6 {
                break;
            }
        }
    }
    // the mallet: a few ms of low-passed noise
    let cl = (0.004 * SR) as usize;
    let mut lp = 0.0f32;
    let c = 0.15 + 0.7 * (1.0 - soft);
    for (i, v) in y.iter_mut().take(cl).enumerate() {
        lp += c * (rng.white() - lp);
        *v += click * lp * (1.0 - i as f32 / cl as f32).powi(2);
    }
    y
}

/// A bank of two-pole resonators driven by `exc` (bowed, blown, rubbed).
fn bank(exc: &[f32], f0: f32, modes: &[(f32, f32, f32)]) -> Vec<f32> {
    let mut y = vec![0.0f32; exc.len()];
    for &(ratio, amp, q) in modes {
        let f = f0 * ratio;
        if f >= 0.45 * SR {
            continue;
        }
        let w = TAU * f / SR;
        let r = (-w / (2.0 * q)).exp();
        let (a1, a2) = (2.0 * r * w.cos(), -r * r);
        let g = (1.0 - r * r) * amp;
        let (mut y1, mut y2) = (0.0f32, 0.0f32);
        for (o, &e) in y.iter_mut().zip(exc) {
            let v = g * e + a1 * y1 + a2 * y2;
            y2 = y1;
            y1 = v;
            *o += v;
        }
    }
    y
}

/// Karplus–Strong: a noise burst in a damped loop (`bright` 0..1, `t60` s), tuned by a
/// fractional read (the loop filter's half-sample delay taken off).
fn pluck(n: usize, f0: f32, bright: f32, t60: f32, rng: &mut Rng) -> Vec<f32> {
    let d = SR / f0 - 0.5;
    let m = (d as usize + 4).next_power_of_two();
    let mut line = vec![0.0f32; m];
    let mut lp = 0.0;
    for v in line.iter_mut().take(d as usize) {
        lp += (0.2 + 0.8 * bright) * (rng.white() - lp);
        *v = lp;
    }
    let loss = 10f32.powf(-3.0 / (t60 * f0));
    let mut y = vec![0.0f32; n];
    let mut w = d as usize;
    let mut prev = 0.0;
    for o in y.iter_mut() {
        let rp = w as f32 + m as f32 - d;
        let i = rp.floor();
        let f = rp - i;
        let a = line[i as usize & (m - 1)];
        let b = line[(i as usize + 1) & (m - 1)];
        let s = a + (b - a) * f;
        // a two-point average (half a sample of delay) with a little extra brightness
        let out = 0.5 * (s + prev);
        prev = s;
        let fb = out + bright * 0.3 * (s - out);
        *o = s;
        line[w & (m - 1)] = fb * loss;
        w += 1;
    }
    y
}

/// A voice by additive synthesis: harmonics of `f0` up to 6 kHz, shaped by three formants
/// (Hz, bandwidth Hz, gain), with a slow vibrato and a breath floor.
fn voice(n: usize, f0: f32, formants: &[(f32, f32, f32)], breath: f32, rng: &mut Rng) -> Vec<f32> {
    let mut y = vec![0.0f32; n];
    let nh = ((6000.0 / f0) as usize).max(1);
    let shape = |f: f32| -> f32 { formants.iter().map(|&(c, bw, g)| g / (1.0 + ((f - c) / bw).powi(2))).sum::<f32>() };
    for h in 1..=nh {
        let amp = shape(f0 * h as f32) / h as f32;
        let ph0 = rng.white() * PI;
        let mut ph = ph0;
        for (i, v) in y.iter_mut().enumerate() {
            let t = i as f32 / SR;
            let vib = 1.0 + 0.004 * (TAU * 5.1 * t).sin() * (t * 0.8).min(1.0);
            ph += TAU * f0 * h as f32 * vib / SR;
            *v += amp * ph.sin();
        }
    }
    if breath > 0.0 {
        let mut nz = vec![0.0f32; n];
        nz.iter_mut().for_each(|v| *v = rng.white() * breath);
        let b = bank(&nz, 1.0, &formants.iter().map(|&(c, _bw, g)| (c, g, 6.0)).collect::<Vec<_>>());
        y.iter_mut().zip(&b).for_each(|(a, c)| *a += c);
    }
    y
}

fn noise(n: usize, rng: &mut Rng) -> Vec<f32> {
    (0..n).map(|_| rng.white()).collect()
}

fn lowpass(x: &mut [f32], hz: f32) {
    let c = 1.0 - (-TAU * hz / SR).exp();
    let mut s = 0.0;
    x.iter_mut().for_each(|v| {
        s += c * (*v - s);
        *v = s;
    });
}

fn highpass(x: &mut [f32], hz: f32) {
    let c = 1.0 - (-TAU * hz / SR).exp();
    let mut s = 0.0;
    x.iter_mut().for_each(|v| {
        s += c * (*v - s);
        *v -= s;
    });
}

/// A slow swell 0..1 for a held sound (`a` s attack), then a gentle breathing.
fn breathe(n: usize, a: f32, rate: f32, depth: f32) -> impl Fn(usize) -> f32 {
    move |i| {
        let t = i as f32 / SR;
        let _ = n;
        (t / a).min(1.0) * (1.0 - depth * 0.5 * (1.0 - (TAU * rate * t).cos()))
    }
}

fn gen_raw(id: &str, n: usize, seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed | 1);
    let f0 = F0;
    match id {
        "knuckle-wood" => {
            struck(n, f0 * 0.5, &[(1.0, 1.0, 0.18), (2.61, 0.5, 0.09), (4.07, 0.3, 0.05), (5.43, 0.15, 0.03)], 0.6, 0.2, &mut rng)
        }
        "table-tap" => struck(n, f0, &[(1.0, 1.0, 0.12), (1.72, 0.6, 0.08), (2.81, 0.4, 0.05), (3.93, 0.2, 0.03)], 0.8, 0.0, &mut rng),
        "box-thump" => {
            let mut y = struck(n, f0 * 0.35, &[(1.0, 1.0, 0.09), (1.9, 0.4, 0.05)], 1.2, 0.6, &mut rng);
            lowpass(&mut y, 1800.0);
            y
        }
        "stone-click" => struck(n, f0, &[(9.1, 1.0, 0.02), (13.7, 0.7, 0.015), (17.9, 0.5, 0.012), (22.3, 0.3, 0.01)], 0.5, 0.0, &mut rng),
        "kalimba" => struck(n, f0, &[(1.0, 1.0, 1.6), (5.93, 0.25, 0.25), (15.8, 0.08, 0.06)], 0.25, 0.15, &mut rng),
        "music-box" => struck(n, f0 * 2.0, &[(1.0, 1.0, 2.2), (5.4, 0.18, 0.4), (11.8, 0.06, 0.1)], 0.15, 0.0, &mut rng),
        "rubber-band" => {
            let mut y = pluck(n, f0, 0.25, 0.7, &mut rng);
            lowpass(&mut y, 2500.0);
            y
        }
        "nylon" => pluck(n, f0, 0.6, 2.0, &mut rng),
        "felt-wood" => {
            let mut y = struck(n, f0, &[(1.0, 1.0, 0.9), (3.98, 0.22, 0.25), (9.2, 0.06, 0.08), (2.0, 0.08, 0.5)], 0.12, 0.9, &mut rng);
            lowpass(&mut y, 5000.0);
            y
        }
        "bowed-cymbal" => {
            let env = breathe(n, 1.2, 0.17, 0.25);
            let mut e = noise(n, &mut rng);
            e.iter_mut().enumerate().for_each(|(i, v)| *v *= env(i));
            bank(
                &e,
                f0,
                &[
                    (1.0, 1.0, 400.0),
                    (1.47, 0.8, 380.0),
                    (2.09, 0.7, 360.0),
                    (2.56, 0.5, 340.0),
                    (3.39, 0.4, 300.0),
                    (4.18, 0.3, 280.0),
                    (5.07, 0.2, 250.0),
                    (6.21, 0.15, 220.0),
                ],
            )
        }
        "wine-glass" => {
            let env = breathe(n, 0.8, 0.11, 0.15);
            let mut e = noise(n, &mut rng);
            e.iter_mut().enumerate().for_each(|(i, v)| *v *= env(i));
            bank(&e, f0, &[(1.0, 1.0, 1500.0), (1.003, 0.6, 1500.0), (2.32, 0.2, 900.0), (4.25, 0.05, 600.0)])
        }
        "hum-mm" => {
            let mut y = voice(n, f0, &[(250.0, 90.0, 1.0), (1000.0, 200.0, 0.08), (2300.0, 300.0, 0.03)], 0.0, &mut rng);
            let env = breathe(n, 0.25, 0.09, 0.15);
            y.iter_mut().enumerate().for_each(|(i, v)| *v *= env(i));
            y
        }
        "whisper-ah" => {
            let env = breathe(n, 0.4, 0.13, 0.3);
            let mut e = noise(n, &mut rng);
            e.iter_mut().enumerate().for_each(|(i, v)| *v *= env(i));
            let mut y = bank(&e, 1.0, &[(f0 * 1.0, 0.25, 12.0), (750.0, 1.0, 8.0), (1200.0, 0.6, 8.0), (2600.0, 0.3, 10.0)]);
            highpass(&mut y, 120.0);
            y
        }
        "bottle-blow" => {
            let env = breathe(n, 0.15, 0.21, 0.1);
            let mut e = noise(n, &mut rng);
            e.iter_mut().enumerate().for_each(|(i, v)| *v *= env(i));
            let mut y = bank(&e, f0, &[(1.0, 1.0, 120.0), (3.0, 0.12, 80.0), (5.0, 0.04, 60.0)]);
            let mut air = e.clone();
            highpass(&mut air, 2000.0);
            y.iter_mut().zip(&air).for_each(|(a, b)| *a += 0.05 * b);
            y
        }
        "rain-roof" => {
            let mut y = noise(n, &mut rng);
            lowpass(&mut y, 3000.0);
            y.iter_mut().for_each(|v| *v *= 0.3);
            for i in 0..n {
                if rng.white() > 0.9985 {
                    let a = 0.2 + 0.8 * rng.white().abs();
                    let f = 1500.0 + 4000.0 * rng.white().abs();
                    let len = (0.004 * SR) as usize;
                    for k in 0..len.min(n - i) {
                        y[i + k] += a * (-(k as f32) / (0.0012 * SR)).exp() * (TAU * f * k as f32 / SR).sin();
                    }
                }
            }
            y
        }
        "thunder" => {
            let mut y = noise(n, &mut rng);
            lowpass(&mut y, 120.0);
            lowpass(&mut y, 200.0);
            let env = breathe(n, 0.6, 0.23, 0.7);
            y.iter_mut().enumerate().for_each(|(i, v)| *v *= env(i));
            y
        }
        "gusts" => {
            let e = noise(n, &mut rng);
            let mut y = vec![0.0; n];
            let (mut ic1, mut ic2) = (0.0f32, 0.0f32);
            for i in 0..n {
                let t = i as f32 / SR;
                let fc = 400.0 + 900.0 * (0.5 + 0.5 * (TAU * 0.13 * t).sin() * (TAU * 0.07 * t + 1.0).sin());
                let g = (PI * fc / SR).tan();
                let k = 1.0 / 2.5;
                let a1 = 1.0 / (1.0 + g * (g + k));
                let v3 = e[i] - ic2;
                let v1 = a1 * ic1 + g * a1 * v3;
                let v2 = ic2 + g * v1;
                ic1 = 2.0 * v1 - ic1;
                ic2 = 2.0 * v2 - ic2;
                y[i] = v1 * (0.4 + 0.6 * (0.5 + 0.5 * (TAU * 0.19 * t).sin()));
            }
            y
        }
        "fire" => {
            let mut y = noise(n, &mut rng);
            lowpass(&mut y, 300.0);
            y.iter_mut().for_each(|v| *v *= 0.6);
            for i in 0..n {
                if rng.white() > 0.997 {
                    let a = rng.white().abs().powi(3);
                    let len = (0.002 * SR) as usize;
                    for k in 0..len.min(n - i) {
                        y[i + k] += a * rng.white() * (1.0 - k as f32 / len as f32);
                    }
                }
            }
            y
        }
        "tape-hiss" => {
            let mut y = noise(n, &mut rng);
            highpass(&mut y, 2500.0);
            lowpass(&mut y, 12000.0);
            y
        }
        "room-tone" => {
            let mut y = noise(n, &mut rng);
            lowpass(&mut y, 600.0);
            highpass(&mut y, 60.0);
            y
        }
        "bowl-ring" => struck(n, f0, &[(1.0, 1.0, 2.4), (2.71, 0.5, 1.6), (5.15, 0.25, 0.9), (8.43, 0.1, 0.5)], 0.2, 0.3, &mut rng),
        "pan-lid" => struck(
            n,
            f0,
            &[
                (1.0, 1.0, 1.2),
                (1.59, 0.8, 1.0),
                (2.14, 0.6, 0.9),
                (2.3, 0.5, 0.8),
                (2.65, 0.45, 0.7),
                (2.92, 0.4, 0.6),
                (3.16, 0.3, 0.5),
                (3.5, 0.25, 0.4),
            ],
            0.4,
            0.1,
            &mut rng,
        ),
        "steel-bowl" => struck(n, f0, &[(1.0, 1.0, 1.5), (2.0, 0.45, 0.8), (3.0, 0.2, 0.5), (4.02, 0.12, 0.3)], 0.3, 0.2, &mut rng),
        "log-drum" => {
            // a boom whose pitch falls a little in the first 60 ms: the Afro house log drum
            let mut y = vec![0.0f32; n];
            let mut ph = 0.0f32;
            for (i, v) in y.iter_mut().enumerate() {
                let t = i as f32 / SR;
                let f = f0 * 0.5 * (1.0 + 0.18 * (-t / 0.03).exp());
                ph += TAU * f / SR;
                let e = (t / 0.002).min(1.0) * (-t / 0.35).exp();
                *v = e * (ph.sin() + 0.25 * (2.0 * ph).sin() * (-t / 0.08).exp());
            }
            let click = struck(n, f0 * 2.0, &[(1.0, 0.3, 0.03)], 0.3, 0.5, &mut rng);
            y.iter_mut().zip(&click).for_each(|(a, b)| *a += b);
            y
        }
        "marimba" => struck(n, f0, &[(1.0, 1.0, 1.1), (3.93, 0.35, 0.3), (9.2, 0.1, 0.08)], 0.2, 0.6, &mut rng),
        _ => vec![0.0; n],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_is_levelled_finite_and_seamless() {
        let lib = library();
        assert_eq!(lib.len(), FOUND.len());
        assert!(lib.len() >= 40);
        for (info, s) in FOUND.iter().zip(lib) {
            let x: Vec<f32> = (0..s.frames()).map(|i| s.at(i)).collect();
            assert!(x.iter().all(|v| v.is_finite()), "{}", info.id);
            let pk = x.iter().fold(0f32, |m, v| m.max(v.abs()));
            assert!(pk <= PEAK + 1e-3, "{}: peak {pk}", info.id);
            let m = if info.held { x.len() } else { x.len().min((0.5 * SR) as usize) };
            let r = (x[..m].iter().map(|v| v * v).sum::<f32>() / m as f32).sqrt();
            let want = if info.held && !info.pitched { RMS * BED_GAIN } else { RMS };
            // levelled within ±0.5 dB, unless the peak cap had to win (a spiky one-shot)
            let db = 20.0 * (r / want).log10();
            assert!(db.abs() < 0.5 || (db < 0.0 && pk > PEAK - 0.01), "{}: {db:.2} dB", info.id);
            if info.held {
                let n = x.len();
                let wrap = (x[n - 1] - x[0]).abs();
                let typical = (1..n).map(|i| (x[i] - x[i - 1]).abs()).fold(0f32, f32::max);
                assert!(wrap <= typical * 1.05 + 2e-4, "{}: seam {wrap} vs {typical}", info.id);
            }
        }
        // every group has sources
        for g in 0..GROUPS.len() as u8 {
            assert!(FOUND.iter().filter(|f| f.group == g).count() >= 4, "group {g}");
        }
    }

    #[test]
    fn renders_hash_identically() {
        let h = |s: &SourceBuf| s.data.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &v| (h ^ v as u16 as u64).wrapping_mul(0x100_0000_01b3));
        for i in [0usize, 7, 17, 26, 30, 44] {
            assert_eq!(h(&render(&FOUND[i])), h(&library()[i]), "{}", FOUND[i].id);
        }
    }
}
