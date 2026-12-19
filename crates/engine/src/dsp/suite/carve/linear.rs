//! Linear phase: the static curve as one symmetric FIR, run by uniformly partitioned FFT
//! convolution.
//!
//! **Kernels are designed off the audio thread** ([`design`], from a [`LinearRequest`] that
//! [`super::Carve::linear_request`] hands out) and delivered through
//! [`crate::processor::Processor::swap_data`] as a `Box<Kernel>`; the audio thread only swaps
//! boxes and crossfades the old kernel's output into the new one's over 30 ms. The design: the
//! analog magnitude of every band in the kernel, multiplied, sampled on `taps/2 + 1` bins,
//! made zero-phase, inverse-FFT'd, centred and windowed (4-term Blackman–Harris, −92 dB side
//! lobes, so a 96 dB/oct or brickwall cut stays deep), then cut into [`PARTS`] partitions of
//! `P = taps / 64` samples, each stored as its `2P`-point spectrum.
//!
//! The convolver collects `P` input samples, transforms the last `2P`, multiplies the 64 most
//! recent input spectra by the 64 kernel partitions (a frequency-domain delay line), and
//! transforms back (overlap-save). Work per `P` samples is fixed: two FFTs of `2P` points and
//! `64·(P+1)` complex multiply-adds per channel. Latency is `P + taps/2`, fixed per resolution
//! and reported: Low 4,096 taps (2,112 samples), Medium 16,384 (8,448), High 65,536 (33,792).
//! Plans and buffers for all three are made in `prepare`.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use crate::dsp::shared::eqband::{BandSpec, Design};
use crate::dsp::shared::spectrum::blackman_harris;

pub const PARTS: usize = 64;
pub const TAPS: [usize; 3] = [4096, 16_384, 65_536];

pub fn taps_for(res: usize) -> usize {
    TAPS[res.min(2)]
}
pub fn part_for(res: usize) -> usize {
    taps_for(res) / PARTS
}
pub fn latency_for(res: usize) -> usize {
    part_for(res) + taps_for(res) / 2
}

/// Everything a kernel design needs (a copy, so the designer can run anywhere).
#[derive(Clone, Debug)]
pub struct LinearRequest {
    pub sr: f32,
    pub res: usize,
    pub stamp: u64,
    pub bands: Vec<BandSpec>,
}

/// A designed kernel: `PARTS` partitions of `P + 1` bins each.
pub struct Kernel {
    pub sr: f32,
    pub res: usize,
    pub stamp: u64,
    pub parts: Vec<Complex<f32>>,
}

/// Off the audio thread: the kernel for `req`.
pub fn design(req: &LinearRequest) -> Box<Kernel> {
    let m = taps_for(req.res);
    let p = part_for(req.res);
    let sr = req.sr;
    let designs: Vec<Design> = req.bands.iter().map(|b| Design::new(b, sr)).collect();
    let mut planner = RealFftPlanner::<f32>::new();
    let inv = planner.plan_fft_inverse(m);
    let mut spec = vec![Complex::new(0.0f32, 0.0); m / 2 + 1];
    for (k, c) in spec.iter_mut().enumerate() {
        let f = (k as f32 * sr / m as f32).max(1.0);
        let db: f32 = designs.iter().map(|d| d.analog_db(f)).sum();
        *c = Complex::new(10f32.powf(db.max(-200.0) / 20.0), 0.0);
    }
    let mut h = vec![0.0f32; m];
    let _ = inv.process(&mut spec, &mut h);
    let mut centred = vec![0.0f32; m];
    for i in 0..m {
        let src = (i + m / 2) % m;
        centred[i] = h[src] / m as f32 * blackman_harris(i, m) / blackman_harris(m / 2, m);
    }
    let fwd = planner.plan_fft_forward(2 * p);
    let mut parts = vec![Complex::new(0.0f32, 0.0); PARTS * (p + 1)];
    let mut buf = vec![0.0f32; 2 * p];
    let mut out = vec![Complex::new(0.0f32, 0.0); p + 1];
    let scale = 1.0 / (2 * p) as f32;
    for j in 0..PARTS {
        buf.iter_mut().for_each(|x| *x = 0.0);
        for i in 0..p {
            buf[i] = centred[j * p + i] * scale;
        }
        let _ = fwd.process(&mut buf, &mut out);
        parts[j * (p + 1)..(j + 1) * (p + 1)].copy_from_slice(&out);
    }
    Box::new(Kernel { sr, res: req.res, stamp: req.stamp, parts })
}

/// One FFT size's forward and inverse plans.
type Plan = (usize, Arc<dyn RealToComplex<f32>>, Arc<dyn ComplexToReal<f32>>);

/// The partitioned convolver (two channels).
pub struct Conv {
    res: usize,
    p: usize,
    plans: Vec<Plan>,
    scratch: Vec<Complex<f32>>,
    fdl: [Vec<Complex<f32>>; 2],
    head: usize,
    inbuf: [Vec<f32>; 2],
    fill: usize,
    out_cur: [Vec<f32>; 2],
    out_old: [Vec<f32>; 2],
    acc: Vec<Complex<f32>>,
    time: Vec<f32>,
    /// Kernel crossfade 0..1 (1 = current only) and its step per sample.
    pub fade: f32,
    pub step: f32,
}

impl Default for Conv {
    fn default() -> Self {
        Conv {
            res: 0,
            p: 64,
            plans: Vec::new(),
            scratch: Vec::new(),
            fdl: [Vec::new(), Vec::new()],
            head: 0,
            inbuf: [Vec::new(), Vec::new()],
            fill: 0,
            out_cur: [Vec::new(), Vec::new()],
            out_old: [Vec::new(), Vec::new()],
            acc: Vec::new(),
            time: Vec::new(),
            fade: 1.0,
            step: 1.0,
        }
    }
}

impl Conv {
    pub fn prepare(&mut self, sr: f32) {
        let mut planner = RealFftPlanner::<f32>::new();
        self.plans.clear();
        let mut scratch = 0;
        for r in 0..3 {
            let n = 2 * part_for(r);
            let f = planner.plan_fft_forward(n);
            let i = planner.plan_fft_inverse(n);
            scratch = scratch.max(f.get_scratch_len()).max(i.get_scratch_len());
            self.plans.push((n, f, i));
        }
        let pmax = part_for(2);
        self.scratch = vec![Complex::new(0.0, 0.0); scratch];
        self.fdl = [vec![Complex::new(0.0, 0.0); PARTS * (pmax + 1)], vec![Complex::new(0.0, 0.0); PARTS * (pmax + 1)]];
        self.inbuf = [vec![0.0; 2 * pmax], vec![0.0; 2 * pmax]];
        self.out_cur = [vec![0.0; pmax], vec![0.0; pmax]];
        self.out_old = [vec![0.0; pmax], vec![0.0; pmax]];
        self.acc = vec![Complex::new(0.0, 0.0); pmax + 1];
        self.time = vec![0.0; 2 * pmax];
        self.step = 1.0 / (0.03 * sr);
        self.set_res(1);
    }

    /// Switches resolution and clears (audio-thread safe).
    pub fn set_res(&mut self, res: usize) {
        self.res = res.min(2);
        self.p = part_for(self.res);
        self.reset();
    }

    pub fn res(&self) -> usize {
        self.res
    }

    pub fn reset(&mut self) {
        for c in 0..2 {
            self.fdl[c].iter_mut().for_each(|x| *x = Complex::new(0.0, 0.0));
            self.inbuf[c].iter_mut().for_each(|x| *x = 0.0);
            self.out_cur[c].iter_mut().for_each(|x| *x = 0.0);
            self.out_old[c].iter_mut().for_each(|x| *x = 0.0);
        }
        self.head = 0;
        self.fill = 0;
        self.fade = 1.0;
    }

    /// A new kernel takes over: what the old one is playing now becomes the fade's start.
    pub fn begin_fade(&mut self) {
        for c in 0..2 {
            let (a, b) = (&self.out_cur[c], &mut self.out_old[c]);
            b.copy_from_slice(a);
        }
        self.fade = 0.0;
    }

    /// One stereo sample through `cur` (crossfading from `old` while `fade < 1`).
    #[inline]
    pub fn tick(&mut self, a: f32, b: f32, cur: &Kernel, old: Option<&Kernel>) -> (f32, f32) {
        let p = self.p;
        self.inbuf[0][p + self.fill] = a;
        self.inbuf[1][p + self.fill] = b;
        let (mut ya, mut yb) = (self.out_cur[0][self.fill], self.out_cur[1][self.fill]);
        if self.fade < 1.0 {
            let (oa, ob) = (self.out_old[0][self.fill], self.out_old[1][self.fill]);
            ya = oa + (ya - oa) * self.fade;
            yb = ob + (yb - ob) * self.fade;
            self.fade = (self.fade + self.step).min(1.0);
        }
        self.fill += 1;
        if self.fill >= p {
            self.frame(cur, if self.fade < 1.0 { old } else { None });
            self.fill = 0;
        }
        (ya, yb)
    }

    fn frame(&mut self, cur: &Kernel, old: Option<&Kernel>) {
        let p = self.p;
        let nb = p + 1;
        let Some((_, fwd, inv)) = self.plans.iter().find(|x| x.0 == 2 * p).map(|x| (x.0, x.1.clone(), x.2.clone())) else {
            return;
        };
        let ok = |k: &Kernel| k.res == self.res && k.parts.len() == PARTS * nb;
        for c in 0..2 {
            self.time[..2 * p].copy_from_slice(&self.inbuf[c][..2 * p]);
            let slot = self.head * nb;
            if fwd.process_with_scratch(&mut self.time[..2 * p], &mut self.fdl[c][slot..slot + nb], &mut self.scratch).is_err() {
                return;
            }
            for (which, k) in [(0usize, Some(cur)), (1, old)] {
                let Some(k) = k else { continue };
                if !ok(k) {
                    continue;
                }
                self.acc[..nb].iter_mut().for_each(|x| *x = Complex::new(0.0, 0.0));
                for j in 0..PARTS {
                    let s = ((self.head + PARTS - j) % PARTS) * nb;
                    let hk = &k.parts[j * nb..(j + 1) * nb];
                    let x = &self.fdl[c][s..s + nb];
                    for i in 0..nb {
                        self.acc[i] += x[i] * hk[i];
                    }
                }
                self.acc[0].im = 0.0;
                self.acc[nb - 1].im = 0.0;
                if inv.process_with_scratch(&mut self.acc[..nb], &mut self.time[..2 * p], &mut self.scratch).is_err() {
                    return;
                }
                let dst = if which == 0 { &mut self.out_cur[c] } else { &mut self.out_old[c] };
                dst[..p].copy_from_slice(&self.time[p..2 * p]);
            }
            self.inbuf[c].copy_within(p..2 * p, 0);
        }
        self.head = (self.head + 1) % PARTS;
    }
}
