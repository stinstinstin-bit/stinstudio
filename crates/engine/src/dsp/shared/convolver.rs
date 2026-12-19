//! Partitioned FFT convolution, shared by Carve's Linear phase and Expanse's Convolve.
//!
//! **[`Stage`]**: one uniformly partitioned overlap-save convolver for two input and two output
//! channels. It collects `P` input samples, transforms the last `2P`, keeps the transforms in a
//! frequency-domain delay line (a ring of `ring` spectra per input) and multiplies them by a
//! kernel's partitions, then transforms back. Up to four paths (input → output, each with its own
//! partitions) share the input spectra, so true stereo costs two forward and two inverse FFTs
//! per block, like plain stereo. Two kernels can run at once (the current one and the one it
//! crossfades from) on the same input history.
//!
//! A stage works one of two ways:
//! - **immediate**: everything at the block boundary; latency `P` (Carve's Linear phase);
//! - **spread**: the forward FFTs at the boundary, the multiply-adds spread evenly over the
//!   first three quarters of the next block, the inverse FFTs at the three-quarter mark; the
//!   result plays one block later, so the latency is `2P` but the work per sample is even.
//!
//! **[`LowLatency`]** ([`LlKernel`] + [`LlState`]): Expanse's non-uniform zero-latency
//! convolver: a 64-tap direct-form head, then stages of 64 (immediate), 256, 2,048 and 8,192
//! (spread) samples, each starting where the one before ends (64, 512, 4,096, 16,384), so the
//! sum is the whole impulse response with no added delay and the big FFT work is spread evenly.
//! Kernels and states are built off the audio thread ([`LlKernel::design`], [`LlState::new`]);
//! `tick` never allocates.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

type C = Complex<f32>;
const ZERO: C = Complex::new(0.0, 0.0);

/// A forward and an inverse plan.
type Plans = (Arc<dyn RealToComplex<f32>>, Arc<dyn ComplexToReal<f32>>);
/// One FFT size's forward and inverse plans (size `2P`).
pub type Plan = (usize, Arc<dyn RealToComplex<f32>>, Arc<dyn ComplexToReal<f32>>);

/// One path of a kernel: input channel, output channel, its partitions (`parts · (P + 1)` bins).
pub type Path<'a> = (usize, usize, &'a [C]);

/// A kernel as a stage reads it: how many partitions, and up to four paths.
#[derive(Clone, Copy)]
pub struct Taps<'a> {
    pub parts: usize,
    pub paths: [Option<Path<'a>>; 4],
}

/// Off the audio thread: `h` (taps from the stage's own offset on) cut into `parts` partitions of
/// `p` samples, each as its `2P`-point spectrum scaled for the unnormalised inverse FFT.
pub fn partition_spectra(h: &[f32], p: usize, parts: usize, fwd: &dyn RealToComplex<f32>) -> Vec<C> {
    let nb = p + 1;
    let mut out = vec![ZERO; parts * nb];
    let mut buf = vec![0.0f32; 2 * p];
    let mut spec = vec![ZERO; nb];
    let scale = 1.0 / (2 * p) as f32;
    for j in 0..parts {
        buf.iter_mut().for_each(|x| *x = 0.0);
        let a = (j * p).min(h.len());
        let b = ((j + 1) * p).min(h.len());
        for (d, s) in buf.iter_mut().zip(&h[a..b]) {
            *d = *s * scale;
        }
        let _ = fwd.process(&mut buf, &mut spec);
        out[j * nb..(j + 1) * nb].copy_from_slice(&spec);
    }
    out
}

/// A uniformly partitioned overlap-save convolver (see the module docs).
#[derive(Default)]
pub struct Stage {
    plans: Vec<Plan>,
    pmax: usize,
    p: usize,
    ring: usize,
    spread: bool,
    head: usize,
    /// Spectra written since the last reset: older slots hold stale data and are never read
    /// (so a reset clears no delay line).
    filled: usize,
    fill: usize,
    fdl: [Vec<C>; 2],
    win: [Vec<f32>; 2],
    /// [kernel slot][output]: 0 = current, 1 = the one faded from.
    acc: [[Vec<C>; 2]; 2],
    work: [usize; 2],
    done: [bool; 2],
    out: [[Vec<f32>; 2]; 2],
    next: [[Vec<f32>; 2]; 2],
    time: Vec<f32>,
    scratch: Vec<C>,
}

impl Stage {
    /// A stage for partition sizes `sizes` (it runs one at a time, [`Stage::set_p`]) and kernels
    /// of up to `ring` partitions. Off the audio thread.
    pub fn new(sizes: &[usize], ring: usize, spread: bool) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let mut plans = Vec::new();
        let mut scratch = 0;
        for &p in sizes {
            let n = 2 * p;
            let f = planner.plan_fft_forward(n);
            let i = planner.plan_fft_inverse(n);
            scratch = scratch.max(f.get_scratch_len()).max(i.get_scratch_len());
            plans.push((n, f, i));
        }
        let pmax = sizes.iter().copied().max().unwrap_or(1);
        let ring = ring.max(1);
        let nb = pmax + 1;
        let v = |n: usize| vec![0.0f32; n];
        let c = |n: usize| vec![ZERO; n];
        let nx = if spread { pmax } else { 0 };
        let mut s = Stage {
            plans,
            pmax,
            p: sizes.first().copied().unwrap_or(1),
            ring,
            spread,
            head: 0,
            filled: 0,
            fill: 0,
            fdl: [c(ring * nb), c(ring * nb)],
            win: [v(2 * pmax), v(2 * pmax)],
            acc: [[c(nb), c(nb)], [c(nb), c(nb)]],
            work: [0; 2],
            done: [false; 2],
            out: [[v(pmax), v(pmax)], [v(pmax), v(pmax)]],
            next: [[v(nx), v(nx)], [v(nx), v(nx)]],
            time: v(2 * pmax),
            scratch: c(scratch),
        };
        s.reset();
        s
    }

    /// Switches to partition size `p` (one of the sizes it was made for) and clears.
    pub fn set_p(&mut self, p: usize) {
        if self.plans.iter().any(|x| x.0 == 2 * p) && p <= self.pmax {
            self.p = p;
        }
        self.reset();
    }

    pub fn p(&self) -> usize {
        self.p
    }

    /// Kernels of up to this many partitions fit.
    pub fn ring(&self) -> usize {
        self.ring
    }

    /// Samples from input to output (`P`, or `2P` when spread).
    pub fn latency(&self) -> usize {
        if self.spread {
            2 * self.p
        } else {
            self.p
        }
    }

    /// Clears the input history and the outputs; the delay line is only forgotten (`filled`).
    pub fn reset(&mut self) {
        for c in 0..2 {
            self.win[c].iter_mut().for_each(|x| *x = 0.0);
            for s in 0..2 {
                self.acc[s][c].iter_mut().for_each(|x| *x = ZERO);
                self.out[s][c].iter_mut().for_each(|x| *x = 0.0);
                self.next[s][c].iter_mut().for_each(|x| *x = 0.0);
            }
        }
        self.work = [0; 2];
        self.done = [false; 2];
        self.head = 0;
        self.filled = 0;
        self.fill = 0;
    }

    /// A new kernel takes over: what the current one is playing (and has half computed) carries
    /// on in the old slot; the new one starts its block's sum from scratch.
    pub fn begin_fade(&mut self) {
        let [a, b] = &mut self.out;
        for c in 0..2 {
            b[c].copy_from_slice(&a[c]);
        }
        let [a, b] = &mut self.next;
        for c in 0..2 {
            b[c].copy_from_slice(&a[c]);
        }
        let [a, b] = &mut self.acc;
        for c in 0..2 {
            b[c].copy_from_slice(&a[c]);
            a[c].iter_mut().for_each(|x| *x = ZERO);
        }
        self.work[1] = self.work[0];
        self.done[1] = self.done[0];
        self.work[0] = 0;
        self.done[0] = false;
    }

    /// One stereo sample in; the current kernel's output and the old one's (zeros without it).
    #[inline]
    pub fn tick(&mut self, a: f32, b: f32, cur: Option<&Taps>, old: Option<&Taps>) -> [[f32; 2]; 2] {
        let p = self.p;
        let f = self.fill;
        self.win[0][p + f] = a;
        self.win[1][p + f] = b;
        let y0 = [self.out[0][0][f], self.out[0][1][f]];
        let y1 = if old.is_some() { [self.out[1][0][f], self.out[1][1][f]] } else { [0.0; 2] };
        self.fill += 1;
        if self.spread {
            let q = (3 * p / 4).max(1);
            let at = self.fill.min(q);
            for (slot, k) in [(0usize, cur), (1, old)] {
                let Some(k) = k else { continue };
                let due = k.parts.min(self.ring) * at / q;
                if due > self.work[slot] {
                    self.mac(slot, k, self.work[slot], due);
                    self.work[slot] = due;
                }
                if at == q && !self.done[slot] {
                    self.finish(slot, true);
                }
            }
        }
        if self.fill >= p {
            self.boundary(cur, old);
            self.fill = 0;
        }
        [y0, y1]
    }

    /// The plans for the current size.
    fn plan(&self) -> Option<Plans> {
        self.plans.iter().find(|x| x.0 == 2 * self.p).map(|x| (x.1.clone(), x.2.clone()))
    }

    /// Partitions `j0..j1` of kernel `k` into slot `slot`'s sums.
    fn mac(&mut self, slot: usize, k: &Taps, j0: usize, j1: usize) {
        let nb = self.p + 1;
        let ring = self.ring;
        let j1 = j1.min(self.filled);
        for (i, o, h) in k.paths.iter().flatten() {
            if *i > 1 || *o > 1 || h.len() < k.parts * nb {
                continue;
            }
            let acc = &mut self.acc[slot][*o][..nb];
            let fdl = &self.fdl[*i];
            for j in j0..j1.min(ring) {
                let s = ((self.head + ring - j % ring) % ring) * nb;
                let hk = &h[j * nb..(j + 1) * nb];
                let x = &fdl[s..s + nb];
                for ((a, x), h) in acc.iter_mut().zip(x).zip(hk) {
                    *a += x * h;
                }
            }
        }
    }

    /// Slot `slot`'s sums back to time: into `next` (spread) or `out` (immediate).
    fn finish(&mut self, slot: usize, spread: bool) {
        let p = self.p;
        let nb = p + 1;
        let Some((_, inv)) = self.plan() else { return };
        for c in 0..2 {
            let acc = &mut self.acc[slot][c][..nb];
            acc[0].im = 0.0;
            acc[nb - 1].im = 0.0;
            if inv.process_with_scratch(acc, &mut self.time[..2 * p], &mut self.scratch).is_err() {
                return;
            }
            let dst = if spread { &mut self.next[slot][c] } else { &mut self.out[slot][c] };
            dst[..p].copy_from_slice(&self.time[p..2 * p]);
        }
        self.done[slot] = true;
    }

    fn boundary(&mut self, cur: Option<&Taps>, old: Option<&Taps>) {
        let p = self.p;
        let nb = p + 1;
        if self.spread {
            // what was computed over this block plays over the next one
            for (slot, k) in [(0usize, cur), (1, old)] {
                if let Some(k) = k {
                    let n = k.parts.min(self.ring);
                    if self.work[slot] < n {
                        self.mac(slot, k, self.work[slot], n);
                    }
                    if !self.done[slot] {
                        self.finish(slot, true);
                    }
                } else {
                    self.next[slot].iter_mut().for_each(|b| b.iter_mut().for_each(|x| *x = 0.0));
                }
                let [o, n] = [&mut self.out[slot], &mut self.next[slot]];
                std::mem::swap(o, n);
            }
        }
        let Some((fwd, _)) = self.plan() else { return };
        self.head = (self.head + 1) % self.ring;
        self.filled = (self.filled + 1).min(self.ring);
        let slot = self.head * nb;
        for c in 0..2 {
            self.time[..2 * p].copy_from_slice(&self.win[c][..2 * p]);
            if fwd.process_with_scratch(&mut self.time[..2 * p], &mut self.fdl[c][slot..slot + nb], &mut self.scratch).is_err() {
                return;
            }
            self.win[c].copy_within(p..2 * p, 0);
        }
        for s in 0..2 {
            for acc in &mut self.acc[s] {
                acc[..nb].iter_mut().for_each(|x| *x = ZERO);
            }
            self.work[s] = 0;
            self.done[s] = false;
        }
        if !self.spread {
            for (slot, k) in [(0usize, cur), (1, old)] {
                match k {
                    Some(k) => {
                        self.mac(slot, k, 0, k.parts.min(self.ring));
                        self.finish(slot, false);
                    }
                    None => self.out[slot].iter_mut().for_each(|b| b.iter_mut().for_each(|x| *x = 0.0)),
                }
            }
        }
    }
}

// ------------------------------------------------------------------ the low-latency convolver

/// Taps of the direct-form head.
pub const DIRECT: usize = 64;
/// The stages: partition size and whether its work is spread.
pub const STAGES: [(usize, bool); 4] = [(64, false), (256, true), (2048, true), (8192, true)];

/// Where stage `s`'s taps start (its own latency).
pub const fn stage_offset(s: usize) -> usize {
    let (p, spread) = STAGES[s];
    if spread {
        2 * p
    } else {
        p
    }
}

/// Where stage `s`'s taps end (`usize::MAX` for the last).
pub const fn stage_end(s: usize) -> usize {
    if s + 1 < STAGES.len() {
        stage_offset(s + 1)
    } else {
        usize::MAX
    }
}

/// Partitions stage `s` needs for an impulse response of `len` taps.
pub fn stage_parts(s: usize, len: usize) -> usize {
    let (p, _) = STAGES[s];
    let (a, b) = (stage_offset(s), stage_end(s).min(len));
    if b <= a {
        0
    } else {
        (b - a).div_ceil(p)
    }
}

const _: () = assert!(stage_offset(0) == DIRECT);

/// A designed impulse response for [`LlState`]: up to four paths (input → output).
pub struct LlKernel {
    /// Taps (the longest path).
    pub len: usize,
    pub npaths: usize,
    pub paths: [(usize, usize); 4],
    /// The direct head of each path, reversed (`npaths · DIRECT`).
    pub direct: Vec<f32>,
    pub parts: [usize; 4],
    /// Per stage: every path's partitions, one after the other.
    pub spectra: [Vec<C>; 4],
}

impl LlKernel {
    /// Off the audio thread: the kernel for impulse responses `irs` (input, output, taps).
    pub fn design(irs: &[(usize, usize, &[f32])]) -> LlKernel {
        let irs = &irs[..irs.len().min(4)];
        let len = irs.iter().map(|x| x.2.len()).max().unwrap_or(0);
        let mut paths = [(0usize, 0usize); 4];
        let mut direct = vec![0.0f32; irs.len() * DIRECT];
        for (k, (i, o, h)) in irs.iter().enumerate() {
            paths[k] = ((*i).min(1), (*o).min(1));
            for t in 0..DIRECT.min(h.len()) {
                direct[k * DIRECT + DIRECT - 1 - t] = h[t];
            }
        }
        let mut planner = RealFftPlanner::<f32>::new();
        let mut parts = [0usize; 4];
        let mut spectra: [Vec<C>; 4] = Default::default();
        for s in 0..STAGES.len() {
            let n = stage_parts(s, len);
            parts[s] = n;
            if n == 0 {
                continue;
            }
            let p = STAGES[s].0;
            let fwd = planner.plan_fft_forward(2 * p);
            let mut all = Vec::with_capacity(irs.len() * n * (p + 1));
            for (_, _, h) in irs {
                let off = stage_offset(s).min(h.len());
                all.extend(partition_spectra(&h[off..], p, n, &*fwd));
            }
            spectra[s] = all;
        }
        LlKernel { len, npaths: irs.len(), paths, direct, parts, spectra }
    }

    fn taps(&self, s: usize) -> Taps<'_> {
        let p = STAGES[s].0;
        let w = self.parts[s] * (p + 1);
        let mut paths = [None; 4];
        if w > 0 {
            for (k, (p, &(i, o))) in paths.iter_mut().zip(&self.paths).take(self.npaths).enumerate() {
                *p = Some((i, o, &self.spectra[s][k * w..(k + 1) * w]));
            }
        }
        Taps { parts: self.parts[s], paths }
    }
}

/// The running state for [`LlKernel`]s up to a length (the input history of every stage).
pub struct LlState {
    cap: usize,
    stages: Vec<Stage>,
    hist: [Vec<f32>; 2],
    hpos: usize,
}

impl LlState {
    /// Off the audio thread: a state for kernels of up to `cap` taps.
    pub fn new(cap: usize) -> Self {
        let stages = STAGES.iter().enumerate().map(|(s, &(p, spread))| Stage::new(&[p], stage_parts(s, cap).max(1), spread)).collect();
        LlState { cap, stages, hist: [vec![0.0; 2 * DIRECT], vec![0.0; 2 * DIRECT]], hpos: DIRECT }
    }

    /// The longest kernel it can run.
    pub fn capacity(&self) -> usize {
        self.cap
    }

    pub fn fits(&self, k: &LlKernel) -> bool {
        k.len <= self.cap && (0..STAGES.len()).all(|s| k.parts[s] <= self.stages[s].ring())
    }

    /// Forgets the history (no delay line is cleared: see [`Stage::reset`]).
    pub fn reset(&mut self) {
        for s in &mut self.stages {
            s.reset();
        }
        for h in &mut self.hist {
            h.iter_mut().for_each(|x| *x = 0.0);
        }
        self.hpos = DIRECT;
    }

    /// A new kernel takes over on the same history (see [`Stage::begin_fade`]).
    pub fn begin_fade(&mut self) {
        for s in &mut self.stages {
            s.begin_fade();
        }
    }

    /// One stereo sample through `cur` (and `old`, when fading): each one's output.
    #[inline]
    pub fn tick(&mut self, a: f32, b: f32, cur: Option<&LlKernel>, old: Option<&LlKernel>) -> [[f32; 2]; 2] {
        let i = self.hpos;
        self.hist[0][i] = a;
        self.hist[0][i - DIRECT] = a;
        self.hist[1][i] = b;
        self.hist[1][i - DIRECT] = b;
        let mut y = [[0.0f32; 2]; 2];
        for (slot, k) in [(0usize, cur), (1, old)] {
            let Some(k) = k else { continue };
            for n in 0..k.npaths {
                let (ci, co) = k.paths[n];
                let h = &k.direct[n * DIRECT..(n + 1) * DIRECT];
                let x = &self.hist[ci][i + 1 - DIRECT..=i];
                y[slot][co] += x.iter().zip(h).map(|(x, h)| x * h).sum::<f32>();
            }
        }
        self.hpos = if i + 1 >= 2 * DIRECT { DIRECT } else { i + 1 };
        for (s, st) in self.stages.iter_mut().enumerate() {
            // no kernel that fits reaches this stage
            if self.cap <= stage_offset(s) {
                continue;
            }
            let tc = cur.filter(|k| k.parts[s] > 0).map(|k| k.taps(s));
            let to = old.filter(|k| k.parts[s] > 0).map(|k| k.taps(s));
            let z = st.tick(a, b, tc.as_ref(), to.as_ref());
            for slot in 0..2 {
                y[slot][0] += z[slot][0];
                y[slot][1] += z[slot][1];
            }
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rng(seed: &mut u32) -> f32 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        (*seed as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    fn direct(x: &[f32], h: &[f32]) -> Vec<f32> {
        let mut y = vec![0.0f64; x.len()];
        for n in 0..x.len() {
            let mut s = 0.0f64;
            for (k, hk) in h.iter().enumerate().take(n + 1) {
                s += f64::from(*hk) * f64::from(x[n - k]);
            }
            y[n] = s;
        }
        y.into_iter().map(|v| v as f32).collect()
    }

    #[test]
    fn low_latency_matches_a_direct_fir_true_stereo() {
        let mut s = 7u32;
        let len = 20_000;
        let h: Vec<Vec<f32>> = (0..4).map(|_| (0..len).map(|t| rng(&mut s) * (-(t as f32) / 4000.0).exp()).collect()).collect();
        let k = LlKernel::design(&[(0, 0, &h[0]), (1, 0, &h[1]), (0, 1, &h[2]), (1, 1, &h[3])]);
        let mut st = LlState::new(len);
        assert!(st.fits(&k));
        let n = 40_000;
        let xl: Vec<f32> = (0..n).map(|_| rng(&mut s)).collect();
        let xr: Vec<f32> = (0..n).map(|_| rng(&mut s)).collect();
        let mut yl = vec![0.0; n];
        let mut yr = vec![0.0; n];
        for t in 0..n {
            let y = st.tick(xl[t], xr[t], Some(&k), None);
            yl[t] = y[0][0];
            yr[t] = y[0][1];
        }
        let el: Vec<f32> = direct(&xl, &h[0]).iter().zip(direct(&xr, &h[1])).map(|(a, b)| a + b).collect();
        let er: Vec<f32> = direct(&xl, &h[2]).iter().zip(direct(&xr, &h[3])).map(|(a, b)| a + b).collect();
        let peak = el.iter().chain(&er).fold(0.0f32, |m, v| m.max(v.abs()));
        let err = yl.iter().zip(&el).chain(yr.iter().zip(&er)).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        // within -100 dB of the output's peak (f32 FFTs)
        assert!(err / peak < 1e-5, "error {} of peak {}", err, peak);
    }

    #[test]
    fn crossfade_carries_the_history() {
        let len = 9000;
        let h1: Vec<f32> = (0..len).map(|t| if t % 1000 == 0 { 0.5 } else { 0.0 }).collect();
        let k1 = LlKernel::design(&[(0, 0, &h1), (1, 1, &h1)]);
        let k2 = LlKernel::design(&[(0, 0, &h1), (1, 1, &h1)]);
        let mut st = LlState::new(len);
        let mut y = Vec::new();
        for t in 0..30_000 {
            let x = if t < 5000 { ((t as f32) * 0.05).sin() } else { 0.0 };
            if t == 6000 {
                st.begin_fade();
            }
            let o = if t >= 6000 { st.tick(x, x, Some(&k2), Some(&k1)) } else { st.tick(x, x, Some(&k1), None) };
            y.push(if t >= 6000 { o[0][0] * 0.5 + o[1][0] * 0.5 } else { o[0][0] });
        }
        // the same kernel either side: the echo of the input before the swap still plays after it
        let tail: f32 = y[9000..13_000].iter().map(|v| v.abs()).fold(0.0, f32::max);
        assert!(tail > 0.3, "{tail}");
    }
}
