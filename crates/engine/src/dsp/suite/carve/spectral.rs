//! Spectral bands: resonance taming (and spectral lift) inside a band's region.
//!
//! One STFT serves every spectral band: square-root periodic Hann windows on both sides, 75 %
//! overlap (hop `n/4`, so analysis × synthesis sums to exactly 2 and is divided out), real
//! FFTs planned in `prepare`. Each hop, per bin, the power (the louder channel for a stereo
//! band) is grouped into units of 1–8 bins (DENSITY) and compared with a local average over
//! about a third of an octave around it (its own unit and two more on each side left out). A unit that sticks out more than the band's
//! selectivity (KNEE, dB) is pulled toward the average by `(1 − 1/ratio)` of the excess, at most
//! RANGE dB (a negative range); a positive range lifts units that sit that far *below* the
//! average instead. Only units louder than THRESHOLD (dBFS per bin) move. The gains glide per
//! hop at the band's attack and release, and the band's region (bell-like around FREQ by its
//! WIDTH, or everything below / above FREQ for shelves and cuts) is tapered over a third of an
//! octave, so nothing outside it changes: there the STFT reconstructs its input exactly, delayed
//! by [`Spectral::latency`] (`n`: a sample waits for the last of the four frames that cover
//! it).
//!
//! The FFT size follows the sample rate (2,048 points at 44.1/48 kHz, 4,096 at 88.2/96, 8,192 at
//! 176.4/192; twice that in Quality), so resolution in Hz and latency in ms are the same at every
//! rate. Work is bounded: two forward and two inverse FFTs plus one pass over the bins per hop,
//! on the audio thread; nothing allocates after `prepare`.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use crate::dsp::shared::eqband::Shape;

/// What one spectral band asks of the stage.
#[derive(Clone, Copy, Debug, Default)]
pub struct SpecBand {
    pub shape: Shape,
    pub freq: f32,
    pub q: f32,
    /// 0 stereo (linked), 1 left, 2 right (mid and side act as stereo here)
    pub place: u8,
    pub thr_db: f32,
    pub sel_db: f32,
    pub ratio: f32,
    pub range: f32,
    pub att_ms: f32,
    pub rel_ms: f32,
    /// 0..100
    pub density: f32,
}

pub const MAX_SPEC: usize = 24;

/// FFT size for `sr` (Eco) — doubled for Quality.
pub fn size_for(sr: f32, quality: bool) -> usize {
    let base = if sr > 132_000.0 {
        8192
    } else if sr > 66_000.0 {
        4096
    } else {
        2048
    };
    if quality {
        base * 2
    } else {
        base
    }
}

pub struct Spectral {
    sr: f32,
    n: usize,
    hop: usize,
    fwd: Vec<(usize, Arc<dyn RealToComplex<f32>>)>,
    inv: Vec<(usize, Arc<dyn ComplexToReal<f32>>)>,
    scratch: Vec<Complex<f32>>,
    win: Vec<f32>,
    inq: [Vec<f32>; 2],
    outq: [Vec<f32>; 2],
    ready: [Vec<f32>; 2],
    p: usize,
    frame: Vec<f32>,
    spec: [Vec<Complex<f32>>; 2],
    pw: [Vec<f32>; 2],
    prefix: Vec<f64>,
    tgt: [Vec<f32>; 2],
    wm: [Vec<f32>; 2],
    ka: [Vec<f32>; 2],
    kr: [Vec<f32>; 2],
    gdb: [Vec<f32>; 2],
    bands: [SpecBand; MAX_SPEC],
    n_bands: usize,
    /// Largest pull this hop (dB, ≤ 0), for meters.
    pub depth_db: f32,
}

impl Default for Spectral {
    fn default() -> Self {
        Spectral {
            sr: 48_000.0,
            n: 0,
            hop: 0,
            fwd: Vec::new(),
            inv: Vec::new(),
            scratch: Vec::new(),
            win: Vec::new(),
            inq: [Vec::new(), Vec::new()],
            outq: [Vec::new(), Vec::new()],
            ready: [Vec::new(), Vec::new()],
            p: 0,
            frame: Vec::new(),
            spec: [Vec::new(), Vec::new()],
            pw: [Vec::new(), Vec::new()],
            prefix: Vec::new(),
            tgt: [Vec::new(), Vec::new()],
            wm: [Vec::new(), Vec::new()],
            ka: [Vec::new(), Vec::new()],
            kr: [Vec::new(), Vec::new()],
            gdb: [Vec::new(), Vec::new()],
            bands: [SpecBand::default(); MAX_SPEC],
            n_bands: 0,
            depth_db: 0.0,
        }
    }
}

impl Spectral {
    /// Plans both sizes for `sr` and allocates for the larger one.
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        let mut planner = RealFftPlanner::<f32>::new();
        self.fwd.clear();
        self.inv.clear();
        let mut scratch = 0;
        for q in [false, true] {
            let n = size_for(sr, q);
            let f = planner.plan_fft_forward(n);
            let i = planner.plan_fft_inverse(n);
            scratch = scratch.max(f.get_scratch_len()).max(i.get_scratch_len());
            self.fwd.push((n, f));
            self.inv.push((n, i));
        }
        let max = size_for(sr, true);
        self.scratch = vec![Complex::new(0.0, 0.0); scratch];
        self.win = vec![0.0; max];
        self.inq = [vec![0.0; max], vec![0.0; max]];
        self.outq = [vec![0.0; max], vec![0.0; max]];
        self.ready = [vec![0.0; max / 4], vec![0.0; max / 4]];
        self.frame = vec![0.0; max];
        let nb = max / 2 + 1;
        self.spec = [vec![Complex::new(0.0, 0.0); nb], vec![Complex::new(0.0, 0.0); nb]];
        self.pw = [vec![0.0; nb], vec![0.0; nb]];
        self.prefix = vec![0.0; nb + 1];
        self.tgt = [vec![0.0; nb], vec![0.0; nb]];
        self.wm = [vec![0.0; nb], vec![0.0; nb]];
        self.ka = [vec![0.0; nb], vec![0.0; nb]];
        self.kr = [vec![0.0; nb], vec![0.0; nb]];
        self.gdb = [vec![0.0; nb], vec![0.0; nb]];
        self.set_size(false);
    }

    /// Switches the FFT size (Eco or Quality) and clears the stage. Audio-thread safe.
    pub fn set_size(&mut self, quality: bool) {
        let n = size_for(self.sr, quality);
        if n > self.win.len() {
            return;
        }
        self.n = n;
        self.hop = n / 4;
        for i in 0..n {
            let h = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos();
            self.win[i] = h.sqrt();
        }
        self.reset();
    }

    pub fn latency(&self) -> usize {
        self.n
    }

    pub fn size(&self) -> usize {
        self.n
    }

    pub fn reset(&mut self) {
        for c in 0..2 {
            self.inq[c].iter_mut().for_each(|x| *x = 0.0);
            self.outq[c].iter_mut().for_each(|x| *x = 0.0);
            self.ready[c].iter_mut().for_each(|x| *x = 0.0);
            self.gdb[c].iter_mut().for_each(|x| *x = 0.0);
        }
        self.p = 0;
        self.depth_db = 0.0;
    }

    /// The bands for the next hops.
    pub fn set_bands(&mut self, bands: &[SpecBand]) {
        let n = bands.len().min(MAX_SPEC);
        self.bands[..n].copy_from_slice(&bands[..n]);
        self.n_bands = n;
    }

    /// One stereo sample in, one out (delayed by [`Spectral::latency`]).
    #[inline]
    pub fn tick(&mut self, a: f32, b: f32) -> (f32, f32) {
        let base = self.n - self.hop;
        self.inq[0][base + self.p] = if a.is_finite() { a } else { 0.0 };
        self.inq[1][base + self.p] = if b.is_finite() { b } else { 0.0 };
        let y = (self.ready[0][self.p], self.ready[1][self.p]);
        self.p += 1;
        if self.p >= self.hop {
            self.frame_now();
            self.p = 0;
        }
        y
    }

    fn frame_now(&mut self) {
        let n = self.n;
        let hop = self.hop;
        let nb = n / 2 + 1;
        let Some(fwd) = self.fwd.iter().find(|p| p.0 == n).map(|p| p.1.clone()) else { return };
        let Some(inv) = self.inv.iter().find(|p| p.0 == n).map(|p| p.1.clone()) else { return };
        // analysis
        let norm = 1.0 / (0.318_31 * n as f32);
        for c in 0..2 {
            for i in 0..n {
                self.frame[i] = self.inq[c][i] * self.win[i];
            }
            if fwd.process_with_scratch(&mut self.frame[..n], &mut self.spec[c][..nb], &mut self.scratch).is_err() {
                return;
            }
            for k in 0..nb {
                let m = self.spec[c][k].norm_sqr() * norm * norm;
                self.pw[c][k] = if m.is_finite() { m } else { 0.0 };
            }
        }
        self.gains(nb);
        // apply, synthesis, overlap-add
        let scale = 1.0 / (2.0 * n as f32);
        for c in 0..2 {
            for k in 0..nb {
                let g = self.gdb[c][k];
                if g != 0.0 {
                    let lin = (g * (std::f32::consts::LN_10 / 20.0)).exp();
                    self.spec[c][k] *= lin;
                }
            }
            // a real signal's DC and Nyquist bins must be real
            self.spec[c][0].im = 0.0;
            self.spec[c][nb - 1].im = 0.0;
            if inv.process_with_scratch(&mut self.spec[c][..nb], &mut self.frame[..n], &mut self.scratch).is_err() {
                return;
            }
            for i in 0..n {
                self.outq[c][i] += self.frame[i] * self.win[i] * scale;
            }
            // the first hop now has all four frames in it: it plays during the next hop
            let (o, rd) = (&self.outq[c], &mut self.ready[c]);
            rd[..hop].copy_from_slice(&o[..hop]);
            self.outq[c].copy_within(hop..n, 0);
            for x in self.outq[c][n - hop..n].iter_mut() {
                *x = 0.0;
            }
            self.inq[c].copy_within(hop..n, 0);
        }
    }

    /// Per-bin target gains from every band, then the per-hop glide.
    fn gains(&mut self, nb: usize) {
        let n = self.n;
        let bin_hz = self.sr / n as f32;
        let hop_s = self.hop as f32 / self.sr;
        for c in 0..2 {
            self.tgt[c][..nb].iter_mut().for_each(|x| *x = 0.0);
            self.wm[c][..nb].iter_mut().for_each(|x| *x = 0.0);
        }
        let mut deepest = 0.0f32;
        for bi in 0..self.n_bands {
            let b = self.bands[bi];
            let (lo, hi) = region(&b, self.sr);
            let k0 = ((lo / bin_hz).floor() as usize).clamp(1, nb - 1);
            let k1 = ((hi / bin_hz).ceil() as usize + 1).clamp(1, nb - 1);
            if k1 <= k0 {
                continue;
            }
            let unit = 1 + (b.density.clamp(0.0, 100.0) / 100.0 * 7.0).round() as usize;
            // linked power for this band's channels, grouped into units, prefix-summed
            let span_lo = k0.saturating_sub(k0 / 4 + 4 * unit).max(1);
            let span_hi = (k1 + k1 / 4 + 4 * unit).min(nb - 1);
            self.prefix[span_lo] = 0.0;
            let mut acc = 0.0f64;
            for k in span_lo..=span_hi {
                let p = self.power_at(&b, k, unit, span_lo, span_hi);
                acc += p as f64;
                self.prefix[k + 1] = acc;
            }
            let ratio_k = 1.0 - 1.0 / b.ratio.max(1.0);
            let att_k = 1.0 - (-hop_s / (b.att_ms.max(0.1) * 0.001)).exp();
            let rel_k = 1.0 - (-hop_s / (b.rel_ms.max(1.0) * 0.001)).exp();
            for k in k0..=k1 {
                let f = k as f32 * bin_hz;
                let w = weight(&b, f, self.sr);
                if w <= 0.0 {
                    continue;
                }
                let h = ((k as f32 * 0.12).round() as usize).max(4 * unit);
                let a0 = k.saturating_sub(h).max(span_lo);
                let a1 = (k + h).min(span_hi);
                // the neighbours' average: the unit itself (and two units each side) left out, so
                // a resonance does not raise its own reference
                let e = 2 * unit;
                let (e0, e1) = (k.saturating_sub(e).max(a0), (k + e).min(a1));
                let cnt = (a1 + 1 - a0) - (e1 + 1 - e0);
                let sum = (self.prefix[a1 + 1] - self.prefix[a0]) - (self.prefix[e1 + 1] - self.prefix[e0]);
                let avg = if cnt > 0 { (sum / cnt as f64) as f32 } else { 0.0 };
                let p = self.power_at(&b, k, unit, span_lo, span_hi);
                if !(avg > 1e-20) || !(p > 1e-20) {
                    continue;
                }
                let lvl = 10.0 * p.log10();
                if lvl < b.thr_db {
                    continue;
                }
                let ex = 10.0 * (p / avg).log10();
                let t = if b.range < 0.0 {
                    -((ex - b.sel_db).max(0.0) * ratio_k).min(-b.range)
                } else {
                    ((-ex - b.sel_db).max(0.0) * ratio_k).min(b.range)
                } * w;
                for c in 0..2 {
                    if b.place == 1 && c == 1 || b.place == 2 && c == 0 {
                        continue;
                    }
                    self.tgt[c][k] += t;
                    // the glide of the band that owns this bin the most
                    if w > self.wm[c][k] {
                        self.wm[c][k] = w;
                        self.ka[c][k] = att_k;
                        self.kr[c][k] = rel_k;
                    }
                }
            }
        }
        for c in 0..2 {
            for k in 0..nb {
                let t = self.tgt[c][k].clamp(-30.0, 30.0);
                let cur = self.gdb[c][k];
                if t == 0.0 && cur.abs() < 1e-3 {
                    self.gdb[c][k] = 0.0;
                    continue;
                }
                let k_ = if self.wm[c][k] <= 0.0 {
                    1.0 - (-hop_s / 0.08).exp()
                } else if t < cur {
                    self.ka[c][k]
                } else {
                    self.kr[c][k]
                };
                self.gdb[c][k] = cur + (t - cur) * k_;
                deepest = deepest.min(self.gdb[c][k]);
            }
        }
        self.depth_db = deepest;
    }

    /// The detection power at bin `k` for band `b`: its channels (louder of the two when
    /// stereo), averaged over its density unit.
    #[inline]
    fn power_at(&self, b: &SpecBand, k: usize, unit: usize, lo: usize, hi: usize) -> f32 {
        let u0 = (k / unit) * unit;
        let a0 = u0.max(lo);
        let a1 = (u0 + unit - 1).min(hi);
        let mut s = 0.0;
        for j in a0..=a1 {
            s += match b.place {
                1 => self.pw[0][j],
                2 => self.pw[1][j],
                _ => self.pw[0][j].max(self.pw[1][j]),
            };
        }
        s / (a1 + 1 - a0) as f32
    }
}

/// Octave width of a bell with quality `q`.
pub fn bw_oct(q: f32) -> f32 {
    2.0 / std::f32::consts::LN_2 * (1.0 / (2.0 * q.max(0.025))).asinh()
}

/// The band's region (Hz), taper included.
fn region(b: &SpecBand, sr: f32) -> (f32, f32) {
    let top = 0.49 * sr;
    match b.shape {
        Shape::LowShelf | Shape::LowCut => (20.0, (b.freq * 2f32.powf(1.0 / 3.0)).min(top)),
        Shape::HighShelf | Shape::HighCut | Shape::TiltShelf => ((b.freq * 2f32.powf(-1.0 / 3.0)).max(20.0), top),
        Shape::FlatTilt => (20.0, top),
        _ => {
            let half = bw_oct(b.q) / 2.0 + 1.0 / 3.0;
            ((b.freq * 2f32.powf(-half)).max(20.0), (b.freq * 2f32.powf(half)).min(top))
        }
    }
}

/// How much bin frequency `f` belongs to the band: 1 inside, a cosine taper over a third of an
/// octave at the edges, 0 outside (and below 20 Hz).
pub fn weight(b: &SpecBand, f: f32, sr: f32) -> f32 {
    if f < 20.0 || f > 0.49 * sr {
        return 0.0;
    }
    let taper = 1.0 / 3.0;
    let o = (f / b.freq.max(10.0)).log2();
    let dist = match b.shape {
        Shape::LowShelf | Shape::LowCut => o,
        Shape::HighShelf | Shape::HighCut | Shape::TiltShelf => -o,
        Shape::FlatTilt => -1.0,
        _ => o.abs() - bw_oct(b.q) / 2.0,
    };
    if dist <= 0.0 {
        1.0
    } else if dist >= taper {
        0.0
    } else {
        0.5 + 0.5 * (std::f32::consts::PI * dist / taper).cos()
    }
}
