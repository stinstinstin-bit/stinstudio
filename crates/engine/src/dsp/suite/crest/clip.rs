//! Clip mode: a clipper as a loudness and punch tool, one band or up to four, on L/R, mid,
//! side or both, oversampled.
//!
//! **Shapes.** Every shape is linear up to its knee `k` (Softness: 0 % = knee at the ceiling, a
//! hard clip; 100 % = no linear part), then bends to the ceiling along a saturating curve `g`
//! with unit slope at the knee, so the transfer curve has no corner and no slope above 1:
//!
//! ```text
//! f(x) = x                         |x| ≤ k
//!        k + (1 − k)·g((x − k)/(1 − k))   above (and mirrored, scaled by `neg` below zero)
//! ```
//!
//! | shape | `g` | below zero | character |
//! |---|---|---|---|
//! | Round | tanh | same | smooth, the classic soft clip |
//! | Edge | cubic, flat from 1.5 | same | crisp, reaches the ceiling |
//! | Valve | tanh | clips at 80 % | even harmonics, tube-like |
//! | Tape | u/√(1+u²) | same | soft, long tail |
//! | Germ | u/√(1+u²) | clips at 75 % | fuzzy asymmetric transistor |
//! | Silicon | u/(1+u) | same | firm, odd-heavy transistor |
//! | Torn | sin | same | folds back past the knee: a torn speaker |
//! | Amp | 2/π·atan(π/2·u) | clips at 90 % | amp-like, slow approach |
//!
//! Each `g` has a closed-form antiderivative `G`, so the clipper runs first-order
//! antiderivative antialiasing on the **distortion part only** (`f(x) − x`), the method the
//! engine's Master clipper uses: below the knee the output is the input exactly (a wire), and
//! above it the corners alias far less than the oversampling factor alone would allow.
//!
//! **Bands.** 2–4 bands split at the oversampled rate by complementary Linkwitz-Riley splits
//! (`shared::bands`, the bands sum to the input itself), each clipped with its own shape (or
//! the main one, or left alone) and its own drive into the clip (trim in, the inverse trim out,
//! so a trim changes how hard the band clips, not its level), then the sum is clipped once
//! more with the main shape so the bands together never pass the ceiling.
//!
//! **Where.** Stereo (L and R), Mid, Side, or M+S (mid and side each clipped). A channel left
//! alone still goes through the same oversampling filters so the two line up. Mid and side are
//! each held at the ceiling, so in the M/S choices L or R can pass it where both are loud (up
//! to 6 dB on hard-panned peaks with M+S): on the master, Limit follows.
//!
//! **Ceiling.** The clip's threshold, held at the oversampled rate. The down-sampling filter
//! can ring a fraction of a dB past it on hard clipping; a base-rate clamp to stop that was
//! tried and dropped, because clamping there aliases (−43 dB at 8×, against −60 dB without):
//! on the master, Limit follows and catches those inter-sample peaks, and Set Output measures
//! the real peak. Output follows. Delta plays what was taken off (the driven input through
//! identical filters, minus the clipped signal).
//!
//! Oversampling: 1×, 2×, 4×, 8× or 16× (`shared::oversample`); latency is the up/down pair's.

use super::switch::Slot;
use super::CHUNK;
use crate::dsp::db_to_gain;
use crate::dsp::shared::bands::{slope, Splitter, Topology, MAX_BANDS};
use crate::dsp::shared::oversample::{self, Downsampler, Frame, Upsampler};
use crate::dsp::suite::kit::Smooth;

/// The saturating curve past the knee.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum G {
    Tanh,
    Cubic,
    Alg,
    Rat,
    Sine,
    Atan,
}

const HALF_PI: f64 = std::f64::consts::FRAC_PI_2;
const TWO_OVER_PI: f64 = std::f64::consts::FRAC_2_PI;

impl G {
    /// `g(u)` for `u ≥ 0`: g(0) = 0, g'(0) = 1.
    #[inline]
    fn g(self, u: f64) -> f64 {
        match self {
            G::Tanh => u.tanh(),
            G::Cubic => {
                if u < 1.5 {
                    u - u * u * u * (4.0 / 27.0)
                } else {
                    1.0
                }
            }
            G::Alg => u / (1.0 + u * u).sqrt(),
            G::Rat => u / (1.0 + u),
            G::Sine => u.sin(),
            G::Atan => TWO_OVER_PI * (HALF_PI * u).atan(),
        }
    }
    /// `G(u) = ∫₀ᵘ g` for `u ≥ 0`.
    #[inline]
    fn big(self, u: f64) -> f64 {
        match self {
            // ln cosh u, stable for large u
            G::Tanh => u + (-2.0 * u).exp().ln_1p() - std::f64::consts::LN_2,
            G::Cubic => {
                if u < 1.5 {
                    u * u * 0.5 - u * u * u * u / 27.0
                } else {
                    0.9375 + (u - 1.5)
                }
            }
            G::Alg => (1.0 + u * u).sqrt() - 1.0,
            G::Rat => u - u.ln_1p(),
            G::Sine => 1.0 - u.cos(),
            G::Atan => TWO_OVER_PI * (u * (HALF_PI * u).atan() - (HALF_PI * HALF_PI * u * u).ln_1p() / (2.0 * HALF_PI)),
        }
    }
}

/// A shape: its curve and how early it clips below zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub g: G,
    pub neg: f64,
}

pub const SHAPE_DEFS: [Shape; 8] = [
    Shape { g: G::Tanh, neg: 1.0 },
    Shape { g: G::Cubic, neg: 1.0 },
    Shape { g: G::Tanh, neg: 0.8 },
    Shape { g: G::Alg, neg: 1.0 },
    Shape { g: G::Alg, neg: 0.75 },
    Shape { g: G::Rat, neg: 1.0 },
    Shape { g: G::Sine, neg: 1.0 },
    Shape { g: G::Atan, neg: 0.9 },
];

impl Shape {
    pub fn asymmetric(&self) -> bool {
        self.neg != 1.0
    }
    /// Positive half at threshold 1, knee `k`.
    #[inline]
    fn fp(&self, x: f64, k: f64) -> f64 {
        if x <= k {
            x
        } else {
            let w = 1.0 - k;
            k + w * self.g.g((x - k) / w)
        }
    }
    #[inline]
    fn bigp(&self, x: f64, k: f64) -> f64 {
        if x <= k {
            0.5 * x * x
        } else {
            let w = 1.0 - k;
            0.5 * k * k + k * (x - k) + w * w * self.g.big((x - k) / w)
        }
    }
    /// The curve at threshold 1.
    #[inline]
    pub fn f(&self, x: f64, k: f64) -> f64 {
        if x >= 0.0 {
            self.fp(x, k)
        } else {
            -self.neg * self.fp(-x / self.neg, k)
        }
    }
    /// Its antiderivative, F(0) = 0.
    #[inline]
    pub fn big_f(&self, x: f64, k: f64) -> f64 {
        if x >= 0.0 {
            self.bigp(x, k)
        } else {
            self.neg * self.neg * self.bigp(-x / self.neg, k)
        }
    }
}

/// Softness 0..1 → knee (kept under 1 so the curve stays defined).
#[inline]
pub fn knee(soft: f32) -> f64 {
    (1.0 - soft.clamp(0.0, 1.0) as f64).clamp(0.0, 0.999)
}

/// One channel of one clip with ADAA on the distortion part.
#[derive(Clone, Copy, Debug, Default)]
pub struct Clipper {
    x1: f64,
}

impl Clipper {
    pub fn reset(&mut self) {
        self.x1 = 0.0;
    }

    /// `x` clipped at threshold `t` (> 0) with shape `s` and knee `k`.
    #[inline]
    pub fn tick(&mut self, s: &Shape, k: f64, t: f64, x: f64) -> f64 {
        let u = x / t;
        let u1 = self.x1 / t;
        self.x1 = x;
        // below every knee on both ends of the step: exactly the input
        let lin = k * s.neg.min(1.0);
        if u.abs() <= lin && u1.abs() <= lin {
            return x;
        }
        let d = |v: f64| s.big_f(v, k) - 0.5 * v * v;
        let du = u - u1;
        let dist = if du.abs() > 1e-6 {
            (d(u) - d(u1)) / du
        } else {
            let m = 0.5 * (u + u1);
            s.f(m, k) - m
        };
        x + dist * t
    }
}

/// What needs a switch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipCfg {
    pub shape: usize,
    pub bands: usize,
    pub wher: usize,
    pub factor: usize,
    pub band_shapes: [usize; 4],
    pub delta: bool,
}

impl Default for ClipCfg {
    fn default() -> Self {
        ClipCfg { shape: 0, bands: 1, wher: 0, factor: 4, band_shapes: [0; 4], delta: false }
    }
}

/// What glides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipLive {
    pub drive_db: f32,
    pub ceil_db: f32,
    pub soft: f32,
    pub out_db: f32,
    pub trims_db: [f32; 4],
    pub xovers: [f32; 3],
}

impl Default for ClipLive {
    fn default() -> Self {
        ClipLive { drive_db: 0.0, ceil_db: -0.1, soft: 0.5, out_db: 0.0, trims_db: [0.0; 4], xovers: [120.0, 1000.0, 6000.0] }
    }
}

#[derive(Clone, Copy, Default)]
struct Chan {
    up: Upsampler,
    down: Downsampler,
    dry_up: Upsampler,
    dry_down: Downsampler,
    split: Splitter,
    bands: [Clipper; 4],
    main: Clipper,
    /// DC blocker for asymmetric shapes
    dc_x: f64,
    dc_y: f64,
}

pub struct ClipEngine {
    sr: f32,
    cfg: ClipCfg,
    live: ClipLive,
    ch: [Chan; 2],
    drive: Smooth,
    ceil: Smooth,
    soft: Smooth,
    out: Smooth,
    trims: [Smooth; 4],
    xo: [Smooth; 3],
    xo_set: [f32; 3],
    n: u64,
    dc_on: bool,
    dc_k: f64,
    /// deepest reduction of the last block, dB (meters)
    pub gr_db: f32,
}

impl Default for ClipEngine {
    fn default() -> Self {
        ClipEngine {
            sr: 48_000.0,
            cfg: ClipCfg::default(),
            live: ClipLive::default(),
            ch: [Chan::default(); 2],
            drive: Smooth::default(),
            ceil: Smooth::default(),
            soft: Smooth::default(),
            out: Smooth::default(),
            trims: [Smooth::default(); 4],
            xo: [Smooth::default(); 3],
            xo_set: [0.0; 3],
            n: 0,
            dc_on: false,
            dc_k: 0.0,
            gr_db: 0.0,
        }
    }
}

impl ClipEngine {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        for s in [&mut self.drive, &mut self.ceil, &mut self.soft, &mut self.out] {
            s.set_time(20.0, sr);
        }
        for s in self.trims.iter_mut() {
            s.set_time(20.0, sr);
        }
        for s in self.xo.iter_mut() {
            s.set_time(30.0, sr);
        }
        self.configure(self.cfg);
        self.snap_live();
    }

    /// Settings that glide; applied smoothly from the next sample.
    pub fn set_live(&mut self, v: &ClipLive) {
        self.live = *v;
        self.drive.set(v.drive_db.clamp(0.0, 36.0));
        self.ceil.set(v.ceil_db.clamp(-48.0, 24.0));
        self.soft.set(v.soft.clamp(0.0, 1.0));
        self.out.set(v.out_db);
        for k in 0..4 {
            self.trims[k].set(v.trims_db[k]);
        }
        let mut lo = 20.0f32;
        for k in 0..3 {
            let f = v.xovers[k].max(lo * 1.25).min(0.45 * self.sr);
            self.xo[k].set(f);
            lo = f;
        }
    }

    fn snap_live(&mut self) {
        let v = self.live;
        self.set_live(&v);
        for s in [&mut self.drive, &mut self.ceil, &mut self.soft, &mut self.out] {
            let t = s.target();
            s.snap(t);
        }
        for s in self.trims.iter_mut().chain(self.xo.iter_mut()) {
            let t = s.target();
            s.snap(t);
        }
        self.set_split();
    }

    fn set_split(&mut self) {
        let f = self.cfg.factor as f64;
        let hsr = self.sr as f64 * f;
        let freqs = [self.xo[0].value() as f64, self.xo[1].value() as f64, self.xo[2].value() as f64];
        for c in self.ch.iter_mut() {
            c.split.set(self.cfg.bands, &freqs, slope(24.0), Topology::Complementary, hsr);
        }
        self.xo_set = [self.xo[0].value(), self.xo[1].value(), self.xo[2].value()];
    }

    fn shape_of(&self, b: usize) -> Option<&'static Shape> {
        match self.cfg.band_shapes[b] {
            0 => Some(&SHAPE_DEFS[self.cfg.shape.min(7)]),
            1 => None,
            s => Some(&SHAPE_DEFS[(s - 2).min(7)]),
        }
    }

    #[inline]
    fn process_one(&mut self, c: usize, x: f32, active: bool, k: f64, t: f64, trims: &[f64; 4]) -> f32 {
        let mut fr: Frame = [0.0; oversample::MAX_FACTOR];
        let f = self.cfg.factor;
        let nb = self.cfg.bands;
        let main = &SHAPE_DEFS[self.cfg.shape.min(7)];
        let shapes = [self.shape_of(0), self.shape_of(1), self.shape_of(2), self.shape_of(3)];
        let dc_on = self.dc_on;
        let dc_k = self.dc_k;
        let ch = &mut self.ch[c];
        ch.up.process(x, &mut fr);
        if active {
            for v in fr[..f].iter_mut() {
                let x = *v as f64;
                let y = if nb <= 1 {
                    ch.main.tick(main, k, t, x)
                } else {
                    let mut b = [0f64; MAX_BANDS];
                    ch.split.split(x, &mut b);
                    let mut s = 0.0;
                    for j in 0..nb {
                        s += match shapes[j] {
                            Some(sh) => ch.bands[j].tick(sh, k, t, b[j] * trims[j]) / trims[j],
                            None => b[j],
                        };
                    }
                    ch.main.tick(main, k, t, s)
                };
                let y = if dc_on {
                    // asymmetric shapes add DC: a high-pass on the distortion part only, so
                    // below the knee the clip stays a wire
                    let d = y - x;
                    let o = d - ch.dc_x + dc_k * ch.dc_y;
                    ch.dc_x = d;
                    ch.dc_y = if o.abs() < 1e-30 { 0.0 } else { o };
                    x + o
                } else {
                    y
                };
                *v = y as f32;
            }
        }
        ch.down.process(&fr)
    }

    #[inline]
    fn dry_one(&mut self, c: usize, x: f32) -> f32 {
        let mut fr: Frame = [0.0; oversample::MAX_FACTOR];
        let ch = &mut self.ch[c];
        ch.dry_up.process(x, &mut fr);
        ch.dry_down.process(&fr)
    }
}

impl Slot for ClipEngine {
    type Cfg = ClipCfg;

    fn cfg(&self) -> ClipCfg {
        self.cfg
    }

    fn configure(&mut self, c: ClipCfg) {
        let mut c = c;
        c.factor = oversample::normalize(c.factor);
        c.bands = c.bands.clamp(1, 4);
        self.cfg = c;
        for ch in self.ch.iter_mut() {
            ch.up.set_factor(c.factor);
            ch.down.set_factor(c.factor);
            ch.dry_up.set_factor(c.factor);
            ch.dry_down.set_factor(c.factor);
        }
        let mut asym = SHAPE_DEFS[c.shape.min(7)].asymmetric();
        for b in 0..c.bands {
            if c.band_shapes[b] >= 2 {
                asym |= SHAPE_DEFS[(c.band_shapes[b] - 2).min(7)].asymmetric();
            }
        }
        self.dc_on = asym;
        self.dc_k = (-std::f64::consts::TAU * 8.0 / (self.sr as f64 * c.factor as f64)).exp();
        self.set_split();
    }

    fn run(&mut self, l: &mut [f32], r: &mut [f32]) {
        let wher = self.cfg.wher;
        let mut gr = 1f32;
        for i in 0..l.len() {
            let drive = db_to_gain(self.drive.next());
            let tdb = self.ceil.next();
            let t = db_to_gain(tdb) as f64;
            let k = knee(self.soft.next());
            let out = db_to_gain(self.out.next());
            let mut trims = [1f64; 4];
            for j in 0..4 {
                trims[j] = db_to_gain(self.trims[j].next()) as f64;
            }
            for s in self.xo.iter_mut() {
                s.next();
            }
            self.n += 1;
            if self.n % 32 == 0 && self.cfg.bands > 1 && (0..3).any(|j| (self.xo[j].value() - self.xo_set[j]).abs() > 1e-3) {
                self.set_split();
            }
            let (a, b) = (l[i] * drive, r[i] * drive);
            let (c0, c1) = if wher == 0 { (a, b) } else { (0.5 * (a + b), 0.5 * (a - b)) };
            let act0 = wher == 0 || wher == 1 || wher == 3;
            let act1 = wher == 0 || wher == 2 || wher == 3;
            let y0 = self.process_one(0, c0, act0, k, t, &trims);
            let y1 = self.process_one(1, c1, act1, k, t, &trims);
            let (mut ol, mut or) = if wher == 0 { (y0, y1) } else { (y0 + y1, y0 - y1) };
            let tf = t as f32;
            if self.cfg.delta {
                let d0 = self.dry_one(0, a);
                let d1 = self.dry_one(1, b);
                ol = d0 - ol;
                or = d1 - or;
            } else {
                let pk = a.abs().max(b.abs());
                if pk > tf {
                    gr = gr.min(tf / pk);
                }
            }
            l[i] = ol * out;
            r[i] = or * out;
        }
        self.gr_db = crate::dsp::gain_to_db(gr).min(0.0);
    }

    fn reset(&mut self) {
        for ch in self.ch.iter_mut() {
            ch.up.reset();
            ch.down.reset();
            ch.dry_up.reset();
            ch.dry_down.reset();
            ch.split.reset();
            for b in ch.bands.iter_mut() {
                b.reset();
            }
            ch.main.reset();
            ch.dc_x = 0.0;
            ch.dc_y = 0.0;
        }
        self.snap_live();
        self.gr_db = 0.0;
        self.n = 0;
    }

    fn latency(&self) -> usize {
        oversample::latency_samples(self.cfg.factor)
    }
}

const _: () = assert!(CHUNK <= 256);
