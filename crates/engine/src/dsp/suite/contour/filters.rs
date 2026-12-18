//! Contour's filter core: the 36 types of Filter mode (and the Draw Filter lane's 7, a subset),
//! for one channel, with the cutoff and resonance free to move every sample.
//!
//! - **SVF** types (LP/HP 6–48 dB, BP 6–24, notches, peak, all-passes, shelves, wide reject):
//!   zero-delay-feedback state-variable stages (Simper) cascaded with Butterworth stage Qs; the
//!   resonance lifts the last stage's Q (0.5 · 2^(7·res), the engine Filter's `svf_q` law).
//! - **Ladder** LP / HP / BP and **Acid** (3-pole) and **Diode**: a 4-pole TPT ladder solved
//!   without a unit delay, its input soft-clipped (tanh) and its feedback capped below runaway
//!   ([`LADDER_K_MAX`]).
//! - **Comb ±**: a feedback comb tuned to the cutoff (period 1/f), feedback ±(0.5…0.95).
//! - **Vowels**: three formant band-passes (A, E, I, O, U), shifted by cutoff / 1 kHz; "Vowel
//!   morph" walks A→E→I→O→U as the cutoff sweeps; "Formant pair" is two peaks a tenth apart.
//! - **DJ**: the engine Filter's DJ law ([`crate::dsp::filter::dj_map`]): the cutoff knob's
//!   lower half is a low-pass closing from 20 kHz, the upper half a high-pass opening from 20 Hz.
//!
//! Every state is flushed of denormals; non-finite states reset the core.

use std::f32::consts::PI;

use crate::dsp::flush;
use crate::dsp::shared::delayline::DelayLine;

/// Ladder feedback cap (4 is the runaway point).
pub const LADDER_K_MAX: f32 = 3.85;
/// Longest comb period, seconds (20 Hz).
pub const COMB_MAX_S: f32 = 0.05;

/// Filter-mode type indices (see `params::FILTER_TYPES`).
pub mod ty {
    pub const LP6: usize = 0;
    pub const LP12: usize = 1;
    pub const LP24: usize = 2;
    pub const LP36: usize = 3;
    pub const LP48: usize = 4;
    pub const HP6: usize = 5;
    pub const HP12: usize = 6;
    pub const HP24: usize = 7;
    pub const HP36: usize = 8;
    pub const HP48: usize = 9;
    pub const BP6: usize = 10;
    pub const BP12: usize = 11;
    pub const BP24: usize = 12;
    pub const NOTCH12: usize = 13;
    pub const NOTCH24: usize = 14;
    pub const PEAK: usize = 15;
    pub const AP12: usize = 16;
    pub const AP24: usize = 17;
    pub const LADDER_LP: usize = 18;
    pub const LADDER_HP: usize = 19;
    pub const LADDER_BP: usize = 20;
    pub const DIODE: usize = 21;
    pub const COMB_P: usize = 22;
    pub const COMB_M: usize = 23;
    pub const VOWEL_A: usize = 24;
    pub const VOWEL_U: usize = 28;
    pub const VOWEL_MORPH: usize = 29;
    pub const DJ: usize = 30;
    pub const LOW_SHELF: usize = 31;
    pub const HIGH_SHELF: usize = 32;
    pub const ACID: usize = 33;
    pub const WIDE_REJECT: usize = 34;
    pub const FORMANT_PAIR: usize = 35;
    pub const COUNT: usize = 36;
}

/// The Draw Filter lane's types as Filter-mode types: LP 12, LP 24, HP 12, HP 24, Band, Notch,
/// Ladder.
pub const LANE_TYPES: [usize; 7] = [ty::LP12, ty::LP24, ty::HP12, ty::HP24, ty::BP12, ty::NOTCH12, ty::LADDER_LP];

/// Whether a type is a high-pass (its "open" end is the low cutoff).
pub fn is_highpass(t: usize) -> bool {
    matches!(t, ty::HP6 | ty::HP12 | ty::HP24 | ty::HP36 | ty::HP48 | ty::LADDER_HP)
}

/// Resonance (0..1) → SVF Q (the engine Filter's law: 0.5 at 0, 64 at 1).
#[inline]
pub fn res_q(res: f32) -> f32 {
    crate::dsp::filter::svf_q(res)
}

/// Formants (Hz, relative gain) per vowel A, E, I, O, U.
const VOWELS: [[(f32, f32); 3]; 5] = [
    [(800.0, 1.0), (1150.0, 0.5), (2900.0, 0.25)],
    [(400.0, 1.0), (1600.0, 0.35), (2700.0, 0.2)],
    [(350.0, 1.0), (1700.0, 0.25), (2700.0, 0.2)],
    [(450.0, 1.0), (800.0, 0.5), (2830.0, 0.15)],
    [(325.0, 1.0), (700.0, 0.3), (2530.0, 0.1)],
];

/// Butterworth stage Qs for 2, 4, 6 and 8 poles.
const BW_Q: [[f32; 4]; 4] =
    [[0.7071, 0.0, 0.0, 0.0], [0.5412, 1.3066, 0.0, 0.0], [0.5176, 0.7071, 1.9319, 0.0], [0.5098, 0.6013, 0.9000, 2.5629]];

#[derive(Clone, Copy, Default)]
struct St {
    ic1: f32,
    ic2: f32,
}

impl St {
    /// One SVF stage with `g` = tan(πf/sr), `k` = 1/Q: (low, band, high).
    #[inline(always)]
    fn tick(&mut self, g: f32, k: f32, v0: f32) -> (f32, f32, f32) {
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = v0 - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = flush(2.0 * v1 - self.ic1);
        self.ic2 = flush(2.0 * v2 - self.ic2);
        (v2, v1, v0 - k * v1 - v2)
    }
}

/// One channel of the filter core.
#[derive(Clone)]
pub struct FilterCore {
    st: [St; 4],
    /// one-pole TPT states (6 dB types) and ladder stages
    s: [f32; 4],
    comb: DelayLine,
    sr: f32,
}

impl Default for FilterCore {
    fn default() -> Self {
        FilterCore { st: [St::default(); 4], s: [0.0; 4], comb: DelayLine::empty(), sr: 48_000.0 }
    }
}

#[inline(always)]
fn g_of(f: f32, sr: f32) -> f32 {
    (PI * f.clamp(10.0, 0.47 * sr) / sr).tan()
}

#[inline(always)]
fn onepole(s: &mut f32, g: f32, x: f32) -> f32 {
    let gg = g / (1.0 + g);
    let v = (x - *s) * gg;
    let y = v + *s;
    *s = flush(y + v);
    y
}

impl FilterCore {
    /// Off the audio thread: the comb line for `sr`.
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.comb = DelayLine::new((COMB_MAX_S * sr) as usize + 8);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.st = [St::default(); 4];
        self.s = [0.0; 4];
        self.comb.clear();
    }

    fn svf_cascade(&mut self, x: f32, g: f32, poles: usize, q_last: f32, hp: bool) -> f32 {
        let n = poles / 2;
        let qs = &BW_Q[n - 1];
        let mut y = x;
        for i in 0..n {
            let q = if i + 1 == n { qs[i].max(q_last * qs[i] / 0.7071) } else { qs[i] };
            let o = self.st[i].tick(g, 1.0 / q, y);
            y = if hp { o.2 } else { o.0 };
        }
        y
    }

    fn ladder(&mut self, x: f32, g: f32, res: f32, poles: usize, kmax: f32, diode: bool) -> (f32, [f32; 4], f32) {
        let gg = g / (1.0 + g);
        let k = res.clamp(0.0, 1.0) * kmax;
        let n = poles.clamp(3, 4);
        // y_n = G^n x + S, S from the stage states
        let mut s_sum = 0.0;
        let mut gp = 1.0;
        for i in (0..n).rev() {
            s_sum += gp * (1.0 - gg) * self.s[i];
            gp *= gg;
        }
        let gn = gp;
        let y_est = (gn * x + s_sum) / (1.0 + k * gn);
        let drive = if diode { 1.6 } else { 1.0 };
        let u = ((x * (1.0 + 0.3 * k) - k * y_est) * drive).tanh() / drive;
        let mut v = u;
        let mut ys = [0.0f32; 4];
        for i in 0..n {
            let inp = if diode && i > 0 { v / (1.0 + 0.3 * v.abs()) } else { v };
            v = onepole(&mut self.s[i], g, inp);
            ys[i] = v;
        }
        (v, ys, u)
    }

    /// One sample through type `t` at cutoff `f` (Hz) and resonance `res` 0..1.
    #[inline]
    pub fn tick(&mut self, t: usize, x: f32, f: f32, res: f32) -> f32 {
        let sr = self.sr;
        let res = res.clamp(0.0, 1.0);
        let y = match t {
            ty::LP6 | ty::HP6 => {
                let lp = onepole(&mut self.s[0], g_of(f, sr), x);
                if t == ty::LP6 {
                    lp
                } else {
                    x - lp
                }
            }
            ty::LP12 | ty::LP24 | ty::LP36 | ty::LP48 | ty::HP12 | ty::HP24 | ty::HP36 | ty::HP48 => {
                let hp = t >= ty::HP6;
                let poles = 2 * (1 + if hp { t - ty::HP12 } else { t - ty::LP12 });
                self.svf_cascade(x, g_of(f, sr), poles, res_q(res), hp)
            }
            ty::BP6 => {
                let g = g_of(f, sr);
                let lp = onepole(&mut self.s[0], g, x);
                2.0 * onepole(&mut self.s[1], g, x - lp)
            }
            ty::BP12 | ty::BP24 => {
                let g = g_of(f, sr);
                let q = res_q(res).max(0.7);
                let k = 1.0 / q;
                let b = k * self.st[0].tick(g, k, x).1;
                if t == ty::BP24 {
                    k * self.st[1].tick(g, k, b).1
                } else {
                    b
                }
            }
            ty::NOTCH12 | ty::NOTCH24 | ty::WIDE_REJECT => {
                let g = g_of(f, sr);
                let q = if t == ty::WIDE_REJECT { 0.3 } else { 0.5 + 4.0 * res };
                let k = 1.0 / q;
                let a = x - k * self.st[0].tick(g, k, x).1;
                if t == ty::NOTCH12 {
                    a
                } else {
                    a - k * self.st[1].tick(g, k, a).1
                }
            }
            ty::PEAK => {
                let g = g_of(f, sr);
                let k = 1.0 / 1.5;
                let gain = crate::dsp::db_to_gain(24.0 * res) - 1.0;
                x + gain * k * self.st[0].tick(g, k, x).1
            }
            ty::AP12 | ty::AP24 => {
                let g = g_of(f, sr);
                let k = 1.0 / res_q(res).max(0.5);
                let a = x - 2.0 * k * self.st[0].tick(g, k, x).1;
                if t == ty::AP12 {
                    a
                } else {
                    a - 2.0 * k * self.st[1].tick(g, k, a).1
                }
            }
            ty::LOW_SHELF | ty::HIGH_SHELF => {
                // gain −24 dB at 0 % … +12 dB at 100 %
                let a = crate::dsp::db_to_gain(-24.0 + 36.0 * res);
                let g = g_of(f, sr);
                let (lp, _, hp) = self.st[0].tick(g, std::f32::consts::SQRT_2, x);
                if t == ty::LOW_SHELF {
                    hp + lp * a + (x - hp - lp)
                } else {
                    lp + hp * a + (x - hp - lp)
                }
            }
            ty::LADDER_LP => self.ladder(x, g_of(f, sr), res, 4, LADDER_K_MAX, false).0,
            ty::LADDER_HP => {
                let (_, y, u) = self.ladder(x, g_of(f, sr), res, 4, LADDER_K_MAX, false);
                u - 4.0 * y[0] + 6.0 * y[1] - 4.0 * y[2] + y[3]
            }
            ty::LADDER_BP => {
                let (_, y, _) = self.ladder(x, g_of(f, sr), res, 4, LADDER_K_MAX, false);
                4.0 * (y[1] - 2.0 * y[2] + y[3])
            }
            ty::DIODE => self.ladder(x, g_of(f, sr), res, 4, 3.2, true).0,
            ty::ACID => self.ladder(x, g_of(f, sr), res, 3, 6.5, false).0,
            ty::COMB_P | ty::COMB_M => {
                let d = (sr / f.clamp(20.0, 0.45 * sr)).clamp(2.0, self.comb.max_delay() - 4.0);
                let fb = (0.5 + 0.45 * res) * if t == ty::COMB_P { 1.0 } else { -1.0 };
                let y = x + fb * self.comb.read_lin(d);
                self.comb.push(flush(y));
                y * (1.0 - fb.abs())
            }
            ty::VOWEL_A..=ty::VOWEL_MORPH => {
                let fm = if t == ty::VOWEL_MORPH {
                    // the cutoff's place in 20 Hz–20 kHz walks the five vowels
                    let p = ((f.max(20.0) / 20.0).log2() / 9.966).clamp(0.0, 1.0) * 4.0;
                    let (i, w) = ((p.floor() as usize).min(3), p - p.floor().min(3.0));
                    let mut o = [(0.0, 0.0); 3];
                    for j in 0..3 {
                        let (a, b) = (VOWELS[i][j], VOWELS[i + 1][j]);
                        o[j] = (a.0 + (b.0 - a.0) * w, a.1 + (b.1 - a.1) * w);
                    }
                    o
                } else {
                    let v = VOWELS[t - ty::VOWEL_A];
                    let s = f.clamp(100.0, 10_000.0) / 1000.0;
                    [(v[0].0 * s, v[0].1), (v[1].0 * s, v[1].1), (v[2].0 * s, v[2].1)]
                };
                let k = 1.0 / (4.0 + 16.0 * res);
                let mut y = 0.0;
                for j in 0..3 {
                    y += fm[j].1 * k * self.st[j].tick(g_of(fm[j].0, sr), k, x).1;
                }
                y * 2.0
            }
            ty::FORMANT_PAIR => {
                let k = 1.0 / (2.0 + 14.0 * res);
                let a = k * self.st[0].tick(g_of(f, sr), k, x).1;
                let b = k * self.st[1].tick(g_of(f * 2.5, sr), k, x).1;
                (a + 0.7 * b) * 1.5
            }
            ty::DJ => {
                // the cutoff knob's place in 20 Hz–20 kHz is the DJ knob −1..1
                let pos = ((f.max(20.0) / 20.0).log2() / 9.966).clamp(0.0, 1.0) * 2.0 - 1.0;
                let (fc, kind, w) = crate::dsp::filter::dj_map(pos);
                let q = res_q(res * 0.6);
                let y = self.svf_cascade(x, g_of(fc, sr), 2, q, kind != crate::dsp::filter::LP);
                x + (y - x) * w
            }
            _ => x,
        };
        if y.is_finite() {
            y
        } else {
            self.reset();
            0.0
        }
    }
}

/// Smooth clip towards ±1: linear to −3 dBFS (0.708), then a tanh knee.
#[inline]
pub fn soft_clip(x: f32) -> f32 {
    const K: f32 = 0.708;
    let a = x.abs();
    if a <= K {
        x
    } else {
        let r = 1.0 - K;
        (K + r * ((a - K) / r).tanh()).copysign(x)
    }
}
