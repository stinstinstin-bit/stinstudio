//! The shared 16-line feedback delay network: the tank under every algorithmic reverb of the
//! suite (Expanse's Space, Room and Reverse; Grove, Vertex and Forge Wear call it later).
//!
//! ```text
//! in L ─┬─ even lines ─┐                                     ┌─ even lines ─ out L
//! in R ─┴─ odd lines ──┤ 16 lines (modulated Hermite reads) ─┤
//!                      └─ absorption (low and high shelves, 4 decay-EQ peaks, gain)
//!                         ─ lossless blend (freeze, ∞) ─ rotation mixer ─ DC block
//!                         ─ soft limit ─ back into the lines
//! ```
//!
//! - **Mixer**: four butterfly stages of plane rotations by one angle. At angle 0 the matrix is
//!   the identity (every line repeats on its own: separate echoes); at π/4 it is the normalised
//!   Walsh–Hadamard matrix (Jot & Chaigne 1991; every line feeds every other: dense wash). Each
//!   stage is a rotation, so the matrix is orthogonal at every angle: a loop gain of exactly 1
//!   keeps the energy, and density is a continuous control (Space's DENSITY).
//! - **Decay**: each line carries a first-order low shelf and high shelf and a gain from Jot's
//!   rule `g = 10^(−3·L/T60)` for its own length, so the network decays at the requested RT60
//!   at DC (bass), mid and Nyquist (highs). Four peaking filters at 300 Hz, 800 Hz, 2 kHz and 5
//!   kHz carry the decay EQ (each band's RT60 times its multiplier); they cost nothing while flat.
//! - **Lossless**: freeze and ∞ blend every line's absorption out to exactly 1 (a 20 ms glide);
//!   the modulation glides to 0 and lengths sit on whole samples, so the reads are exact and the
//!   loop keeps its level for minutes.
//! - **Safety**: every write passes a 10 Hz DC blocker and a soft limiter that is linear below 1
//!   and never exceeds ±2, so even a lossless loop fed forever stays bounded.
//! - **Clear**: [`Fdn::start_clear`] writes zeros for one pass of the longest line, which empties
//!   the network without a memset spike on the audio thread.
//! - **Eco**: 8 active lines instead of 16 (three mixer stages).
//!
//! No allocation after [`Fdn::new`]. Output depends only on the samples fed in, never on how
//! they are split into blocks.

#![allow(clippy::needless_range_loop, clippy::should_implement_trait)] // DSP index loops over parallel arrays read clearer; `next()` is a sample tick, not an iterator

use std::f32::consts::PI;

use super::super::{flush_to, Biquad, FilterType};
use super::delayline::DelayLine;

pub const LINES: usize = 16;
/// Centres of the decay EQ's four peaking bands (Hz); bands 1 and 6 are the low and high shelves.
pub const PEAK_HZ: [f32; 4] = [300.0, 800.0, 2000.0, 5000.0];
const PEAK_Q: f32 = 0.9;
/// Ceiling of anything written into a line.
pub const WRITE_CEILING: f32 = 2.0;

#[inline]
fn flush(x: f32) -> f32 {
    // long tails sit at very small values: flush a little earlier than the house threshold
    flush_to(x, 1e-18)
}

/// Linear below 1, then a tanh knee that approaches (never passes) ±2.
#[inline]
pub fn soft_limit(x: f32) -> f32 {
    let a = x.abs();
    if a <= 1.0 {
        x
    } else {
        (1.0 + (a - 1.0).tanh()).copysign(x)
    }
}

/// What the network's decay should be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decay {
    /// RT60 at DC, mid and Nyquist (s).
    pub t_low: f32,
    pub t_mid: f32,
    pub t_high: f32,
    /// Shelf crossovers (Hz).
    pub x_low: f32,
    pub x_high: f32,
    /// Decay multipliers of the four peaking bands ([`PEAK_HZ`]); 1 = flat.
    pub eq: [f32; 4],
}

impl Default for Decay {
    fn default() -> Self {
        Decay { t_low: 1.5, t_mid: 1.5, t_high: 0.8, x_low: 250.0, x_high: 4000.0, eq: [1.0; 4] }
    }
}

impl Decay {
    /// The longest RT60 of any band (s).
    pub fn longest(&self) -> f32 {
        let eq = self.eq.iter().fold(1.0f32, |m, v| m.max(*v));
        self.t_low.max(self.t_mid * eq).max(self.t_high)
    }
}

/// First-order low shelf × first-order high shelf × mid gain: one line's absorption.
#[derive(Clone, Copy, Debug, Default)]
struct Absorb {
    g: f32,
    lb0: f32,
    lb1: f32,
    la1: f32,
    lz: f32,
    hb0: f32,
    hb1: f32,
    ha1: f32,
    hz: f32,
    /// designed coefficients (g, lb0, lb1, la1, hb0, hb1, ha1); the running ones glide there
    t: [f32; 7],
}

impl Absorb {
    /// `wl`, `wh`: prewarped crossovers tan(π f / sr).
    fn design(&mut self, gl: f32, gm: f32, gh: f32, wl: f32, wh: f32) {
        let gls = gl / gm;
        let d = 1.0 + wl;
        let ghs = gh / gm;
        let e = 1.0 + wh;
        self.t = [gm, (1.0 + gls * wl) / d, (gls * wl - 1.0) / d, (wl - 1.0) / d, (ghs + wh) / e, (wh - ghs) / e, (wh - 1.0) / e];
    }
    fn snap(&mut self) {
        [self.g, self.lb0, self.lb1, self.la1, self.hb0, self.hb1, self.ha1] = self.t;
    }
    #[inline]
    fn glide(&mut self, k: f32) {
        let t = &self.t;
        self.g += (t[0] - self.g) * k;
        self.lb0 += (t[1] - self.lb0) * k;
        self.lb1 += (t[2] - self.lb1) * k;
        self.la1 += (t[3] - self.la1) * k;
        self.hb0 += (t[4] - self.hb0) * k;
        self.hb1 += (t[5] - self.hb1) * k;
        self.ha1 += (t[6] - self.ha1) * k;
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let y = self.lb0 * x + self.lz;
        self.lz = flush(self.lb1 * x - self.la1 * y);
        let z = self.hb0 * y + self.hz;
        self.hz = flush(self.hb1 * y - self.ha1 * z);
        z * self.g
    }
    fn clear(&mut self) {
        self.lz = 0.0;
        self.hz = 0.0;
    }
    /// |H| at angular frequency `w` (rad/sample).
    fn mag(&self, w: f32) -> f32 {
        let (c, s) = (w.cos(), -w.sin());
        let m = |b0: f32, b1: f32, a1: f32| {
            let (nr, ni) = (b0 + b1 * c, b1 * s);
            let (dr, di) = (1.0 + a1 * c, a1 * s);
            ((nr * nr + ni * ni) / (dr * dr + di * di)).sqrt()
        };
        let t = &self.t;
        t[0] * m(t[1], t[2], t[3]) * m(t[4], t[5], t[6])
    }
}

/// A smoothed random walk for one line's modulation.
#[derive(Clone, Copy, Debug, Default)]
struct Wander {
    seed: u32,
    target: f32,
    v: f32,
    left: u32,
}

impl Wander {
    #[inline]
    fn next(&mut self, period: u32, k: f32) -> f32 {
        if self.left == 0 {
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 17;
            self.seed ^= self.seed << 5;
            self.target = (self.seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
            self.left = period.max(1);
        }
        self.left -= 1;
        self.v += (self.target - self.v) * k;
        self.v
    }
}

/// Line `k`'s share of the modulation rate (spread so the lines never move together).
fn rate_factor(k: usize) -> f32 {
    0.6 + ((k as f32 * 0.618_034 + 0.21).fract())
}

/// Input / output sign pattern (decorrelates the injection across lines).
const IN_SIGN: u16 = 0b1011_0010_1101_0110;

#[inline]
fn sign(mask: u16, k: usize) -> f32 {
    if mask >> k & 1 == 1 {
        -1.0
    } else {
        1.0
    }
}

pub struct Fdn {
    sr: f32,
    lines: [DelayLine; LINES],
    len_tgt: [f32; LINES],
    len_cur: [f32; LINES],
    k_len: f32,
    absorb: [Absorb; LINES],
    peaks: [[Biquad; 4]; LINES],
    peaks_on: bool,
    decay: Decay,
    // lossless blend
    frz: f32,
    frz_tgt: f32,
    k_frz: f32,
    // mixer
    rot: (f32, f32),
    ang: f32,
    ang_tgt: f32,
    // absorption and mixer changes glide (a jump inside the loop would come round again)
    glide_n: u32,
    k_glide: f32,
    /// Nothing has run since `new` or `clear`: settings land at once.
    fresh: bool,
    // modulation
    lfo: [(f32, f32); LINES],
    lfo_rot: [(f32, f32); LINES],
    wander: [Wander; LINES],
    wander_period: u32,
    wander_k: f32,
    rnd_mix: f32,
    depth: f32,
    depth_tgt: f32,
    k_depth: f32,
    active: usize,
    // the upper 8 lines fade in and out (eco): weight, target, step, lines left to empty
    hi_w: f32,
    hi_tgt: f32,
    hi_step: f32,
    hi_clear: usize,
    dc: [(f32, f32); LINES],
    dc_r: f32,
    dc_g: f32,
    clearing: usize,
    ticks: u32,
}

impl Default for Fdn {
    fn default() -> Self {
        Fdn::new(48_000.0, 0.0)
    }
}

fn wanders() -> [Wander; LINES] {
    std::array::from_fn(|k| Wander { seed: 0x9E37_79B9 ^ (k as u32 + 1).wrapping_mul(0x85EB_CA6B), ..Wander::default() })
}

impl Fdn {
    /// A network for `sr` whose lines reach `max_line_s` seconds (plus modulation room). Off the
    /// audio thread: this allocates.
    pub fn new(sr: f32, max_line_s: f32) -> Self {
        let sr = sr.max(1.0);
        let n = (max_line_s.max(0.0) * sr) as usize + (0.004 * sr) as usize + 8;
        let mut f = Fdn {
            sr,
            lines: std::array::from_fn(|_| if max_line_s > 0.0 { DelayLine::new(n) } else { DelayLine::empty() }),
            len_tgt: [2.0; LINES],
            len_cur: [2.0; LINES],
            k_len: 1.0 - (-1.0 / (0.08 * sr)).exp(),
            absorb: [Absorb::default(); LINES],
            peaks: [[Biquad::default(); 4]; LINES],
            peaks_on: false,
            decay: Decay::default(),
            frz: 0.0,
            frz_tgt: 0.0,
            k_frz: 1.0 - (-1.0 / (0.02 * sr)).exp(),
            rot: (std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2),
            ang: PI * 0.25,
            ang_tgt: PI * 0.25,
            glide_n: 0,
            k_glide: 1.0 - (-1.0 / (0.012 * sr)).exp(),
            fresh: true,
            lfo: [(1.0, 0.0); LINES],
            lfo_rot: [(1.0, 0.0); LINES],
            wander: wanders(),
            wander_period: 1,
            wander_k: 1.0,
            rnd_mix: 0.0,
            depth: 0.0,
            depth_tgt: 0.0,
            k_depth: 1.0 - (-1.0 / (0.05 * sr)).exp(),
            active: LINES,
            hi_w: 1.0,
            hi_tgt: 1.0,
            hi_step: 1.0 / (0.05 * sr),
            hi_clear: 0,
            dc: [(0.0, 0.0); LINES],
            dc_r: 1.0 - 2.0 * PI * 10.0 / sr,
            dc_g: 1.0 - PI * 10.0 / sr,
            clearing: 0,
            ticks: 0,
        };
        f.reset_lfo();
        f.set_decay(&Decay::default());
        f
    }

    fn reset_lfo(&mut self) {
        for k in 0..LINES {
            let ph = k as f32 * 2.399_963;
            self.lfo[k] = (ph.cos(), ph.sin());
        }
    }

    /// The longest line a length can ask for (ms).
    pub fn max_line_ms(&self) -> f32 {
        (self.lines[0].max_delay() - 0.004 * self.sr - 4.0).max(2.0) / self.sr * 1000.0
    }

    /// 16 (Quality) or 8 (Eco) lines.
    pub fn set_active(&mut self, n: usize) {
        self.hi_tgt = if n <= 8 { 0.0 } else { 1.0 };
        if self.fresh {
            self.hi_w = self.hi_tgt;
            self.active = if self.hi_tgt > 0.0 { LINES } else { 8 };
        }
    }

    /// Lines that run (16, or 8 in eco once the upper half has faded out).
    pub fn active(&self) -> usize {
        self.active
    }

    /// Line lengths (ms), each rounded to whole samples; they glide there (80 ms). Call
    /// [`Fdn::set_decay`] afterwards so the absorption matches.
    pub fn set_lengths(&mut self, ms: &[f32; LINES]) {
        let hi = self.max_line_ms() / 1000.0 * self.sr;
        for k in 0..LINES {
            self.len_tgt[k] = (ms[k] / 1000.0 * self.sr).round().clamp(2.0, hi);
        }
    }

    /// Jump the lengths, the modulation depth and the lossless blend to their targets (prepare,
    /// or while the output is muted).
    pub fn snap(&mut self) {
        self.len_cur = self.len_tgt;
        self.frz = self.frz_tgt;
        self.depth = self.depth_tgt * (1.0 - self.frz_tgt);
        self.snap_coefs();
    }

    pub fn lengths_samples(&self) -> &[f32; LINES] {
        &self.len_tgt
    }

    /// Longest target line (samples).
    pub fn longest_line(&self) -> f32 {
        self.len_tgt[..self.active].iter().fold(0.0f32, |m, v| m.max(*v))
    }

    /// Mixer density 0 (identity: separate echoes) .. 1 (Hadamard: dense).
    pub fn set_density(&mut self, d: f32) {
        self.ang_tgt = d.clamp(0.0, 1.0) * PI * 0.25;
        if self.fresh {
            self.ang = self.ang_tgt;
            self.rot = (self.ang.cos(), self.ang.sin());
        } else if self.ang != self.ang_tgt {
            self.glide_n = self.glide_len();
        }
    }

    /// Modulation: depth (ms of read movement), rate (Hz, spread per line), how much of it is a
    /// random walk instead of a sine (0..1).
    pub fn set_mod(&mut self, depth_ms: f32, rate_hz: f32, random: f32) {
        self.depth_tgt = (depth_ms.clamp(0.0, 4.0) / 1000.0 * self.sr).max(0.0);
        let rate = rate_hz.clamp(0.01, 20.0);
        for k in 0..LINES {
            let w = 2.0 * PI * rate * rate_factor(k) / self.sr;
            self.lfo_rot[k] = (w.cos(), w.sin());
        }
        self.wander_period = (self.sr / (rate * 2.0)) as u32;
        self.wander_k = 1.0 - (-2.0 * PI * rate * 1.5 / self.sr).exp();
        self.rnd_mix = random.clamp(0.0, 1.0);
    }

    /// Glide towards a lossless loop (freeze, ∞) or back.
    pub fn set_lossless(&mut self, on: bool) {
        self.frz_tgt = if on { 1.0 } else { 0.0 };
    }

    pub fn is_lossless(&self) -> bool {
        self.frz_tgt >= 1.0
    }

    /// Per-line absorption for `d` at the current target lengths.
    pub fn set_decay(&mut self, d: &Decay) {
        let sr = self.sr;
        let t_mid = d.t_mid.max(0.01);
        let t_low = d.t_low.max(0.01);
        // the highs never ring longer than the mids at Nyquist (stability margin of the shelves)
        let t_high = d.t_high.clamp(0.01, t_mid.max(t_low) * 1.5);
        let wl = (PI * d.x_low.clamp(20.0, sr * 0.2) / sr).tan();
        let wh = (PI * d.x_high.clamp(200.0, sr * 0.4) / sr).tan();
        let flat = d.eq.iter().all(|m| (*m - 1.0).abs() < 1e-3);
        for k in 0..LINES {
            let ls = self.len_tgt[k] / sr;
            let g = |t: f32| 10f32.powf(-3.0 * ls / t);
            self.absorb[k].design(g(t_low), g(t_mid), g(t_high), wl, wh);
            if !flat {
                for (b, (&f, &m)) in self.peaks[k].iter_mut().zip(PEAK_HZ.iter().zip(d.eq.iter())) {
                    let m = m.clamp(0.05, 8.0);
                    // gain that turns this line's mid loss into the band's loss
                    let db = -60.0 * ls * (1.0 / (t_mid * m) - 1.0 / t_mid);
                    if f < sr * 0.45 {
                        b.set(FilterType::Peak, sr, f, PEAK_Q, db.clamp(-60.0, 24.0));
                    } else {
                        b.bypass();
                    }
                }
            }
        }
        if flat && self.peaks_on {
            for p in self.peaks.iter_mut().flatten() {
                p.reset();
            }
        }
        self.peaks_on = !flat;
        self.decay = *d;
        if self.fresh {
            self.snap_coefs();
        } else {
            self.glide_n = self.glide_len();
        }
    }

    #[cold]
    fn step_upper(&mut self) {
        if self.active == LINES {
            if self.hi_w > self.hi_tgt {
                self.hi_w = (self.hi_w - self.hi_step).max(0.0);
                if self.hi_w <= 0.0 {
                    self.active = 8;
                    self.hi_clear = self.lines[8].len();
                }
            } else {
                self.hi_w = (self.hi_w + self.hi_step).min(1.0);
            }
        } else if self.hi_clear > 0 {
            self.hi_clear -= 1;
            for l in self.lines[8..].iter_mut() {
                l.push(0.0);
            }
        } else if self.hi_tgt > 0.0 {
            for k in 8..LINES {
                self.absorb[k].clear();
                self.dc[k] = (0.0, 0.0);
            }
            for p in self.peaks[8..].iter_mut().flatten() {
                p.reset();
            }
            self.active = LINES;
            self.hi_w = 0.0;
        }
    }

    fn glide_len(&self) -> u32 {
        (0.1 * self.sr) as u32
    }

    fn snap_coefs(&mut self) {
        for a in self.absorb.iter_mut() {
            a.snap();
        }
        self.ang = self.ang_tgt;
        self.rot = (self.ang.cos(), self.ang.sin());
        self.glide_n = 0;
    }

    pub fn decay(&self) -> &Decay {
        &self.decay
    }

    /// The RT60 the network is designed to have at `f` Hz (mean over the active lines).
    pub fn design_rt60(&self, f: f32) -> f32 {
        let w = 2.0 * PI * f / self.sr;
        let mut acc = 0.0;
        for k in 0..self.active {
            let mut m = self.absorb[k].mag(w);
            if self.peaks_on {
                for b in &self.peaks[k] {
                    m *= 10f32.powf(b.response_db(f, self.sr) / 20.0);
                }
            }
            let ls = self.len_tgt[k] / self.sr;
            acc += -3.0 * ls / m.min(0.999_999).log10();
        }
        acc / self.active as f32
    }

    /// Empty the network over the next pass of its longest line (no memset spike): inputs and
    /// feedback are dropped and zeros written. Small states are cleared now.
    pub fn start_clear(&mut self) {
        self.clearing = self.lines[0].len();
        for a in self.absorb.iter_mut() {
            a.clear();
        }
        for p in self.peaks.iter_mut().flatten() {
            p.reset();
        }
        self.dc = [(0.0, 0.0); LINES];
    }

    pub fn clearing(&self) -> bool {
        self.clearing > 0
    }

    /// Everything to silence at once (prepare, reset, park: off the hot path).
    pub fn clear(&mut self) {
        for l in self.lines.iter_mut() {
            l.clear();
        }
        for a in self.absorb.iter_mut() {
            a.clear();
        }
        for p in self.peaks.iter_mut().flatten() {
            p.reset();
        }
        self.dc = [(0.0, 0.0); LINES];
        self.clearing = 0;
        self.len_cur = self.len_tgt;
        self.depth = self.depth_tgt * (1.0 - self.frz_tgt);
        self.frz = self.frz_tgt;
        self.reset_lfo();
        self.wander = wanders();
        self.ticks = 0;
        self.snap_coefs();
        self.hi_w = self.hi_tgt;
        self.active = if self.hi_tgt > 0.0 { LINES } else { 8 };
        self.hi_clear = 0;
        self.fresh = true;
    }

    /// One stereo sample in, one out.
    #[inline]
    pub fn tick(&mut self, xl: f32, xr: f32) -> (f32, f32) {
        // eco: the upper half fades out, empties while it sleeps, and fades back in empty
        if self.hi_w != self.hi_tgt || self.hi_clear > 0 {
            self.step_upper();
        }
        let n = self.active;
        let hw = self.hi_w;
        let norm = if n == LINES { 1.0 / (4.0 + 4.0 * hw).sqrt() } else { 0.5 };
        self.frz += (self.frz_tgt - self.frz) * self.k_frz;
        if (self.frz - self.frz_tgt).abs() < 1e-6 {
            self.frz = self.frz_tgt;
        }
        let frz = self.frz;
        let depth_tgt = self.depth_tgt * (1.0 - self.frz_tgt);
        self.depth = depth_tgt + flush_to(self.depth - depth_tgt, 1e-6) * (1.0 - self.k_depth);
        let depth = self.depth;
        self.ticks = self.ticks.wrapping_add(1);
        if self.ticks & 1023 == 0 {
            for p in self.lfo.iter_mut() {
                let m = 1.0 / (p.0 * p.0 + p.1 * p.1).sqrt();
                p.0 *= m;
                p.1 *= m;
            }
        }
        self.fresh = false;
        if self.glide_n > 0 {
            self.glide_n -= 1;
            if self.glide_n == 0 {
                self.snap_coefs();
            } else {
                let k = self.k_glide;
                for a in self.absorb[..n].iter_mut() {
                    a.glide(k);
                }
                if self.ang != self.ang_tgt {
                    self.ang += (self.ang_tgt - self.ang) * k;
                    self.rot = (self.ang.cos(), self.ang.sin());
                }
            }
        }
        let rnd = self.rnd_mix;
        let mut o = [0f32; LINES];
        let (mut ol, mut or) = (0.0f32, 0.0f32);
        for k in 0..n {
            let t = self.len_tgt[k];
            let c = &mut self.len_cur[k];
            if *c != t {
                *c += (t - *c) * self.k_len;
                if (t - *c).abs() < 1e-3 {
                    *c = t;
                }
            }
            let d = if depth > 0.0 {
                let (lc, ls) = self.lfo[k];
                let (rc, rs) = self.lfo_rot[k];
                self.lfo[k] = (lc * rc - ls * rs, lc * rs + ls * rc);
                let w = if rnd > 0.0 { self.wander[k].next(self.wander_period, self.wander_k) } else { 0.0 };
                let m = ls + (w - ls) * rnd;
                *c + depth * (1.0 + m)
            } else {
                *c
            };
            let y = self.lines[k].read_cubic(d);
            let mut ya = self.absorb[k].tick(y);
            if self.peaks_on {
                for b in self.peaks[k].iter_mut() {
                    ya = b.tick(ya);
                }
            }
            let v = if frz >= 1.0 {
                y
            } else if frz <= 0.0 {
                ya
            } else {
                ya + (y - ya) * frz
            };
            o[k] = v;
            let s = if k >= 8 { hw } else { 1.0 } * sign(IN_SIGN, k);
            if k & 1 == 0 {
                ol += s * v;
            } else {
                or += s * v;
            }
        }
        // mixer: butterfly stages of one rotation
        let (mut c, mut s) = self.rot;
        let mut h = 1;
        while h < n {
            if h == 8 && hw < 1.0 {
                // the stage that couples the halves opens with the upper half's weight
                let a = self.ang * hw;
                (c, s) = (a.cos(), a.sin());
            }
            let mut j = 0;
            while j < n {
                for k in j..j + h {
                    let (a, b) = (o[k], o[k + h]);
                    o[k] = c * a - s * b;
                    o[k + h] = s * a + c * b;
                }
                j += 2 * h;
            }
            h *= 2;
        }
        if self.clearing > 0 {
            self.clearing -= 1;
            for k in 0..n {
                self.lines[k].push(0.0);
            }
        } else {
            let il = xl * norm;
            let ir = xr * norm;
            for k in 0..n {
                let x = if k & 1 == 0 { il } else { ir } * sign(IN_SIGN, k) * if k >= 8 { hw } else { 1.0 };
                let w = o[k] + x;
                // DC blocker (unity gain at Nyquist, so a lossless loop holds), then the soft limit
                let (x1, y1) = self.dc[k];
                let y = flush(self.dc_g * (w - x1) + self.dc_r * y1);
                self.dc[k] = (w, y);
                let y = if y.is_finite() { soft_limit(y) } else { 0.0 };
                self.lines[k].push(y);
            }
        }
        (ol * norm, or * norm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lengths(base_ms: f32) -> [f32; LINES] {
        std::array::from_fn(|k| base_ms * (1.0 + 0.9 * k as f32 / 15.0) * (1.0 + 0.05 * ((k as f32 * 0.618).fract() - 0.5)))
    }

    #[test]
    fn lossless_loop_keeps_its_energy_and_finite_decay_falls() {
        let sr = 48_000.0;
        let mut f = Fdn::new(sr, 0.2);
        f.set_lengths(&lengths(30.0));
        f.snap();
        f.set_density(1.0);
        f.set_decay(&Decay { t_low: 1.0, t_mid: 1.0, t_high: 1.0, ..Decay::default() });
        f.set_lossless(true);
        f.clear();
        let mut e0 = 0.0;
        for i in 0..2000 {
            let x = if i < 200 { ((i * 7919) % 13) as f32 / 13.0 - 0.5 } else { 0.0 };
            let (l, r) = f.tick(x, -x);
            if (8000..16000).contains(&i) {
                e0 += l * l + r * r;
            }
        }
        let mut e = [0.0f32; 2];
        for i in 0..48_000 {
            let (l, r) = f.tick(0.0, 0.0);
            if i < 8000 {
                e[0] += l * l + r * r;
            } else if i >= 40_000 {
                e[1] += l * l + r * r;
            }
        }
        let _ = e0;
        let ratio = 10.0 * (e[1] / e[0]).log10();
        assert!(ratio.abs() < 1.5, "lossless drifted {ratio} dB");
        // back to a 1 s decay: falls 60 dB a second
        f.set_lossless(false);
        let mut late = 0.0;
        for i in 0..96_000 {
            let (l, r) = f.tick(0.0, 0.0);
            if i >= 88_000 {
                late += l * l + r * r;
            }
        }
        assert!(10.0 * (late / e[1]).log10() < -80.0);
    }

    #[test]
    fn writes_never_pass_the_ceiling() {
        let mut f = Fdn::new(48_000.0, 0.1);
        f.set_lengths(&lengths(10.0));
        f.snap();
        f.set_lossless(true);
        f.clear();
        for _ in 0..48_000 {
            let (l, r) = f.tick(5.0, -5.0);
            assert!(l.is_finite() && r.is_finite());
            assert!(l.abs() <= 2.0 * 8.0 / (8f32).sqrt() + 1e-3);
        }
    }
}
