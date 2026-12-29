//! The waveshaper library: memoryless transfer curves with closed-form antiderivatives, run
//! through first-order antiderivative antialiasing (ADAA), plus the linear filter that keeps an
//! ADAA path flat and lets a dry path line up with it.
//!
//! Every curve `f` here passes through the origin with unit slope and never has a slope above 1
//! (Lipschitz 1): a curve can be placed inside a feedback loop of gain below 1 and the loop
//! stays stable at any drive, and a curve is transparent for small signals, so bands that each
//! run through one still sum flat when nothing is driven. Asymmetry comes from a bias: the
//! shaper evaluates `f(u + b) − f(b)`, which keeps the origin and the unit slope.
//!
//! ADAA: instead of `f(xₙ)` the shaper outputs the mean of `f` over the step from `xₙ₋₁` to
//! `xₙ`, `(F(xₙ) − F(xₙ₋₁)) / (xₙ − xₙ₋₁)`, which removes most aliasing of the curve's corners
//! at a fraction of the cost of more oversampling. Its linear part is a half-sample average
//! (`(xₙ + xₙ₋₁) / 2`), a gentle high-cut that [`AdaaEq`] undoes to within ±0.05 dB up to
//! 20 kHz at 2× and above. A dry path that must mix with an ADAA path runs through
//! [`AdaaLinear`], the same linear filter without the curve.
//!
//! [`Blend`] mixes up to three curves with weights (the Saturator's voicings are blends of
//! tanh, an asymmetric tanh and a cubic). Digital curves ([`Kind::Crush`], [`Kind::Wrap`]) have
//! no antiderivative that helps and run without ADAA.

#![allow(clippy::needless_range_loop, clippy::should_implement_trait)] // DSP index loops over parallel arrays read clearer; `next()` is a sample tick, not an iterator

/// A transfer curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// tanh: the classic smooth saturation.
    Tanh,
    /// Positive half tanh, negative half `tanh(k·u)/k`: clips `k` times earlier below zero
    /// (tube asymmetry, even harmonics). `k ≥ 1`.
    Asym(f32),
    /// Cubic soft clipper, flat from |u| = 1.5.
    Cubic,
    /// Hard clip at ±1.
    Hard,
    /// Arctangent, scaled to unit slope (softer knee than tanh, slower approach).
    Atan,
    /// u / √(1 + u²): very soft, long tail.
    Algebraic,
    /// u / (1 + |u|): the softest, odd-heavy far out.
    Rational,
    /// Linear up to `t` (0..1), then a tanh knee to 1.
    Knee(f32),
    /// sin(u): folds back past π/2.
    Sine,
    /// Triangle wave fold: linear to ±1, then folds back and forth.
    Fold,
    /// Two folds at different rates (a denser, buzzier fold).
    DoubleFold,
    /// sign(u)·(1 − e^−|u|): instant compression, fuzz.
    Fuzz,
    /// Diode pair with unequal knees: soft early above zero, `k` (< 1) times later below.
    Diode(f32),
    /// u − u⁵/5 up to |u| = 1, flat at 0.8 beyond: odd harmonics, a fat knee.
    Odd,
    /// Amplitude quantizer with `n` steps per unit (no ADAA).
    Crush(f32),
    /// Wrap-around overflow (no ADAA).
    Wrap,
}

const LN2: f64 = std::f64::consts::LN_2;
const HALF_PI: f64 = std::f64::consts::FRAC_PI_2;

#[inline]
fn lncosh(u: f64) -> f64 {
    let a = u.abs();
    a + (-2.0 * a).exp().ln_1p() - LN2
}

#[inline]
fn tri(u: f64) -> f64 {
    let p = (u + 1.0).rem_euclid(4.0);
    1.0 - (p - 2.0).abs()
}

#[inline]
fn tri_int(u: f64) -> f64 {
    let p = (u + 1.0).rem_euclid(4.0);
    let g = if p <= 2.0 { p * p / 2.0 - p } else { 3.0 * p - p * p / 2.0 - 4.0 };
    g + 0.5
}

impl Kind {
    /// Whether ADAA applies (false for the digital curves).
    pub fn smooth(&self) -> bool {
        !matches!(self, Kind::Crush(_) | Kind::Wrap)
    }

    /// The curve.
    #[inline]
    pub fn f(&self, u: f64) -> f64 {
        match *self {
            Kind::Tanh => u.tanh(),
            Kind::Asym(k) => {
                let k = (k as f64).max(1.0);
                if u >= 0.0 {
                    u.tanh()
                } else {
                    (k * u).tanh() / k
                }
            }
            Kind::Cubic => {
                let x = u / 1.5;
                if x.abs() <= 1.0 {
                    1.5 * (x - x * x * x / 3.0)
                } else {
                    x.signum()
                }
            }
            Kind::Hard => u.clamp(-1.0, 1.0),
            Kind::Atan => (HALF_PI * u).atan() / HALF_PI,
            Kind::Algebraic => u / (1.0 + u * u).sqrt(),
            Kind::Rational => u / (1.0 + u.abs()),
            Kind::Knee(t) => {
                let t = (t as f64).clamp(0.0, 0.99);
                let a = u.abs();
                if a <= t {
                    u
                } else {
                    u.signum() * (t + (1.0 - t) * ((a - t) / (1.0 - t)).tanh())
                }
            }
            Kind::Sine => u.sin(),
            Kind::Fold => tri(u),
            Kind::DoubleFold => (tri(u) + 0.5 * tri(3.0 * u)) / 2.5,
            Kind::Fuzz => u.signum() * (1.0 - (-u.abs()).exp()),
            Kind::Diode(k) => {
                let k = (k as f64).clamp(0.05, 1.0);
                if u >= 0.0 {
                    1.0 - (-u).exp()
                } else {
                    -(1.0 - (k * u).exp()) / k
                }
            }
            Kind::Odd => {
                if u.abs() <= 1.0 {
                    u - u.powi(5) / 5.0
                } else {
                    0.8 * u.signum()
                }
            }
            Kind::Crush(n) => {
                let n = (n as f64).max(1.0);
                (u.clamp(-1.0, 1.0) * n).round() / n
            }
            Kind::Wrap => (u + 1.0).rem_euclid(2.0) - 1.0,
        }
    }

    /// The antiderivative, F(0) = 0.
    #[inline]
    pub fn big_f(&self, u: f64) -> f64 {
        match *self {
            Kind::Tanh => lncosh(u),
            Kind::Asym(k) => {
                let k = (k as f64).max(1.0);
                if u >= 0.0 {
                    lncosh(u)
                } else {
                    lncosh(k * u) / (k * k)
                }
            }
            Kind::Cubic => {
                let x = u / 1.5;
                let a = x.abs();
                1.5 * if a <= 1.0 { 1.5 * (x * x / 2.0 - x * x * x * x / 12.0) } else { a - 0.375 }
            }
            Kind::Hard => {
                let a = u.abs();
                if a <= 1.0 {
                    u * u / 2.0
                } else {
                    a - 0.5
                }
            }
            Kind::Atan => {
                let a = HALF_PI;
                (u * (a * u).atan() - (a * a * u * u).ln_1p() / (2.0 * a)) / a
            }
            Kind::Algebraic => (1.0 + u * u).sqrt() - 1.0,
            Kind::Rational => {
                let a = u.abs();
                a - a.ln_1p()
            }
            Kind::Knee(t) => {
                let t = (t as f64).clamp(0.0, 0.99);
                let a = u.abs();
                if a <= t {
                    u * u / 2.0
                } else {
                    let w = 1.0 - t;
                    t * t / 2.0 + t * (a - t) + w * w * lncosh((a - t) / w)
                }
            }
            Kind::Sine => 1.0 - u.cos(),
            Kind::Fold => tri_int(u),
            Kind::DoubleFold => (tri_int(u) + 0.5 * tri_int(3.0 * u) / 3.0) / 2.5,
            Kind::Fuzz => {
                let a = u.abs();
                a + (-a).exp() - 1.0
            }
            Kind::Diode(k) => {
                let k = (k as f64).clamp(0.05, 1.0);
                if u >= 0.0 {
                    u + (-u).exp() - 1.0
                } else {
                    -(u - (k * u).exp() / k + 1.0 / k) / k
                }
            }
            Kind::Odd => {
                let a = u.abs();
                if a <= 1.0 {
                    u * u / 2.0 - u.powi(6) / 30.0
                } else {
                    0.5 - 1.0 / 30.0 + 0.8 * (a - 1.0)
                }
            }
            // not used (no ADAA); a plain ramp keeps the type total
            Kind::Crush(_) | Kind::Wrap => u * u / 2.0,
        }
    }
}

/// Up to three curves mixed by weight (weights should sum to 1 for unit slope).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blend {
    pub parts: [(Kind, f32); 3],
    pub n: usize,
}

impl Blend {
    pub const fn one(k: Kind) -> Self {
        Blend { parts: [(k, 1.0), (Kind::Tanh, 0.0), (Kind::Tanh, 0.0)], n: 1 }
    }
    pub const fn two(a: Kind, wa: f32, b: Kind, wb: f32) -> Self {
        Blend { parts: [(a, wa), (b, wb), (Kind::Tanh, 0.0)], n: 2 }
    }
    pub const fn three(a: (Kind, f32), b: (Kind, f32), c: (Kind, f32)) -> Self {
        Blend { parts: [a, b, c], n: 3 }
    }
    /// Whether ADAA applies (every part is smooth).
    pub fn smooth(&self) -> bool {
        self.parts[..self.n].iter().all(|(k, _)| k.smooth())
    }
    #[inline]
    pub fn f(&self, u: f64) -> f64 {
        self.evaluate(u, Kind::f)
    }
    #[inline]
    pub fn big_f(&self, u: f64) -> f64 {
        self.evaluate(u, Kind::big_f)
    }

    /// Tanh and Asym evaluate exactly the same expression on the nonnegative half, for
    /// both the curve and its antiderivative. A mixed shape need only evaluate it once.
    /// Keep each multiply and sum in its original order: do not combine the weights.
    #[inline]
    fn evaluate(&self, u: f64, eval: impl Fn(&Kind, f64) -> f64) -> f64 {
        let mut y = 0.0;
        if self.n > 1 && u >= 0.0 {
            let mut common = None;
            for (k, w) in &self.parts[..self.n] {
                if *w != 0.0 {
                    let v = if matches!(k, Kind::Tanh | Kind::Asym(_)) { *common.get_or_insert_with(|| eval(k, u)) } else { eval(k, u) };
                    y += *w as f64 * v;
                }
            }
        } else {
            // Keep the single-curve and negative-half paths unchanged; Asym's negative
            // expression is not interchangeable with Tanh's.
            for (k, w) in &self.parts[..self.n] {
                if *w != 0.0 {
                    y += *w as f64 * eval(k, u);
                }
            }
        }
        y
    }
}

impl Default for Blend {
    fn default() -> Self {
        Blend::one(Kind::Tanh)
    }
}

/// One channel of a curve with ADAA. `gen` tells it when the curve changed (its cached
/// antiderivative is then recomputed).
#[derive(Clone, Copy, Debug, Default)]
pub struct Shaper {
    x1: f64,
    f1: f64,
    gen: u32,
    primed: bool,
}

impl Shaper {
    pub fn reset(&mut self) {
        *self = Shaper::default();
    }

    /// `f(u + bias) − f(bias)` averaged over the step from the previous input (ADAA) when
    /// `adaa` is on and the curve is smooth, else evaluated directly.
    #[inline]
    pub fn tick(&mut self, c: &Blend, gen: u32, u: f32, bias: f32, adaa: bool) -> f32 {
        let x = (u + bias) as f64;
        let fb = if bias != 0.0 { c.f(bias as f64) } else { 0.0 };
        if !adaa || !c.smooth() {
            self.x1 = x;
            self.primed = false;
            return (c.f(x) - fb) as f32;
        }
        if !self.primed || self.gen != gen {
            if !self.primed {
                self.x1 = bias as f64;
            }
            self.f1 = c.big_f(self.x1);
            self.gen = gen;
            self.primed = true;
        }
        let dx = x - self.x1;
        let fx = c.big_f(x);
        let y = if dx.abs() > 1e-5 { (fx - self.f1) / dx } else { c.f(0.5 * (x + self.x1)) };
        self.x1 = x;
        self.f1 = fx;
        (y - fb) as f32
    }
}

/// Taps of the symmetric 5-tap filter that undoes ADAA's half-sample average up to 20 kHz at
/// a high rate of `hsr` (least squares on 0..20 kHz; DC gain exactly 1). Off-thread or in
/// `prepare` (a few hundred cosines).
pub fn adaa_eq_taps(hsr: f32) -> [f32; 3] {
    let w_top = std::f64::consts::TAU * 20_000.0f64.min(0.45 * hsr as f64) / hsr as f64;
    // H(w) = cos(w/2) · (c0 + 2c1 cos w + 2c2 cos 2w), c0 = 1 − 2c1 − 2c2; fit H = 1
    // residual r = cos(w/2)·(1 + 2c1 (cos w − 1) + 2c2 (cos 2w − 1)) − 1, linear in c1, c2
    let (mut a11, mut a12, mut a22, mut b1, mut b2) = (0f64, 0f64, 0f64, 0f64, 0f64);
    let n = 400;
    for i in 0..=n {
        let w = w_top * i as f64 / n as f64;
        let h = (w / 2.0).cos();
        let p = 2.0 * h * (w.cos() - 1.0);
        let q = 2.0 * h * ((2.0 * w).cos() - 1.0);
        let e = 1.0 - h;
        a11 += p * p;
        a12 += p * q;
        a22 += q * q;
        b1 += p * e;
        b2 += q * e;
    }
    let det = a11 * a22 - a12 * a12;
    let (c1, c2) = if det.abs() > 1e-30 { ((b1 * a22 - b2 * a12) / det, (a11 * b2 - a12 * b1) / det) } else { (0.0, 0.0) };
    [(1.0 - 2.0 * c1 - 2.0 * c2) as f32, c1 as f32, c2 as f32]
}

/// The correction after an ADAA curve (2 samples of delay).
#[derive(Clone, Copy, Debug, Default)]
pub struct AdaaEq {
    z: [f32; 4],
}

impl AdaaEq {
    #[inline]
    pub fn tick(&mut self, t: &[f32; 3], x: f32) -> f32 {
        // symmetric taps [c2, c1, c0, c1, c2] over x, z1 .. z4
        let [z1, z2, z3, z4] = self.z;
        let y = t[2] * (x + z4) + t[1] * (z1 + z3) + t[0] * z2;
        self.z = [x, z1, z2, z3];
        y
    }
    pub fn reset(&mut self) {
        self.z = [0.0; 4];
    }
}

/// What an ADAA curve plus [`AdaaEq`] does to a signal that stays in the curve's linear part:
/// the half-sample average and the correction. A dry path runs through this to line up with
/// an ADAA path, sample for sample.
#[derive(Clone, Copy, Debug, Default)]
pub struct AdaaLinear {
    prev: f32,
    eq: AdaaEq,
}

impl AdaaLinear {
    #[inline]
    pub fn tick(&mut self, t: &[f32; 3], x: f32) -> f32 {
        let a = 0.5 * (x + self.prev);
        self.prev = x;
        self.eq.tick(t, a)
    }
    pub fn reset(&mut self) {
        *self = AdaaLinear::default();
    }
}

/// Samples of delay of [`AdaaLinear`] (and of an ADAA curve plus [`AdaaEq`]) at the rate they
/// run at.
pub const ADAA_DELAY: f32 = 2.5;

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Kind; 14] = [
        Kind::Tanh,
        Kind::Asym(2.0),
        Kind::Cubic,
        Kind::Hard,
        Kind::Atan,
        Kind::Algebraic,
        Kind::Rational,
        Kind::Knee(0.6),
        Kind::Sine,
        Kind::Fold,
        Kind::DoubleFold,
        Kind::Fuzz,
        Kind::Diode(0.5),
        Kind::Odd,
    ];

    // The exact pre-memoization evaluation, including the initial +0 and each multiply/add.
    fn reference(c: &Blend, u: f64, integral: bool) -> f64 {
        let mut y = 0.0;
        for (k, w) in &c.parts[..c.n] {
            if *w != 0.0 {
                y += *w as f64 * if integral { k.big_f(u) } else { k.f(u) };
            }
        }
        y
    }

    // The original ADAA state machine with the unmemoized Blend evaluation.
    fn reference_tick(s: &mut Shaper, c: &Blend, gen: u32, u: f32, bias: f32, adaa: bool) -> f32 {
        let x = (u + bias) as f64;
        let fb = if bias != 0.0 { reference(c, bias as f64, false) } else { 0.0 };
        if !adaa || !c.smooth() {
            s.x1 = x;
            s.primed = false;
            return (reference(c, x, false) - fb) as f32;
        }
        if !s.primed || s.gen != gen {
            if !s.primed {
                s.x1 = bias as f64;
            }
            s.f1 = reference(c, s.x1, true);
            s.gen = gen;
            s.primed = true;
        }
        let dx = x - s.x1;
        let fx = reference(c, x, true);
        let y = if dx.abs() > 1e-5 { (fx - s.f1) / dx } else { reference(c, 0.5 * (x + s.x1), false) };
        s.x1 = x;
        s.f1 = fx;
        (y - fb) as f32
    }

    #[test]
    fn shared_positive_curves_match_unmemoized_bits() {
        use crate::dsp::suite::forge::shapes::SHAPES;
        let mut blends: Vec<Blend> = SHAPES.iter().map(|s| s.blend).collect();
        blends.extend(ALL.into_iter().map(Blend::one));
        blends.extend([
            Blend::two(Kind::Asym(1.3), 0.7, Kind::Tanh, 0.3),
            Blend::two(Kind::Tanh, 0.7, Kind::Asym(1.3), 0.3),
            Blend::three((Kind::Asym(1.3), 0.2), (Kind::Cubic, 0.3), (Kind::Asym(2.1), 0.5)),
            Blend::three((Kind::Tanh, 0.0), (Kind::Asym(2.0), 0.5), (Kind::Tanh, 0.5)),
            Blend::two(Kind::Tanh, 0.0, Kind::Asym(1.3), 0.0),
        ]);
        let signed_edges = [-100.0, -1e-6, -1e-20, -0.0, 0.0, 1e-20, 1e-6, 100.0];
        for c in &blends {
            for u in signed_edges.into_iter().chain((-2048..=2048).map(|i| i as f64 / 127.0)) {
                assert_eq!(c.f(u).to_bits(), reference(c, u, false).to_bits(), "curve {c:?}, {u}");
                assert_eq!(c.big_f(u).to_bits(), reference(c, u, true).to_bits(), "integral {c:?}, {u}");
            }
        }
        // Exercise the same Shaper through smooth/digital, tiny/ordinary steps, changing
        // bias and generations, and ADAA on/off transitions; compare output AND state bits.
        let (mut got, mut want) = (Shaper::default(), Shaper::default());
        for i in 0..12_000 {
            let gen = (i / 97) as u32;
            let c = &blends[gen as usize % blends.len()];
            let u = if i % 7 == 0 { 0.0 } else { (i as f32 * 0.017).sin() * 2.0 };
            let bias = if i % 11 == 0 { -0.0 } else { (i as f32 * 0.003).cos() * 0.25 };
            let adaa = i % 401 < 300;
            let a = got.tick(c, gen, u, bias, adaa);
            let b = reference_tick(&mut want, c, gen, u, bias, adaa);
            assert_eq!(a.to_bits(), b.to_bits(), "tick {i}, {c:?}");
            assert_eq!(got.x1.to_bits(), want.x1.to_bits());
            assert_eq!(got.f1.to_bits(), want.f1.to_bits());
            assert_eq!((got.primed, got.gen), (want.primed, want.gen));
        }
    }

    #[test]
    fn curves_have_unit_slope_and_lipschitz_one() {
        for k in ALL {
            assert!(k.f(0.0).abs() < 1e-12, "{k:?} f(0)");
            let s0 = (k.f(1e-6) - k.f(-1e-6)) / 2e-6;
            assert!((s0 - 1.0).abs() < 1e-3, "{k:?} slope at 0: {s0}");
            let mut u = -12.0;
            while u < 12.0 {
                let s = (k.f(u + 1e-5) - k.f(u)) / 1e-5;
                assert!(s.abs() <= 1.0 + 1e-3, "{k:?} slope {s} at {u}");
                u += 0.0137;
            }
        }
    }

    #[test]
    fn antiderivatives_match_the_curves() {
        for k in ALL {
            assert!(k.big_f(0.0).abs() < 1e-12, "{k:?} F(0)");
            // (off the corners, where the derivative jumps)
            let mut u = -9.0123;
            while u < 9.0 {
                let h = 1e-4;
                let d = (k.big_f(u + h) - k.big_f(u - h)) / (2.0 * h);
                assert!((d - k.f(u)).abs() < 1e-5, "{k:?} at {u}: F' {d} f {}", k.f(u));
                u += 0.0731;
            }
        }
    }

    #[test]
    fn adaa_follows_slow_signals_and_stays_bounded() {
        for k in ALL {
            let c = Blend::one(k);
            let mut s = Shaper::default();
            let mut worst = 0f32;
            for i in 0..4000 {
                let u = 3.0 * (i as f32 * 0.001).sin();
                let y = s.tick(&c, 0, u, 0.0, true);
                // ADAA = f at the midpoint for slow input
                let um = 3.0 * ((i as f32 - 0.5) * 0.001).sin();
                worst = worst.max((y - k.f(um as f64) as f32).abs());
                assert!(y.abs() <= 1.0001 * 3.0);
            }
            assert!(worst < 2e-3, "{k:?} {worst}");
        }
    }

    #[test]
    fn bias_keeps_the_origin() {
        let c = Blend::one(Kind::Tanh);
        let mut s = Shaper::default();
        for _ in 0..10 {
            assert!(s.tick(&c, 0, 0.0, 0.4, true).abs() < 1e-6);
        }
    }

    #[test]
    fn eq_flattens_the_adaa_average() {
        for hsr in [88_200.0f32, 96_000.0, 192_000.0, 384_000.0] {
            let t = adaa_eq_taps(hsr);
            assert!((t[0] + 2.0 * t[1] + 2.0 * t[2] - 1.0).abs() < 1e-6);
            let mut f = 20.0;
            while f <= 20_000.0 {
                let w = std::f64::consts::TAU * f / hsr as f64;
                let h = (w / 2.0).cos() * (t[0] as f64 + 2.0 * t[1] as f64 * w.cos() + 2.0 * t[2] as f64 * (2.0 * w).cos());
                let db = 20.0 * h.abs().log10();
                assert!(db.abs() < 0.05, "{hsr}: {f} Hz {db} dB");
                f *= 1.1;
            }
            // the filter itself does what the formula says
            let mut lin = AdaaLinear::default();
            let x: Vec<f32> = (0..4000).map(|i| (std::f32::consts::TAU * 15_000.0 * i as f32 / hsr).sin()).collect();
            let y: Vec<f32> = x.iter().map(|&v| lin.tick(&t, v)).collect();
            let e = |s: &[f32]| s[1000..].iter().map(|v| v * v).sum::<f32>();
            assert!((10.0 * (e(&y) / e(&x)).log10()).abs() < 0.06, "{hsr}");
        }
    }
}
