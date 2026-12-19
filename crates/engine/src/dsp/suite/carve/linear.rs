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
//! The convolver (the shared [`Stage`], immediate) collects `P` input samples, transforms the last `2P`, multiplies the 64 most
//! recent input spectra by the 64 kernel partitions (a frequency-domain delay line), and
//! transforms back (overlap-save). Work per `P` samples is fixed: two FFTs of `2P` points and
//! `64·(P+1)` complex multiply-adds per channel. Latency is `P + taps/2`, fixed per resolution
//! and reported: Low 4,096 taps (2,112 samples), Medium 16,384 (8,448), High 65,536 (33,792).
//! Plans and buffers for all three are made in `prepare`.

use realfft::num_complex::Complex;
use realfft::RealFftPlanner;

use crate::dsp::shared::convolver::{partition_spectra, Stage, Taps};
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
    let parts = partition_spectra(&centred, p, PARTS, &*fwd);
    Box::new(Kernel { sr, res: req.res, stamp: req.stamp, parts })
}

/// Kernel `k` as the stage reads it, when it is for resolution `res` (`nb` bins a partition).
fn view(k: &Kernel, res: usize, nb: usize) -> Option<Taps<'_>> {
    (k.res == res && k.parts.len() == PARTS * nb)
        .then(|| Taps { parts: PARTS, paths: [Some((0, 0, &k.parts[..])), Some((1, 1, &k.parts[..])), None, None] })
}

/// The partitioned convolver (two channels): the shared uniformly partitioned [`Stage`],
/// immediate, one size per resolution.
pub struct Conv {
    res: usize,
    stage: Stage,
    /// Kernel crossfade 0..1 (1 = current only) and its step per sample.
    pub fade: f32,
    pub step: f32,
}

impl Default for Conv {
    fn default() -> Self {
        Conv { res: 0, stage: Stage::default(), fade: 1.0, step: 1.0 }
    }
}

impl Conv {
    pub fn prepare(&mut self, sr: f32) {
        self.stage = Stage::new(&[part_for(0), part_for(1), part_for(2)], PARTS, false);
        self.step = 1.0 / (0.03 * sr);
        self.set_res(1);
    }

    /// Switches resolution and clears (audio-thread safe).
    pub fn set_res(&mut self, res: usize) {
        self.res = res.min(2);
        self.stage.set_p(part_for(self.res));
        self.fade = 1.0;
    }

    pub fn res(&self) -> usize {
        self.res
    }

    pub fn reset(&mut self) {
        self.stage.reset();
        self.fade = 1.0;
    }

    /// A new kernel takes over: what the old one is playing now becomes the fade's start.
    pub fn begin_fade(&mut self) {
        self.stage.begin_fade();
        self.fade = 0.0;
    }

    /// One stereo sample through `cur` (crossfading from `old` while `fade < 1`).
    #[inline]
    pub fn tick(&mut self, a: f32, b: f32, cur: &Kernel, old: Option<&Kernel>) -> (f32, f32) {
        let nb = self.stage.p() + 1;
        let res = self.res;
        let tc = view(cur, res, nb);
        let to = if self.fade < 1.0 { old.and_then(|k| view(k, res, nb)) } else { None };
        let [y, o] = self.stage.tick(a, b, tc.as_ref(), to.as_ref());
        let (mut ya, mut yb) = (y[0], y[1]);
        if self.fade < 1.0 {
            ya = o[0] + (ya - o[0]) * self.fade;
            yb = o[1] + (yb - o[1]) * self.fade;
            self.fade = (self.fade + self.step).min(1.0);
        }
        (ya, yb)
    }
}
