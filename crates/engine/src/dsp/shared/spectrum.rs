//! Spectrum analysis shared by StinStudio's devices: windowed FFT frames, a decimator for long
//! bass FFTs, log-frequency band grouping to N bands and fractional-octave smoothing. Lens's
//! analyser runs on it; Carve's curve and Compass can reuse the same frames later, so every
//! spectrum in the studio reads alike.
//!
//! - [`Ring`]: a sample history a frame reads its last `n` samples from.
//! - [`FftBank`]: real FFTs of several sizes planned up front, each with a 4-term
//!   Blackman–Harris window (about −92 dB sidelobes, so a kick's leakage cannot hide a quiet
//!   sub). [`FftBank::power`] gives power per bin, scaled so a sine of amplitude `A` reads `A²`
//!   at its bin (0 dB for a full-scale sine).
//! - [`Decimator`]: an 8th-order Butterworth low-pass (four f64 biquads) and a down-sampler, so
//!   a short FFT at a low rate resolves bass like a long one at the full rate: at 48 kHz, ÷8 and
//!   2,048 points give the 2.9 Hz bins of a 16,384-point FFT for an eighth of the work. Aliases
//!   that would fold below 300 Hz sit 110 dB down.
//! - [`LogGrid`] and [`BandMap`]: N bands spaced evenly in log frequency, and where each band's
//!   FFT bins are. A band narrower than a bin reads the spectrum at its centre (interpolated),
//!   so a single sine does not show as a plateau across every band within one bin.
//! - [`octave_smooth`]: fractional-octave smoothing of a log-band spectrum in the power domain
//!   (prefix sums, so 1/24 octave and 1 octave cost the same).
//!
//! Everything allocates only in its constructor; the per-frame calls are audio-thread safe.

#![allow(clippy::needless_range_loop, clippy::should_implement_trait)] // DSP index loops over parallel arrays read clearer; `next()` is a sample tick, not an iterator

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};

/// Sample history: the newest `capacity` samples.
#[derive(Clone, Debug)]
pub struct Ring {
    buf: Vec<f32>,
    w: usize,
}

impl Ring {
    pub fn new(capacity: usize) -> Self {
        Ring { buf: vec![0.0; capacity.max(1)], w: 0 }
    }
    pub fn capacity(&self) -> usize {
        self.buf.len()
    }
    #[inline]
    pub fn push(&mut self, x: f32) {
        self.buf[self.w] = x;
        self.w += 1;
        if self.w == self.buf.len() {
            self.w = 0;
        }
    }
    /// The newest `out.len()` samples (≤ capacity), oldest first.
    pub fn last_into(&self, out: &mut [f32]) {
        let n = out.len().min(self.buf.len());
        let cap = self.buf.len();
        let start = (self.w + cap - n) % cap;
        let first = (cap - start).min(n);
        out[..first].copy_from_slice(&self.buf[start..start + first]);
        out[first..n].copy_from_slice(&self.buf[..n - first]);
    }
    pub fn clear(&mut self) {
        self.buf.fill(0.0);
        self.w = 0;
    }
}

/// 4-term Blackman–Harris window value `i` of `n` (periodic form, for FFT frames).
pub fn blackman_harris(i: usize, n: usize) -> f32 {
    let x = std::f64::consts::TAU * i as f64 / n as f64;
    (0.35875 - 0.48829 * x.cos() + 0.14128 * (2.0 * x).cos() - 0.01168 * (3.0 * x).cos()) as f32
}
/// The window's coherent gain (its mean): a sine's bin reads `A · n · BH_GAIN / 2`.
pub const BH_GAIN: f32 = 0.35875;

/// Real FFTs of a fixed set of power-of-two sizes, windowed, with every buffer allocated up
/// front.
pub struct FftBank {
    sizes: Vec<usize>,
    plans: Vec<Arc<dyn RealToComplex<f32>>>,
    windows: Vec<Vec<f32>>,
    input: Vec<f32>,
    out: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
}

impl FftBank {
    pub fn new(sizes: &[usize]) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let max = sizes.iter().copied().max().unwrap_or(2).max(2);
        let plans: Vec<Arc<dyn RealToComplex<f32>>> = sizes.iter().map(|&n| planner.plan_fft_forward(n)).collect();
        let scratch_len = plans.iter().map(|p| p.get_scratch_len()).max().unwrap_or(0);
        FftBank {
            sizes: sizes.to_vec(),
            windows: sizes.iter().map(|&n| (0..n).map(|i| blackman_harris(i, n)).collect()).collect(),
            plans,
            input: vec![0.0; max],
            out: vec![Complex::new(0.0, 0.0); max / 2 + 1],
            scratch: vec![Complex::new(0.0, 0.0); scratch_len],
        }
    }

    pub fn has(&self, n: usize) -> bool {
        self.sizes.contains(&n)
    }

    /// Power per bin (`n / 2 + 1` values into `out`) of the newest `n` samples of `src`, a sine
    /// of amplitude `A` reading `A²` at its bin. Non-finite samples count as 0. Returns false
    /// (and leaves `out`) when `n` is not one of the bank's sizes.
    pub fn power(&mut self, src: &Ring, n: usize, out: &mut [f32]) -> bool {
        let Some(k) = self.sizes.iter().position(|&s| s == n) else {
            return false;
        };
        let input = &mut self.input[..n];
        src.last_into(input);
        for (x, w) in input.iter_mut().zip(&self.windows[k]) {
            *x = if x.is_finite() { *x * w } else { 0.0 };
        }
        let spec = &mut self.out[..n / 2 + 1];
        if self.plans[k].process_with_scratch(input, spec, &mut self.scratch).is_err() {
            return false;
        }
        let norm = 2.0 / (n as f32 * BH_GAIN);
        let g = norm * norm;
        for (o, c) in out.iter_mut().zip(spec.iter()) {
            *o = c.norm_sqr() * g;
        }
        true
    }
}

/// f64 biquad low-pass with a free Q (the decimator's sections).
#[derive(Clone, Copy, Debug, Default)]
struct Lp64 {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Lp64 {
    fn new(f: f64, q: f64, sr: f64) -> Self {
        let w = std::f64::consts::TAU * f / sr;
        let (s, c) = w.sin_cos();
        let alpha = s / (2.0 * q);
        let a0 = 1.0 + alpha;
        Lp64 { b: [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0], a: [-2.0 * c / a0, (1.0 - alpha) / a0], z: [0.0; 2] }
    }
    #[inline(always)]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        if self.z[0].abs() < 1e-30 {
            self.z[0] = 0.0;
        }
        if self.z[1].abs() < 1e-30 {
            self.z[1] = 0.0;
        }
        y
    }
}

/// Q of the four sections of an 8th-order Butterworth low-pass.
const BW8_Q: [f64; 4] = [0.509_795_579_104_159, 0.601_344_886_935_045, 0.899_976_223_136_415, 2.562_915_447_741_505];

/// Low-pass and keep every `factor`-th sample.
#[derive(Clone, Copy, Debug)]
pub struct Decimator {
    lp: [Lp64; 4],
    factor: usize,
    phase: usize,
}

impl Decimator {
    /// Cut-off at 18 % of the output rate (well inside its Nyquist, so the bass bands are clean).
    pub fn new(factor: usize, sr: f32) -> Self {
        let factor = factor.max(1);
        let fc = 0.18 * sr as f64 / factor as f64;
        let mut lp = [Lp64::default(); 4];
        for (s, &q) in lp.iter_mut().zip(BW8_Q.iter()) {
            *s = Lp64::new(fc, q, sr as f64);
        }
        Decimator { lp, factor, phase: 0 }
    }
    pub fn factor(&self) -> usize {
        self.factor
    }
    /// Feeds one input sample; returns the output sample when one is due.
    #[inline]
    pub fn feed(&mut self, x: f32) -> Option<f32> {
        let mut y = if x.is_finite() { x as f64 } else { 0.0 };
        for s in &mut self.lp {
            y = s.run(y);
        }
        self.phase += 1;
        if self.phase >= self.factor {
            self.phase = 0;
            Some(y as f32)
        } else {
            None
        }
    }
    pub fn clear(&mut self) {
        for s in &mut self.lp {
            s.z = [0.0; 2];
        }
        self.phase = 0;
    }
}

/// `N` bands spaced evenly in log frequency from `lo` to `hi`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogGrid<const N: usize> {
    pub lo: f32,
    pub hi: f32,
}

impl<const N: usize> LogGrid<N> {
    pub fn new(lo: f32, hi: f32) -> Self {
        let lo = lo.max(1.0);
        LogGrid { lo, hi: hi.max(lo * 1.01) }
    }
    /// Lower edge of band `k` (k = N gives the top edge).
    pub fn edge(&self, k: usize) -> f32 {
        self.lo * (self.hi / self.lo).powf(k as f32 / N as f32)
    }
    pub fn centre(&self, k: usize) -> f32 {
        self.lo * (self.hi / self.lo).powf((k as f32 + 0.5) / N as f32)
    }
    /// Bands per octave.
    pub fn per_octave(&self) -> f32 {
        N as f32 / (self.hi / self.lo).log2()
    }
    /// The band holding `hz` (clamped).
    pub fn band_of(&self, hz: f32) -> usize {
        let x = (hz.max(self.lo) / self.lo).ln() / (self.hi / self.lo).ln() * N as f32;
        (x.max(0.0) as usize).min(N - 1)
    }
}

/// Where each band of a [`LogGrid`] reads one FFT's bins.
#[derive(Clone, Copy, Debug)]
pub struct BandMap<const N: usize> {
    /// first and last bin (inclusive); `lo > hi` marks a band narrower than a bin
    pub lo: [u32; N],
    pub hi: [u32; N],
    /// the band centre in bins (for narrow bands)
    pub centre: [f32; N],
    pub bin_hz: f32,
    pub bins: usize,
}

impl<const N: usize> Default for BandMap<N> {
    fn default() -> Self {
        BandMap { lo: [1; N], hi: [0; N], centre: [1.0; N], bin_hz: 1.0, bins: 2 }
    }
}

impl<const N: usize> BandMap<N> {
    /// Maps `grid` onto an FFT of `n` points at `sr`. No allocation.
    pub fn build(&mut self, grid: &LogGrid<N>, n: usize, sr: f32) {
        let bins = n / 2 + 1;
        let bin_hz = sr / n as f32;
        self.bin_hz = bin_hz;
        self.bins = bins;
        let last = (bins - 1) as f32;
        for k in 0..N {
            let (f0, f1) = (grid.edge(k), grid.edge(k + 1));
            let b0 = (f0 / bin_hz).ceil().clamp(1.0, last);
            let b1 = ((f1 / bin_hz).ceil() - 1.0).clamp(0.0, last);
            self.lo[k] = b0 as u32;
            self.hi[k] = b1 as u32;
            self.centre[k] = (grid.centre(k) / bin_hz).clamp(1.0, last - 1.0);
        }
    }

    #[inline]
    fn interp(&self, pow: &[f32], k: usize) -> f32 {
        let c = self.centre[k];
        let i = c.floor() as usize;
        let u = c - i as f32;
        let i = i.min(pow.len().saturating_sub(2));
        // interpolate magnitude, not power, so a peak between two bins reads its level
        let m = pow[i].sqrt() * (1.0 - u) + pow[i + 1].sqrt() * u;
        m * m
    }

    /// Per band, the largest bin power (narrow bands: interpolated at the centre). Bands from
    /// `from` to `to` (exclusive) only.
    pub fn peak(&self, pow: &[f32], out: &mut [f32; N], from: usize, to: usize) {
        for k in from..to.min(N) {
            let (lo, hi) = (self.lo[k] as usize, self.hi[k] as usize);
            out[k] = if hi < lo { self.interp(pow, k) } else { pow[lo..=hi.min(pow.len() - 1)].iter().fold(0.0f32, |m, &p| m.max(p)) };
        }
    }

    /// Per band, the summed bin power (energy in the band; narrow bands: the interpolated bin
    /// scaled by their width in bins).
    pub fn sum(&self, pow: &[f32], out: &mut [f32; N], from: usize, to: usize, grid: &LogGrid<N>) {
        for k in from..to.min(N) {
            let (lo, hi) = (self.lo[k] as usize, self.hi[k] as usize);
            out[k] = if hi < lo {
                self.interp(pow, k) * (grid.edge(k + 1) - grid.edge(k)) / self.bin_hz
            } else {
                pow[lo..=hi.min(pow.len() - 1)].iter().sum()
            };
        }
    }
}

/// Summed bin power between `f0` and `f1` Hz of an FFT with `bin_hz` bins.
pub fn band_power(pow: &[f32], bin_hz: f32, f0: f32, f1: f32) -> f32 {
    let b0 = ((f0 / bin_hz).ceil() as usize).max(1);
    let b1 = (((f1 / bin_hz).ceil() as usize).saturating_sub(1)).min(pow.len().saturating_sub(1));
    if b1 < b0 {
        return 0.0;
    }
    pow[b0..=b1].iter().sum()
}

/// Fractional-octave smoothing of a log-band power spectrum: each band becomes the mean power
/// of the bands within `half` bands of it. `prefix` needs `x.len() + 1` slots.
pub fn octave_smooth(x: &[f32], out: &mut [f32], prefix: &mut [f64], half: usize) {
    let n = x.len().min(out.len());
    if half == 0 {
        out[..n].copy_from_slice(&x[..n]);
        return;
    }
    prefix[0] = 0.0;
    for i in 0..n {
        prefix[i + 1] = prefix[i] + x[i] as f64;
    }
    for i in 0..n {
        let a = i.saturating_sub(half);
        let b = (i + half + 1).min(n);
        out[i] = ((prefix[b] - prefix[a]) / (b - a) as f64) as f32;
    }
}

/// Bands each side of a band for `fraction`-octave smoothing on a grid of `per_octave` bands.
pub fn smoothing_half_width(fraction: f32, per_octave: f32) -> usize {
    if fraction <= 0.0 {
        0
    } else {
        ((fraction * per_octave) * 0.5).round() as usize
    }
}

/// Display tilt of `slope_db` per octave pivoting at 1 kHz, at `hz` (dB).
#[inline]
pub fn slope_db(hz: f32, slope_db: f32) -> f32 {
    slope_db * (hz.max(1.0) / 1000.0).log2()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(r: &mut Ring, sr: f32, hz: f32, amp: f32, n: usize) {
        for i in 0..n {
            r.push(amp * (std::f32::consts::TAU * hz * i as f32 / sr).sin());
        }
    }

    #[test]
    fn a_sine_reads_its_level() {
        let sr = 48_000.0;
        let mut r = Ring::new(8192);
        fill(&mut r, sr, 1000.0, 0.5, 8192);
        let mut bank = FftBank::new(&[4096]);
        let mut pow = vec![0.0; 2049];
        assert!(bank.power(&r, 4096, &mut pow));
        let peak = pow.iter().fold(0.0f32, |m, &p| m.max(p));
        let db = 10.0 * peak.log10();
        // −6.02 dB, within the window's scalloping (0.83 dB)
        assert!((db + 6.02).abs() < 0.9, "{db}");
        assert!(!bank.power(&r, 1024, &mut pow));
    }

    #[test]
    fn sidelobes_stay_90_db_down() {
        let sr = 48_000.0;
        let mut r = Ring::new(4096);
        fill(&mut r, sr, 1000.0 + 5.86, 1.0, 4096);
        let mut bank = FftBank::new(&[4096]);
        let mut pow = vec![0.0; 2049];
        bank.power(&r, 4096, &mut pow);
        let bin = sr / 4096.0;
        let far = band_power(&pow, bin, 3000.0, 20_000.0) / (20_000.0 - 3000.0) * bin;
        assert!(10.0 * far.log10() < -90.0, "{}", 10.0 * far.log10());
    }

    #[test]
    fn decimated_fft_tells_41_from_49_hz() {
        let sr = 48_000.0;
        let mut d = Decimator::new(8, sr);
        let mut r = Ring::new(2048);
        for i in 0..(2048 * 8 + 4000) {
            let x = 0.5 * (std::f32::consts::TAU * 41.2 * i as f32 / sr).sin();
            if let Some(y) = d.feed(x) {
                r.push(y);
            }
        }
        let mut bank = FftBank::new(&[2048]);
        let mut pow = vec![0.0; 1025];
        bank.power(&r, 2048, &mut pow);
        let grid = LogGrid::<512>::new(20.0, 20_000.0);
        let mut map = BandMap::<512>::default();
        map.build(&grid, 2048, sr / 8.0);
        let mut out = [0.0; 512];
        map.peak(&pow, &mut out, 0, grid.band_of(300.0));
        let (on, off) = (grid.band_of(41.2), grid.band_of(49.0));
        let (a, b) = (10.0 * out[on].log10(), 10.0 * out[off].log10());
        assert!(a - b > 20.0, "{a} vs {b}");
        assert!((a + 6.02).abs() < 1.0, "{a}");
    }

    #[test]
    fn smoothing_keeps_a_flat_spectrum_flat() {
        let x = [2.0f32; 64];
        let mut out = [0.0; 64];
        let mut pre = [0.0f64; 65];
        octave_smooth(&x, &mut out, &mut pre, 5);
        assert!(out.iter().all(|&v| (v - 2.0).abs() < 1e-6));
    }
}
