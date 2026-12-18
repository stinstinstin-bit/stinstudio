//! Contour's curves as data: the 12 Draw patterns (ten lanes plus the Filter lane's resonance
//! curve each), the 36 time and 36 volume slots of Time mode, and the 12 Trance Gate patterns.
//!
//! A [`Patterns`] is built and edited off the audio thread, checked as it is built (at most 256
//! points per curve, ordered, every value inside 0..1; at most 12 patterns and 72 slots by
//! construction), and travels to the audio thread whole through `Processor::swap_data`
//! (`Box<Patterns>`); the old one comes back to be dropped off the audio thread. All curves live
//! in one point pool, so the box is a few kilobytes plus the points actually drawn.
//!
//! Factory content: every pattern and gate pattern below; Time's slots 1–16 are Warp's factory
//! slots (`warp_factory.json`) and 17–36 the first maps of Warp's library (`warp_library.json`)
//! not already among them, so maps drawn for Warp play the same in Contour.

use crate::dsp::shared::pumpcurve::{bent, check, eval, hold, pt, shaped, CurveError, Pt};
use crate::model::{AutoPoint, CurveShape};

pub const PATTERNS: usize = 12;
/// Curves per Draw pattern: the ten lanes, then the Filter lane's resonance.
pub const LANE_CURVES: usize = 11;
pub const RES_CURVE: usize = 10;
pub const SLOTS: usize = 36;
pub const MAX_STEPS: usize = 64;

/// One gate step: how loud it opens (0 = closed) and for how much of its length (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub level: f32,
    pub len: f32,
}

const OFF: Step = Step { level: 0.0, len: 1.0 };

/// One Trance Gate pattern: `count` steps (1..64), a left and a right row (the right one is
/// used when the device's left/right switch is on).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GatePattern {
    pub count: u8,
    pub l: [Step; MAX_STEPS],
    pub r: [Step; MAX_STEPS],
}

impl GatePattern {
    /// From a step string: `X` full, `x` half level, `-` tied (open, longer), `.` closed. The
    /// right row is the left shifted by `r_shift` steps.
    pub fn from_str(s: &str, r_shift: usize) -> Self {
        let n = s.len().clamp(1, MAX_STEPS);
        let mut l = [OFF; MAX_STEPS];
        for (i, c) in s.bytes().take(n).enumerate() {
            l[i] = match c {
                b'X' => Step { level: 1.0, len: 0.8 },
                b'x' => Step { level: 0.5, len: 0.8 },
                b'-' => Step { level: 1.0, len: 1.0 },
                _ => OFF,
            };
        }
        let mut r = [OFF; MAX_STEPS];
        for i in 0..n {
            r[(i + r_shift) % n] = l[i];
        }
        GatePattern { count: n as u8, l, r }
    }

    /// Values clamped into range, count into 1..64.
    pub fn sanitized(mut self) -> Self {
        self.count = self.count.clamp(1, MAX_STEPS as u8);
        for s in self.l.iter_mut().chain(self.r.iter_mut()) {
            let f = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
            s.level = f(s.level);
            s.len = f(s.len);
        }
        self
    }
}

type Span = (u32, u32);

/// Everything Contour draws from (see the module docs).
#[derive(Clone, Debug)]
pub struct Patterns {
    pts: Vec<Pt>,
    draw: [[Span; LANE_CURVES]; PATTERNS],
    time: [Span; SLOTS],
    vol: [Span; SLOTS],
    pub gate: [GatePattern; PATTERNS],
}

impl Patterns {
    fn push(&mut self, p: &[Pt]) -> Result<Span, CurveError> {
        check(p)?;
        let a = self.pts.len() as u32;
        self.pts.extend_from_slice(p);
        Ok((a, self.pts.len() as u32))
    }

    #[inline]
    fn get(&self, s: Span) -> &[Pt] {
        &self.pts[s.0 as usize..s.1 as usize]
    }

    /// Draw pattern `p`'s curve `c` (a lane, or [`RES_CURVE`]).
    #[inline]
    pub fn lane(&self, p: usize, c: usize) -> &[Pt] {
        self.get(self.draw[p.min(PATTERNS - 1)][c.min(LANE_CURVES - 1)])
    }

    /// Time mode's time slot `i`.
    #[inline]
    pub fn time_slot(&self, i: usize) -> &[Pt] {
        self.get(self.time[i.min(SLOTS - 1)])
    }

    /// Time mode's volume slot `i`.
    #[inline]
    pub fn vol_slot(&self, i: usize) -> &[Pt] {
        self.get(self.vol[i.min(SLOTS - 1)])
    }

    /// Replace a Draw curve (off the audio thread). Refuses a bad curve.
    pub fn set_lane(&mut self, p: usize, c: usize, points: &[Pt]) -> Result<(), CurveError> {
        let s = self.push(points)?;
        self.draw[p.min(PATTERNS - 1)][c.min(LANE_CURVES - 1)] = s;
        self.compact();
        Ok(())
    }

    /// Replace a time slot (off the audio thread).
    pub fn set_time_slot(&mut self, i: usize, points: &[Pt]) -> Result<(), CurveError> {
        let s = self.push(points)?;
        self.time[i.min(SLOTS - 1)] = s;
        self.compact();
        Ok(())
    }

    /// Replace a volume slot (off the audio thread).
    pub fn set_vol_slot(&mut self, i: usize, points: &[Pt]) -> Result<(), CurveError> {
        let s = self.push(points)?;
        self.vol[i.min(SLOTS - 1)] = s;
        self.compact();
        Ok(())
    }

    /// Replace a gate pattern (off the audio thread); values are clamped into range.
    pub fn set_gate(&mut self, p: usize, g: GatePattern) {
        self.gate[p.min(PATTERNS - 1)] = g.sanitized();
    }

    /// Drops points no curve uses any more.
    fn compact(&mut self) {
        let old = std::mem::take(&mut self.pts);
        let mut out = Patterns { pts: Vec::with_capacity(old.len()), ..self.clone_empty() };
        let re = |out: &mut Patterns, s: Span| out.push(&old[s.0 as usize..s.1 as usize]).expect("stored curves are valid");
        for p in 0..PATTERNS {
            for c in 0..LANE_CURVES {
                out.draw[p][c] = re(&mut out, self.draw[p][c]);
            }
        }
        for i in 0..SLOTS {
            out.time[i] = re(&mut out, self.time[i]);
            out.vol[i] = re(&mut out, self.vol[i]);
        }
        *self = out;
    }

    fn clone_empty(&self) -> Patterns {
        Patterns { pts: Vec::new(), draw: self.draw, time: self.time, vol: self.vol, gate: self.gate }
    }

    /// Every pattern neutral: lanes at rest, time slots live, volume slots full, gates open.
    pub fn neutral() -> Box<Self> {
        let mut p = Patterns {
            pts: Vec::new(),
            draw: [[(0, 0); LANE_CURVES]; PATTERNS],
            time: [(0, 0); SLOTS],
            vol: [(0, 0); SLOTS],
            gate: [GatePattern::from_str("----------------", 0); PATTERNS],
        };
        for pat in 0..PATTERNS {
            for c in 0..LANE_CURVES {
                p.draw[pat][c] = p.push(&flat(rest(c))).unwrap();
            }
        }
        for i in 0..SLOTS {
            p.time[i] = p.push(&flat(1.0)).unwrap();
            p.vol[i] = p.push(&flat(1.0)).unwrap();
        }
        Box::new(p)
    }

    /// The factory content (off the audio thread).
    pub fn factory() -> Box<Self> {
        let mut p = Patterns::neutral();
        for (i, f) in FACTORY.iter().enumerate() {
            for (c, curve) in f.iter().enumerate() {
                if let Some(points) = curve {
                    p.draw[i][c] = p.push(points).expect("factory curve");
                }
            }
        }
        for (i, g) in GATES.iter().enumerate() {
            p.gate[i] = GatePattern::from_str(g.0, g.1);
        }
        let (time, vol) = warp_slots();
        for i in 0..SLOTS {
            if let Some(t) = time.get(i) {
                p.time[i] = p.push(t).expect("warp time map");
            }
            if let Some(v) = vol.get(i) {
                p.vol[i] = p.push(v).expect("warp volume map");
            }
        }
        p.compact();
        p
    }
}

/// A lane's resting value: where its curve does nothing.
pub const fn rest(c: usize) -> f32 {
    match c {
        0 | 1 | 5 | RES_CURVE => 1.0,
        2..=4 => 0.5,
        _ => 0.0,
    }
}

fn flat(y: f32) -> [Pt; 2] {
    [pt(0.0, y), pt(1.0, y)]
}

/// Value of `points` at `x` 0..1.
#[inline]
pub fn at(points: &[Pt], x: f64, tension: f32) -> f32 {
    eval(points, x, tension)
}

/// Warp maps (points over one 4-beat bar) as curves over one cycle.
fn convert(points: &[AutoPoint]) -> Vec<Pt> {
    let mut v: Vec<Pt> = Vec::with_capacity(points.len());
    let mut last = 0.0f32;
    for q in points.iter().take(crate::dsp::shared::pumpcurve::MAX_POINTS) {
        let x = ((q.t / crate::model::WARP_BAR) as f32).clamp(last, 1.0);
        last = x;
        v.push(Pt { x, y: q.v.clamp(0.0, 1.0), tension: q.tension.clamp(-1.0, 1.0), shape: q.shape });
    }
    if v.is_empty() {
        v.extend_from_slice(&flat(1.0));
    }
    v
}

/// Time's 36 + 36 factory slots from Warp's factory slots and library.
pub fn warp_slots() -> (Vec<Vec<Pt>>, Vec<Vec<Pt>>) {
    let f = crate::dsp::warp::factory_maps();
    let lib = crate::dsp::warp::library();
    let mut time: Vec<Vec<Pt>> = f.time.iter().map(|s| convert(&s.points)).collect();
    let mut vol: Vec<Vec<Pt>> = f.vol.iter().map(|s| convert(&s.points)).collect();
    let names_t: Vec<&str> = f.time.iter().map(|s| s.name.as_str()).collect();
    let names_v: Vec<&str> = f.vol.iter().map(|s| s.name.as_str()).collect();
    for m in lib.time.iter().filter(|m| !names_t.contains(&m.name.as_str())) {
        if time.len() < SLOTS {
            time.push(convert(&m.points));
        }
    }
    for m in lib.vol.iter().filter(|m| !names_v.contains(&m.name.as_str())) {
        if vol.len() < SLOTS {
            vol.push(convert(&m.points));
        }
    }
    (time, vol)
}

// ---------------------------------------------------------------- factory patterns

const C: CurveShape = CurveShape::Curve;
const DOUBLE: CurveShape = CurveShape::Double;
const PULSE: CurveShape = CurveShape::Pulse;
const WAVE: CurveShape = CurveShape::Wave;
const STAIRS: CurveShape = CurveShape::Stairs;
const HALFSINE: CurveShape = CurveShape::HalfSine;

/// Tension that gives `n` cycles of a Pulse or Wave segment.
const fn cycles(n: u32) -> f32 {
    (n as f32 - 1.0) / 15.0 * 2.0 - 1.0
}

/// Tension that gives `n` steps of a Stairs segment.
const fn steps(n: u32) -> f32 {
    (n as f32 - 2.0) / 14.0 * 2.0 - 1.0
}

const DUCK: &[Pt] = &[pt(0.0, 0.0), bent(0.5, 1.0, -0.3), pt(1.0, 1.0)];
const OPENER: &[Pt] = &[pt(0.0, 0.2), bent(0.5, 0.85, 0.3), bent(1.0, 0.2, -0.3)];
const HAT_PAN: &[Pt] = &[pt(0.0, 0.15), hold(0.5, 0.85), pt(1.0, 0.85)];
const TALK: &[Pt] = &[pt(0.0, 0.35), hold(0.25, 0.7), hold(0.375, 0.45), hold(0.5, 0.8), hold(0.75, 0.4), hold(0.875, 0.65), pt(1.0, 0.65)];
const TALK_DRIVE: &[Pt] = &[pt(0.0, 0.2), hold(0.25, 0.6), hold(0.5, 0.3), hold(0.75, 0.7), pt(1.0, 0.7)];
const GROWL: &[Pt] = &[
    pt(0.0, 0.3),
    hold(0.0625, 0.75),
    hold(0.125, 0.4),
    hold(0.1875, 0.9),
    hold(0.25, 0.3),
    hold(0.3125, 0.6),
    hold(0.375, 0.85),
    hold(0.4375, 0.35),
    hold(0.5, 0.7),
    hold(0.5625, 0.3),
    hold(0.625, 0.95),
    hold(0.6875, 0.5),
    hold(0.75, 0.4),
    hold(0.8125, 0.8),
    hold(0.875, 0.3),
    hold(0.9375, 0.7),
    pt(1.0, 0.7),
];
const GROWL_DRIVE: &[Pt] = &[pt(0.0, 0.8), shaped(1.0, 0.2, steps(8), STAIRS)];
const TRIPLET_GATE: &[Pt] = &[pt(0.0, 0.0), shaped(1.0, 1.0, cycles(12), PULSE)];
const STUTTER_TIME: &[Pt] = &[pt(0.0, 1.0), hold(0.5, 1.0), shaped(1.0, 0.25, steps(4), STAIRS)];
const SKIP: &[Pt] = &[pt(0.0, 1.0), hold(0.375, 0.0), hold(0.5, 1.0), hold(0.875, 0.0), pt(1.0, 0.0)];
const BASSLINE: &[Pt] = &[
    pt(0.0, 0.25),
    hold(0.125, 0.6),
    hold(0.25, 0.3),
    hold(0.375, 0.75),
    hold(0.5, 0.25),
    hold(0.625, 0.55),
    hold(0.75, 0.35),
    hold(0.875, 0.8),
    pt(1.0, 0.8),
];
const REPEAT_TIME: &[Pt] = &[pt(0.0, 1.0), hold(0.5, 1.0), pt(0.5, 0.75), pt(0.75, 0.75), pt(0.75, 0.5), pt(1.0, 0.5)];
const BLOOM: &[Pt] = &[pt(0.0, 0.5), bent(1.0, 1.0, 0.4)];
const REVERSE_TIME: &[Pt] = &[pt(0.0, 1.0), hold(0.5, 1.0), pt(1.0, 0.0)];
const TAPE_TIME: &[Pt] = &[pt(0.0, 1.0), hold(0.5, 1.0), shaped(1.0, 0.75, -1.0, HALFSINE)];
const TAPE_VOL: &[Pt] = &[pt(0.0, 1.0), hold(0.5, 1.0), shaped(1.0, 0.0, -0.6, C)];
const SWEEP: &[Pt] = &[pt(0.0, 0.3), shaped(0.5, 0.85, 0.0, DOUBLE), shaped(1.0, 0.3, 0.0, DOUBLE)];
const PAN_SINE: &[Pt] = &[pt(0.0, 0.5), shaped(0.25, 0.9, 0.0, DOUBLE), shaped(0.75, 0.1, 0.0, DOUBLE), shaped(1.0, 0.5, 0.0, DOUBLE)];
const WOBBLE: &[Pt] = &[pt(0.0, 0.2), shaped(1.0, 0.8, cycles(2), WAVE)];
const GATE16: &[Pt] = &[pt(0.0, 0.0), shaped(1.0, 1.0, cycles(16), PULSE)];
const CRUSH_STEPS: &[Pt] = &[pt(0.0, 0.0), hold(0.75, 0.8), pt(1.0, 0.8)];
const NOISE_RISE: &[Pt] = &[pt(0.0, 0.0), bent(1.0, 0.8, 0.5)];
const LIQUID_RAMP: &[Pt] = &[pt(0.0, 0.1), shaped(1.0, 0.9, 0.0, DOUBLE)];
const DIVE: &[Pt] = &[pt(0.0, 0.5), hold(0.75, 0.5), bent(1.0, 0.25, 0.5)];
const RES_STEPS: &[Pt] = &[pt(0.0, 0.6), hold(0.5, 1.0), pt(1.0, 1.0)];

type Pat = [Option<&'static [Pt]>; LANE_CURVES];

/// The 12 factory Draw patterns: volume, filter, pan, width, pitch, time, drive, noise, crush,
/// liquid, resonance (`None` = at rest). A preset turns on the lanes it uses by their depth.
const FACTORY: [Pat; PATTERNS] = [
    // 1 Opener: an off-beat filter open, a beat duck
    [Some(DUCK), Some(OPENER), Some(PAN_SINE), Some(BLOOM), None, None, None, Some(NOISE_RISE), None, Some(LIQUID_RAMP), None],
    // 2 Hat pan
    [Some(DUCK), Some(SWEEP), Some(HAT_PAN), Some(BLOOM), None, None, None, None, None, None, None],
    // 3 Talk
    [Some(DUCK), Some(TALK), None, None, None, None, Some(TALK_DRIVE), None, None, None, Some(RES_STEPS)],
    // 4 Growl
    [Some(GATE16), Some(GROWL), None, None, None, None, Some(GROWL_DRIVE), None, Some(CRUSH_STEPS), None, None],
    // 5 Garage chop
    [Some(TRIPLET_GATE), Some(OPENER), None, None, None, Some(STUTTER_TIME), None, None, None, None, None],
    // 6 Two-step skip
    [Some(SKIP), Some(SWEEP), Some(HAT_PAN), None, None, None, None, None, None, None, None],
    // 7 Bassline steps
    [Some(DUCK), Some(BASSLINE), None, None, None, None, Some(TALK_DRIVE), None, None, None, Some(RES_STEPS)],
    // 8 Phrase repeat
    [Some(DUCK), Some(SWEEP), None, Some(BLOOM), None, Some(REPEAT_TIME), None, None, None, Some(LIQUID_RAMP), None],
    // 9 Reverse
    [Some(DUCK), Some(SWEEP), None, Some(BLOOM), None, Some(REVERSE_TIME), None, None, None, None, None],
    // 10 Tape stop
    [Some(TAPE_VOL), Some(SWEEP), None, None, Some(DIVE), Some(TAPE_TIME), None, None, None, None, None],
    // 11 Groove A
    [Some(GATE16), Some(WOBBLE), Some(PAN_SINE), Some(BLOOM), None, None, None, None, Some(CRUSH_STEPS), None, None],
    // 12 Groove B
    [Some(TRIPLET_GATE), Some(BASSLINE), Some(HAT_PAN), None, None, None, Some(GROWL_DRIVE), None, None, Some(LIQUID_RAMP), None],
];

/// The 12 factory gate patterns: steps, right-row shift.
const GATES: [(&str, usize); PATTERNS] = [
    ("X.X.X.X.X.X.X.X.", 0),
    ("XxXxXxXxXxXxXxXx", 0),
    ("X.XX.XX.X.XX.XX.", 0),
    ("X--.X--.X--.X.X.", 0),
    ("X..X..X..X..X.X.", 0),
    ("XX.XX.X.XX.XX.X.", 1),
    ("X.x.X.x.X.x.XxXx", 0),
    ("-.-.-.-.-.-.-.-.", 0),
    ("X...X...X...X...", 2),
    ("XXX.XXX.XXX.XXXX", 0),
    ("X.X..X.X..X.X.X.", 3),
    ("XxX.xXx.XxX.xXxX", 1),
];

/// The editor's Pattern tools (copy and paste are the UI's): pure functions on one curve, off
/// the audio thread; the result goes back through [`Patterns::set_lane`] (or a slot setter),
/// which checks it. Each keeps `x` in 0..1, ordered, and `y` in 0..1.
pub mod tools {
    use super::{CurveShape, Pt};
    use crate::dsp::shared::pumpcurve::{eval, hold, pt, CurveError, MAX_POINTS};

    fn bends(s: CurveShape) -> bool {
        matches!(s, CurveShape::Curve | CurveShape::HalfSine)
    }

    /// Upside down: `y` → 1 − `y` (shapes are relative to their segment, so they carry over).
    pub fn invert(p: &[Pt]) -> Vec<Pt> {
        p.iter().map(|q| Pt { y: 1.0 - q.y, ..*q }).collect()
    }

    /// Levels scaled around `centre` by `k` (0 flattens, 2 doubles the swing), clamped to 0..1.
    pub fn scale(p: &[Pt], centre: f32, k: f32) -> Vec<Pt> {
        p.iter().map(|q| Pt { y: (centre + (q.y - centre) * k).clamp(0.0, 1.0), ..*q }).collect()
    }

    /// Back to front: the value at `x` becomes the value at 1 − `x`. A hold (jump at its end)
    /// becomes a jump at its start.
    pub fn mirror(p: &[Pt]) -> Vec<Pt> {
        let n = p.len();
        let mut out: Vec<Pt> = Vec::with_capacity(n + 4);
        if n == 0 {
            return out;
        }
        out.push(pt(1.0 - p[n - 1].x, p[n - 1].y));
        for j in (1..n).rev() {
            // the segment p[j-1] → p[j], walked backwards
            let (a, b) = (p[j - 1], p[j]);
            let x_end = 1.0 - a.x;
            match b.shape {
                CurveShape::Hold => {
                    // forwards: a's value, then the jump to b at b.x; backwards: the jump first
                    out.push(pt(1.0 - b.x, a.y));
                    out.push(pt(x_end, a.y));
                }
                s => {
                    let t = if bends(s) { -b.tension } else { b.tension };
                    out.push(Pt { x: x_end, y: a.y, tension: t, shape: s });
                }
            }
        }
        out
    }

    /// Twice as fast: the curve twice, each in half the length.
    pub fn double(p: &[Pt]) -> Result<Vec<Pt>, CurveError> {
        if 2 * p.len() > MAX_POINTS {
            return Err(CurveError::TooMany);
        }
        let mut out: Vec<Pt> = p.iter().map(|q| Pt { x: q.x * 0.5, ..*q }).collect();
        out.extend(p.iter().map(|q| Pt { x: 0.5 + q.x * 0.5, ..*q }));
        Ok(out)
    }

    /// Half as fast: the first half stretched over the whole length (a segment crossing the
    /// middle ends straight at its value there).
    pub fn halve(p: &[Pt]) -> Vec<Pt> {
        let mut out: Vec<Pt> = p.iter().filter(|q| q.x <= 0.5).map(|q| Pt { x: q.x * 2.0, ..*q }).collect();
        if !matches!(out.last(), Some(q) if q.x >= 1.0) {
            out.push(pt(1.0, eval(p, 0.5, 0.0)));
        }
        out
    }

    /// The envelope sequencer: one held level per step (1–64 steps).
    pub fn sequence(levels: &[f32]) -> Vec<Pt> {
        let n = levels.len().clamp(1, 64);
        let lv = |i: usize| levels.get(i).copied().unwrap_or(1.0).clamp(0.0, 1.0);
        let mut out = vec![pt(0.0, lv(0))];
        for i in 1..n {
            out.push(hold(i as f32 / n as f32, lv(i)));
        }
        out.push(hold(1.0, lv(n - 1)));
        out
    }

    /// Dice: `steps` random held levels between `lo` and `hi`, the same for the same `seed`.
    pub fn dice(seed: u64, steps: usize, lo: f32, hi: f32) -> Vec<Pt> {
        let mut s = seed ^ 0x9E37_79B9_7F4A_7C15;
        let (lo, hi) = (lo.clamp(0.0, 1.0).min(hi.clamp(0.0, 1.0)), hi.clamp(0.0, 1.0).max(lo.clamp(0.0, 1.0)));
        let levels: Vec<f32> = (0..steps.clamp(1, 64))
            .map(|_| {
                s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                lo + (hi - lo) * ((s >> 40) as f32 / (1u64 << 24) as f32)
            })
            .collect();
        sequence(&levels)
    }
}
