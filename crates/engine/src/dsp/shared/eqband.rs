//! EQ bands: every filter shape a parametric EQ needs, at any slope, as zero-latency
//! trapezoidal (Simper) state-variable sections that stay clean while their frequency or gain
//! moves. Carve's band engine is built on it; Grip's sidechain EQ (and any device that needs a
//! "real" EQ band) calls [`EqBand`] so filter shapes are the same everywhere.
//!
//! A band is described by a [`BandSpec`] (shape, frequency, gain, Q, slope in dB/oct). [`Design`]
//! turns it into analog prototype sections, each normalized to its own pole frequency:
//!
//! ```text
//! second order:  H(s) = m0 + (m1·s + m2) / (s² + k·s + 1)      s = jω / ωp
//! first order:   H(s) = m0 + m1 / (s + 1)
//! ```
//!
//! [`Coefs`] maps those sections through the bilinear transform (prewarped at each pole) into
//! the trapezoidal SVF / one-pole form that [`State`] runs. Because the prototypes are kept,
//! the same design also gives the analog response ([`Design::analog_db`], what a linear-phase
//! kernel or a curve fitter wants) and the exact digital one ([`Coefs::digital_db`]).
//!
//! **Slopes.** Cuts and shelves are Butterworth of order `N = slope / 6` (6 to 96 dB/oct): cuts
//! the classic maximally flat cascade, shelves the Holters–Zölzer "Butterworth shelving" form
//! (poles and zeros on circles `G^(±1/2N)`, midpoint gain `√G` exactly at the set frequency). A
//! slope between two multiples of 6 dB adds a cascade of first-order shelves spaced an octave
//! apart, each worth the leftover dB, so the skirt falls in a straight line of that fractional
//! slope (a 3 dB/oct cut, 14.2 dB/oct). Q on a cut or shelf is resonance: it scales the
//! highest-Q section (0.707 = flat Butterworth). Notch, band pass and all-pass stack 1 to 4
//! identical sections (12 dB/oct per section; an all-pass below 9 dB/oct is first order).
//! Slopes above 96 mean *brickwall* ([`BandSpec::brickwall`]); IIR runs them at 96, a
//! linear-phase designer can draw them ideal.
//!
//! **Tilt shelf** is the old EQ's tilt (a high shelf at Q 0.5 around the frequency, output
//! pulled down by half the gain, so the curve pivots there). **Flat tilt** is a straight line in
//! dB per octave across 20 Hz–20 kHz pivoting at the frequency: GAIN is the total change across
//! those ten octaves (±30 dB = ±3 dB/oct, from pink to white).
//!
//! Guards: frequency 10 Hz–0.49·sr, Q 0.025–40, gain ±30 dB (as the design doc asks); a section
//! whose pole lands past 0.4999·sr is held there. Nothing allocates; [`State::tick`] flushes
//! denormals.

use std::f64::consts::PI;

/// Second-order sections a band can hold (96 dB/oct = order 16).
pub const MAX_SOS: usize = 8;
/// First-order sections: one for an odd order plus up to 12 shelves (fractional slope, flat tilt).
pub const MAX_FO: usize = 13;
/// Slope range, dB/oct. Above [`MAX_SLOPE`] a cut is brickwall.
pub const MIN_SLOPE: f32 = 3.0;
pub const MAX_SLOPE: f32 = 96.0;
pub const BRICK_SLOPE: f32 = 102.0;

/// Band shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum Shape {
    #[default]
    Bell,
    LowShelf,
    HighShelf,
    LowCut,
    HighCut,
    Notch,
    BandPass,
    TiltShelf,
    FlatTilt,
    AllPass,
}

pub const SHAPE_NAMES: [&str; 10] =
    ["Bell", "Low shelf", "High shelf", "Low cut", "High cut", "Notch", "Band pass", "Tilt shelf", "Flat tilt", "All-pass"];

impl Shape {
    pub const ALL: [Shape; 10] = [
        Shape::Bell,
        Shape::LowShelf,
        Shape::HighShelf,
        Shape::LowCut,
        Shape::HighCut,
        Shape::Notch,
        Shape::BandPass,
        Shape::TiltShelf,
        Shape::FlatTilt,
        Shape::AllPass,
    ];
    pub fn from_index(i: usize) -> Shape {
        Shape::ALL[i.min(9)]
    }
    pub fn index(self) -> usize {
        Shape::ALL.iter().position(|&s| s == self).unwrap_or(0)
    }
    /// Shapes whose GAIN does something (and that a dynamic band can move).
    pub fn has_gain(self) -> bool {
        matches!(self, Shape::Bell | Shape::LowShelf | Shape::HighShelf | Shape::TiltShelf | Shape::FlatTilt)
    }
    /// Shapes whose slope is a free choice.
    pub fn has_slope(self) -> bool {
        matches!(
            self,
            Shape::LowShelf | Shape::HighShelf | Shape::LowCut | Shape::HighCut | Shape::Notch | Shape::BandPass | Shape::AllPass
        )
    }
}

/// What a band does, in natural units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandSpec {
    pub shape: Shape,
    /// Hz
    pub freq: f32,
    /// dB (bell, shelves, tilts)
    pub gain_db: f32,
    pub q: f32,
    /// dB/oct, [`MIN_SLOPE`]..[`BRICK_SLOPE`]
    pub slope: f32,
}

impl Default for BandSpec {
    fn default() -> Self {
        BandSpec { shape: Shape::Bell, freq: 1000.0, gain_db: 0.0, q: std::f32::consts::FRAC_1_SQRT_2, slope: 12.0 }
    }
}

impl BandSpec {
    pub fn new(shape: Shape, freq: f32, gain_db: f32, q: f32, slope: f32) -> Self {
        BandSpec { shape, freq, gain_db, q, slope }
    }
    /// A cut past 96 dB/oct: ideal in a linear-phase design, 96 dB/oct in IIR.
    pub fn brickwall(&self) -> bool {
        matches!(self.shape, Shape::LowCut | Shape::HighCut) && self.slope > MAX_SLOPE + 0.5
    }
}

/// A second-order analog section normalized to its pole frequency `fp` (see the module docs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sos {
    pub fp: f32,
    pub k: f32,
    pub m0: f32,
    pub m1: f32,
    pub m2: f32,
}

impl Default for Sos {
    fn default() -> Self {
        Sos { fp: 1000.0, k: 1.0, m0: 1.0, m1: 0.0, m2: 0.0 }
    }
}

/// A first-order analog section `m0 + m1 / (s + 1)`, `s = jω/ωp`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fo {
    pub fp: f32,
    pub m0: f32,
    pub m1: f32,
}

impl Default for Fo {
    fn default() -> Self {
        Fo { fp: 1000.0, m0: 1.0, m1: 0.0 }
    }
}

/// Minimal complex arithmetic for responses (f64).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cx(pub f64, pub f64);

#[allow(clippy::should_implement_trait)] // plain helpers, not operator overloads
impl Cx {
    #[inline]
    pub fn mul(self, o: Cx) -> Cx {
        Cx(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    #[inline]
    pub fn div(self, o: Cx) -> Cx {
        let d = (o.0 * o.0 + o.1 * o.1).max(1e-300);
        Cx((self.0 * o.0 + self.1 * o.1) / d, (self.1 * o.0 - self.0 * o.1) / d)
    }
    #[inline]
    pub fn add(self, o: Cx) -> Cx {
        Cx(self.0 + o.0, self.1 + o.1)
    }
    #[inline]
    pub fn norm_sqr(self) -> f64 {
        self.0 * self.0 + self.1 * self.1
    }
}

impl Sos {
    /// Response at normalized frequency `x = ω/ωp` (s = jx).
    #[inline]
    pub fn resp(&self, x: f64) -> Cx {
        let d = Cx(1.0 - x * x, self.k as f64 * x);
        let n = Cx(self.m2 as f64, self.m1 as f64 * x);
        Cx(self.m0 as f64, 0.0).add(n.div(d))
    }
}

impl Fo {
    #[inline]
    pub fn resp(&self, x: f64) -> Cx {
        Cx(self.m0 as f64, 0.0).add(Cx(self.m1 as f64, 0.0).div(Cx(1.0, x)))
    }
}

/// A band as analog prototype sections plus a linear output gain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Design {
    pub sos: [Sos; MAX_SOS],
    pub n_sos: usize,
    pub fo: [Fo; MAX_FO],
    pub n_fo: usize,
    pub gain: f32,
    /// The spec as clamped.
    pub spec: BandSpec,
}

impl Default for Design {
    fn default() -> Self {
        Design { sos: [Sos::default(); MAX_SOS], n_sos: 0, fo: [Fo::default(); MAX_FO], n_fo: 0, gain: 1.0, spec: BandSpec::default() }
    }
}

/// `sin((2i+1)π / 2N)`: the damping ζ of section `i` of an order-`N` Butterworth (2ζ = k).
fn bw_zeta(order: usize, i: usize) -> f64 {
    ((2 * i + 1) as f64 * PI / (2.0 * order as f64)).sin()
}

/// The spec with its guards applied (sr-aware).
pub fn clamp_spec(s: &BandSpec, sr: f32) -> BandSpec {
    let fmax = (0.49 * sr).max(20.0);
    BandSpec {
        shape: s.shape,
        freq: if s.freq.is_finite() { s.freq.clamp(10.0, fmax) } else { 1000.0 },
        gain_db: if s.gain_db.is_finite() { s.gain_db.clamp(-30.0, 30.0) } else { 0.0 },
        q: if s.q.is_finite() { s.q.clamp(0.025, 40.0) } else { 0.707 },
        slope: if s.slope.is_finite() { s.slope.clamp(MIN_SLOPE, BRICK_SLOPE) } else { 12.0 },
    }
}

impl Design {
    /// Designs `spec` (guards applied for `sr`).
    pub fn new(spec: &BandSpec, sr: f32) -> Design {
        let s = clamp_spec(spec, sr);
        let mut d = Design { spec: s, ..Default::default() };
        let f = s.freq;
        let q = s.q as f64;
        let slope = s.slope.min(MAX_SLOPE);
        let fmax = 0.49 * sr;
        match s.shape {
            Shape::Bell => {
                let a = 10f64.powf(s.gain_db as f64 / 40.0);
                let k = 1.0 / (q * a);
                d.push_sos(f, k, 1.0, k * (a * a - 1.0), 0.0);
            }
            Shape::LowShelf | Shape::HighShelf => {
                let order = ((slope / 6.0).round() as usize).clamp(1, 16);
                let g = 10f64.powf(s.gain_db as f64 / 20.0);
                let r = g.powf(1.0 / order as f64);
                let low = s.shape == Shape::LowShelf;
                let fp = if low { f as f64 * g.powf(-0.5 / order as f64) } else { f as f64 * g.powf(0.5 / order as f64) };
                for i in 0..order / 2 {
                    let mut k = 2.0 * bw_zeta(order, i);
                    if i == 0 {
                        k *= std::f64::consts::FRAC_1_SQRT_2 / q;
                    }
                    if low {
                        d.push_sos(fp as f32, k, 1.0, k * (r - 1.0), r * r - 1.0);
                    } else {
                        d.push_sos(fp as f32, k, r * r, k * (1.0 - r) * r, 1.0 - r * r);
                    }
                }
                if order % 2 == 1 {
                    if low {
                        d.push_fo(fp as f32, 1.0, r - 1.0);
                    } else {
                        d.push_fo(fp as f32, r, 1.0 - r);
                    }
                }
            }
            Shape::LowCut | Shape::HighCut => {
                let order = (slope / 6.0).floor() as usize;
                let order = order.min(16);
                let frac = slope - 6.0 * order as f32;
                let hp = s.shape == Shape::LowCut;
                for i in 0..order / 2 {
                    let mut k = 2.0 * bw_zeta(order, i);
                    if i == 0 {
                        k *= std::f64::consts::FRAC_1_SQRT_2 / q;
                    }
                    if hp {
                        d.push_sos(f, k, 1.0, -k, -1.0);
                    } else {
                        d.push_sos(f, k, 0.0, 0.0, 1.0);
                    }
                }
                if order % 2 == 1 {
                    if hp {
                        d.push_fo(f, 1.0, -1.0);
                    } else {
                        d.push_fo(f, 0.0, 1.0);
                    }
                }
                if frac > 0.05 {
                    // first-order shelves an octave apart, each worth `frac` dB, starting half an
                    // octave past the corner: the skirt falls `frac` dB per octave. Always 12 (a
                    // fixed structure while the band glides); the ones past 10 Hz or the top fade
                    // to unity over their last octave.
                    for i in 0..12 {
                        let c = if hp { f as f64 * 2f64.powf(-(i as f64) - 0.5) } else { f as f64 * 2f64.powf(i as f64 + 0.5) };
                        let w = if hp { (c / 10.0).log2() } else { (fmax as f64 / c).log2() }.clamp(0.0, 1.0);
                        let g = 10f64.powf(-frac as f64 * w / 20.0);
                        d.push_shelf1(c.clamp(1.0, fmax as f64), g, hp);
                    }
                }
            }
            Shape::Notch | Shape::BandPass => {
                let n = ((slope / 12.0).round() as usize).clamp(1, 4);
                let k = 1.0 / q;
                for _ in 0..n {
                    if s.shape == Shape::Notch {
                        d.push_sos(f, k, 1.0, -k, 0.0);
                    } else {
                        d.push_sos(f, k, 0.0, k, 0.0);
                    }
                }
            }
            Shape::AllPass => {
                if slope < 9.0 {
                    d.push_fo(f, -1.0, 2.0);
                } else {
                    let n = ((slope / 12.0).round() as usize).clamp(1, 4);
                    let k = 1.0 / q;
                    for _ in 0..n {
                        d.push_sos(f, k, 1.0, -2.0 * k, 0.0);
                    }
                }
            }
            Shape::TiltShelf => {
                let a = 10f64.powf(s.gain_db as f64 / 40.0);
                let k = 2.0; // Q 0.5
                d.push_sos((f as f64 * a.sqrt()) as f32, k, a * a, k * (1.0 - a) * a, 1.0 - a * a);
                d.gain = 10f32.powf(-s.gain_db / 40.0);
            }
            Shape::FlatTilt => {
                // GAIN across ten octaves: per-octave shelves of gain/10 dB from 20 Hz up (always
                // ten; any past the top fade to unity over their last octave)
                let per = s.gain_db as f64 / 10.0;
                for i in 0..10 {
                    let c = 20.0 * 2f64.powf(i as f64 + 0.5);
                    let w = (fmax as f64 / c).log2().clamp(0.0, 1.0);
                    d.push_shelf1(c.min(fmax as f64), 10f64.powf(per * w / 20.0), false);
                }
                let at = d.analog_db(f);
                d.gain = 10f32.powf(-at / 20.0);
            }
        }
        d
    }

    fn push_sos(&mut self, fp: f32, k: f64, m0: f64, m1: f64, m2: f64) {
        if self.n_sos < MAX_SOS {
            self.sos[self.n_sos] = Sos { fp, k: k as f32, m0: m0 as f32, m1: m1 as f32, m2: m2 as f32 };
            self.n_sos += 1;
        }
    }

    fn push_fo(&mut self, fp: f32, m0: f64, m1: f64) {
        if self.n_fo < MAX_FO {
            self.fo[self.n_fo] = Fo { fp, m0: m0 as f32, m1: m1 as f32 };
            self.n_fo += 1;
        }
    }

    /// A first-order shelf with gain `g` (linear) whose midpoint is `c` Hz: a low shelf (gain
    /// below `c`) when `low`, else a high shelf.
    fn push_shelf1(&mut self, c: f64, g: f64, low: bool) {
        let sg = g.sqrt();
        if low {
            self.push_fo((c / sg) as f32, 1.0, g - 1.0);
        } else {
            self.push_fo((c * sg) as f32, g, 1.0 - g);
        }
    }

    /// Response with each section evaluated at `x = w(f) / w(fp)`.
    #[inline]
    fn resp_with(&self, w: impl Fn(f64) -> f64, f: f64) -> Cx {
        let wf = w(f);
        let mut h = Cx(self.gain as f64, 0.0);
        for s in &self.sos[..self.n_sos] {
            h = h.mul(s.resp(wf / w(s.fp as f64)));
        }
        for s in &self.fo[..self.n_fo] {
            h = h.mul(s.resp(wf / w(s.fp as f64)));
        }
        h
    }

    /// Analog (prototype) response at `f` Hz.
    pub fn analog(&self, f: f32) -> Cx {
        self.resp_with(|x| x, f as f64)
    }

    /// Analog magnitude at `f`, dB. A brickwall cut reads 0 dB on its pass side and −200 dB on
    /// its stop side.
    pub fn analog_db(&self, f: f32) -> f32 {
        if self.spec.brickwall() {
            let pass = if self.spec.shape == Shape::LowCut { f >= self.spec.freq } else { f <= self.spec.freq };
            return if pass { 0.0 } else { -200.0 };
        }
        (10.0 * self.analog(f).norm_sqr().max(1e-30).log10()) as f32
    }
}

/// Runtime coefficients of one SVF section.
#[derive(Clone, Copy, Debug, Default)]
pub struct SvfC {
    pub g: f32,
    pub a1: f32,
    pub a2: f32,
    pub a3: f32,
    pub m0: f32,
    pub m1: f32,
    pub m2: f32,
}

/// Runtime coefficients of one first-order TPT section.
#[derive(Clone, Copy, Debug, Default)]
pub struct OneC {
    pub g: f32,
    pub gg: f32,
    pub m0: f32,
    pub m1: f32,
}

/// A [`Design`] in run form: trapezoidal SVF and one-pole sections, bilinear transform
/// prewarped at each section's pole.
#[derive(Clone, Copy, Debug)]
pub struct Coefs {
    pub sos: [SvfC; MAX_SOS],
    pub n_sos: usize,
    pub fo: [OneC; MAX_FO],
    pub n_fo: usize,
    pub gain: f32,
}

impl Default for Coefs {
    fn default() -> Self {
        Coefs { sos: [SvfC::default(); MAX_SOS], n_sos: 0, fo: [OneC::default(); MAX_FO], n_fo: 0, gain: 1.0 }
    }
}

#[inline]
fn warp(f: f64, sr: f64) -> f64 {
    (PI * f.min(0.4999 * sr) / sr).tan()
}

impl Coefs {
    pub fn new(d: &Design, sr: f32) -> Coefs {
        let sr = sr as f64;
        let mut c = Coefs { n_sos: d.n_sos, n_fo: d.n_fo, gain: d.gain, ..Default::default() };
        for (o, s) in c.sos.iter_mut().zip(&d.sos[..d.n_sos]) {
            let g = warp(s.fp as f64, sr);
            let k = s.k as f64;
            let a1 = 1.0 / (1.0 + g * (g + k));
            let a2 = g * a1;
            let a3 = g * a2;
            *o = SvfC { g: g as f32, a1: a1 as f32, a2: a2 as f32, a3: a3 as f32, m0: s.m0, m1: s.m1, m2: s.m2 };
        }
        for (o, s) in c.fo.iter_mut().zip(&d.fo[..d.n_fo]) {
            let g = warp(s.fp as f64, sr);
            *o = OneC { g: g as f32, gg: (g / (1.0 + g)) as f32, m0: s.m0, m1: s.m1 };
        }
        c
    }

    /// The exact digital response at `f`, dB: each section's analog prototype at the warped
    /// frequency.
    pub fn digital_db(&self, d: &Design, f: f32, sr: f32) -> f32 {
        let sr = sr as f64;
        let h = d.resp_with(|x| warp(x, sr), f as f64);
        (10.0 * h.norm_sqr().max(1e-30).log10()) as f32
    }
}

/// Filter memory for one channel of a band.
#[derive(Clone, Copy, Debug)]
pub struct State {
    s1: [f32; MAX_SOS],
    s2: [f32; MAX_SOS],
    f1: [f32; MAX_FO],
}

impl Default for State {
    fn default() -> Self {
        State { s1: [0.0; MAX_SOS], s2: [0.0; MAX_SOS], f1: [0.0; MAX_FO] }
    }
}

#[inline(always)]
fn fl(x: f32) -> f32 {
    if x.abs() < 1e-20 {
        0.0
    } else {
        x
    }
}

impl State {
    /// One sample through every section of `c`.
    #[inline]
    pub fn tick(&mut self, c: &Coefs, x: f32) -> f32 {
        let mut y = x;
        for i in 0..c.n_sos {
            let s = &c.sos[i];
            let (ic1, ic2) = (self.s1[i], self.s2[i]);
            let v3 = y - ic2;
            let v1 = s.a1 * ic1 + s.a2 * v3;
            let v2 = ic2 + s.a2 * ic1 + s.a3 * v3;
            self.s1[i] = fl(2.0 * v1 - ic1);
            self.s2[i] = fl(2.0 * v2 - ic2);
            y = s.m0 * y + s.m1 * v1 + s.m2 * v2;
        }
        for i in 0..c.n_fo {
            let s = &c.fo[i];
            let v = (y - self.f1[i]) * s.gg;
            let lp = v + self.f1[i];
            self.f1[i] = fl(lp + v);
            y = s.m0 * y + s.m1 * lp;
        }
        y * c.gain
    }

    pub fn reset(&mut self) {
        *self = State::default();
    }
}

/// A ready-to-use stereo EQ band: design, coefficients and two channels of memory. What Grip's
/// sidechain EQ (and any device needing one band) calls.
#[derive(Clone, Copy, Debug, Default)]
pub struct EqBand {
    pub design: Design,
    pub coefs: Coefs,
    st: [State; 2],
    sr: f32,
}

impl EqBand {
    pub fn new(spec: &BandSpec, sr: f32) -> Self {
        let mut b = EqBand::default();
        b.set(spec, sr);
        b
    }
    /// New settings (keeps the filter memory, so a moving band stays smooth; change the
    /// shape or slope only between notes or under a crossfade). Audio-thread safe.
    pub fn set(&mut self, spec: &BandSpec, sr: f32) {
        self.sr = sr;
        self.design = Design::new(spec, sr);
        self.coefs = Coefs::new(&self.design, sr);
    }
    #[inline]
    pub fn tick(&mut self, ch: usize, x: f32) -> f32 {
        self.st[ch & 1].tick(&self.coefs, x)
    }
    pub fn process(&mut self, ch: usize, buf: &mut [f32]) {
        let c = self.coefs;
        let st = &mut self.st[ch & 1];
        for x in buf.iter_mut() {
            *x = st.tick(&c, *x);
        }
    }
    pub fn reset(&mut self) {
        self.st = [State::default(); 2];
    }
    /// Digital magnitude at `f`, dB.
    pub fn response_db(&self, f: f32) -> f32 {
        self.coefs.digital_db(&self.design, f, self.sr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measured_db(spec: &BandSpec, f: f32, sr: f32) -> f32 {
        // steady-state gain of a sine through the band
        let mut b = EqBand::new(spec, sr);
        let n = (sr as usize) / 2;
        let w = 2.0 * std::f64::consts::PI * f as f64 / sr as f64;
        let (mut e_in, mut e_out) = (0.0f64, 0.0f64);
        for i in 0..n {
            let x = (w * i as f64).sin() as f32;
            let y = b.tick(0, x);
            if i > n / 2 {
                e_in += (x as f64).powi(2);
                e_out += (y as f64).powi(2);
            }
        }
        (10.0 * (e_out / e_in).log10()) as f32
    }

    #[test]
    fn digital_response_matches_a_sine_through_the_filter() {
        let sr = 48_000.0;
        for (shape, slope) in [
            (Shape::Bell, 12.0),
            (Shape::LowShelf, 12.0),
            (Shape::HighShelf, 30.0),
            (Shape::LowCut, 24.0),
            (Shape::HighCut, 14.2),
            (Shape::Notch, 24.0),
            (Shape::BandPass, 12.0),
            (Shape::TiltShelf, 12.0),
            (Shape::FlatTilt, 12.0),
        ] {
            let spec = BandSpec::new(shape, 1000.0, 6.0, 1.0, slope);
            let b = EqBand::new(&spec, sr);
            for f in [100.0, 700.0, 1000.0, 1400.0, 5000.0] {
                let want = b.response_db(f);
                if want < -60.0 {
                    continue;
                }
                let got = measured_db(&spec, f, sr);
                assert!((got - want).abs() < 0.05, "{shape:?} at {f}: {got} vs {want}");
            }
        }
    }

    #[test]
    fn shapes_hit_their_targets() {
        let sr = 96_000.0;
        let d = |s: Shape, g: f32, q: f32, sl: f32| {
            let d = Design::new(&BandSpec::new(s, 1000.0, g, q, sl), sr);
            let c = Coefs::new(&d, sr);
            move |f: f32| c.digital_db(&d, f, sr)
        };
        let bell = d(Shape::Bell, 6.0, 1.0, 12.0);
        assert!((bell(1000.0) - 6.0).abs() < 0.01);
        assert!(bell(20.0).abs() < 0.05 && bell(20_000.0).abs() < 0.2);
        for sl in [6.0, 12.0, 24.0, 48.0, 96.0] {
            let ls = d(Shape::LowShelf, 12.0, 0.707, sl);
            assert!((ls(20.0) - 12.0).abs() < 0.2, "low shelf {sl}: {}", ls(20.0));
            assert!((ls(1000.0) - 6.0).abs() < 0.05, "low shelf mid {sl}: {}", ls(1000.0));
            let hs = d(Shape::HighShelf, -12.0, 0.707, sl);
            assert!((hs(1000.0) + 6.0).abs() < 0.05, "high shelf mid {sl}: {}", hs(1000.0));
            assert!((hs(30_000.0) + 12.0).abs() < 0.3, "high shelf top {sl}: {}", hs(30_000.0));
        }
        // cuts: −3 dB at the corner (Butterworth), the set slope two to three octaves out
        for sl in [12.0f32, 24.0, 48.0, 96.0] {
            let hp = d(Shape::LowCut, 0.0, 0.707, sl);
            assert!((hp(1000.0) + 3.01).abs() < 0.05, "hp corner {sl}: {}", hp(1000.0));
            let fall = if sl <= 24.0 { hp(250.0) - hp(125.0) } else { hp(500.0) - hp(250.0) };
            // an order is 6.02 dB per octave
            assert!((fall - sl * 1.0034).abs() < 0.1, "hp slope {sl}: {fall}");
        }
        // a fractional slope falls in a straight line
        let frac = d(Shape::HighCut, 0.0, 0.707, 3.0);
        let step = frac(4000.0) - frac(8000.0);
        assert!((step - 3.0).abs() < 0.4, "3 dB/oct: {step}");
        let f14 = d(Shape::HighCut, 0.0, 0.707, 14.2);
        let step = f14(4000.0) - f14(8000.0);
        assert!((step - 14.2).abs() < 0.8, "14.2 dB/oct: {step}");
        // flat tilt: a straight line pivoting at the frequency
        let tilt = d(Shape::FlatTilt, 20.0, 0.707, 12.0);
        assert!(tilt(1000.0).abs() < 0.05);
        let per = (tilt(8000.0) - tilt(1000.0)) / 3.0;
        assert!((per - 2.0).abs() < 0.2, "flat tilt per octave {per}");
        // all-pass is flat
        let ap = d(Shape::AllPass, 0.0, 0.707, 24.0);
        assert!(ap(300.0).abs() < 1e-3 && ap(5000.0).abs() < 1e-3);
        // notch is deep at the centre
        let n = d(Shape::Notch, 0.0, 2.0, 12.0);
        assert!(n(1000.0) < -60.0);
    }

    #[test]
    fn moving_band_stays_finite() {
        let sr = 44_100.0;
        let mut b = EqBand::default();
        let mut x = 0.3f32;
        for i in 0..44_100 {
            let f = 20.0 * 1000f32.powf((i as f32 / 44_100.0 * 7.0).sin().abs());
            b.set(&BandSpec::new(Shape::Bell, f, 18.0, 4.0, 12.0), sr);
            x = -x * 0.999;
            let y = b.tick(0, x);
            assert!(y.is_finite() && y.abs() < 100.0);
        }
    }
}
