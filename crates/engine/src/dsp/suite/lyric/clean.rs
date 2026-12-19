//! Clean: steady noise, hum, breaths and mouth clicks off a voice. Never adds gain.
//!
//! Chain: **De-hum** → **Clicks** → spectral stage (**Hiss**, **Hum/tones**, floor curve,
//! **Breaths**) → Listen.
//!
//! - **De-hum**: the base (Auto finds it between 45 and 65 Hz from one-second Goertzel scans on
//!   a 4 kHz copy, refined between candidates; or 50 / 60 Hz) and its first 8 harmonics are
//!   notched (a narrow band-pass subtracted, so the notch is exact on the tone), depth by Hum.
//! - **Clicks**: short broadband spikes in the voice (a 2 kHz high-pass far above its running
//!   level, under 1.5 ms) are replaced by a straight line between clean neighbours, inside a
//!   3 ms look-ahead. Clicks sets how far above the running level a spike must be.
//! - **Spectral**: an STFT (2048 points at 44.1/48 kHz, 4096 above, 75 % overlap, sqrt-Hann)
//!   on the engine Denoiser's method: a learned floor per bin (Adaptive follows the room, Hold
//!   freezes it), a decision-directed Wiener gain smoothed across bins and over time. Lyric adds
//!   the **floor curve** (six nodes, ±12 dB on the floor estimate, so a band can be cleaned harder
//!   or left alone), the **hiss / tones split** (peaks standing 6 dB over the learned floor's
//!   neighbourhood are tones: their reduction follows Hum, the rest follows Hiss), **Speech or
//!   Singing** time constants (speech opens and closes faster; singing keeps tails smooth), and
//!   **Breaths**: frames that are noise-like (spectrally flat), well below the voice's running
//!   level and above the floor are lowered by the Breaths amount (quieter, not gone).
//! - **Listen: Removed** plays what is taken out (input minus output, time-aligned).
//!
//! Latency: the STFT frame plus the click look-ahead.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use super::params::NODE_HZ;
use crate::dsp::{db_to_gain, flush, Biquad, FilterType};

pub const HARMONICS: usize = 8;

/// A band-pass in f64: at 50 Hz and Q 18 the poles sit so near the unit circle that f32
/// coefficients cost the notch its depth.
#[derive(Clone, Copy, Debug, Default)]
struct Bp64 {
    b0: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Bp64 {
    fn set(&mut self, sr: f32, f: f32, q: f32) {
        let w = std::f64::consts::TAU * f as f64 / sr as f64;
        let alpha = w.sin() / (2.0 * q as f64);
        let a0 = 1.0 + alpha;
        self.b0 = alpha / a0;
        self.a1 = -2.0 * w.cos() / a0;
        self.a2 = (1.0 - alpha) / a0;
    }
    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        // transposed direct form II; b1 = 0, b2 = -b0
        let x = x as f64;
        let y = self.b0 * x + self.z1;
        self.z1 = -self.a1 * y + self.z2;
        self.z2 = -self.b0 * x - self.a2 * y;
        if self.z1.abs() < 1e-30 {
            self.z1 = 0.0;
        }
        if self.z2.abs() < 1e-30 {
            self.z2 = 0.0;
        }
        y as f32
    }
}
const CANDS: usize = 41; // 45..65 Hz in 0.5 Hz steps
const HUM_Q: f32 = 18.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CleanSet {
    pub amount: f32,
    pub hiss: f32,
    pub hum: f32,
    pub breaths: f32,
    pub clicks: f32,
    pub speech: bool,
    pub listen: bool,
    pub hold: bool,
    pub humbase: usize,
    pub sens: f32,
    pub nodes: [f32; 6],
    pub eco: bool,
}

impl Default for CleanSet {
    fn default() -> Self {
        CleanSet {
            amount: 12.0,
            hiss: 0.7,
            hum: 0.0,
            breaths: 0.0,
            clicks: 0.0,
            speech: false,
            listen: false,
            hold: false,
            humbase: 0,
            sens: 0.5,
            nodes: [0.0; 6],
            eco: false,
        }
    }
}

pub fn fft_size(sr: f32) -> usize {
    crate::denoise::fft_size(sr)
}

fn click_delay(sr: f32) -> usize {
    (0.003 * sr) as usize + 1
}

pub fn latency(sr: f32) -> usize {
    fft_size(sr) + click_delay(sr)
}

/// Hum finder: Goertzel scans of 45–65 Hz on a decimated copy.
#[derive(Clone, Debug)]
struct HumFinder {
    dec: usize,
    acc: f32,
    phase: usize,
    coef: [f32; CANDS],
    s1: [f32; CANDS],
    s2: [f32; CANDS],
    n: usize,
    len: usize,
    /// found base (Hz), 0 = none
    found: f32,
}

impl Default for HumFinder {
    fn default() -> Self {
        HumFinder { dec: 1, acc: 0.0, phase: 0, coef: [0.0; CANDS], s1: [0.0; CANDS], s2: [0.0; CANDS], n: 0, len: 1, found: 0.0 }
    }
}

impl HumFinder {
    fn prepare(&mut self, sr: f32) {
        self.dec = ((sr / 4000.0).round() as usize).max(1);
        let fs = sr / self.dec as f32;
        for c in 0..CANDS {
            let f = 45.0 + 0.5 * c as f32;
            self.coef[c] = 2.0 * (std::f32::consts::TAU * f / fs).cos();
        }
        self.len = fs as usize; // one second
        self.reset();
    }
    fn reset(&mut self) {
        self.acc = 0.0;
        self.phase = 0;
        self.s1 = [0.0; CANDS];
        self.s2 = [0.0; CANDS];
        self.n = 0;
        self.found = 0.0;
    }
    /// Returns true when a scan finished (the base may have changed).
    #[inline]
    fn push(&mut self, x: f32) -> bool {
        self.acc += x;
        self.phase += 1;
        if self.phase < self.dec {
            return false;
        }
        let y = self.acc / self.dec as f32;
        self.acc = 0.0;
        self.phase = 0;
        for c in 0..CANDS {
            let s0 = y + self.coef[c] * self.s1[c] - self.s2[c];
            self.s2[c] = self.s1[c];
            self.s1[c] = flush(s0);
        }
        self.n += 1;
        if self.n < self.len {
            return false;
        }
        let mut pw = [0.0f32; CANDS];
        let mut sum = 0.0;
        for c in 0..CANDS {
            pw[c] = self.s1[c] * self.s1[c] + self.s2[c] * self.s2[c] - self.coef[c] * self.s1[c] * self.s2[c];
            sum += pw[c];
        }
        let (mut bi, mut bp) = (0usize, 0.0f32);
        for (c, &p) in pw.iter().enumerate() {
            if p > bp {
                bp = p;
                bi = c;
            }
        }
        let mean = sum / CANDS as f32;
        self.found = if bp > 4.0 * mean && bp > 1e-6 * self.len as f32 {
            // refine between the neighbouring candidates (parabola on log power)
            let off = if bi > 0 && bi + 1 < CANDS {
                let (a, b, c) = (pw[bi - 1].max(1e-20).ln(), bp.max(1e-20).ln(), pw[bi + 1].max(1e-20).ln());
                let d = a - 2.0 * b + c;
                if d.abs() > 1e-9 {
                    (0.5 * (a - c) / d).clamp(-0.5, 0.5)
                } else {
                    0.0
                }
            } else {
                0.0
            };
            45.0 + 0.5 * (bi as f32 + off)
        } else {
            0.0
        };
        self.s1 = [0.0; CANDS];
        self.s2 = [0.0; CANDS];
        self.n = 0;
        true
    }
}

pub struct CleanMode {
    sr: f32,
    set: CleanSet,
    // de-hum
    finder: HumFinder,
    base: f32,
    bp: [[Bp64; HARMONICS]; 2],
    nh: usize,
    // clicks
    cring: [Vec<f32>; 2],
    cw: usize,
    cd: usize,
    hp: Biquad,
    hp_rms: f32,
    k_rms: f32,
    spike_len: usize,
    quiet_len: usize,
    max_spike: usize,
    pad: usize,
    // spectral
    n: usize,
    hop: usize,
    lat: usize,
    fwd: Option<Arc<dyn RealToComplex<f32>>>,
    inv: Option<Arc<dyn ComplexToReal<f32>>>,
    win: Vec<f32>,
    norm: f32,
    inb: [Vec<f32>; 2],
    outb: [Vec<f32>; 2],
    acc: [Vec<f32>; 2],
    tmp: Vec<f32>,
    spec: [Vec<Complex<f32>>; 2],
    scratch_f: Vec<Complex<f32>>,
    scratch_i: Vec<Complex<f32>>,
    rover: usize,
    psm: Vec<f32>,
    noise: Vec<f32>,
    curve: Vec<f32>,
    curve_set: [f32; 6],
    tonal: Vec<bool>,
    gain: Vec<f32>,
    graw: Vec<f32>,
    clean: Vec<f32>,
    frames: u32,
    learn_frames: u32,
    rise: f32,
    voice_p: f32,
    breath_g: f32,
    // the input, delayed to line up with the output (Listen: Removed)
    dry: [Vec<f32>; 2],
    dw: usize,
    pub meters: [f32; 4],
}

impl Default for CleanMode {
    fn default() -> Self {
        CleanMode {
            sr: 48_000.0,
            set: CleanSet::default(),
            finder: HumFinder::default(),
            base: 0.0,
            bp: [[Bp64::default(); HARMONICS]; 2],
            nh: 0,
            cring: [Vec::new(), Vec::new()],
            cw: 0,
            cd: 0,
            hp: Biquad::default(),
            hp_rms: 0.0,
            k_rms: 0.0,
            spike_len: 0,
            quiet_len: 0,
            max_spike: 0,
            pad: 0,
            n: 0,
            hop: 0,
            lat: 0,
            fwd: None,
            inv: None,
            win: Vec::new(),
            norm: 1.0,
            inb: [Vec::new(), Vec::new()],
            outb: [Vec::new(), Vec::new()],
            acc: [Vec::new(), Vec::new()],
            tmp: Vec::new(),
            spec: [Vec::new(), Vec::new()],
            scratch_f: Vec::new(),
            scratch_i: Vec::new(),
            rover: 0,
            psm: Vec::new(),
            noise: Vec::new(),
            curve: Vec::new(),
            curve_set: [f32::NAN; 6],
            tonal: Vec::new(),
            gain: Vec::new(),
            graw: Vec::new(),
            clean: Vec::new(),
            frames: 0,
            learn_frames: 0,
            rise: 1.0,
            voice_p: 0.0,
            breath_g: 1.0,
            dry: [Vec::new(), Vec::new()],
            dw: 0,
            meters: [0.0; 4],
        }
    }
}

impl CleanMode {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.finder.prepare(sr);
        self.cd = click_delay(sr);
        let cl = (self.cd * 2).next_power_of_two();
        self.cring = [vec![0.0; cl], vec![0.0; cl]];
        self.hp.set(FilterType::Highpass, sr, 2000.0, 0.707, 0.0);
        self.k_rms = 1.0 - (-1.0 / (0.02 * sr)).exp();
        self.max_spike = (0.0015 * sr) as usize + 1;
        self.pad = (0.0003 * sr) as usize + 1;
        let n = fft_size(sr);
        self.n = n;
        self.hop = n / 4;
        self.lat = n - self.hop;
        let mut planner = RealFftPlanner::<f32>::new();
        let fwd = planner.plan_fft_forward(n);
        let inv = planner.plan_fft_inverse(n);
        self.spec = [fwd.make_output_vec(), fwd.make_output_vec()];
        self.scratch_f = fwd.make_scratch_vec();
        self.scratch_i = inv.make_scratch_vec();
        self.fwd = Some(fwd);
        self.inv = Some(inv);
        self.win = (0..n).map(|k| (0.5 - 0.5 * (std::f32::consts::TAU * k as f32 / n as f32).cos()).sqrt()).collect();
        let wsum: f32 = self.win.iter().sum();
        self.norm = (2.0 / wsum) * (2.0 / wsum);
        self.inb = [vec![0.0; n], vec![0.0; n]];
        self.outb = [vec![0.0; n], vec![0.0; n]];
        self.acc = [vec![0.0; n], vec![0.0; n]];
        self.tmp = vec![0.0; n];
        let bins = n / 2 + 1;
        self.psm = vec![0.0; bins];
        self.noise = vec![1e-14; bins];
        self.curve = vec![1.0; bins];
        self.curve_set = [f32::NAN; 6];
        self.tonal = vec![false; bins];
        self.gain = vec![1.0; bins];
        self.graw = vec![1.0; bins];
        self.clean = vec![0.0; bins];
        let hop_s = self.hop as f32 / sr;
        self.rise = 10f32.powf(0.3 * hop_s);
        self.learn_frames = (0.5 / hop_s) as u32;
        self.dry = [vec![0.0; latency(sr)], vec![0.0; latency(sr)]];
        self.set_curve();
        self.reset();
    }

    pub fn latency(&self) -> usize {
        latency(self.sr)
    }

    pub fn set(&mut self, s: &CleanSet) {
        self.set = *s;
        if self.curve_set != s.nodes {
            self.set_curve();
        }
    }

    fn set_curve(&mut self) {
        let n = self.n.max(2);
        let nodes = self.set.nodes;
        for (k, c) in self.curve.iter_mut().enumerate() {
            let f = (k as f32 * self.sr / n as f32).max(1.0);
            let lf = f.ln();
            let db = if f <= NODE_HZ[0] {
                nodes[0]
            } else if f >= NODE_HZ[5] {
                nodes[5]
            } else {
                let mut j = 0;
                while j < 4 && f > NODE_HZ[j + 1] {
                    j += 1;
                }
                let (a, b) = (NODE_HZ[j].ln(), NODE_HZ[j + 1].ln());
                let t = (lf - a) / (b - a);
                nodes[j] + (nodes[j + 1] - nodes[j]) * t
            };
            *c = 10f32.powf(db / 10.0);
        }
        self.curve_set = nodes;
    }

    fn set_base(&mut self, f0: f32) {
        self.base = f0;
        self.nh = 0;
        if f0 <= 0.0 {
            return;
        }
        for h in 0..HARMONICS {
            let f = f0 * (h + 1) as f32;
            if f >= self.sr * 0.45 {
                break;
            }
            for ch in 0..2 {
                self.bp[ch][h].set(self.sr, f, HUM_Q);
            }
            self.nh = h + 1;
        }
    }

    /// The hum base in use (Hz, 0 = none).
    pub fn hum_base(&self) -> f32 {
        self.base
    }

    pub fn reset(&mut self) {
        self.finder.reset();
        self.base = 0.0;
        self.nh = 0;
        for ch in &mut self.bp {
            for b in ch {
                b.reset();
            }
        }
        for c in &mut self.cring {
            c.fill(0.0);
        }
        self.cw = 0;
        self.hp.reset();
        self.hp_rms = 0.0;
        self.spike_len = 0;
        self.quiet_len = 0;
        for b in self.inb.iter_mut().chain(self.outb.iter_mut()).chain(self.acc.iter_mut()) {
            b.fill(0.0);
        }
        self.gain.fill(1.0);
        self.noise.fill(1e-14);
        self.psm.fill(0.0);
        self.clean.fill(0.0);
        self.tonal.fill(false);
        self.frames = 0;
        self.rover = self.lat;
        self.voice_p = 0.0;
        self.breath_g = 1.0;
        for d in &mut self.dry {
            d.fill(0.0);
        }
        self.dw = 0;
        self.meters = [0.0; 4];
    }

    fn frame(&mut self) {
        let (Some(fwd), Some(inv)) = (self.fwd.clone(), self.inv.clone()) else { return };
        let n = self.n;
        let bins = n / 2 + 1;
        let s = self.set;
        for ch in 0..2 {
            for ((t, &x), &w) in self.tmp[..n].iter_mut().zip(&self.inb[ch][..n]).zip(&self.win[..n]) {
                *t = x * w;
            }
            let _ = fwd.process_with_scratch(&mut self.tmp, &mut self.spec[ch], &mut self.scratch_f);
        }
        let first = self.frames == 0;
        let learning = self.frames < self.learn_frames;
        self.frames = self.frames.saturating_add(1);
        let beta = 0.4 + 3.0 * s.sens;
        let fl_hiss = db_to_gain(-s.amount * s.hiss);
        let fl_tone = db_to_gain(-s.amount * s.hum.max(s.hiss * 0.5));
        let follow = if s.speech { 0.12 } else { 0.05 };
        let (mut p_in, mut p_out) = (0f32, 0f32);
        // frame statistics for Breaths: flatness over 300 Hz–4 kHz, total power, floor power
        let (b_lo, b_hi) = ((300.0 * n as f32 / self.sr) as usize, ((4000.0 * n as f32 / self.sr) as usize).min(bins - 1));
        let (mut lsum, mut psum, mut cnt, mut ptot, mut ntot) = (0f64, 0f64, 0usize, 0f32, 0f32);
        for k in 0..bins {
            let p = (self.spec[0][k].norm_sqr() + self.spec[1][k].norm_sqr()) * 0.5 * self.norm;
            if first {
                self.psm[k] = p;
                self.noise[k] = p.max(1e-14);
            } else {
                self.psm[k] = 0.7 * self.psm[k] + 0.3 * p;
            }
            if !s.hold {
                let sm = self.psm[k];
                let nz = self.noise[k];
                self.noise[k] = if learning {
                    nz + (sm - nz) * 0.25
                } else if sm < nz {
                    0.7 * nz + 0.3 * sm
                } else if sm < 4.0 * nz {
                    nz + (sm - nz) * follow
                } else {
                    nz * self.rise
                }
                .max(1e-14);
            }
            if k >= b_lo && k <= b_hi {
                lsum += (p.max(1e-20) as f64).ln();
                psum += p as f64;
                cnt += 1;
            }
            ptot += p;
            ntot += self.noise[k];
        }
        // tones: a learned-floor bin 6 dB over its neighbourhood (±8 bins, its own ±2 left out)
        for k in 0..bins {
            let (a, b) = (k.saturating_sub(8), (k + 8).min(bins - 1));
            let (mut sum, mut c) = (0f32, 0usize);
            for j in a..=b {
                if j + 2 < k || j > k + 2 {
                    sum += self.noise[j];
                    c += 1;
                }
            }
            self.tonal[k] = c > 0 && self.noise[k] > 4.0 * sum / c as f32;
        }
        for k in 0..bins {
            let p = (self.spec[0][k].norm_sqr() + self.spec[1][k].norm_sqr()) * 0.5 * self.norm;
            let nz = self.noise[k] * self.curve[k];
            let post = p / nz;
            let prio = if first { (post - 1.0).max(0.0) } else { 0.95 * self.clean[k] / nz + 0.05 * (post - 1.0).max(0.0) };
            let floor = if self.tonal[k] { fl_tone } else { fl_hiss };
            let g = (prio / (prio + beta)).clamp(floor, 1.0);
            self.clean[k] = g * g * p;
            self.graw[k] = g;
            p_in += p;
        }
        // Breaths: noise-like, well under the voice, above the floor
        let flat = if cnt > 0 && psum > 0.0 { ((lsum / cnt as f64).exp() / (psum / cnt as f64)) as f32 } else { 0.0 };
        let voiced = flat < 0.2 && ptot > 10.0 * ntot;
        if voiced {
            self.voice_p = if self.voice_p == 0.0 { ptot } else { self.voice_p + (ptot - self.voice_p) * 0.05 };
        }
        let breath = !s.eco && s.breaths > 0.0 && flat > 0.3 && ptot > 3.0 * ntot && self.voice_p > 0.0 && ptot < self.voice_p * 0.05;
        let bt = if breath { db_to_gain(-s.breaths) } else { 1.0 };
        self.breath_g += (bt - self.breath_g) * if bt < self.breath_g { 0.5 } else { 0.35 };
        let w = 1 + if s.speech { 1 } else { 2 };
        let (k_open, k_close) = if s.speech { (0.95, 0.6) } else { (0.9, 0.35) };
        for k in 0..bins {
            let (a, b) = (k.saturating_sub(w), (k + w).min(bins - 1));
            let sum: f32 = self.graw[a..=b].iter().sum();
            let g = (sum / (b - a + 1) as f32).max(self.graw[k]).min(1.0);
            let kk = if g > self.gain[k] { k_open } else { k_close };
            self.gain[k] += (g - self.gain[k]) * kk;
            let gg = (self.gain[k] * self.breath_g).min(1.0);
            self.spec[0][k] *= gg;
            self.spec[1][k] *= gg;
            p_out += (self.spec[0][k].norm_sqr() + self.spec[1][k].norm_sqr()) * 0.5 * self.norm;
        }
        for sp in &mut self.spec {
            sp[0].im = 0.0;
            sp[bins - 1].im = 0.0;
        }
        let scale = 1.0 / (2.0 * n as f32);
        for ch in 0..2 {
            let _ = inv.process_with_scratch(&mut self.spec[ch], &mut self.tmp, &mut self.scratch_i);
            for ((a, &t), &w) in self.acc[ch][..n].iter_mut().zip(&self.tmp[..n]).zip(&self.win[..n]) {
                *a += t * w * scale;
            }
        }
        let hop = self.hop;
        for ch in 0..2 {
            let (acc, out) = (&mut self.acc[ch], &mut self.outb[ch]);
            out[..hop].copy_from_slice(&acc[..hop]);
            acc.copy_within(hop.., 0);
            acc[n - hop..].fill(0.0);
            self.inb[ch].copy_within(hop.., 0);
        }
        let gr = if p_in > 1e-12 { 10.0 * (p_out.max(1e-14) / p_in).log10() } else { 0.0 };
        self.meters = [gr.clamp(-60.0, 0.0), 10.0 * (ntot.max(1e-14)).log10(), if breath { 1.0 } else { 0.0 }, self.base];
    }

    /// Repairs a click of `spike` samples whose last sample was `ago` samples before the newest
    /// one, if it still lies inside the look-ahead: a straight line from the sample `pad` before
    /// it to the sample `pad` after it.
    fn repair(&mut self, spike: usize, ago: usize) {
        let m = self.cring[0].len();
        let back = ago + spike + self.pad; // distance of the anchor before the patch
        if back + 1 >= self.cd || ago < self.pad {
            return;
        }
        let newest = (self.cw + m - 1) % m;
        let before = (newest + m - back) % m;
        let span = back - (ago - self.pad); // anchor to anchor
        for ch in 0..2 {
            let a = self.cring[ch][before];
            let b = self.cring[ch][(before + span) % m];
            for j in 1..span {
                let t = j as f32 / span as f32;
                self.cring[ch][(before + j) % m] = a + (b - a) * t;
            }
        }
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.fwd.is_none() {
            return;
        }
        let s = self.set;
        // de-hum base
        let want_base = match s.humbase {
            1 => 50.0,
            2 => 60.0,
            _ => self.finder.found,
        };
        if s.hum > 0.0 && (want_base - self.base).abs() > 0.05 {
            self.set_base(want_base);
        }
        let depth = s.hum.clamp(0.0, 1.0);
        let thr = 12.0 - 8.0 * s.clicks.clamp(0.0, 1.0); // spike / running level
        let m = self.cring[0].len();
        for i in 0..l.len() {
            let (mut x0, mut x1) = (l[i], r[i]);
            if !x0.is_finite() {
                x0 = 0.0;
            }
            if !x1.is_finite() {
                x1 = 0.0;
            }
            if s.hum > 0.0 && s.humbase == 0 && self.finder.push((x0 + x1) * 0.5) && (self.finder.found - self.base).abs() > 0.05 {
                let f = self.finder.found;
                self.set_base(f);
            }
            if depth > 0.0 {
                for h in 0..self.nh {
                    x0 -= depth * self.bp[0][h].tick(x0);
                    x1 -= depth * self.bp[1][h].tick(x1);
                }
            }
            // clicks (look-ahead ring)
            self.cring[0][self.cw] = x0;
            self.cring[1][self.cw] = x1;
            self.cw = (self.cw + 1) % m;
            if s.clicks > 0.0 && !s.eco {
                let h = self.hp.tick((x0 + x1) * 0.5);
                let a = h.abs();
                let spike = self.hp_rms > 1e-6 && a > thr * self.hp_rms;
                if spike {
                    self.spike_len += 1;
                    self.quiet_len = 0;
                } else if self.spike_len > 0 {
                    self.quiet_len += 1;
                    if self.quiet_len > self.pad {
                        if self.spike_len <= self.max_spike {
                            self.repair(self.spike_len, self.quiet_len);
                        }
                        self.spike_len = 0;
                        self.quiet_len = 0;
                    }
                }
                if self.spike_len > 4 * self.max_spike {
                    // a long loud passage, not a click
                    self.spike_len = 0;
                }
                if !spike {
                    self.hp_rms += (a - self.hp_rms) * self.k_rms;
                } else {
                    self.hp_rms += (a.min(thr * self.hp_rms) - self.hp_rms) * self.k_rms * 0.1;
                }
                self.hp_rms = flush(self.hp_rms);
            }
            let rd = (self.cw + 2 * m - 1 - self.cd) % m;
            let (y0, y1) = (self.cring[0][rd], self.cring[1][rd]);
            // spectral stage
            let rv = self.rover;
            self.inb[0][rv] = y0;
            self.inb[1][rv] = y1;
            let mut o0 = self.outb[0][rv - self.lat];
            let mut o1 = self.outb[1][rv - self.lat];
            self.rover += 1;
            if self.rover >= self.n {
                self.rover = self.lat;
                self.frame();
            }
            // Listen: the input lined up with the output, minus the output
            let dl = self.dry[0].len();
            let (d0, d1) = (self.dry[0][self.dw], self.dry[1][self.dw]);
            self.dry[0][self.dw] = l[i];
            self.dry[1][self.dw] = r[i];
            self.dw = (self.dw + 1) % dl;
            if s.listen {
                o0 = d0 - o0;
                o1 = d1 - o1;
            }
            l[i] = o0;
            r[i] = o1;
        }
    }
}
