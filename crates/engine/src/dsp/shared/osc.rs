//! Band-limited oscillator primitives shared by the suite's instruments (Vertex first; Build's
//! riser tone and Grove later): polyBLEP / polyBLAMP corrections, a fast sine table, the 2×
//! half-band decimator and interpolator that oversampled oscillators and filters run through,
//! and a slow random drift for analog-style pitch wander.
//!
//! Everything here is allocation-free once built and safe on the audio thread. The half-band
//! taps and the sine table are computed off the audio thread ([`Halfband::new`],
//! [`sine_table`], call it once in `prepare`).

#![allow(clippy::needless_range_loop, clippy::should_implement_trait)] // DSP index loops over parallel arrays read clearer; `next()` is a sample tick, not an iterator

use std::f64::consts::PI;
use std::sync::OnceLock;

use super::super::flush;

/// The polyBLEP residual for a unit step at phase 0 of a phasor with increment `dt` (both in
/// cycles): add `h·poly_blep(t, dt)` around a jump of height `h` (from −h/2… to …+h/2 scaled:
/// a falling saw subtracts it). Zero away from the jump.
#[inline]
pub fn poly_blep(t: f32, dt: f32) -> f32 {
    if dt <= 0.0 {
        return 0.0;
    }
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

/// The polyBLAMP residual (for a jump in slope), same conventions as [`poly_blep`], scaled for
/// a slope change of one unit per cycle.
#[inline]
pub fn poly_blamp(t: f32, dt: f32) -> f32 {
    if dt <= 0.0 {
        return 0.0;
    }
    if t < dt {
        let x = t / dt - 1.0;
        -x * x * x / 3.0 * dt
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt + 1.0;
        x * x * x / 3.0 * dt
    } else {
        0.0
    }
}

/// Points in one cycle of [`sine_table`].
pub const SINE_N: usize = 4096;

/// One sine cycle of [`SINE_N`] points plus a guard point, for [`fast_sin`]. Built once; call
/// from `prepare` so the audio thread never builds it.
pub fn sine_table() -> &'static [f32; SINE_N + 1] {
    static T: OnceLock<Box<[f32; SINE_N + 1]>> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Box::new([0f32; SINE_N + 1]);
        for (i, v) in t.iter_mut().enumerate() {
            *v = (2.0 * PI * i as f64 / SINE_N as f64).sin() as f32;
        }
        t
    })
}

/// sin(2π·`phase`) from the table with linear interpolation (error below 3e-7 of full scale):
/// `phase` may be any finite value (it wraps).
#[inline]
pub fn fast_sin(table: &[f32; SINE_N + 1], phase: f32) -> f32 {
    let p = phase - phase.floor();
    let x = p * SINE_N as f32;
    let i = (x as usize).min(SINE_N - 1);
    let f = x - i as f32;
    let a = table[i];
    a + (table[i + 1] - a) * f
}

/// Half-band taps of the 2× resamplers: the odd taps of a 31-tap Kaiser-windowed (β 8)
/// half-band low-pass, centre tap 0.5. Rejects about 70 dB from 0.6·fs/2 up.
pub const HB_TAPS: usize = 8;

#[derive(Clone, Copy, Debug)]
pub struct Halfband {
    pub h: [f32; HB_TAPS],
}

impl Default for Halfband {
    fn default() -> Self {
        Self::new()
    }
}

impl Halfband {
    pub fn new() -> Self {
        fn i0(x: f64) -> f64 {
            let (mut s, mut t) = (1.0, 1.0);
            for k in 1..40 {
                t *= (x / 2.0) / k as f64;
                s += t * t;
            }
            s
        }
        let m = (2 * HB_TAPS - 1) as f64;
        let beta = 8.0;
        let mut h = [0f64; HB_TAPS];
        for (j, v) in h.iter_mut().enumerate() {
            let k = (2 * j + 1) as f64;
            let sinc = (PI * k / 2.0).sin() / (PI * k / 2.0);
            let w = i0(beta * (1.0 - (k / (m + 1.0)).powi(2)).max(0.0).sqrt()) / i0(beta);
            *v = 0.5 * sinc * w;
        }
        // the odd taps of a half-band sum to 1/4 per side (DC gain 1 with the 0.5 centre)
        let s: f64 = h.iter().sum();
        let mut out = [0f32; HB_TAPS];
        for j in 0..HB_TAPS {
            out[j] = (h[j] * 0.25 / s) as f32;
        }
        Halfband { h: out }
    }
}

/// 2× → 1× decimator: give it the two sub-samples of each output sample in time order; it
/// returns the low-passed output (group delay 7.5 output samples).
#[derive(Clone, Copy, Debug)]
pub struct Decim2 {
    /// even sub-samples, doubled ring (`e[p..p+16]` contiguous, newest last)
    e: [f32; 32],
    ep: usize,
    /// odd sub-samples, doubled ring of 9
    o: [f32; 18],
    op: usize,
}

impl Default for Decim2 {
    fn default() -> Self {
        Decim2 { e: [0.0; 32], ep: 0, o: [0.0; 18], op: 0 }
    }
}

impl Decim2 {
    #[inline]
    pub fn push(&mut self, even: f32, odd: f32, hb: &Halfband) -> f32 {
        self.e[self.ep] = even;
        self.e[self.ep + 16] = even;
        self.ep = if self.ep == 15 { 0 } else { self.ep + 1 };
        self.o[self.op] = odd;
        self.o[self.op + 9] = odd;
        self.op = if self.op == 8 { 0 } else { self.op + 1 };
        let e = &self.e[self.ep..self.ep + 16]; // e[15] = newest
        let o = &self.o[self.op..self.op + 9]; // o[8] = newest
                                               // y[n] = 0.5·o[n−8] + Σ h_j (e[n−7+j] + e[n−8−j])
        let mut y = 0.5 * o[0];
        for j in 0..HB_TAPS {
            y += hb.h[j] * (e[8 + j] + e[7 - j]);
        }
        flush(y)
    }

    pub fn reset(&mut self) {
        *self = Decim2::default();
    }
}

/// Runs a per-sample process at twice the rate: each input sample is interpolated into two
/// sub-samples, `f` processes them in time order (it may hold state, a filter), and the two
/// results are decimated back to one. Group delay 15 input samples in total… 7.5 each way.
#[derive(Clone, Copy, Debug, Default)]
pub struct Os2 {
    x: [f32; 32],
    xp: usize,
    down: Decim2,
}

impl Os2 {
    #[inline]
    pub fn process(&mut self, x: f32, hb: &Halfband, mut f: impl FnMut(f32) -> f32) -> f32 {
        self.x[self.xp] = x;
        self.x[self.xp + 16] = x;
        self.xp = if self.xp == 15 { 0 } else { self.xp + 1 };
        let h = &self.x[self.xp..self.xp + 16]; // h[15] = newest
        let even = h[7];
        let mut odd = 0.0;
        for j in 0..HB_TAPS {
            odd += hb.h[j] * (h[7 - j] + h[8 + j]);
        }
        let a = f(even);
        let b = f(2.0 * odd);
        self.down.push(a, b, hb)
    }

    pub fn reset(&mut self) {
        *self = Os2::default();
    }
}

/// Slow random pitch wander (analog drift): a smoothed random walk in −1..1, stepped at
/// control rate. Deterministic from its seed.
#[derive(Clone, Copy, Debug)]
pub struct Drift {
    rng: u32,
    target: f32,
    v: f32,
    left: u32,
}

impl Drift {
    pub fn new(seed: u32) -> Self {
        let mut d = Drift { rng: seed | 1, target: 0.0, v: 0.0, left: 0 };
        d.v = d.rand();
        d.target = d.v;
        d
    }

    fn rand(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Advances `n` samples at `sr`; the walk picks a new target every ~0.3–0.8 s and glides.
    pub fn advance(&mut self, n: u32, sr: f32) -> f32 {
        if self.left <= n {
            self.target = self.rand();
            let r = 0.5 * (self.rand() + 1.0);
            self.left = ((0.3 + 0.5 * r) * sr) as u32;
        } else {
            self.left -= n;
        }
        let k = 1.0 - (-(n as f32) / (0.25 * sr)).exp();
        self.v += (self.target - self.v) * k;
        self.v
    }

    pub fn value(&self) -> f32 {
        self.v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_sin_is_accurate() {
        let t = sine_table();
        for k in 0..1000 {
            let p = k as f32 / 997.0 - 0.3;
            let e = (fast_sin(t, p) - (std::f32::consts::TAU * p).sin()).abs();
            assert!(e < 2e-6, "{p}: {e}");
        }
    }

    #[test]
    fn decimator_passes_low_and_rejects_high() {
        let hb = Halfband::new();
        let gain = |f: f32| {
            // f in cycles per output sample; the 2× input runs at f/2 per sub-sample.
            // Amplitude from the RMS (a sampled peak under-reads a sine).
            let mut d = Decim2::default();
            let (mut e, mut m) = (0f64, 0);
            for n in 0..8000 {
                let a = (std::f32::consts::TAU * f * (n as f32)).sin();
                let b = (std::f32::consts::TAU * f * (n as f32 + 0.5)).sin();
                let y = d.push(a, b, &hb);
                if n > 100 {
                    e += (y as f64).powi(2);
                    m += 1;
                }
            }
            ((e / m as f64) * 2.0).sqrt() as f32
        };
        assert!((gain(0.05) - 1.0).abs() < 0.01, "{}", gain(0.05));
        assert!((gain(0.2) - 1.0).abs() < 0.02);
        // images of the band above Nyquist (0.6..1.0 of the output rate) are rejected
        assert!(gain(0.7) < 0.001, "{}", gain(0.7));
        assert!(gain(0.9) < 0.001, "{}", gain(0.9));
    }

    #[test]
    fn os2_is_transparent_at_low_frequencies() {
        let hb = Halfband::new();
        let mut o = Os2::default();
        let mut pk = 0f32;
        for n in 0..4000 {
            let x = (std::f32::consts::TAU * 0.01 * n as f32).sin();
            let y = o.process(x, &hb, |v| v);
            if n > 100 {
                pk = pk.max(y.abs());
            }
        }
        assert!((pk - 1.0).abs() < 0.01, "{pk}");
    }

    #[test]
    fn blep_residuals_vanish_away_from_the_jump() {
        assert_eq!(poly_blep(0.5, 0.01), 0.0);
        assert!((poly_blep(0.0, 0.01) + 1.0).abs() < 1e-6);
        assert_eq!(poly_blamp(0.5, 0.01), 0.0);
    }

    #[test]
    fn drift_stays_bounded() {
        let mut d = Drift::new(9);
        for _ in 0..100_000 {
            let v = d.advance(32, 48_000.0);
            assert!((-1.0..=1.0).contains(&v));
        }
    }
}
