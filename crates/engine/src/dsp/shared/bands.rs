//! Phase-coherent band splitting: 2 to 6 bands at slopes of 6 to 48 dB/oct whose sum is flat,
//! plus the f64 filter sections it is built from (also handy for any filter that must run at a
//! high oversampled rate, where f32 coefficients lose the low frequencies).
//!
//! **Crossovers** pair a low-pass and a high-pass of the same analog prototype through the same
//! bilinear transform, so the analog identities hold exactly in the digital domain:
//!
//! | slope | prototype | low + high |
//! |---|---|---|
//! | 6, 18, 30, 42 dB/oct | Butterworth of order 1, 3, 5, 7 | an all-pass (identity at 6) |
//! | 12, 24, 36, 48 dB/oct | Linkwitz-Riley 2, 4, 6, 8 (a Butterworth squared) | an all-pass (high band inverted at 12 and 36) |
//!
//! A split into `n` bands cascades `n − 1` crossovers (each splits what is above the previous
//! one) and runs every band through the all-passes of the crossovers above its own, so all
//! bands share one phase and the sum is the input through the chain of all-passes: flat in
//! magnitude for any spacing and slope (Linkwitz; Rane note 160). A dry path that must blend
//! with the bands runs through [`DryMatch`], the same chain of all-passes, so no blend cuts a
//! notch at a crossover.
//!
//! [`Topology::Complementary`] splits by subtraction instead (each band is what the low-pass
//! of the next crossover takes from the rest): the bands then sum to the input itself, with no
//! phase turn at all (zero latency, nothing changes until a band's gain moves), at the cost of
//! a gentle +3.5 dB shoulder in the band above each crossover.
//!
//! Everything runs in f64 (crossovers at 20 Hz on a 16× oversampled 192 kHz signal sit very
//! close to the unit circle) and allocates nothing.

#![allow(clippy::needless_range_loop, clippy::should_implement_trait)] // DSP index loops over parallel arrays read clearer; `next()` is a sample tick, not an iterator

use std::f64::consts::PI;

/// Most bands of a [`Splitter`].
pub const MAX_BANDS: usize = 6;
/// The slopes on offer, dB/oct, in [`slope`] index order.
pub const SLOPES: [u32; 8] = [6, 12, 18, 24, 30, 36, 42, 48];
/// The slope names for a choice row.
pub const SLOPE_NAMES: [&str; 8] = ["6 dB", "12 dB", "18 dB", "24 dB", "30 dB", "36 dB", "42 dB", "48 dB"];

/// Filter types of a [`Bq`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ft {
    Lowpass,
    Highpass,
    Allpass,
    /// Constant 0 dB peak gain band-pass.
    Bandpass,
    Notch,
    Peak,
    LowShelf,
    HighShelf,
    /// First-order sections (Q ignored).
    Lowpass1,
    Highpass1,
    Allpass1,
}

/// Biquad in f64, transposed direct form II, RBJ formulas (bilinear transform with the
/// frequency pre-warped). Coefficients can change while it runs.
#[derive(Clone, Copy, Debug)]
pub struct Bq {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Default for Bq {
    fn default() -> Self {
        Bq { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, z1: 0.0, z2: 0.0 }
    }
}

impl Bq {
    pub fn new(t: Ft, f: f64, q: f64, gain_db: f64, sr: f64) -> Self {
        let mut b = Bq::default();
        b.set(t, f, q, gain_db, sr);
        b
    }

    pub fn set(&mut self, t: Ft, f: f64, q: f64, gain_db: f64, sr: f64) {
        let f = f.clamp(1.0, sr * 0.49);
        let w = 2.0 * PI * f / sr;
        let (sw, cw) = w.sin_cos();
        let q = q.max(0.025);
        let alpha = sw / (2.0 * q);
        let a = 10f64.powf(gain_db / 40.0);
        let k = 1.0 / (w / 2.0).tan();
        let (b0, b1, b2, a0, a1, a2) = match t {
            Ft::Lowpass => ((1.0 - cw) / 2.0, 1.0 - cw, (1.0 - cw) / 2.0, 1.0 + alpha, -2.0 * cw, 1.0 - alpha),
            Ft::Highpass => ((1.0 + cw) / 2.0, -(1.0 + cw), (1.0 + cw) / 2.0, 1.0 + alpha, -2.0 * cw, 1.0 - alpha),
            Ft::Allpass => (1.0 - alpha, -2.0 * cw, 1.0 + alpha, 1.0 + alpha, -2.0 * cw, 1.0 - alpha),
            Ft::Bandpass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cw, 1.0 - alpha),
            Ft::Notch => (1.0, -2.0 * cw, 1.0, 1.0 + alpha, -2.0 * cw, 1.0 - alpha),
            Ft::Peak => (1.0 + alpha * a, -2.0 * cw, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cw, 1.0 - alpha / a),
            Ft::LowShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cw + s),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cw),
                    a * ((a + 1.0) - (a - 1.0) * cw - s),
                    (a + 1.0) + (a - 1.0) * cw + s,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cw),
                    (a + 1.0) + (a - 1.0) * cw - s,
                )
            }
            Ft::HighShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cw + s),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cw),
                    a * ((a + 1.0) + (a - 1.0) * cw - s),
                    (a + 1.0) - (a - 1.0) * cw + s,
                    2.0 * ((a - 1.0) - (a + 1.0) * cw),
                    (a + 1.0) - (a - 1.0) * cw - s,
                )
            }
            // first order: 1/(1+s), s/(1+s), (1−s)/(1+s) with s = k(1−z⁻¹)/(1+z⁻¹)
            Ft::Lowpass1 => (1.0, 1.0, 0.0, 1.0 + k, 1.0 - k, 0.0),
            Ft::Highpass1 => (k, -k, 0.0, 1.0 + k, 1.0 - k, 0.0),
            Ft::Allpass1 => (1.0 - k, 1.0 + k, 0.0, 1.0 + k, 1.0 - k, 0.0),
        };
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }

    #[inline(always)]
    pub fn tick(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        if self.z1.abs() < 1e-30 {
            self.z1 = 0.0;
        }
        if self.z2.abs() < 1e-30 {
            self.z2 = 0.0;
        }
        y
    }

    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    /// Magnitude in dB at `f`.
    pub fn response_db(&self, f: f64, sr: f64) -> f64 {
        let w = 2.0 * PI * f / sr;
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = -(self.b1 * s1 + self.b2 * s2);
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = -(self.a1 * s1 + self.a2 * s2);
        10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di)).max(1e-300).log10()
    }
}

/// One section of a prototype: first order, or second order with this Q.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sec {
    First,
    Second(f64),
}

/// Most sections in one crossover filter (LR8: 4) or its all-pass (2).
const MAX_SEC: usize = 4;

/// A slope's design: low-pass sections, high-band sign, all-pass sections of the sum.
struct Design {
    lp: &'static [Sec],
    invert: bool,
    ap: &'static [Sec],
}

use Sec::{First as F1, Second as S2};

// Butterworth quadratic-factor Qs (1 / (2 cos θ))
const Q3: f64 = 1.0;
const Q5A: f64 = 0.618_033_988_749_894_8;
#[allow(clippy::approx_constant)] // a Butterworth Q (1 / (2 cos 72°)) that happens to equal the golden ratio
const Q5B: f64 = 1.618_033_988_749_895;
const Q7A: f64 = 0.554_958_132_087_371_2;
const Q7B: f64 = 0.801_937_735_804_838_3;
const Q7C: f64 = 2.246_979_603_717_467;
const Q2: f64 = std::f64::consts::FRAC_1_SQRT_2;
const Q4A: f64 = 0.541_196_100_146_197;
const Q4B: f64 = 1.306_562_964_876_376_6;

fn design(slope: usize) -> Design {
    match slope.min(7) {
        0 => Design { lp: &[F1], invert: false, ap: &[] },
        1 => Design { lp: &[F1, F1], invert: true, ap: &[F1] },
        2 => Design { lp: &[F1, S2(Q3)], invert: false, ap: &[S2(Q3)] },
        3 => Design { lp: &[S2(Q2), S2(Q2)], invert: false, ap: &[S2(Q2)] },
        4 => Design { lp: &[F1, S2(Q5A), S2(Q5B)], invert: false, ap: &[S2(Q5A)] },
        5 => Design { lp: &[F1, S2(Q3), F1, S2(Q3)], invert: true, ap: &[F1, S2(Q3)] },
        6 => Design { lp: &[F1, S2(Q7A), S2(Q7B), S2(Q7C)], invert: false, ap: &[S2(Q7A), S2(Q7C)] },
        _ => Design { lp: &[S2(Q4A), S2(Q4B), S2(Q4A), S2(Q4B)], invert: false, ap: &[S2(Q4A), S2(Q4B)] },
    }
}

/// The index of the slope in [`SLOPES`] nearest to `db_per_oct`.
pub fn slope(db_per_oct: f32) -> usize {
    let mut best = 0;
    for (i, s) in SLOPES.iter().enumerate() {
        if (*s as f32 - db_per_oct).abs() < (SLOPES[best] as f32 - db_per_oct).abs() {
            best = i;
        }
    }
    best
}

/// A chain of up to four sections.
#[derive(Clone, Copy, Debug, Default)]
struct Chain {
    s: [Bq; MAX_SEC],
    n: usize,
}

impl Chain {
    fn set(&mut self, secs: &[Sec], t2: Ft, t1: Ft, f: f64, sr: f64) {
        self.n = secs.len();
        for (b, s) in self.s.iter_mut().zip(secs) {
            match s {
                Sec::First => b.set(t1, f, 0.707, 0.0, sr),
                Sec::Second(q) => b.set(t2, f, *q, 0.0, sr),
            }
        }
    }
    #[inline(always)]
    fn run(&mut self, mut x: f64) -> f64 {
        for b in &mut self.s[..self.n] {
            x = b.tick(x);
        }
        x
    }
    fn reset(&mut self) {
        for b in &mut self.s {
            b.reset();
        }
    }
}

/// One crossover of one channel.
#[derive(Clone, Copy, Debug, Default)]
pub struct Crossover {
    lp: Chain,
    hp: Chain,
    invert: bool,
}

impl Crossover {
    /// Sets frequency and slope (index into [`SLOPES`]); state is kept, so it can glide.
    pub fn set(&mut self, f: f64, slope: usize, sr: f64) {
        let d = design(slope);
        self.lp.set(d.lp, Ft::Lowpass, Ft::Lowpass1, f, sr);
        self.hp.set(d.lp, Ft::Highpass, Ft::Highpass1, f, sr);
        self.invert = d.invert;
    }
    /// (low, high); `low + high` is `x` through [`CrossoverAllpass`] at the same setting.
    #[inline(always)]
    pub fn split(&mut self, x: f64) -> (f64, f64) {
        let lo = self.lp.run(x);
        let hi = self.hp.run(x);
        (lo, if self.invert { -hi } else { hi })
    }
    /// The low-pass alone (for complementary splits).
    #[inline(always)]
    pub fn low(&mut self, x: f64) -> f64 {
        self.lp.run(x)
    }
    pub fn reset(&mut self) {
        self.lp.reset();
        self.hp.reset();
    }
}

/// The all-pass a [`Crossover`]'s sum equals.
#[derive(Clone, Copy, Debug, Default)]
pub struct CrossoverAllpass(Chain);

impl CrossoverAllpass {
    pub fn set(&mut self, f: f64, slope: usize, sr: f64) {
        let d = design(slope);
        self.0.set(d.ap, Ft::Allpass, Ft::Allpass1, f, sr);
    }
    #[inline(always)]
    pub fn run(&mut self, x: f64) -> f64 {
        self.0.run(x)
    }
    pub fn reset(&mut self) {
        self.0.reset();
    }
    /// Magnitude in dB at `f` (0 for an all-pass, up to rounding).
    pub fn response_db(&self, f: f64, sr: f64) -> f64 {
        self.0.s[..self.0.n].iter().map(|b| b.response_db(f, sr)).sum()
    }
}

/// How a [`Splitter`] splits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Topology {
    /// Cascaded crossovers with all-pass compensation: bands sum to an all-pass.
    #[default]
    Coherent,
    /// Split by subtraction: bands sum to the input itself.
    Complementary,
}

/// One channel of a 1..=6 band split.
#[derive(Clone, Copy, Debug, Default)]
pub struct Splitter {
    n: usize,
    topo: Topology,
    xo: [Crossover; MAX_BANDS - 1],
    /// comp[b][j]: band b through the all-pass of crossover b + 1 + j
    comp: [[CrossoverAllpass; MAX_BANDS - 2]; MAX_BANDS - 2],
}

impl Splitter {
    /// `freqs[..bands − 1]` ascending (Hz), `slope` index into [`SLOPES`].
    pub fn set(&mut self, bands: usize, freqs: &[f64], slope: usize, topo: Topology, sr: f64) {
        self.n = bands.clamp(1, MAX_BANDS);
        self.topo = topo;
        for k in 0..self.n - 1 {
            self.xo[k].set(freqs[k], slope, sr);
        }
        for b in 0..self.n.saturating_sub(2) {
            for j in 0..self.n - 2 - b {
                self.comp[b][j].set(freqs[b + 1 + j], slope, sr);
            }
        }
    }

    pub fn bands(&self) -> usize {
        self.n
    }

    /// Splits one sample into `out[..bands]`, lowest first.
    #[inline]
    pub fn split(&mut self, x: f64, out: &mut [f64; MAX_BANDS]) {
        let n = self.n;
        if n == 1 {
            out[0] = x;
            return;
        }
        let mut rest = x;
        match self.topo {
            Topology::Coherent => {
                for k in 0..n - 1 {
                    let (lo, hi) = self.xo[k].split(rest);
                    out[k] = lo;
                    rest = hi;
                }
                out[n - 1] = rest;
                for b in 0..n - 2 {
                    let mut v = out[b];
                    for j in 0..n - 2 - b {
                        v = self.comp[b][j].run(v);
                    }
                    out[b] = v;
                }
            }
            Topology::Complementary => {
                for k in 0..n - 1 {
                    let lo = self.xo[k].low(rest);
                    out[k] = lo;
                    rest -= lo;
                }
                out[n - 1] = rest;
            }
        }
    }

    pub fn reset(&mut self) {
        for x in &mut self.xo {
            x.reset();
        }
        for row in &mut self.comp {
            for a in row {
                a.reset();
            }
        }
    }
}

/// The phase a [`Splitter`]'s band sum has, for a dry path: the all-passes of every crossover
/// ([`Topology::Coherent`]); the identity for [`Topology::Complementary`].
#[derive(Clone, Copy, Debug, Default)]
pub struct DryMatch {
    n: usize,
    ap: [CrossoverAllpass; MAX_BANDS - 1],
}

impl DryMatch {
    pub fn set(&mut self, bands: usize, freqs: &[f64], slope: usize, topo: Topology, sr: f64) {
        self.n = if topo == Topology::Coherent { bands.clamp(1, MAX_BANDS) - 1 } else { 0 };
        for k in 0..self.n {
            self.ap[k].set(freqs[k], slope, sr);
        }
    }
    #[inline]
    pub fn run(&mut self, mut x: f64) -> f64 {
        for a in &mut self.ap[..self.n] {
            x = a.run(x);
        }
        x
    }
    pub fn reset(&mut self) {
        for a in &mut self.ap {
            a.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gain (dB) of `f` for a sine at `hz`, after it settles.
    fn gain_db(sr: f64, hz: f64, mut f: impl FnMut(f64) -> f64) -> f64 {
        let n = (sr * 0.5).max(200.0 * sr / hz) as usize;
        let (mut e_in, mut e_out) = (0.0, 0.0);
        for i in 0..n {
            let x = (2.0 * PI * hz * i as f64 / sr).sin();
            let y = f(x);
            if i > n / 2 {
                e_in += x * x;
                e_out += y * y;
            }
        }
        10.0 * (e_out / e_in).log10()
    }

    const FREQS: [f64; 5] = [60.0, 180.0, 700.0, 2_500.0, 8_000.0];

    #[test]
    fn bands_sum_to_an_allpass_for_every_slope_count_and_rate() {
        for sr in [44_100.0, 768_000.0] {
            for slope in 0..SLOPES.len() {
                // the all-pass is flat
                let mut ap = CrossoverAllpass::default();
                ap.set(700.0, slope, sr);
                for hz in [10.0, 300.0, 700.0, 5_000.0, 20_000.0] {
                    assert!(ap.response_db(hz, sr).abs() < 1e-6, "slope {} {hz}", SLOPES[slope]);
                }
                for bands in 1..=MAX_BANDS {
                    for topo in [Topology::Coherent, Topology::Complementary] {
                        let (mut s, mut m) = (Splitter::default(), DryMatch::default());
                        s.set(bands, &FREQS, slope, topo, sr);
                        m.set(bands, &FREQS, slope, topo, sr);
                        let mut out = [0.0; MAX_BANDS];
                        let mut g = 7u32;
                        let mut worst = 0f64;
                        for _ in 0..3000 {
                            g = g.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                            let x = (g >> 8) as f64 / (1u32 << 24) as f64 - 0.5;
                            s.split(x, &mut out);
                            worst = worst.max((out[..bands].iter().sum::<f64>() - m.run(x)).abs());
                        }
                        assert!(worst < 1e-9, "{sr} slope {} bands {bands} {topo:?}: {worst}", SLOPES[slope]);
                    }
                }
            }
        }
        // and a sine through a 6-band split at 24 dB/oct comes out at its level
        let sr = 48_000.0;
        for hz in [40.0, 180.0, 1_000.0, 12_000.0] {
            let mut s = Splitter::default();
            s.set(6, &FREQS, 3, Topology::Coherent, sr);
            let mut out = [0.0; MAX_BANDS];
            let g = gain_db(sr, hz, |x| {
                s.split(x, &mut out);
                out.iter().sum()
            });
            assert!(g.abs() < 0.02, "{hz}: {g}");
        }
    }

    #[test]
    fn complementary_sum_is_the_input_and_dry_match_follows_coherent() {
        let sr = 48_000.0;
        let mut g = 1u32;
        let mut noise = || {
            g = g.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (g >> 8) as f64 / (1u32 << 24) as f64 - 0.5
        };
        for slope in 0..SLOPES.len() {
            let (mut c, mut d, mut m) = (Splitter::default(), Splitter::default(), DryMatch::default());
            c.set(4, &FREQS, slope, Topology::Complementary, sr);
            d.set(4, &FREQS, slope, Topology::Coherent, sr);
            m.set(4, &FREQS, slope, Topology::Coherent, sr);
            let mut out = [0.0; MAX_BANDS];
            let (mut w1, mut w2) = (0f64, 0f64);
            for _ in 0..20_000 {
                let x = noise();
                c.split(x, &mut out);
                w1 = w1.max((out[..4].iter().sum::<f64>() - x).abs());
                d.split(x, &mut out);
                w2 = w2.max((out[..4].iter().sum::<f64>() - m.run(x)).abs());
            }
            assert!(w1 < 1e-12 && w2 < 1e-9, "slope {} {w1} {w2}", SLOPES[slope]);
        }
    }

    #[test]
    fn slopes_are_what_they_say() {
        let sr = 96_000.0;
        for (i, &s) in SLOPES.iter().enumerate() {
            let mut x = Crossover::default();
            x.set(1000.0, i, sr);
            // two and three octaves above the crossover, the low band falls by about the slope
            let g2 = gain_db(sr, 4000.0, |v| x.split(v).0);
            let g3 = gain_db(sr, 8000.0, |v| x.split(v).0);
            let per_oct = g2 - g3;
            assert!((per_oct - s as f64).abs() < 0.12 * s as f64 + 1.0, "{s} dB/oct measured {per_oct}");
        }
    }
}
