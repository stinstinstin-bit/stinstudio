//! Tempo-synced curves and the pump engine: the breakpoint curve every drawn movement in the
//! suite plays (Contour's lanes, slots and pump curves; Build's Pump; Expanse's synced wet pump),
//! the clock maths that turns the song's beat into a curve phase (length, nudge, swing), a
//! transient detector that restarts a curve on a kick, and the pump engine (a curve ducking the
//! low and high bands by their own amounts).
//!
//! ```text
//! beat ─ phase(len, nudge, swing) ─┐            sidechain / input ─ band-pass (Kick, Snare, Hats) ─ peak ─ threshold ─ fire
//!                                  ├─ curve(phase, slope) ─ depth ─ low gain ─┐
//!                                                                 └ high gain ─┤
//! in ─ complementary split (low + high = in exactly) ─────────────────────────┴─ out
//! ```
//!
//! **Curves** ([`Curve`]) hold up to [`MAX_POINTS`] points with `x` 0..1 (one cycle) and `y`
//! 0..1, each segment shaped by its end point's [`CurveShape`] and tension: the same shapes and
//! the same evaluation as Warp's maps and automation (`model::curve_at`): single curve, S-curve,
//! hold, stairs, pulse, wave and half sine. A curve is a fixed-size value (no heap), so whole
//! banks of them can be swapped onto the audio thread in one box. Constant presets are plain
//! `&'static [Pt]` slices evaluated by [`eval`].
//!
//! **Pump curves**: [`pump_curves`] is the 32-curve library: the engine Pump's 16
//! (`pump_curves.json`, so they duck exactly as the old Pump's do) and 16 new ones. Each has a
//! knee (where its active part ends), which [`knee_at`] moves for Slope as the old Pump does.
//!
//! **Pump engine** ([`PumpEngine`]): call [`PumpEngine::prepare`] off the audio thread, then
//! [`PumpEngine::tick`] once per stereo frame with a [`PumpFrame`] (curve, phase or idle, depth,
//! slope, low and high amounts, pan swing). The split is complementary (low = LR4 low-pass, high
//! = the rest), so equal amounts are an exact full-band gain and moving Low or High never clicks.
//! Gains are smoothed over 1 ms. Zero latency. Build's Pump module calls it like this:
//!
//! ```text
//! phase  = Some(beat.rem_euclid(t.rate_beats) / t.rate_beats)
//! curve  = BUILD_SHAPE_CURVES[t.shape]   (smooth pump, hard gate, tremolo)
//! frame  = PumpFrame { curve, phase, depth: t.depth, slope: 0, low: if t.highs_only {0} else {1}, high: 1, pan: t.pan }
//! x      = engine.tick(x, &frame)
//! ```
//!
//! Everything here is allocation-free on the audio thread and sample-rate independent.

use std::sync::OnceLock;

use super::bands::{Splitter, Topology, MAX_BANDS};
use super::svf::{Svf, SvfCoefs};
use crate::model::{curve_at, AutoPoint, CurveShape};

/// Most points one curve holds.
pub const MAX_POINTS: usize = 256;

/// One breakpoint: position `x` 0..1 in the cycle, value `y` 0..1, and how the segment that ends
/// here travels from the previous point (`shape`, bent or counted by `tension` −1..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub x: f32,
    pub y: f32,
    pub tension: f32,
    pub shape: CurveShape,
}

/// A straight segment ending at (`x`, `y`).
pub const fn pt(x: f32, y: f32) -> Pt {
    Pt { x, y, tension: 0.0, shape: CurveShape::Curve }
}

/// A bent segment ending at (`x`, `y`).
pub const fn bent(x: f32, y: f32, tension: f32) -> Pt {
    Pt { x, y, tension, shape: CurveShape::Curve }
}

/// A segment of any shape ending at (`x`, `y`).
pub const fn shaped(x: f32, y: f32, tension: f32, shape: CurveShape) -> Pt {
    Pt { x, y, tension, shape }
}

/// A hold: the previous value until `x`, then a jump to `y`.
pub const fn hold(x: f32, y: f32) -> Pt {
    Pt { x, y, tension: 0.0, shape: CurveShape::Hold }
}

/// Value of the points `p` at `x` 0..1 (held before the first and after the last point; a
/// zero-length segment is a vertical jump). `tension_add` bends every `Curve` segment further.
/// The same evaluation as Warp's maps.
#[inline]
pub fn eval(p: &[Pt], x: f64, tension_add: f32) -> f32 {
    let Some(first) = p.first() else { return 1.0 };
    if x < first.x as f64 {
        return first.y;
    }
    let i = p.partition_point(|q| (q.x as f64) <= x);
    if i >= p.len() {
        return p[p.len() - 1].y;
    }
    let (a, b) = (p[i - 1], p[i]);
    let f = (x - a.x as f64) / (b.x as f64 - a.x as f64).max(1e-9);
    let t = if b.shape == CurveShape::Curve { (b.tension + tension_add).clamp(-1.0, 1.0) } else { b.tension };
    let g = curve_at(b.shape, t, f);
    (a.y as f64 + (b.y as f64 - a.y as f64) * g) as f32
}

/// Why a set of points was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveError {
    Empty,
    TooMany,
    /// A point's `x` or `y` is outside 0..1 or not finite, or its tension outside −1..1.
    OutOfRange(usize),
    /// A point comes before the previous one.
    Unordered(usize),
}

/// A curve of up to [`MAX_POINTS`] points, stored inline (no heap): safe to copy into banks that
/// travel to the audio thread.
#[derive(Clone, Copy, Debug)]
pub struct Curve {
    pts: [Pt; MAX_POINTS],
    n: u16,
}

impl Default for Curve {
    fn default() -> Self {
        Curve::flat(1.0)
    }
}

impl PartialEq for Curve {
    fn eq(&self, o: &Self) -> bool {
        self.points() == o.points()
    }
}

impl Curve {
    /// A constant curve at `y`.
    pub fn flat(y: f32) -> Self {
        let mut c = Curve { pts: [pt(0.0, 0.0); MAX_POINTS], n: 2 };
        c.pts[0] = pt(0.0, y);
        c.pts[1] = pt(1.0, y);
        c
    }

    /// Checks `p` (1..=256 points, ordered by `x`, everything inside its range) and stores it.
    pub fn from_points(p: &[Pt]) -> Result<Self, CurveError> {
        check(p)?;
        let mut c = Curve { pts: [pt(0.0, 0.0); MAX_POINTS], n: p.len() as u16 };
        c.pts[..p.len()].copy_from_slice(p);
        Ok(c)
    }

    /// For constant presets known to be valid (panics on a bad one: a bug in the preset).
    pub fn of(p: &[Pt]) -> Self {
        Curve::from_points(p).unwrap_or_else(|e| panic!("bad preset curve: {e:?}"))
    }

    /// Automation-style points (`t` in beats over `width` beats) as a curve over one cycle,
    /// clamped into range (Warp's maps and the old Pump's curves).
    pub fn from_auto(p: &[AutoPoint], width: f64) -> Self {
        let mut c = Curve { pts: [pt(0.0, 0.0); MAX_POINTS], n: 0 };
        let mut last = 0.0f32;
        for q in p.iter().take(MAX_POINTS) {
            let x = ((q.t / width.max(1e-9)) as f32).clamp(last, 1.0);
            last = x;
            c.pts[c.n as usize] = Pt { x, y: q.v.clamp(0.0, 1.0), tension: q.tension.clamp(-1.0, 1.0), shape: q.shape };
            c.n += 1;
        }
        if c.n == 0 {
            return Curve::flat(1.0);
        }
        c
    }

    pub fn points(&self) -> &[Pt] {
        &self.pts[..self.n as usize]
    }

    /// Value at `x` 0..1.
    #[inline]
    pub fn at(&self, x: f64, tension_add: f32) -> f32 {
        eval(self.points(), x, tension_add)
    }
}

/// Checks a point list (see [`CurveError`]).
pub fn check(p: &[Pt]) -> Result<(), CurveError> {
    if p.is_empty() {
        return Err(CurveError::Empty);
    }
    if p.len() > MAX_POINTS {
        return Err(CurveError::TooMany);
    }
    let mut last = 0.0f32;
    for (i, q) in p.iter().enumerate() {
        let ok = |v: f32, lo: f32| v.is_finite() && v >= lo && v <= 1.0;
        if !ok(q.x, 0.0) || !ok(q.y, 0.0) || !ok(q.tension, -1.0) {
            return Err(CurveError::OutOfRange(i));
        }
        if q.x < last {
            return Err(CurveError::Unordered(i));
        }
        last = q.x;
    }
    Ok(())
}

// ---------------------------------------------------------------- clock maths

/// Swing: the second sixteenth (of each pair on a `grid`-beat grid, 0.25 for sixteenths) starts
/// late by `amount` 0..0.75 of a sixteenth; time inside each half is stretched or squeezed so
/// the whole stays on the grid. Returns the swung beat.
#[inline]
pub fn swing(beat: f64, amount: f64, grid: f64) -> f64 {
    let a = amount.clamp(0.0, 0.75);
    if a <= 0.0 || grid <= 0.0 {
        return beat;
    }
    let pair = 2.0 * grid;
    let base = (beat / pair).floor() * pair;
    let u = (beat - base) / pair; // 0..1 across the pair
                                  // the off-sixteenth starts at 0.5 + a/2 of the pair in real time
    let split = 0.5 + 0.5 * a;
    let v = if u < split { 0.5 * u / split } else { 0.5 + 0.5 * (u - split) / (1.0 - split) };
    base + v * pair
}

/// Phase 0..1 of a cycle of `len` beats at `beat`, moved by `nudge` (fraction of a cycle).
#[inline]
pub fn phase(beat: f64, len: f64, nudge: f64) -> f64 {
    let len = len.max(1e-6);
    (beat / len + nudge).rem_euclid(1.0)
}

// ---------------------------------------------------------------- pump curves

/// Where the knee moves for `slope` −1..1 (×2^±1.5), kept inside the cycle (as the old Pump).
#[inline]
pub fn knee_at(knee: f64, slope: f64) -> f64 {
    crate::dsp::pump::knee_at(knee, slope)
}

/// One pump curve: the shape over one cycle and where its active part ends.
#[derive(Clone, Copy, Debug)]
pub struct PumpCurve {
    pub name: &'static str,
    pub knee: f64,
    pub curve: Curve,
}

/// The 16 new curves (after the engine's 16): name, knee, points.
pub const NEW_CURVES: [(&str, f64, &[Pt]); 16] = [
    ("Hard Gate", 0.5, &[pt(0.0, 0.0), hold(0.5, 1.0), pt(1.0, 1.0)]),
    ("Soft Gate", 0.45, &[pt(0.0, 0.0), pt(0.05, 0.0), shaped(0.45, 1.0, 0.6, CurveShape::Double), pt(1.0, 1.0)]),
    ("Long Tail", 0.8, &[pt(0.0, 0.0), bent(0.8, 1.0, 0.5), pt(1.0, 1.0)]),
    ("Short Punch", 0.18, &[pt(0.0, 0.0), bent(0.18, 1.0, -0.5), pt(1.0, 1.0)]),
    ("Exp Fast", 0.35, &[pt(0.0, 0.0), bent(0.35, 1.0, -0.85), pt(1.0, 1.0)]),
    ("Exp Slow", 0.65, &[pt(0.0, 0.0), bent(0.65, 1.0, 0.85), pt(1.0, 1.0)]),
    ("Half Bar", 0.6, &[pt(0.0, 0.0), shaped(0.6, 1.0, 0.0, CurveShape::HalfSine), pt(1.0, 1.0)]),
    ("Double", 0.25, &[pt(0.0, 0.0), bent(0.25, 1.0, -0.4), hold(0.5, 0.0), bent(0.75, 1.0, -0.4), pt(1.0, 1.0)]),
    (
        "Triplet",
        0.2,
        &[
            pt(0.0, 0.0),
            bent(0.2, 1.0, -0.4),
            hold(0.3333, 0.0),
            bent(0.53, 1.0, -0.4),
            hold(0.6667, 0.0),
            bent(0.87, 1.0, -0.4),
            pt(1.0, 1.0),
        ],
    ),
    ("Offbeat", 0.5, &[pt(0.0, 1.0), hold(0.5, 0.0), bent(0.9, 1.0, -0.3), pt(1.0, 1.0)]),
    ("Breath", 0.5, &[pt(0.0, 0.2), shaped(0.5, 1.0, 0.0, CurveShape::Double), shaped(1.0, 0.2, 0.0, CurveShape::Double)]),
    ("Ramp Up", 0.95, &[pt(0.0, 0.0), pt(0.95, 1.0), pt(1.0, 1.0)]),
    ("Tremolo", 0.25, &[pt(0.0, 0.0), shaped(1.0, 1.0, -0.6, CurveShape::Wave)]),
    ("Stutter", 0.125, &[pt(0.0, 0.0), shaped(1.0, 1.0, -0.6, CurveShape::Pulse)]),
    ("Late Sub", 0.7, &[pt(0.0, 0.0), hold(0.12, 0.0), bent(0.7, 1.0, 0.3), hold(0.92, 0.4), pt(1.0, 0.4)]),
    ("Swing Duck", 0.4, &[pt(0.0, 0.0), bent(0.4, 1.0, -0.3), hold(0.6667, 0.3), bent(0.9, 1.0, -0.3), pt(1.0, 1.0)]),
];

/// Number of pump curves.
pub const PUMP_CURVES: usize = 32;

/// The curves Build's three Pump shapes run (smooth pump, hard gate, tremolo): indices into
/// [`pump_curves`].
pub const BUILD_SHAPE_CURVES: [usize; 3] = [3, 16, 28];

/// The 32 pump curves, in button order (built once; call it off the audio thread first,
/// [`PumpEngine::prepare`] does).
pub fn pump_curves() -> &'static [PumpCurve] {
    static C: OnceLock<Vec<PumpCurve>> = OnceLock::new();
    C.get_or_init(|| {
        let mut v: Vec<PumpCurve> = crate::dsp::pump::curves()
            .into_iter()
            .zip(crate::dsp::pump::CURVE_NAMES)
            .map(|(c, name)| PumpCurve { name, knee: c.knee, curve: Curve::from_auto(&c.points, 1.0) })
            .collect();
        for (name, knee, p) in NEW_CURVES {
            v.push(PumpCurve { name, knee, curve: Curve::of(p) });
        }
        assert_eq!(v.len(), PUMP_CURVES);
        v
    })
}

/// Gain 0..1 of `c` at `phase` with `slope` −1..1 (the knee remapped as the old Pump does).
#[inline]
pub fn pump_gain(c: &PumpCurve, phase: f64, slope: f64) -> f32 {
    let x = crate::dsp::pump::remap(phase.clamp(0.0, 1.0), c.knee, knee_at(c.knee, slope));
    c.curve.at(x, 0.0).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------- transient detector

/// What the trigger detector listens for.
pub const DETECTORS: [&str; 5] = ["Full", "Kick", "Snare", "Hats", "Custom"];

/// A transient detector: a band-pass for the chosen drum, a peak follower (10 ms release), a
/// threshold with 6 dB of hysteresis (re-arms only after falling that far below) and a hold-off.
/// One crossing fires once.
#[derive(Clone, Copy, Debug)]
pub struct TriggerDetector {
    kind: usize,
    c1: SvfCoefs,
    c2: SvfCoefs,
    f1: Svf,
    f2: Svf,
    env: f32,
    rel: f32,
    armed: bool,
    since: f64,
    sr: f32,
}

impl Default for TriggerDetector {
    fn default() -> Self {
        let mut d = TriggerDetector {
            kind: 0,
            c1: SvfCoefs::default(),
            c2: SvfCoefs::default(),
            f1: Svf::default(),
            f2: Svf::default(),
            env: 0.0,
            rel: 0.0,
            armed: true,
            since: f64::MAX / 4.0,
            sr: 48_000.0,
        };
        d.set(0, 1000.0, 48_000.0);
        d
    }
}

impl TriggerDetector {
    /// Detector `kind` (index into [`DETECTORS`]); `custom_hz` is Custom's band centre.
    pub fn set(&mut self, kind: usize, custom_hz: f32, sr: f32) {
        self.kind = kind.min(DETECTORS.len() - 1);
        self.sr = sr;
        let (f1, q1, f2, q2) = match self.kind {
            1 => (250.0, 0.7, 250.0, 0.7),   // kick: a low-pass
            2 => (220.0, 1.2, 2500.0, 0.8),  // snare: body band-pass, then a gentle lift
            3 => (7000.0, 0.7, 9000.0, 0.7), // hats: two high-passes
            4 => (custom_hz.clamp(20.0, 18_000.0), 1.5, custom_hz.clamp(20.0, 18_000.0), 1.5),
            _ => (1000.0, 0.7, 1000.0, 0.7),
        };
        self.c1 = SvfCoefs::new(f1, q1, sr);
        self.c2 = SvfCoefs::new(f2, q2, sr);
        self.rel = (-1.0 / (0.01 * sr)).exp();
    }

    /// One mono sample; true when a transient starts here. `thr` linear, `hold_s` samples.
    #[inline]
    pub fn tick(&mut self, x: f32, thr: f32, hold_s: f64) -> bool {
        let y = match self.kind {
            1 => self.f1.tick(&self.c1, x).0,
            2 => {
                let a = self.f1.tick(&self.c1, x).1;
                a + 0.3 * self.f2.tick(&self.c2, a).1
            }
            3 => {
                let a = self.f1.tick(&self.c1, x).2;
                self.f2.tick(&self.c2, a).2
            }
            4 => self.f1.tick(&self.c1, x).1,
            _ => x,
        };
        let a = y.abs();
        self.env = if a > self.env { a } else { crate::dsp::flush(self.env * self.rel) };
        if self.env < thr * 0.5 {
            self.armed = true;
        }
        self.since += 1.0;
        if self.armed && self.env >= thr {
            self.armed = false;
            if self.since >= hold_s {
                self.since = 0.0;
                return true;
            }
        }
        false
    }

    /// The follower's level (linear), for meters.
    pub fn level(&self) -> f32 {
        self.env
    }

    pub fn reset(&mut self) {
        self.f1.reset();
        self.f2.reset();
        self.env = 0.0;
        self.armed = true;
        self.since = f64::MAX / 4.0;
    }
}

// ---------------------------------------------------------------- pump engine

/// What the pump does at one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PumpFrame {
    /// Index into [`pump_curves`].
    pub curve: usize,
    /// Where in the curve, 0..1; `None` = idle (no duck: a one-shot that has run out, a stopped
    /// transport).
    pub phase: Option<f64>,
    /// 0..1: how deep it ducks.
    pub depth: f32,
    /// −1..1: moves the curve's knee earlier or later.
    pub slope: f32,
    /// 0..1: share of the duck the low band (under the crossover) takes.
    pub low: f32,
    /// 0..1: share of the duck the high band takes.
    pub high: f32,
    /// 0..1: how far it also swings left and right once per cycle.
    pub pan: f32,
}

/// The pump: a curve ducking the low and the high band (see the module docs).
#[derive(Clone, Copy, Debug)]
pub struct PumpEngine {
    split: [Splitter; 2],
    g_lo: f32,
    g_hi: f32,
    pan: f32,
    k: f32,
    sr: f32,
    curves: Option<&'static [PumpCurve]>,
    /// Gain the last frame applied to the low and high band (for meters).
    pub meter: [f32; 2],
}

impl Default for PumpEngine {
    fn default() -> Self {
        PumpEngine { split: [Splitter::default(); 2], g_lo: 1.0, g_hi: 1.0, pan: 0.0, k: 1.0, sr: 48_000.0, curves: None, meter: [1.0; 2] }
    }
}

impl PumpEngine {
    /// Off the audio thread: loads the curve library, sets the crossover.
    pub fn prepare(&mut self, sr: f32, crossover_hz: f32) {
        self.sr = sr;
        self.curves = Some(pump_curves());
        self.k = 1.0 - (-1.0 / (0.001 * sr)).exp();
        self.set_crossover(crossover_hz);
        self.reset();
    }

    /// The low/high crossover, Hz (audio-thread safe; move it slowly to avoid zipper noise).
    pub fn set_crossover(&mut self, hz: f32) {
        let f = [hz.clamp(20.0, 0.45 * self.sr) as f64];
        for s in &mut self.split {
            s.set(2, &f, 3, Topology::Complementary, self.sr as f64);
        }
    }

    /// The gain the curve asks for at a frame (before smoothing and band amounts), 0..1.
    pub fn curve_gain(&self, f: &PumpFrame) -> f32 {
        match (self.curves, f.phase) {
            (Some(c), Some(ph)) => pump_gain(&c[f.curve.min(c.len() - 1)], ph, f.slope as f64),
            _ => 1.0,
        }
    }

    /// One stereo frame.
    #[inline]
    pub fn tick(&mut self, x: [f32; 2], f: &PumpFrame) -> [f32; 2] {
        let cv = self.curve_gain(f);
        let duck = (cv - 1.0) * f.depth.clamp(0.0, 1.0);
        let t_lo = 1.0 + duck * f.low.clamp(0.0, 1.0);
        let t_hi = 1.0 + duck * f.high.clamp(0.0, 1.0);
        let t_pan = match f.phase {
            Some(ph) => f.pan.clamp(0.0, 1.0) * (std::f64::consts::TAU * ph).sin() as f32,
            None => 0.0,
        };
        self.g_lo += (t_lo - self.g_lo) * self.k;
        self.g_hi += (t_hi - self.g_hi) * self.k;
        self.pan += (t_pan - self.pan) * self.k;
        self.g_lo = crate::dsp::flush(self.g_lo - 1.0) + 1.0;
        self.g_hi = crate::dsp::flush(self.g_hi - 1.0) + 1.0;
        self.pan = crate::dsp::flush(self.pan);
        self.meter = [self.g_lo, self.g_hi];
        let mut out = [0.0f32; 2];
        let mut b = [0.0f64; MAX_BANDS];
        for c in 0..2 {
            self.split[c].split(x[c] as f64, &mut b);
            out[c] = (b[0] * self.g_lo as f64 + b[1] * self.g_hi as f64) as f32;
        }
        if self.pan != 0.0 {
            // constant-sum balance: the side the pan moves away from dips, the other stays
            let p = self.pan;
            out[0] *= 1.0 - p.max(0.0);
            out[1] *= 1.0 + p.min(0.0);
        }
        out
    }

    pub fn reset(&mut self) {
        for s in &mut self.split {
            s.reset();
        }
        self.g_lo = 1.0;
        self.g_hi = 1.0;
        self.pan = 0.0;
        self.meter = [1.0; 2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_validate_and_evaluate_like_warp_maps() {
        assert_eq!(pump_curves().len(), PUMP_CURVES);
        let engine = crate::dsp::pump::curves();
        for (i, c) in engine.iter().enumerate() {
            let slot = crate::model::WarpSlot { name: String::new(), points: c.points.clone() };
            for k in 0..=200 {
                let x = k as f64 / 200.0;
                let a = slot.value_at(x, 0.0);
                let b = pump_curves()[i].curve.at(x, 0.0);
                assert!((a - b).abs() < 1e-5, "curve {i} at {x}: {a} vs {b}");
            }
        }
        for (name, _, p) in NEW_CURVES {
            check(p).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        }
        assert_eq!(check(&[pt(0.5, 0.0), pt(0.2, 1.0)]), Err(CurveError::Unordered(1)));
        assert_eq!(check(&[pt(0.0, 1.5)]), Err(CurveError::OutOfRange(0)));
        assert_eq!(check(&[]), Err(CurveError::Empty));
        assert_eq!(check(&[pt(0.0, 0.0); 257]), Err(CurveError::TooMany));
    }

    #[test]
    fn swing_keeps_the_grid_and_delays_the_offbeat() {
        assert_eq!(swing(1.0, 0.5, 0.25), 1.0);
        assert!((swing(0.5, 0.5, 0.25) - 0.5).abs() < 1e-12);
        // the off-sixteenth (0.25 in straight time) comes later in real time
        let real = 0.25 * (1.0 + 0.5);
        assert!((swing(real, 0.5, 0.25) - 0.25).abs() < 1e-9);
        assert_eq!(swing(0.3, 0.0, 0.25), 0.3);
        assert!((phase(5.0, 4.0, 0.0) - 0.25).abs() < 1e-12);
        assert!((phase(0.0, 4.0, -0.25) - 0.75).abs() < 1e-12);
    }

    #[test]
    fn pump_equal_bands_is_a_plain_gain_and_low_only_spares_the_highs() {
        let sr = 48_000.0;
        let mut e = PumpEngine::default();
        e.prepare(sr, 150.0);
        let f = PumpFrame { curve: 16, phase: Some(0.1), depth: 1.0, slope: 0.0, low: 1.0, high: 1.0, pan: 0.0 };
        // Hard Gate at 0.1 is fully closed: after the smoothing a full-band duck is silence
        let mut last = [1.0f32; 2];
        for i in 0..4800 {
            let x = (i as f32 * 0.05).sin() * 0.5;
            last = e.tick([x, x], &f);
        }
        assert!(last[0].abs() < 1e-4, "{last:?}");
        // low only: a 5 kHz tone passes untouched
        let mut e = PumpEngine::default();
        e.prepare(sr, 150.0);
        let f = PumpFrame { low: 1.0, high: 0.0, ..f };
        let mut pk = 0f32;
        for i in 0..9600 {
            let x = (std::f32::consts::TAU * 5000.0 * i as f32 / sr).sin() * 0.5;
            let y = e.tick([x, x], &f);
            if i > 4800 {
                pk = pk.max(y[0].abs());
            }
        }
        assert!(pk > 0.48 && pk < 0.52, "{pk}");
        // idle is transparent to rounding
        let mut e = PumpEngine::default();
        e.prepare(sr, 150.0);
        let f = PumpFrame { phase: None, ..f };
        for i in 0..2000 {
            let x = ((i * 7919) % 101) as f32 / 101.0 - 0.5;
            let y = e.tick([x, -x], &f);
            assert!((y[0] - x).abs() < 1e-6 && (y[1] + x).abs() < 1e-6);
        }
    }

    #[test]
    fn detector_fires_on_kicks_not_hats() {
        let sr = 48_000.0;
        let mut d = TriggerDetector::default();
        d.set(1, 1000.0, sr);
        let thr = crate::dsp::db_to_gain(-30.0);
        let mut fires = 0;
        // hats: bursts of high noise every 1/8 at 128 bpm
        let mut rng = super::super::noise::Rng::new(3);
        let mut prev = 0.0f32;
        for i in 0..96_000 {
            let t = (i % 11_250) as f32 / sr;
            // differenced white noise: a hat's bright hiss
            let w = rng.white();
            let x = (w - prev) * 0.5 * (-t * 80.0).exp();
            prev = w;
            if d.tick(x, thr, 0.05 * sr as f64) {
                fires += 1;
            }
        }
        assert!(fires <= 1, "hats fired the kick detector {fires} times");
        d.reset();
        let mut at = Vec::new();
        for i in 0..96_000 {
            let t = (i % 22_500) as f32 / sr;
            let x = (std::f32::consts::TAU * 55.0 * t).sin() * (-t * 12.0).exp() * 0.8;
            if d.tick(x, thr, 0.05 * sr as f64) {
                at.push(i % 22_500);
            }
        }
        assert_eq!(at.len(), 5, "{at:?}");
        assert!(at.iter().all(|&o| o < 48), "kick detected late: {at:?}");
    }
}
