//! De-ess: finds "s" sounds and turns them down, on the whole signal or only above the
//! frequency.
//!
//! The detector listens above the frequency (a high-pass on the detector source, own signal or
//! key). **Any** reduces whatever is loud there. **Voice** also asks how much of the signal's
//! energy sits up there, the engine De-esser's idea: a sibilant is mostly high-band energy, a
//! bright sung vowel is not, so a bright voice or a cymbal under it is left alone while the
//! "s" is caught. **Highs** splits the audio with a linear-phase FIR (Kaiser-windowed sinc,
//! 1 kHz transition, about −90 dB ripple): low = the FIR low-pass, high = the input delayed by
//! the FIR's centre minus low, so with no reduction it sums back to the delayed input exactly
//! and what lies below the frequency is never touched (the FIR's centre is reported as
//! latency). **Whole** turns down everything while the "s" lasts. Listen plays the high band (S only) or what is taken out
//! (Removed). The look-ahead delay is the caller's (shared with the other modes).

use crate::dsp::shared::bands::{Bq, Ft};
use crate::dsp::shared::detector::{coef, from_db, to_db, DynSmoother, Release};

#[derive(Clone, Copy, Debug, Default)]
pub struct DeEssSet {
    pub thr: f32,
    pub range: f32,
    pub freq: f32,
    pub voice: bool,
    pub highs: bool,
    /// 0 off, 1 S only, 2 removed.
    pub listen: usize,
    pub link: f32,
}

#[derive(Clone, Default)]
pub struct DeEss {
    det_hp: [Bq; 2],
    split_lp: [Bq; 2],
    win: Vec<f32>,
    fir: Vec<f32>,
    hist: [Vec<f32>; 2],
    pos: usize,
    fir_freq: f32,
    hi: [f32; 2],
    full: [f32; 2],
    sm: [DynSmoother; 2],
    k_att: f32,
    k_rel: f32,
    freq: f32,
    sr: f32,
    /// Reduction applied last sample, dB (≤ 0).
    pub gain: f32,
}

impl DeEss {
    /// Taps of the split FIR at `sr` (odd; the centre is the latency).
    pub fn taps(sr: f32) -> usize {
        ((sr * 0.0057) as usize) | 1
    }

    /// The FIR's latency at `sr`, samples.
    pub fn fir_latency(sr: f32) -> usize {
        (Self::taps(sr) - 1) / 2
    }

    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        let l = Self::taps(sr);
        let m = (l - 1) as f64 / 2.0;
        let beta = 8.6f64;
        let i0 = |x: f64| {
            let (mut sum, mut term) = (1.0f64, 1.0f64);
            for k in 1..40 {
                term *= (x / 2.0) * (x / 2.0) / (k * k) as f64;
                sum += term;
            }
            sum
        };
        self.win = (0..l).map(|n| (i0(beta * (1.0 - ((n as f64 - m) / m).powi(2)).max(0.0).sqrt()) / i0(beta)) as f32).collect();
        self.fir = vec![0.0; l];
        self.hist = [vec![0.0; 2 * l], vec![0.0; 2 * l]];
        self.pos = 0;
        self.fir_freq = 0.0;
        self.k_att = coef(0.3, sr);
        self.k_rel = coef(20.0, sr);
        for s in &mut self.sm {
            s.set(0.5, 60.0, Release::Plain, sr);
        }
        self.freq = 0.0;
    }

    pub fn reset(&mut self) {
        for b in self.det_hp.iter_mut().chain(self.split_lp.iter_mut()) {
            b.reset();
        }
        self.hi = [0.0; 2];
        self.full = [0.0; 2];
        for h in &mut self.hist {
            h.iter_mut().for_each(|x| *x = 0.0);
        }
        self.pos = 0;
        for s in &mut self.sm {
            s.reset();
        }
        self.gain = 0.0;
    }

    fn design(&mut self, freq: f32) {
        let l = self.fir.len();
        if l == 0 {
            return;
        }
        let m = (l - 1) as f64 / 2.0;
        let fc = (freq.clamp(1000.0, 0.45 * self.sr) as f64 - 500.0) / self.sr as f64;
        let mut sum = 0.0f64;
        for n in 0..l {
            let t = n as f64 - m;
            let s = if t == 0.0 { 2.0 * fc } else { (std::f64::consts::TAU * fc * t).sin() / (std::f64::consts::PI * t) };
            let h = s * self.win[n] as f64;
            self.fir[n] = h as f32;
            sum += h;
        }
        for h in &mut self.fir {
            *h = (*h as f64 / sum) as f32;
        }
        self.fir_freq = freq;
    }

    /// Per control block.
    pub fn control(&mut self, s: &DeEssSet) {
        if s.highs && (s.freq / self.fir_freq.max(1.0) - 1.0).abs() > 0.002 {
            self.design(s.freq);
        }
        if s.freq != self.freq {
            self.freq = s.freq;
            let f = s.freq.clamp(1000.0, 0.45 * self.sr) as f64;
            for b in &mut self.det_hp {
                b.set(Ft::Highpass, f, 0.707, 0.0, self.sr as f64);
            }
            for b in &mut self.split_lp {
                b.set(Ft::Lowpass, f, 0.707, 0.0, self.sr as f64);
            }
        }
    }

    /// One sample: `det` the detector source, `x` the (delayed) audio. Returns the output.
    #[inline]
    pub fn tick(&mut self, s: &DeEssSet, det: [f32; 2], x: [f32; 2]) -> [f32; 2] {
        let mut lv = [0.0f32; 2];
        let mut share = [0.0f32; 2];
        for c in 0..2 {
            // amplitude envelopes (fast to let go: an "s" must not duck the vowel after it)
            let h = (self.det_hp[c].tick(det[c] as f64) as f32).abs();
            let k = if h > self.hi[c] { self.k_att } else { self.k_rel };
            self.hi[c] = crate::dsp::flush(self.hi[c] + (h - self.hi[c]) * k);
            let a = det[c].abs();
            let k = if a > self.full[c] { self.k_att } else { self.k_rel };
            self.full[c] = crate::dsp::flush(self.full[c] + (a - self.full[c]) * k);
            lv[c] = to_db(self.hi[c].max(1e-10));
            let r = self.hi[c] / (self.full[c] + 1e-9);
            share[c] = r * r;
        }
        let m = lv[0].max(lv[1]);
        let ms = share[0].max(share[1]);
        let mut out = [0.0f32; 2];
        let mut gmin = 0.0f32;
        for c in 0..2 {
            let l = lv[c] + (m - lv[c]) * s.link;
            let sh = share[c] + (ms - share[c]) * s.link;
            let w = if s.voice { ((sh - 0.2) / 0.3).clamp(0.0, 1.0) } else { 1.0 };
            let over = (l - s.thr).max(0.0);
            let target = -(over * 0.75 * w).min(s.range.max(0.0));
            let g = self.sm[c].tick(target, 0.0);
            gmin = gmin.min(g);
            let gl = from_db(g);
            let xin = x[c];
            let (low, high) = if s.highs && !self.fir.is_empty() {
                let l = self.fir.len();
                let h = &mut self.hist[c];
                h[self.pos] = xin;
                h[self.pos + l] = xin;
                // h[pos .. pos + l]: newest .. oldest
                let w = &h[self.pos..self.pos + l];
                let mut lo = 0.0f32;
                for (a, b) in w.iter().zip(self.fir.iter()) {
                    lo += a * b;
                }
                let centre = w[(l - 1) / 2];
                (lo, centre - lo)
            } else {
                (0.0, xin)
            };
            out[c] = match s.listen {
                1 => {
                    if s.highs {
                        high
                    } else {
                        // the detector's band, for Whole
                        xin - self.split_lp[c].tick(xin as f64) as f32
                    }
                }
                2 => high * (1.0 - gl),
                _ => low + high * gl,
            };
        }
        if s.highs && !self.fir.is_empty() {
            self.pos = if self.pos == 0 { self.fir.len() - 1 } else { self.pos - 1 };
        }
        self.gain = gmin;
        out
    }
}
