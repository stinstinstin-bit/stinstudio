//! A linear-phase band split by FFT (overlap-save, `realfft`): complementary windowed-sinc
//! band filters whose sum is a pure delay, so bands sum to the input exactly, delayed by
//! [`LinSplit::latency`].
//!
//! Block `B` and filter length `B + 1` grow with the rate (2048 at 48 kHz, 8192 at 192 kHz),
//! keeping the same frequency resolution; latency is `B + B/2` samples (64 ms). Everything is
//! allocated in [`LinSplit::prepare`]; redesigning the filters (`set`) and running them do not
//! allocate.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use crate::dsp::shared::bands::MAX_BANDS;

pub struct LinSplit {
    b: usize,
    len: usize,
    fwd: Option<Arc<dyn RealToComplex<f32>>>,
    inv: Option<Arc<dyn ComplexToReal<f32>>>,
    /// Band spectra, `MAX_BANDS × (b + 1)`.
    spec: Vec<Complex<f32>>,
    /// Two channels of input history (`2b` each).
    hist: [Vec<f32>; 2],
    /// Band outputs of the last block, `[ch][band × b]`.
    out: [Vec<f32>; 2],
    pos: usize,
    tmp: Vec<f32>,
    fft_in: Vec<f32>,
    spec_in: Vec<Complex<f32>>,
    spec_b: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    taps: Vec<f32>,
    lp: Vec<f32>,
    n: usize,
    freqs: [f64; MAX_BANDS - 1],
    sr: f32,
}

impl Default for LinSplit {
    fn default() -> Self {
        LinSplit {
            b: 0,
            len: 0,
            fwd: None,
            inv: None,
            spec: Vec::new(),
            hist: [Vec::new(), Vec::new()],
            out: [Vec::new(), Vec::new()],
            pos: 0,
            tmp: Vec::new(),
            fft_in: Vec::new(),
            spec_in: Vec::new(),
            spec_b: Vec::new(),
            scratch: Vec::new(),
            taps: Vec::new(),
            lp: Vec::new(),
            n: 0,
            freqs: [0.0; MAX_BANDS - 1],
            sr: 48_000.0,
        }
    }
}

/// Block size at `sr`.
pub fn block(sr: f32) -> usize {
    let scale = (sr / 50_000.0).ceil().max(1.0) as usize;
    2048 * scale.next_power_of_two()
}

/// Latency at `sr`, samples.
pub fn latency(sr: f32) -> usize {
    let b = block(sr);
    b + b / 2
}

impl LinSplit {
    /// Allocates for `sr` (off the audio thread).
    pub fn prepare(&mut self, sr: f32) {
        let b = block(sr);
        let m = 2 * b;
        let mut planner = RealFftPlanner::<f32>::new();
        let fwd = planner.plan_fft_forward(m);
        let inv = planner.plan_fft_inverse(m);
        let sl = fwd.get_scratch_len().max(inv.get_scratch_len());
        self.b = b;
        self.len = b + 1;
        self.spec = vec![Complex::default(); MAX_BANDS * (b + 1)];
        self.hist = [vec![0.0; m], vec![0.0; m]];
        self.out = [vec![0.0; MAX_BANDS * b], vec![0.0; MAX_BANDS * b]];
        self.tmp = vec![0.0; m];
        self.fft_in = vec![0.0; m];
        self.spec_in = vec![Complex::default(); b + 1];
        self.spec_b = vec![Complex::default(); b + 1];
        self.scratch = vec![Complex::default(); sl];
        self.taps = vec![0.0; m];
        self.lp = vec![0.0; self.len * (MAX_BANDS - 1)];
        self.fwd = Some(fwd);
        self.inv = Some(inv);
        self.sr = sr;
        self.n = 0;
        self.pos = 0;
    }

    pub fn reset(&mut self) {
        for h in self.hist.iter_mut().chain(self.out.iter_mut()) {
            h.iter_mut().for_each(|x| *x = 0.0);
        }
        self.pos = 0;
    }

    /// Redesigns for `bands` and `freqs` (no-op when unchanged). Not on every sample: one FFT
    /// per band.
    pub fn set(&mut self, bands: usize, freqs: &[f64; MAX_BANDS - 1]) {
        if self.fwd.is_none() || (bands == self.n && *freqs == self.freqs) {
            return;
        }
        self.n = bands;
        self.freqs = *freqs;
        let (b, len, m) = (self.b, self.len, 2 * self.b);
        let mid = (len - 1) as f64 / 2.0;
        // low-pass prototypes, Blackman-Harris windowed sinc, unity at DC
        for k in 0..bands.saturating_sub(1) {
            let fc = freqs[k] / self.sr as f64;
            let lp = &mut self.lp[k * len..(k + 1) * len];
            let mut sum = 0.0f64;
            for (i, t) in lp.iter_mut().enumerate() {
                let x = i as f64 - mid;
                let s = if x == 0.0 { 2.0 * fc } else { (std::f64::consts::TAU * fc * x).sin() / (std::f64::consts::PI * x) };
                let p = std::f64::consts::TAU * i as f64 / (len - 1) as f64;
                let w = 0.35875 - 0.48829 * p.cos() + 0.14128 * (2.0 * p).cos() - 0.01168 * (3.0 * p).cos();
                let v = s * w;
                sum += v;
                *t = v as f32;
            }
            let g = (1.0 / sum) as f32;
            lp.iter_mut().for_each(|t| *t *= g);
        }
        let Some(fwd) = self.fwd.clone() else { return };
        for band in 0..bands {
            for (i, t) in self.taps.iter_mut().enumerate() {
                *t = 0.0;
                if i < len {
                    let hi = if band < bands - 1 {
                        self.lp[band * len + i]
                    } else if i == len / 2 {
                        1.0
                    } else {
                        0.0
                    };
                    let lo = if band == 0 { 0.0 } else { self.lp[(band - 1) * len + i] };
                    *t = hi - lo;
                }
            }
            let _ = fwd.process_with_scratch(&mut self.taps, &mut self.spec_b, &mut self.scratch);
            let norm = 1.0 / m as f32;
            for (d, s) in self.spec[band * (b + 1)..(band + 1) * (b + 1)].iter_mut().zip(&self.spec_b) {
                *d = *s * norm;
            }
        }
    }

    /// Pushes one stereo sample; returns the band samples (`out[ch][band]`) that leave now.
    #[inline]
    pub fn tick(&mut self, l: f32, r: f32, out: &mut [[f32; MAX_BANDS]; 2]) {
        let b = self.b;
        if b == 0 {
            out[0][0] = l;
            out[1][0] = r;
            return;
        }
        let p = self.pos;
        self.hist[0][b + p] = l;
        self.hist[1][b + p] = r;
        for ch in 0..2 {
            for band in 0..self.n.max(1) {
                out[ch][band] = self.out[ch][band * b + p];
            }
        }
        self.pos += 1;
        if self.pos == b {
            self.pos = 0;
            self.run_block();
        }
    }

    fn run_block(&mut self) {
        let (Some(fwd), Some(inv)) = (self.fwd.clone(), self.inv.clone()) else { return };
        let b = self.b;
        let n = self.n.max(1);
        for ch in 0..2 {
            self.fft_in.copy_from_slice(&self.hist[ch]);
            let _ = fwd.process_with_scratch(&mut self.fft_in, &mut self.spec_in, &mut self.scratch);
            for band in 0..n {
                let s = &self.spec[band * (b + 1)..(band + 1) * (b + 1)];
                for ((d, x), h) in self.spec_b.iter_mut().zip(&self.spec_in).zip(s) {
                    *d = *x * *h;
                }
                // the DC and Nyquist bins of a real signal's spectrum are real
                self.spec_b[0].im = 0.0;
                self.spec_b[b].im = 0.0;
                let _ = inv.process_with_scratch(&mut self.spec_b, &mut self.tmp, &mut self.scratch);
                self.out[ch][band * b..(band + 1) * b].copy_from_slice(&self.tmp[b..]);
            }
            // slide the history
            self.hist[ch].copy_within(b.., 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_sum_to_a_delay() {
        let sr = 48_000.0;
        let mut s = LinSplit::default();
        s.prepare(sr);
        s.set(4, &[120.0, 1000.0, 6000.0, 0.0, 0.0]);
        let lat = latency(sr);
        let n = lat + 3000;
        let x: Vec<f32> = (0..n).map(|i| ((i as f32 * 0.37).sin() + (i as f32 * 0.011).sin()) * 0.5).collect();
        let mut o = [[0.0; MAX_BANDS]; 2];
        let mut err = 0.0f32;
        let mut low = 0.0f32;
        for i in 0..n {
            s.tick(x[i], -x[i], &mut o);
            if i >= lat {
                let sum: f32 = o[0][..4].iter().sum();
                err = err.max((sum - x[i - lat]).abs());
                low = low.max(o[0][0].abs());
            }
        }
        assert!(err < 1e-4, "sum error {err}");
        assert!(low > 0.1, "the low band carries the slow sine");
    }
}
