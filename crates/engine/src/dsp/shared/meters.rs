//! Meter helpers shared by every device that shows a level, a peak or a stereo reading, so the
//! numbers never disagree between devices: per-channel true peak, per-band stereo statistics,
//! and the mono-loss formula.
//!
//! - [`TruePeak`]: one channel's inter-sample peak, from the same 4× interpolator the engine's
//!   loudness meter uses (`dsp::loudness`, BS.1770 Annex 2 structure). The kernel is built by
//!   that module and only borrowed here, so both meters read the same peak.
//! - [`BandStereo`]: L and R split into four bands by Linkwitz-Riley crossovers
//!   (`dsp::xover`), with the engine's [`StereoStats`] (correlation, balance, side/mid) per band
//!   and over the whole signal. Phase between bands does not matter for a reading that compares
//!   L with R inside one band, so the bands need no all-pass alignment.
//! - [`mono_loss_db`]: how much a signal loses when summed to mono, from its side/mid ratio.
//!
//! Allocation-free after construction; safe on the audio thread.

#![allow(clippy::needless_range_loop, clippy::should_implement_trait)] // DSP index loops over parallel arrays read clearer; `next()` is a sample tick, not an iterator

use super::super::loudness::{tp_kernel, OS, TP_TAPS};
use super::super::stereo::StereoStats;
use super::super::xover::Lr4;

/// The 4× true-peak interpolator's taps, built once off the audio thread and shared by value.
pub type TpKernel = [[f32; TP_TAPS]; OS];

/// The interpolator kernel (allocates while building: call off the audio thread).
pub fn true_peak_kernel() -> TpKernel {
    tp_kernel()
}

/// One channel's true peak (linear): the largest absolute value of the 4× up-sampled signal.
#[derive(Clone, Copy, Debug)]
pub struct TruePeak {
    k: TpKernel,
    /// the last `TP_TAPS` samples, written twice so a window is one contiguous slice
    hist: [f32; 2 * TP_TAPS],
    pos: usize,
}

impl TruePeak {
    pub fn new(k: TpKernel) -> Self {
        TruePeak { k, hist: [0.0; 2 * TP_TAPS], pos: 0 }
    }

    /// Feeds one sample; returns the largest interpolated magnitude between the previous sample
    /// and this one (the four phases).
    #[inline]
    pub fn feed(&mut self, x: f32) -> f32 {
        self.pos = (self.pos + 1) % TP_TAPS;
        self.hist[self.pos] = x;
        self.hist[self.pos + TP_TAPS] = x;
        let w = &self.hist[self.pos + 1..=self.pos + TP_TAPS];
        let mut m = 0f32;
        for ph in &self.k {
            let mut y = 0.0;
            for (k, &c) in ph.iter().enumerate() {
                y += c * w[TP_TAPS - 1 - k];
            }
            m = m.max(y.abs());
        }
        m
    }

    pub fn clear(&mut self) {
        self.hist = [0.0; 2 * TP_TAPS];
        self.pos = 0;
    }
}

/// Mono loss (dB, ≥ 0) of a signal whose side/mid energy ratio is `side_to_mid_db`: the level
/// of (L + R) / 2 against the mean level of L and R. Mono reads 0, uncorrelated L and R read
/// 3 dB, out of phase reads the most (side/mid is clamped at +30 dB by [`StereoStats`]).
pub fn mono_loss_db(side_to_mid_db: f32) -> f32 {
    // (ll + rr) / 2 = M² + S², so the loss is 1 + S²/M²
    10.0 * (1.0 + 10f32.powf(side_to_mid_db / 10.0)).log10()
}

/// Band edges of [`BandStereo`] (Hz): below 60, 60–120, 120–250 and above 250.
pub const BAND_EDGES: [f32; 3] = [60.0, 120.0, 250.0];
pub const STEREO_BANDS: usize = 4;

/// Stereo statistics over the whole signal and per band, plus the band below a movable
/// frequency (the low-end mono check).
#[derive(Clone, Copy, Default)]
pub struct BandStereo {
    split: [[Lr4; 3]; 2],
    low: [Lr4; 2],
    low_hz: f32,
    sr: f32,
    pub all: StereoStats,
    pub bands: [StereoStats; STEREO_BANDS],
    /// below `low_hz`
    pub below: StereoStats,
}

impl BandStereo {
    pub fn new(sr: f32, low_hz: f32) -> Self {
        let mut b = BandStereo { sr, ..Default::default() };
        for ch in &mut b.split {
            for (x, &f) in ch.iter_mut().zip(BAND_EDGES.iter()) {
                x.set(f as f64, sr as f64);
            }
        }
        b.set_low_hz(low_hz);
        b
    }

    /// Moves the low-end split (keeps the filter state; call when the value changes).
    pub fn set_low_hz(&mut self, hz: f32) {
        if hz != self.low_hz {
            self.low_hz = hz;
            for x in &mut self.low {
                x.set(hz as f64, self.sr as f64);
            }
        }
    }

    /// Feeds one stereo sample; `k_all` and `k_band` are the one-pole coefficients of the
    /// overall and per-band statistics.
    #[inline]
    pub fn feed(&mut self, l: f32, r: f32, k_all: f32, k_band: f32) {
        self.all.feed(l, r, k_all);
        let mut x = [l as f64, r as f64];
        let mut bands = [[0f64; STEREO_BANDS]; 2];
        let mut below = [0f64; 2];
        for c in 0..2 {
            for (j, s) in self.split[c].iter_mut().enumerate() {
                let (lo, hi) = s.split(x[c]);
                bands[c][j] = lo;
                x[c] = hi;
            }
            bands[c][STEREO_BANDS - 1] = x[c];
            below[c] = self.low[c].split(if c == 0 { l as f64 } else { r as f64 }).0;
        }
        for (j, st) in self.bands.iter_mut().enumerate() {
            st.feed(bands[0][j] as f32, bands[1][j] as f32, k_band);
        }
        self.below.feed(below[0] as f32, below[1] as f32, k_band);
    }

    pub fn clear(&mut self) {
        for x in self.split.iter_mut().flatten().chain(self.low.iter_mut()) {
            x.clear();
        }
        self.all.clear();
        self.below.clear();
        for b in &mut self.bands {
            b.clear();
        }
    }
}

/// A one-pole coefficient for a time constant of `secs` at `sr`.
#[inline]
pub fn ema_coef(secs: f32, sr: f32) -> f32 {
    1.0 - (-1.0 / (secs.max(1e-4) * sr.max(1.0))).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn true_peak_matches_the_loudness_meter_on_an_fs4_sine() {
        let mut tp = TruePeak::new(true_peak_kernel());
        let mut m = 0f32;
        for i in 0..4800 {
            let v = (std::f32::consts::FRAC_PI_2 * i as f32 + std::f32::consts::FRAC_PI_4).sin();
            m = m.max(tp.feed(v));
        }
        let db = 20.0 * m.log10();
        assert!(db > -0.4 && db < 0.2, "{db}");
    }

    #[test]
    fn mono_loss_reads_0_3_and_large() {
        assert!(mono_loss_db(-60.0) < 0.001);
        assert!((mono_loss_db(0.0) - 3.0103).abs() < 0.001);
        assert!(mono_loss_db(30.0) > 29.9);
    }

    #[test]
    fn band_stereo_finds_an_inverted_low_band_only() {
        let sr = 48_000.0;
        let mut b = BandStereo::new(sr, 120.0);
        let k = ema_coef(0.3, sr);
        for i in 0..(sr as usize) {
            let t = i as f32 / sr;
            let lo = (std::f32::consts::TAU * 40.0 * t).sin() * 0.5;
            let hi = (std::f32::consts::TAU * 2000.0 * t).sin() * 0.5;
            b.feed(lo + hi, -lo + hi, k, k);
        }
        assert!(b.bands[0].correlation() < -0.9, "{}", b.bands[0].correlation());
        assert!(b.bands[3].correlation() > 0.9, "{}", b.bands[3].correlation());
        assert!(b.below.correlation() < -0.9);
    }
}
