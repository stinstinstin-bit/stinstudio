//! Forge's 40 shapes in 7 families, built on the shared curve library
//! ([`crate::dsp::shared::shaper`]): each shape is a blend of curves plus how hard the signal
//! hits them, a bias that can follow the level (tube bloom), pre-/de-emphasis around the curve
//! (which frequencies hit it hardest), a top-end shelf that stays, and for the amps a cabinet
//! low-pass and mid notch.
//!
//! The five Saturator voicings (Tape, Console, Transformer, Triode, Pentode) are re-voiced here
//! from the Saturator's own table (`dsp/saturator.rs`, `voicing`); the Saturator itself is left
//! untouched (its Classic compat voice calls it directly). This is a private copy of those
//! numbers until the Saturator grows a shape-only entry point.
//!
//! Every shape is transparent for small signals at zero drive (unit slope, the emphasis undone
//! exactly), so bands that each run a shape still sum flat. Asymmetric shapes and rectifiers
//! make DC only in the distortion residual, which a 5 Hz high-pass removes without touching the
//! linear part.

use crate::dsp::shared::bands::{Bq, Ft};
use crate::dsp::shared::shaper::{Blend, Kind, Shaper};

pub const FAMILIES: [&str; 7] = ["Tube", "Tape", "Amp", "Iron", "Saturate", "Shape", "Digital"];

/// One shape's voicing.
#[derive(Clone, Copy, Debug)]
pub struct ShapeDef {
    pub name: &'static str,
    pub family: usize,
    pub blend: Blend,
    /// Level at the curve per unit of input (the stage's headroom).
    pub k: f32,
    /// Static bias and bias per unit of envelope (curve units).
    pub bias: f32,
    pub benv: f32,
    /// Pre-emphasis low shelf (dB, Hz) and high shelf (dB, Hz); undone after the curve.
    pub plo: (f32, f32),
    pub phi: (f32, f32),
    /// High shelf after the curve that stays (dB, Hz).
    pub soft: (f32, f32),
    /// Cabinet: low-pass Hz (0 = none) and a mid dip (Hz, dB).
    pub cab_lp: f32,
    pub notch: (f32, f32),
    /// Built-in rectification 0..1 (0.5 = half wave, 1 = full wave).
    pub rect: f32,
    /// Most drive into this shape, dB (folders stop earlier so full drive stays musical).
    pub max_db: f32,
}

const fn def(name: &'static str, family: usize, blend: Blend, k: f32) -> ShapeDef {
    ShapeDef {
        name,
        family,
        blend,
        k,
        bias: 0.0,
        benv: 0.0,
        plo: (0.0, 100.0),
        phi: (0.0, 3000.0),
        soft: (0.0, 10_000.0),
        cab_lp: 0.0,
        notch: (0.0, 0.0),
        rect: 0.0,
        max_db: 36.0,
    }
}

const fn bias(mut d: ShapeDef, b: f32, benv: f32) -> ShapeDef {
    d.bias = b;
    d.benv = benv;
    d
}
const fn emph(mut d: ShapeDef, plo: (f32, f32), phi: (f32, f32)) -> ShapeDef {
    d.plo = plo;
    d.phi = phi;
    d
}
const fn soft(mut d: ShapeDef, s: (f32, f32)) -> ShapeDef {
    d.soft = s;
    d
}
const fn cab(mut d: ShapeDef, lp: f32, notch: (f32, f32)) -> ShapeDef {
    d.cab_lp = lp;
    d.notch = notch;
    d
}
const fn rect(mut d: ShapeDef, r: f32) -> ShapeDef {
    d.rect = r;
    d
}
const fn most(mut d: ShapeDef, db: f32) -> ShapeDef {
    d.max_db = db;
    d
}

use Kind::*;

const fn b1(k: Kind) -> Blend {
    Blend::one(k)
}
const fn b2(a: Kind, wa: f32, b: Kind, wb: f32) -> Blend {
    Blend::two(a, wa, b, wb)
}

/// The shape table, in family order (the order of every shape choice row).
#[rustfmt::skip]
pub static SHAPES: [ShapeDef; 40] = [
    // Tube
    emph(bias(def("Warm Tube", 0, b2(Asym(1.6), 0.7, Tanh, 0.3), 0.7), 0.08, 0.30), (0.0, 100.0), (2.0, 2000.0)),
    soft(emph(bias(def("Triode", 0, b1(Asym(2.0)), 0.75), 0.12, 0.45), (0.0, 100.0), (1.5, 1500.0)), (-1.0, 9000.0)),
    emph(def("Pentode", 0, b2(Tanh, 0.25, Cubic, 0.75), 0.9), (-2.0, 200.0), (4.0, 2000.0)),
    bias(def("Tube Push", 0, b2(Asym(2.5), 0.6, Cubic, 0.4), 0.8), 0.15, 0.5),
    emph(bias(def("Class A", 0, b1(Asym(1.4)), 0.5), 0.2, 0.2), (2.0, 120.0), (0.0, 3000.0)),
    emph(bias(def("Glow", 0, b2(Algebraic, 0.6, Asym(1.8), 0.4), 0.6), 0.1, 0.35), (0.0, 100.0), (3.0, 5000.0)),
    // Tape
    soft(emph(bias(def("Tape", 1, b2(Tanh, 0.55, Asym(1.35), 0.45), 0.6), 0.06, 0.22), (1.5, 90.0), (6.0, 3000.0)), (-1.5, 11_000.0)),
    soft(emph(bias(def("Tape Hot", 1, Blend::three((Tanh, 0.5), (Asym(1.5), 0.3), (Cubic, 0.2)), 0.8), 0.08, 0.3), (0.0, 100.0), (7.0, 2500.0)), (-3.0, 9000.0)),
    soft(emph(bias(def("Cassette", 1, b2(Tanh, 0.7, Asym(1.6), 0.3), 0.7), 0.1, 0.3), (0.0, 100.0), (8.0, 2000.0)), (-6.0, 7000.0)),
    emph(bias(def("Reel", 1, b2(Algebraic, 0.6, Tanh, 0.4), 0.55), 0.04, 0.15), (2.0, 60.0), (4.0, 4000.0)),
    emph(bias(def("Tape Comp", 1, b2(Rational, 0.5, Tanh, 0.5), 0.9), 0.05, 0.2), (0.0, 100.0), (3.0, 3000.0)),
    // Amp
    cab(emph(def("Clean Amp", 2, b2(Tanh, 0.8, Asym(1.3), 0.2), 0.8), (0.0, 100.0), (3.0, 1800.0)), 8000.0, (0.0, 0.0)),
    cab(emph(bias(def("Crunch Amp", 2, b2(Asym(1.8), 0.5, Hard, 0.5), 1.2), 0.1, 0.0), (-4.0, 150.0), (5.0, 1500.0)), 6000.0, (800.0, -4.0)),
    cab(emph(def("Lead Amp", 2, b2(Hard, 0.6, Tanh, 0.4), 1.6), (-6.0, 200.0), (6.0, 1200.0)), 5000.0, (650.0, -5.0)),
    cab(bias(def("Fuzz Amp", 2, b2(Fuzz, 0.7, Hard, 0.3), 2.0), 0.2, 0.3), 4500.0, (0.0, 0.0)),
    cab(emph(def("Bass Amp", 2, b2(Asym(1.5), 0.7, Tanh, 0.3), 1.0), (3.0, 80.0), (2.0, 800.0)), 4000.0, (0.0, 0.0)),
    cab(emph(bias(def("Pedal", 2, b2(Diode(0.6), 0.7, Tanh, 0.3), 1.2), 0.05, 0.0), (-8.0, 500.0), (0.0, 3000.0)), 7000.0, (0.0, 0.0)),
    // Iron
    soft(emph(bias(def("Transformer", 3, b2(Tanh, 0.8, Asym(1.25), 0.2), 0.55), 0.05, 0.12), (10.0, 150.0), (0.0, 4000.0)), (-2.5, 7000.0)),
    soft(emph(bias(def("Console", 3, b2(Tanh, 0.4, Cubic, 0.6), 0.5), 0.02, 0.05), (0.0, 100.0), (2.5, 5000.0)), (0.8, 12_000.0)),
    emph(def("Iron Core", 3, b2(Algebraic, 0.5, Tanh, 0.5), 0.6), (6.0, 100.0), (0.0, 3000.0)),
    emph(bias(def("Germanium", 3, b2(Asym(2.2), 0.6, Fuzz, 0.4), 0.8), 0.15, 0.4), (4.0, 200.0), (0.0, 3000.0)),
    soft(emph(def("Big Iron", 3, b1(Tanh), 0.7), (8.0, 60.0), (0.0, 3000.0)), (-2.0, 10_000.0)),
    // Saturate
    def("Soft", 4, b1(Tanh), 0.5),
    def("Smooth", 4, b1(Algebraic), 0.6),
    def("Soft Knee", 4, b1(Knee(0.6)), 0.8),
    bias(def("Warm", 4, b1(Asym(1.5)), 0.6), 0.05, 0.0),
    def("Round", 4, b1(Atan), 0.7),
    def("Velvet", 4, b1(Rational), 0.8),
    // Shape
    def("Clip", 5, b1(Hard), 1.0),
    most(def("Fold", 5, b1(Fold), 1.0), 24.0),
    most(def("Double Fold", 5, b1(DoubleFold), 1.0), 20.0),
    most(def("Sine", 5, b1(Sine), 1.0), 24.0),
    rect(def("Rectify Half", 5, b1(Tanh), 0.8), 0.5),
    rect(def("Rectify Full", 5, b1(Tanh), 0.8), 1.0),
    def("Diode", 5, b1(Diode(0.4)), 1.0),
    def("Odd", 5, b1(Odd), 0.9),
    def("Fuzz", 5, b1(Fuzz), 1.5),
    // Digital (no antiderivative: no ADAA)
    def("Crush", 6, b1(Crush(32.0)), 1.0),
    def("Bit Wrap", 6, b1(Wrap), 0.7),
    def("Grit", 6, b2(Tanh, 0.5, Crush(12.0), 0.5), 0.9),
];

/// Shape names in table order (a choice row's options).
pub const SHAPE_NAMES: [&str; 40] = [
    "Warm Tube",
    "Triode",
    "Pentode",
    "Tube Push",
    "Class A",
    "Glow",
    "Tape",
    "Tape Hot",
    "Cassette",
    "Reel",
    "Tape Comp",
    "Clean Amp",
    "Crunch Amp",
    "Lead Amp",
    "Fuzz Amp",
    "Bass Amp",
    "Pedal",
    "Transformer",
    "Console",
    "Iron Core",
    "Germanium",
    "Big Iron",
    "Soft",
    "Smooth",
    "Soft Knee",
    "Warm",
    "Round",
    "Velvet",
    "Clip",
    "Fold",
    "Double Fold",
    "Sine",
    "Rectify Half",
    "Rectify Full",
    "Diode",
    "Odd",
    "Fuzz",
    "Crush",
    "Bit Wrap",
    "Grit",
];

/// A band's shape choice: "Main" follows the mode's SHAPE, then every shape.
pub static BAND_SHAPE_NAMES: [&str; 41] = {
    let mut a = ["Main"; 41];
    let mut i = 0;
    while i < 40 {
        a[i + 1] = SHAPE_NAMES[i];
        i += 1;
    }
    a
};

/// Index of a shape by name (tests and presets).
pub fn shape_index(name: &str) -> Option<usize> {
    SHAPE_NAMES.iter().position(|n| *n == name)
}

/// Drive knob 0..100 % → dB into the shape (quadratic: warmth in the first half, grit past it).
#[inline]
pub fn drive_db(pct: f32, max_db: f32) -> f32 {
    let p = (pct / 100.0).clamp(0.0, 1.0);
    max_db * p * p
}

/// The per-block constants of one shape at one rate and drive.
#[derive(Clone, Copy, Debug)]
pub struct ShapeSetup {
    pub id: usize,
    pub blend: Blend,
    pub gen: u32,
    pub k: f32,
    pub bias: f32,
    pub benv: f32,
    pub rect: f32,
    pub adaa: bool,
    pub emph: bool,
    pub post: bool,
    pub env_att: f32,
    pub env_rel: f32,
    pub dc_k: f64,
    pub sr: f64,
    /// 1 / the curve's slope at the shape's own bias: keeps small signals at unit gain.
    pub norm: f32,
}

impl Default for ShapeSetup {
    fn default() -> Self {
        ShapeSetup::new(6, 48_000.0, true, 0.0, 0)
    }
}

impl ShapeSetup {
    /// `drive_pct` only matters for the digital family (more drive, fewer steps).
    pub fn new(id: usize, sr: f32, adaa: bool, drive_pct: f32, gen: u32) -> Self {
        let d = &SHAPES[id.min(SHAPES.len() - 1)];
        let mut blend = d.blend;
        let p = (drive_pct / 100.0).clamp(0.0, 1.0);
        for (k, _) in blend.parts.iter_mut() {
            if let Kind::Crush(n) = k {
                // 64 steps at no drive down to about 3 at full
                let base = if *n > 20.0 { 64.0 } else { 24.0 };
                *n = 2.0 + (base - 2.0) * (1.0 - p) * (1.0 - p);
            }
        }
        let k1 = |ms: f32| 1.0 - (-1.0 / (ms * 0.001 * sr).max(1.0)).exp();
        ShapeSetup {
            id: id.min(SHAPES.len() - 1),
            blend,
            gen,
            k: d.k,
            bias: d.bias,
            benv: d.benv,
            rect: d.rect,
            adaa,
            emph: d.plo.0 != 0.0 || d.phi.0 != 0.0,
            post: d.soft.0 != 0.0 || d.cab_lp > 0.0 || d.notch.0 > 0.0,
            env_att: k1(5.0),
            env_rel: k1(120.0),
            dc_k: 1.0 - (-std::f64::consts::TAU * 5.0 / sr as f64).exp(),
            sr: sr as f64,
            norm: {
                let b = d.bias as f64;
                let slope = (blend.f(b + 1e-6) - blend.f(b - 1e-6)) / 2e-6;
                if slope > 0.5 {
                    (1.0 / slope) as f32
                } else {
                    1.0
                }
            },
        }
    }

    pub fn def(&self) -> &'static ShapeDef {
        &SHAPES[self.id]
    }
}

/// One channel of a shape: emphasis, level-following bias, the curve with ADAA, residual DC
/// removal, de-emphasis and the post filters.
#[derive(Clone, Copy, Debug, Default)]
pub struct ShapeChan {
    sh: Shaper,
    env: f32,
    pre_lo: Bq,
    pre_hi: Bq,
    de_lo: Bq,
    de_hi: Bq,
    soft: Bq,
    cab: Bq,
    notch: Bq,
    prev: f64,
    prev_y: f64,
    dc: f64,
}

impl ShapeChan {
    /// Sets the filter coefficients for `s` (state kept).
    pub fn configure(&mut self, s: &ShapeSetup) {
        let d = s.def();
        let sr = s.sr;
        self.pre_lo.set(Ft::LowShelf, d.plo.1 as f64, 0.707, d.plo.0 as f64, sr);
        self.pre_hi.set(Ft::HighShelf, d.phi.1 as f64, 0.707, d.phi.0 as f64, sr);
        self.de_lo.set(Ft::LowShelf, d.plo.1 as f64, 0.707, -d.plo.0 as f64, sr);
        self.de_hi.set(Ft::HighShelf, d.phi.1 as f64, 0.707, -d.phi.0 as f64, sr);
        self.soft.set(Ft::HighShelf, d.soft.1 as f64, 0.707, d.soft.0 as f64, sr);
        if d.cab_lp > 0.0 {
            self.cab.set(Ft::Lowpass, d.cab_lp as f64, 0.8, 0.0, sr);
        } else {
            self.cab = Bq::default();
        }
        if d.notch.0 > 0.0 {
            self.notch.set(Ft::Peak, d.notch.0 as f64, 0.8, d.notch.1 as f64, sr);
        } else {
            self.notch = Bq::default();
        }
    }

    pub fn reset(&mut self) {
        let keep = *self;
        *self = ShapeChan::default();
        // keep the coefficients
        for (d, s) in [
            (&mut self.pre_lo, keep.pre_lo),
            (&mut self.pre_hi, keep.pre_hi),
            (&mut self.de_lo, keep.de_lo),
            (&mut self.de_hi, keep.de_hi),
            (&mut self.soft, keep.soft),
            (&mut self.cab, keep.cab),
            (&mut self.notch, keep.notch),
        ] {
            *d = s;
            d.reset();
        }
    }

    /// `x` already carries the drive gain; `bias` and `rect` add to the shape's own. Returns
    /// the shaped signal at the input's scale (unit gain for small signals).
    #[inline]
    pub fn tick(&mut self, s: &ShapeSetup, x: f32, bias: f32, rect: f32) -> f32 {
        let mut v = (x * s.k) as f64;
        if s.emph {
            v = self.pre_hi.tick(self.pre_lo.tick(v));
        }
        let a = v.abs() as f32;
        let ke = if a > self.env { s.env_att } else { s.env_rel };
        self.env += (a.min(8.0) - self.env) * ke;
        if self.env < 1e-20 {
            self.env = 0.0;
        }
        let b = (s.bias + s.benv * self.env + bias).clamp(-1.5, 1.5);
        let mut y = self.sh.tick(&s.blend, s.gen, v as f32, b, s.adaa) as f64;
        let r = (s.rect + rect).min(1.0) as f64;
        if r > 0.0 {
            // the rectifier's kink gets its own first-order ADAA (∫|y| = y·|y|/2), and the
            // straight part the same half-sample average, so the two stay aligned
            let (lin, ab) = if s.adaa {
                let y0 = self.prev_y;
                let d = y - y0;
                let ab = if d.abs() < 1e-6 { (0.5 * (y + y0)).abs() } else { (y * y.abs() - y0 * y0.abs()) / (2.0 * d) };
                (0.5 * (y + y0), ab)
            } else {
                (y, y.abs())
            };
            self.prev_y = y;
            y = (1.0 - r) * lin + r * ab;
        }
        // the linear part the curve passes for small signals (ADAA averages half a sample)
        let lin = if s.adaa && s.blend.smooth() { 0.5 * (v + self.prev) } else { v };
        self.prev = v;
        self.dc += (y - lin - self.dc) * s.dc_k;
        if self.dc.abs() < 1e-30 {
            self.dc = 0.0;
        }
        y -= self.dc;
        if s.emph {
            y = self.de_hi.tick(self.de_lo.tick(y));
        }
        if s.post {
            y = self.notch.tick(self.cab.tick(self.soft.tick(y)));
        }
        (y * (s.norm / s.k) as f64) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_complete_and_named() {
        for (i, d) in SHAPES.iter().enumerate() {
            assert_eq!(d.name, SHAPE_NAMES[i]);
            assert!(d.family < FAMILIES.len());
            let w: f32 = d.blend.parts[..d.blend.n].iter().map(|p| p.1).sum();
            assert!((w - 1.0).abs() < 1e-4, "{} weights {w}", d.name);
        }
        for f in 0..FAMILIES.len() {
            assert!(SHAPES.iter().filter(|d| d.family == f).count() >= 3, "family {f}");
        }
        assert_eq!(BAND_SHAPE_NAMES[1], "Warm Tube");
        assert_eq!(BAND_SHAPE_NAMES[40], "Grit");
    }

    #[test]
    fn every_shape_is_transparent_for_small_signals() {
        // −60 dBFS, no drive: the shape passes it at unit gain (no family is excluded except
        // the digital ones, which quantize)
        let sr = 96_000.0;
        for id in 0..SHAPES.len() {
            if SHAPES[id].family == 6 || SHAPES[id].rect > 0.0 {
                continue;
            }
            let s = ShapeSetup::new(id, sr, true, 0.0, 0);
            let mut c = ShapeChan::default();
            c.configure(&s);
            let n = 48_000;
            let (mut ei, mut eo) = (0f64, 0f64);
            for i in 0..n {
                let x = 0.001 * (std::f32::consts::TAU * 440.0 * i as f32 / sr).sin();
                let y = c.tick(&s, x, 0.0, 0.0);
                if i > n / 2 {
                    ei += (x * x) as f64;
                    eo += (y * y) as f64;
                }
            }
            let g = 10.0 * (eo / ei).log10();
            let post = SHAPES[id].soft.0.abs() + SHAPES[id].cab_lp.min(1.0) + SHAPES[id].notch.1.abs();
            if post == 0.0 {
                assert!(g.abs() < 0.05, "{}: {g} dB", SHAPES[id].name);
            } else {
                assert!(g.abs() < 6.0, "{}: {g} dB", SHAPES[id].name);
            }
        }
    }

    #[test]
    fn asymmetric_shapes_leave_no_dc() {
        let sr = 96_000.0;
        for name in ["Triode", "Rectify Full", "Germanium", "Diode"] {
            let id = shape_index(name).unwrap();
            let s = ShapeSetup::new(id, sr, true, 100.0, 0);
            let mut c = ShapeChan::default();
            c.configure(&s);
            let mut sum = 0f64;
            let n = 96_000;
            for i in 0..n {
                let x = 8.0 * (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin();
                let y = c.tick(&s, x, 0.0, 0.0);
                if i > n / 2 {
                    sum += y as f64;
                }
            }
            let mean = sum / (n / 2) as f64;
            assert!(mean.abs() < 2e-3, "{name}: DC {mean}");
        }
    }
}
