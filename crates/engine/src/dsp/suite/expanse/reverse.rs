//! **Reverse**: a reversed, reverbed swell into the hit (the RVRSE job), played live.
//!
//! The swell is a convolution with a reversed reverb: the kernel `h(k) = r(L − k)` is a
//! synthetic reverb tail `r` (decorrelated noise per side, decaying with SPACE's T60 and
//! darkening as it goes, TONE) read backwards, then shaped by CURVE (`(k/L)^p`), GAP (silence
//! just before the hit) and STUTTER (gated on a 1/8–1/32 grid counted back from the hit).
//!
//! - **Live**: the dry is delayed by the swell length `L` and reported as latency, so after
//!   compensation the swell rises *into* the hit and peaks on it ("look-ahead pre-verb").
//!   Live is limited to 1 bar (the doc's default for the latency question).
//!   The tail's first 0.8 ms (its onset) is 3× louder, so the swell lands on a defined point.
//! - **Backwards**: the same swell, no look-ahead: it rises after each hit and ends `L` later.
//! - **Render** (written to the timeline before the clip) needs the studio's timeline-write op
//!   and is left out (see "Plugging in" in the module docs).
//!
//! The convolution is uniformly partitioned (overlap-save, block `B` = 256 at ≤ 48 kHz, 512 at
//! 96 kHz, 1,024 at 192 kHz, so the partition count only depends on seconds). The kernel's first
//! partition is zero (it holds the very end of the reversed tail, below −60 dB), so the output
//! block `j` needs input only up to block `j − 1`: **no latency of its own**. Kernels are
//! rebuilt in the background a slice per block (noise generation, then partition FFTs) into the
//! idle kernel set and crossfaded in over 4 blocks, so moving LENGTH, SPACE or CURVE (or a tempo
//! change) never clicks and never allocates.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use super::super::kit::choice;
use super::params::{idx, REV_LENGTH_BEATS, SLOTS, STUTTER_GRID_BEATS};
use super::Ctl;

/// Longest swell (s): Backwards at 4 bars is capped here.
pub const MAX_SWELL_S: f32 = 4.0;
/// Live's longest swell (beats): 1 bar.
pub const LIVE_MAX_BEATS: f64 = 4.0;
const XF_BLOCKS: usize = 4;
/// Background work per block: noise samples per side, then partition FFTs per side.
const GEN_PER_BLOCK: usize = 16;
const FFT_PER_BLOCK: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    len: usize,
    t60: f32,
    curve: f32,
    gap: usize,
    stut: f32,
    grid: usize,
    tone: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Build {
    Idle,
    Gen(usize),
    Fft(usize),
}

pub struct Reverse {
    sr: f32,
    b: usize,
    bins: usize,
    pmax: usize,
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    scr_f: Vec<Complex<f32>>,
    scr_i: Vec<Complex<f32>>,
    time: Vec<f32>,
    spec: Vec<Complex<f32>>,
    acc: Vec<Complex<f32>>,
    old_out: Vec<f32>,
    win: [Vec<f32>; 2],
    out: [Vec<f32>; 2],
    pos: usize,
    fdl: [Vec<Complex<f32>>; 2],
    head: usize,
    kern: [[Vec<Complex<f32>>; 2]; 2],
    kp: [usize; 2],
    cur: usize,
    xf: usize,
    ir: [Vec<f32>; 2],
    energy: f64,
    scale: f32,
    build: Build,
    building: Shape,
    want: Shape,
    have: Shape,
    built_once: bool,
    seed: [u32; 2],
    lp: [f32; 2],
    live: bool,
    lat: usize,
    clearing: usize,
    in_gain: f32,
}

pub fn block_for(sr: f32) -> usize {
    if sr <= 50_000.0 {
        256
    } else if sr <= 100_000.0 {
        512
    } else {
        1024
    }
}

impl Reverse {
    pub fn new(sr: f32) -> Self {
        let b = block_for(sr);
        let n2 = 2 * b;
        let bins = b + 1;
        let lmax = (MAX_SWELL_S * sr) as usize + 1;
        let pmax = lmax.div_ceil(b) + 2;
        let mut planner = RealFftPlanner::<f32>::new();
        let fwd = planner.plan_fft_forward(n2);
        let inv = planner.plan_fft_inverse(n2);
        let scr_f = fwd.make_scratch_vec();
        let scr_i = inv.make_scratch_vec();
        let z = Complex::new(0.0f32, 0.0);
        let kset = || [vec![z; pmax * bins], vec![z; pmax * bins]];
        let shape = Shape { len: 0, t60: 0.0, curve: 0.0, gap: 0, stut: 0.0, grid: 1, tone: 0.0 };
        Reverse {
            sr,
            b,
            bins,
            pmax,
            fwd,
            inv,
            scr_f,
            scr_i,
            time: vec![0.0; n2],
            spec: vec![z; bins],
            acc: vec![z; bins],
            old_out: vec![0.0; n2],
            win: [vec![0.0; n2], vec![0.0; n2]],
            out: [vec![0.0; b], vec![0.0; b]],
            pos: 0,
            fdl: [vec![z; pmax * bins], vec![z; pmax * bins]],
            head: 0,
            kern: [kset(), kset()],
            kp: [0; 2],
            cur: 0,
            xf: 0,
            ir: [vec![0.0; pmax * b], vec![0.0; pmax * b]],
            energy: 0.0,
            scale: 0.0,
            build: Build::Idle,
            building: shape,
            want: shape,
            have: shape,
            built_once: false,
            seed: [1, 1],
            lp: [0.0; 2],
            live: true,
            lat: 0,
            clearing: 0,
            in_gain: 1.0,
        }
    }

    /// The partition block (samples).
    pub fn block(&self) -> usize {
        self.b
    }

    /// Swell length (samples) for the settings.
    pub fn swell_len(v: &[f32; SLOTS], bpm: f64, sr: f32) -> usize {
        let live = choice(v[idx::REV_STYLE], 2) == 0;
        let mut beats = REV_LENGTH_BEATS[choice(v[idx::REV_LENGTH], REV_LENGTH_BEATS.len())];
        if live {
            beats = beats.min(LIVE_MAX_BEATS);
        }
        let s = (beats * 60.0 / bpm.clamp(20.0, 999.0)) as f32;
        (s.min(MAX_SWELL_S) * sr).round() as usize
    }

    pub fn control(&mut self, v: &[f32; SLOTS], cx: &Ctl) {
        let sr = self.sr;
        if cx.discrete_ok {
            self.live = choice(v[idx::REV_STYLE], 2) == 0;
        }
        let len = Self::swell_len(v, cx.bpm, sr).max(self.b + 1);
        let grid_beats = STUTTER_GRID_BEATS[choice(v[idx::REV_STUTTER_DIV], STUTTER_GRID_BEATS.len())];
        let q = |x: f32, s: f32| (x * s).round() / s;
        self.want = Shape {
            len,
            t60: q(0.3 + 5.7 * (v[idx::REV_SPACE] / 100.0).clamp(0.0, 1.0), 200.0),
            curve: q(v[idx::REV_CURVE] / 100.0, 200.0),
            gap: ((v[idx::REV_GAP] / 1000.0 * sr) as usize).min(len),
            stut: q(v[idx::REV_STUTTER] / 100.0, 200.0),
            grid: ((grid_beats * 60.0 / cx.bpm.clamp(20.0, 999.0)) as f32 * sr).max(64.0) as usize,
            tone: q(v[idx::REV_TONE] / 100.0, 200.0),
        };
        self.lat = if self.live { len } else { 0 };
        // Reverse holds nothing in Freeze: the swell plays on.
        self.in_gain = 1.0;
        if self.build == Build::Idle && self.xf == 0 && (!self.built_once || self.want != self.have) {
            self.start_build();
        }
    }

    /// Latency (samples): the swell length in Live, 0 Backwards.
    pub fn latency(&self) -> usize {
        self.lat
    }

    /// Finish any kernel build at once (off the audio thread: `prepare`).
    pub fn settle(&mut self) {
        if self.build == Build::Idle && (!self.built_once || self.want != self.have) {
            self.start_build();
        }
        while self.build != Build::Idle {
            self.build_step(usize::MAX / 4);
        }
        if self.xf > 0 {
            self.xf = 0;
            self.cur = 1 - self.cur;
        }
    }

    fn start_build(&mut self) {
        self.building = self.want;
        self.energy = 0.0;
        self.seed = [0x2545_F491, 0x9E37_79B9];
        self.lp = [0.0; 2];
        self.build = Build::Gen(0);
    }

    /// Reverb time u = 0..len (u = 0 is the hit) generated forwards into `ir[len − u]`.
    fn build_step(&mut self, budget_scale: usize) {
        let s = self.building;
        let b = self.b;
        match self.build {
            Build::Idle => {}
            Build::Gen(start) => {
                let n = (GEN_PER_BLOCK * b).saturating_mul(budget_scale.max(1));
                let end = (start.saturating_add(n)).min(s.len + 1);
                let sr = self.sr;
                let k60 = -6.907_755 / (s.t60 * sr);
                let p = 0.4 + 3.6 * s.curve;
                let ramp = (0.002 * sr).max(1.0);
                let onset = (0.0008 * sr) as usize;
                let fbase = 4000.0 * 4f32.powf(s.tone);
                let mut a = 0.0f32;
                for u in start..end {
                    if u % 64 == 0 || u == start {
                        let fc = (fbase * (1.0 - 0.8 * u as f32 / s.len as f32)).clamp(200.0, 0.45 * sr);
                        a = (-2.0 * std::f32::consts::PI * fc / sr).exp();
                    }
                    let k = s.len - u;
                    let mut env = (k60 * u as f32).exp() * (k as f32 / s.len as f32).powf(p);
                    if u < s.gap {
                        env = 0.0;
                    } else if u < s.gap + onset {
                        // the reverb's onset: the swell lands on it, right on the hit
                        env *= 3.0;
                    }
                    if s.stut > 0.0 {
                        let cell = (u % s.grid) as f32;
                        let duty = (1.0 - 0.85 * s.stut) * s.grid as f32;
                        let mut g = ((duty - cell) / ramp).clamp(0.0, 1.0);
                        if u >= s.grid {
                            g *= (cell / ramp).clamp(0.0, 1.0);
                        }
                        env *= g;
                    }
                    for c in 0..2 {
                        let sd = &mut self.seed[c];
                        *sd ^= *sd << 13;
                        *sd ^= *sd >> 17;
                        *sd ^= *sd << 5;
                        let n = (*sd >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
                        self.lp[c] = n + (self.lp[c] - n) * a;
                        // the low-passed noise loses level: put back roughly what the filter took
                        let y = if k < b { 0.0 } else { self.lp[c] * env * (1.0 + 2.0 * a) };
                        self.ir[c][k] = y;
                        self.energy += (y as f64) * (y as f64);
                    }
                }
                self.build = if end > s.len { Build::Fft(1) } else { Build::Gen(end) };
                if end > s.len {
                    self.scale = if self.energy > 1e-20 { (0.5 / self.energy).sqrt() as f32 } else { 0.0 };
                }
            }
            Build::Fft(first) => {
                let parts = (s.len + 1).div_ceil(b);
                let set = 1 - self.cur;
                let n = FFT_PER_BLOCK.saturating_mul(budget_scale.max(1));
                let last = (first.saturating_add(n)).min(parts);
                let bins = self.bins;
                let sc = self.scale;
                for p in first..last {
                    for c in 0..2 {
                        let src = &self.ir[c][p * b..(p * b + b).min(s.len + 1)];
                        self.time[..src.len()].copy_from_slice(src);
                        for (i, t) in self.time.iter_mut().enumerate() {
                            if i >= src.len() {
                                *t = 0.0;
                            } else {
                                *t *= sc;
                            }
                        }
                        let dst = &mut self.kern[set][c][p * bins..(p + 1) * bins];
                        let _ = self.fwd.process_with_scratch(&mut self.time, dst, &mut self.scr_f);
                    }
                }
                if last >= parts {
                    self.kp[set] = parts;
                    self.have = s;
                    self.build = Build::Idle;
                    if self.built_once {
                        self.xf = XF_BLOCKS;
                    } else {
                        self.cur = set;
                        self.built_once = true;
                    }
                } else {
                    self.build = Build::Fft(last);
                }
            }
        }
    }

    fn convolve(&mut self, set: usize, c: usize) {
        let bins = self.bins;
        let pmax = self.pmax;
        for z in self.acc.iter_mut() {
            *z = Complex::new(0.0, 0.0);
        }
        let kp = self.kp[set];
        for q in 0..kp.saturating_sub(1) {
            let p = q + 1;
            let slot = (self.head + pmax - q) % pmax;
            let h = &self.kern[set][c][p * bins..(p + 1) * bins];
            let x = &self.fdl[c][slot * bins..(slot + 1) * bins];
            for ((a, hh), xx) in self.acc.iter_mut().zip(h).zip(x) {
                *a += hh * xx;
            }
        }
        self.acc[0].im = 0.0;
        self.acc[bins - 1].im = 0.0;
        let _ = self.inv.process_with_scratch(&mut self.acc, &mut self.time, &mut self.scr_i);
    }

    fn block_done(&mut self) {
        let b = self.b;
        let bins = self.bins;
        self.head = (self.head + 1) % self.pmax;
        let norm = 1.0 / (2 * b) as f32;
        for c in 0..2 {
            self.time.copy_from_slice(&self.win[c]);
            let _ = self.fwd.process_with_scratch(&mut self.time, &mut self.spec, &mut self.scr_f);
            let h = self.head;
            self.fdl[c][h * bins..(h + 1) * bins].copy_from_slice(&self.spec);
            self.win[c].copy_within(b.., 0);
            if self.xf > 0 {
                let old = self.cur;
                self.convolve(old, c);
                self.old_out[b..].copy_from_slice(&self.time[b..]);
                self.convolve(1 - old, c);
                let done = (XF_BLOCKS - self.xf) as f32;
                for i in 0..b {
                    let w = (done + i as f32 / b as f32) / XF_BLOCKS as f32;
                    let (o, n) = (self.old_out[b + i], self.time[b + i]);
                    self.out[c][i] = (o + (n - o) * w) * norm;
                }
            } else {
                let cur = self.cur;
                self.convolve(cur, c);
                for i in 0..b {
                    self.out[c][i] = self.time[b + i] * norm;
                }
            }
        }
        if self.xf > 0 {
            self.xf -= 1;
            if self.xf == 0 {
                self.cur = 1 - self.cur;
            }
        }
        if self.build != Build::Idle {
            self.build_step(1);
        } else if self.xf == 0 && self.want != self.have {
            self.start_build();
        }
    }

    #[inline]
    pub fn tick(&mut self, xl: f32, xr: f32) -> (f32, f32) {
        let b = self.b;
        let i = self.pos;
        let y = (self.out[0][i], self.out[1][i]);
        let (xl, xr) = if self.clearing > 0 {
            self.clearing -= 1;
            (0.0, 0.0)
        } else {
            (xl * self.in_gain, xr * self.in_gain)
        };
        self.win[0][b + i] = if xl.is_finite() { xl } else { 0.0 };
        self.win[1][b + i] = if xr.is_finite() { xr } else { 0.0 };
        self.pos += 1;
        if self.pos == b {
            self.pos = 0;
            self.block_done();
        }
        y
    }

    pub fn start_clear(&mut self) {
        self.clearing = (self.kp[self.cur] + 2) * self.b;
    }

    pub fn clear(&mut self) {
        let z = Complex::new(0.0, 0.0);
        for c in 0..2 {
            self.win[c].fill(0.0);
            self.out[c].fill(0.0);
            self.fdl[c].fill(z);
        }
        self.pos = 0;
        self.head = 0;
        self.clearing = 0;
    }

    pub fn tail_s(&self) -> f32 {
        let len = self.have.len.max(self.want.len);
        (len + 2 * self.b) as f32 / self.sr
    }
}
