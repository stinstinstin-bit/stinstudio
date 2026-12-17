//! Oversampling for nonlinear sound code: a matched up/down pair per channel at 1×, 2×, 4×, 8×
//! or 16×, built from cascaded polyphase IIR half-band stages (the elliptic design the
//! Saturator uses, `dsp::saturator`: two all-pass chains per stage, minimum latency, > 100 dB
//! image rejection at the first stage).
//!
//! The first stage (base rate ↔ 2×) carries the steep 12-coefficient half-band; every stage
//! above it reuses the short 4-coefficient one, since there the audio band sits far below the
//! transition. Work is per sample, so the result never depends on the host's block size.
//!
//! ```text
//! x ─ Upsampler ─▶ [x₀ … x_{F−1}] at F × the rate ─ nonlinear work ─ Downsampler ─▶ y
//! ```
//!
//! Latency: the up and down chains together delay the audio by [`latency`] base-rate samples
//! (group delay near DC: about 3.5 samples at 2×, 4 at 4×, a little more at 8× and 16×). A
//! dry path that must line up with the processed one goes through an identical up/down pair
//! (or the same up chain and a second down chain), never through a plain delay: the half-band
//! phase is not linear near the top of the band.
//!
//! Real time: no allocation anywhere; the state is a few dozen floats per channel.

#![allow(clippy::needless_range_loop, clippy::should_implement_trait)] // DSP index loops over parallel arrays read clearer; `next()` is a sample tick, not an iterator

use crate::dsp::saturator::{coefs, hb_delay, Hb, HbCoefs};

/// The highest factor.
pub const MAX_FACTOR: usize = 16;
/// The factors a [`Factor`] row offers, in order.
pub const FACTORS: [usize; 5] = [1, 2, 4, 8, 16];
const MAX_STAGES: usize = 4;

/// One block of high-rate samples (the first `factor` are used).
pub type Frame = [f32; MAX_FACTOR];

/// Stages for `factor` (1 → 0, 2 → 1, 4 → 2, 8 → 3, 16 → 4). Other values round down to a
/// power of two and clamp to 1..=16.
pub fn stages(factor: usize) -> usize {
    let f = factor.clamp(1, MAX_FACTOR);
    (usize::BITS - 1 - f.leading_zeros()) as usize
}

/// The factor actually used for a requested one (a power of two in 1..=16).
pub fn normalize(factor: usize) -> usize {
    1 << stages(factor)
}

fn stage_coefs(s: usize) -> &'static HbCoefs {
    let (c1, c2) = coefs();
    if s == 0 {
        c1
    } else {
        c2
    }
}

/// Group delay of an up + down pair near DC, in base-rate samples (fractional).
pub fn latency(factor: usize) -> f64 {
    (0..stages(factor)).map(|s| 2.0 * hb_delay(stage_coefs(s)) / (1u32 << (s + 1)) as f64).sum()
}

/// [`latency`] rounded to whole base-rate samples (what a plugin reports).
pub fn latency_samples(factor: usize) -> usize {
    latency(factor).round() as usize
}

/// Base rate → `factor` × base rate, one channel.
#[derive(Clone, Copy, Default)]
pub struct Upsampler {
    stages: usize,
    hb: [Hb; MAX_STAGES],
}

impl Upsampler {
    pub fn new(factor: usize) -> Self {
        let mut u = Upsampler::default();
        u.set_factor(factor);
        u
    }

    /// Changes the factor and clears the state (a host ducks around this: the filters restart).
    pub fn set_factor(&mut self, factor: usize) {
        self.stages = stages(factor);
        self.reset();
    }

    pub fn factor(&self) -> usize {
        1 << self.stages
    }

    pub fn reset(&mut self) {
        self.hb = [Hb::default(); MAX_STAGES];
    }

    /// One base-rate sample in; `out[..factor]` the high-rate samples, oldest first.
    #[inline]
    pub fn process(&mut self, x: f32, out: &mut Frame) {
        out[0] = x;
        let mut len = 1;
        let mut tmp = [0.0f32; MAX_FACTOR];
        for s in 0..self.stages {
            let c = stage_coefs(s);
            for i in 0..len {
                let (a, b) = self.hb[s].up(c, out[i]);
                tmp[2 * i] = a;
                tmp[2 * i + 1] = b;
            }
            len *= 2;
            out[..len].copy_from_slice(&tmp[..len]);
        }
    }
}

/// `factor` × base rate → base rate, one channel.
#[derive(Clone, Copy, Default)]
pub struct Downsampler {
    stages: usize,
    hb: [Hb; MAX_STAGES],
}

impl Downsampler {
    pub fn new(factor: usize) -> Self {
        let mut d = Downsampler::default();
        d.set_factor(factor);
        d
    }

    pub fn set_factor(&mut self, factor: usize) {
        self.stages = stages(factor);
        self.reset();
    }

    pub fn factor(&self) -> usize {
        1 << self.stages
    }

    pub fn reset(&mut self) {
        self.hb = [Hb::default(); MAX_STAGES];
    }

    /// `x[..factor]` high-rate samples (oldest first) in, one base-rate sample out.
    #[inline]
    pub fn process(&mut self, x: &Frame) -> f32 {
        let mut buf = *x;
        let mut len = 1usize << self.stages;
        for s in (0..self.stages).rev() {
            let c = stage_coefs(s);
            for i in 0..len / 2 {
                buf[i] = self.hb[s].down(c, buf[2 * i], buf[2 * i + 1]);
            }
            len /= 2;
        }
        buf[0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(factor: usize, x: &[f32]) -> Vec<f32> {
        let mut u = Upsampler::new(factor);
        let mut d = Downsampler::new(factor);
        let mut f = [0.0; MAX_FACTOR];
        x.iter()
            .map(|&v| {
                u.process(v, &mut f);
                d.process(&f)
            })
            .collect()
    }

    #[test]
    fn factors_and_stages() {
        assert_eq!(FACTORS.map(stages), [0, 1, 2, 3, 4]);
        assert_eq!(normalize(3), 2);
        assert_eq!(normalize(100), 16);
        assert_eq!(latency_samples(1), 0);
        for w in FACTORS.windows(2) {
            assert!(latency(w[1]) > latency(w[0]));
        }
    }

    #[test]
    fn round_trip_is_flat_and_on_time() {
        let sr = 48_000.0;
        for &f in &FACTORS {
            // a step response settles to 1 (unity DC gain)
            let y = run(f, &vec![1.0; 2000]);
            assert!((y[1999] - 1.0).abs() < 1e-4, "{f}× DC {}", y[1999]);
            // a 1 kHz sine passes at unity, delayed by the reported latency
            let n = 9600;
            let x: Vec<f32> = (0..n).map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / sr).sin()).collect();
            let y = run(f, &x);
            let lat = latency(f);
            let mut err = 0f32;
            let mut e_in = 0f32;
            let mut e_out = 0f32;
            for i in 4000..n {
                let t = (i as f64 - lat) / sr as f64;
                let want = (std::f64::consts::TAU * 1000.0 * t).sin() as f32;
                err = err.max((y[i] - want).abs());
                e_in += x[i] * x[i];
                e_out += y[i] * y[i];
            }
            assert!((10.0 * (e_out / e_in).log10()).abs() < 0.01, "{f}× gain");
            assert!(err < 0.01, "{f}× phase error {err}");
        }
    }

    #[test]
    fn images_are_rejected() {
        // a base-rate sine just below Nyquist must not show up mirrored after the round trip
        let sr = 48_000.0;
        let hz = 18_000.0;
        let n = 16_384;
        let x: Vec<f32> = (0..n).map(|i| 0.5 * (std::f32::consts::TAU * hz * i as f32 / sr).sin()).collect();
        for &f in &FACTORS[1..] {
            let mut u = Upsampler::new(f);
            let mut fr = [0.0; MAX_FACTOR];
            // energy of the high-rate signal above the base band = images
            let hsr = sr as f64 * f as f64;
            let (mut re, mut im) = (0f64, 0f64);
            let img = sr as f64 - hz as f64; // first image
            let mut k = 0usize;
            for &v in &x {
                u.process(v, &mut fr);
                for s in fr.iter().take(f) {
                    let ph = std::f64::consts::TAU * img * k as f64 / hsr;
                    if k > 4000 {
                        re += *s as f64 * ph.cos();
                        im += *s as f64 * ph.sin();
                    }
                    k += 1;
                }
            }
            let amp = 2.0 * (re * re + im * im).sqrt() / (k - 4001) as f64;
            assert!(amp < 0.5 * 1e-4, "{f}×: image at {} dB", 20.0 * (amp / 0.5).log10());
        }
    }
}
