//! A pattern's feel: its groove (a timing and velocity template from the project's groove pool)
//! and its non-destructive quantize. Both apply when the timeline is built, on copies of the
//! notes, like swing: the written notes never change. See `docs/stinstudio/specs/groove.md`.
//!
//! The order: quantize, then the groove; a pattern without a groove swings instead (its own
//! swing plus the channel's). The channel functions (arpeggio, echo) run afterwards.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::chanfunc::splitmix;
use crate::model::{Id, Pattern, Project};

/// Most points one groove holds (four 4/4 bars of 16ths).
pub const GROOVE_POINTS_MAX: usize = 64;
/// Most grooves one project holds.
pub const GROOVES_MAX: usize = 64;
pub const GROOVE_NAME_MAX: usize = 80;
/// The largest global groove amount (130 %).
pub const GROOVE_AMOUNT_MAX: f32 = 1.3;
/// The quantize grid, in 16th steps: 1/64 to a 4/4 bar.
pub const QUANTIZE_GRID: (f32, f32) = (0.25, 16.0);
/// The weakest transient a groove is taken from, of the file's strongest.
pub const HIT_THRESHOLD: f32 = 0.25;

/// A timing and velocity template: one point per grid step of its cycle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Groove {
    pub id: Id,
    pub name: String,
    pub base: GrooveBase,
    /// One per grid step of the cycle (1..=[`GROOVE_POINTS_MAX`]): a one-bar 16th groove has 16.
    pub points: Vec<GroovePoint>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GrooveBase {
    #[default]
    Sixteenth,
    Eighth,
    SixteenthTriplet,
    EighthTriplet,
}

impl GrooveBase {
    /// The grid step in 16ths.
    pub fn steps(self) -> f64 {
        match self {
            GrooveBase::Sixteenth => 1.0,
            GrooveBase::Eighth => 2.0,
            GrooveBase::SixteenthTriplet => 2.0 / 3.0,
            GrooveBase::EighthTriplet => 4.0 / 3.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroovePoint {
    /// Timing offset as a fraction of one grid step, −0.5..=0.5.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub shift: f32,
    /// Velocity multiplier 0..=2 (1 = unchanged).
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub vel: f32,
}

/// How a pattern uses a groove.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrooveUse {
    pub groove: Id,
    /// 0..1: how much of the timing applies.
    #[serde(default = "one")]
    pub timing: f32,
    /// −1..1: how much of the velocity applies (negative inverts the accents).
    #[serde(default)]
    pub velocity: f32,
    /// 0..1: seeded timing jitter, up to ±½ grid step.
    #[serde(default)]
    pub random: f32,
}

/// Non-destructive quantize of one channel in one pattern.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quantize {
    /// Grid in 16th steps ([`QUANTIZE_GRID`]), triplets included (2/3, 4/3, 8/3).
    pub grid: f32,
    /// 0..1: how far starts move toward the grid.
    pub amount: f32,
    /// Also move note ends (lengths are kept when false).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ends: bool,
}

/// A pattern's non-destructive feel (`stinFeel` on the wire). Empty for every older pattern.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Feel {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groove: Option<GrooveUse>,
    /// By channel id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", deserialize_with = "crate::model::id_map")]
    pub quantize: BTreeMap<Id, Quantize>,
}

fn one() -> f32 {
    1.0
}
fn is_one(v: &f32) -> bool {
    *v == 1.0
}
fn is_zero(v: &f32) -> bool {
    *v == 0.0
}
fn within(v: f32, (lo, hi): (f32, f32)) -> bool {
    v.is_finite() && (lo..=hi).contains(&v)
}
/// `v` in the range, or `or` when it is not a number.
pub(crate) fn fit(v: f32, (lo, hi): (f32, f32), or: f32) -> f32 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        or
    }
}

impl Groove {
    pub fn check(&self) -> Result<(), String> {
        if self.points.is_empty() || self.points.len() > GROOVE_POINTS_MAX {
            return Err(format!("a groove has 1..={GROOVE_POINTS_MAX} points"));
        }
        if self.points.iter().any(|p| !within(p.shift, (-0.5, 0.5)) || !within(p.vel, (0.0, 2.0))) {
            return Err("a groove point's shift is -0.5..0.5 and its vel 0..2".into());
        }
        if self.name.chars().count() > GROOVE_NAME_MAX {
            return Err(format!("a groove name has at most {GROOVE_NAME_MAX} characters"));
        }
        Ok(())
    }
}

impl Quantize {
    pub fn check(&self) -> Result<(), String> {
        if !within(self.grid, QUANTIZE_GRID) || !within(self.amount, (0.0, 1.0)) {
            return Err("quantize: the grid is 0.25..16 steps and the amount 0..1".into());
        }
        Ok(())
    }
}

impl Feel {
    pub fn is_empty(&self) -> bool {
        self.groove.is_none() && self.quantize.is_empty()
    }

    /// What `putPattern` accepts: a groove of the pool, channels of the project, values in range.
    pub(crate) fn check(&self, p: &Project) -> Result<(), crate::ops::OpError> {
        use crate::ops::OpError;
        if let Some(g) = &self.groove {
            if !p.stin.grooves.iter().any(|x| x.id == g.groove) {
                return Err(OpError::Missing { what: "groove", id: g.groove });
            }
            if !within(g.timing, (0.0, 1.0)) || !within(g.velocity, (-1.0, 1.0)) || !within(g.random, (0.0, 1.0)) {
                return Err(OpError::Invalid("groove timing and random are 0..1, velocity -1..1".into()));
            }
        }
        for (ch, q) in &self.quantize {
            if p.channel(*ch).is_none() {
                return Err(OpError::Missing { what: "channel", id: *ch });
            }
            q.check().map_err(OpError::Invalid)?;
        }
        Ok(())
    }
}

/// Brings grooves and feels of a loaded file to what the ops accept (a file is data: nothing here
/// refuses).
pub(crate) fn migrate(p: &mut Project) {
    let mut seen = std::collections::HashSet::new();
    p.stin.groove_amount = fit(p.stin.groove_amount, (0.0, GROOVE_AMOUNT_MAX), 1.0);
    p.stin.grooves.retain_mut(|g| {
        g.points.truncate(GROOVE_POINTS_MAX);
        for x in &mut g.points {
            x.shift = fit(x.shift, (-0.5, 0.5), 0.0);
            x.vel = fit(x.vel, (0.0, 2.0), 1.0);
        }
        if g.name.chars().count() > GROOVE_NAME_MAX {
            g.name = g.name.chars().take(GROOVE_NAME_MAX).collect();
        }
        !g.points.is_empty() && seen.insert(g.id)
    });
    p.stin.grooves.truncate(GROOVES_MAX);
    let grooves: Vec<Id> = p.stin.grooves.iter().map(|g| g.id).collect();
    let channels: Vec<Id> = p.channels.iter().map(|c| c.id).collect();
    for f in p.patterns.iter_mut().map(|pt| &mut pt.feel) {
        f.groove = f.groove.filter(|g| grooves.contains(&g.groove)).map(|g| GrooveUse {
            groove: g.groove,
            timing: fit(g.timing, (0.0, 1.0), 1.0),
            velocity: fit(g.velocity, (-1.0, 1.0), 0.0),
            random: fit(g.random, (0.0, 1.0), 0.0),
        });
        f.quantize.retain(|ch, q| {
            q.grid = fit(q.grid, QUANTIZE_GRID, 1.0);
            q.amount = fit(q.amount, (0.0, 1.0), 1.0);
            channels.contains(ch)
        });
    }
}

/// A note's place as written (or repeated by its channel's loop): steps in 16ths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub step: f64,
    pub len: f64,
    pub vel: f32,
}

/// One pattern's feel, resolved: what [`crate::engine`]'s timeline build and the melody
/// reference ask where a note plays.
pub struct Placer<'a> {
    pt: &'a Pattern,
    groove: Option<(&'a Groove, GrooveUse)>,
    amount: f64,
}

impl<'a> Placer<'a> {
    pub fn new(p: &'a Project, pt: &'a Pattern) -> Self {
        let groove = pt.feel.groove.and_then(|u| p.stin.grooves.iter().find(|g| g.id == u.groove && !g.points.is_empty()).map(|g| (g, u)));
        Self { pt, groove, amount: f64::from(p.stin.groove_amount) }
    }

    /// Where the note of channel `ch` and key `key` plays; `chan_swing` is the channel's own
    /// swing. A groove decides the timing alone: the pattern's and the channel's swing do not add
    /// to it.
    pub fn place(&self, ch: Id, key: u8, chan_swing: f32, n: Placed) -> Placed {
        let mut n = n;
        if let Some(q) = self.pt.feel.quantize.get(&ch) {
            // `transform::quantize`'s arithmetic, on the copy
            let to = |s: f32| s + ((s / q.grid).round() * q.grid - s) * q.amount;
            let start = to(n.step as f32);
            if q.ends {
                let end = to((n.step + n.len) as f32);
                // a note shorter than the grid keeps its length instead of vanishing
                if f64::from(end - start) > 1e-3 {
                    n.len = f64::from(end - start);
                }
            }
            n.step = f64::from(start);
        }
        let Some((g, u)) = &self.groove else {
            let step = n.step as f32;
            let swing = (self.pt.swing + chan_swing).min(1.0);
            n.step = f64::from(step + crate::model::swing_offset(step, swing));
            return n;
        };
        let grid = g.base.steps();
        let len = g.points.len();
        let at = n.step / grid;
        let i = at.floor();
        let (a, b) = (g.points[i as usize % len], g.points[(i as usize + 1) % len]);
        let f = at - i;
        let shift = f64::from(a.shift) * (1.0 - f) + f64::from(b.shift) * f;
        let hit = g.points[at.round() as usize % len];
        let jitter = if u.random > 0.0 {
            let h = splitmix(splitmix(self.pt.id ^ ch.rotate_left(24)) ^ n.step.to_bits() ^ (u64::from(key) << 1));
            ((h >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * f64::from(u.random)
        } else {
            0.0
        };
        n.step = (n.step + grid * (shift * f64::from(u.timing) + jitter) * self.amount).max(0.0);
        n.vel = (f64::from(n.vel) * (1.0 + (f64::from(hit.vel) - 1.0) * f64::from(u.velocity) * self.amount)).clamp(0.0, 1.0) as f32;
        n
    }
}

/// A groove that ships with the app: choosing one copies it into the project's pool.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FactoryGroove {
    pub id: String,
    pub name: String,
    pub base: GrooveBase,
    pub points: Vec<GroovePoint>,
}

pub fn factory() -> &'static [FactoryGroove] {
    static LIST: std::sync::OnceLock<Vec<FactoryGroove>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| serde_json::from_str(include_str!("grooves.json")).expect("the factory grooves"))
}

/// One hit a groove is read from: where it plays in 16th steps from the cycle's start, and how
/// strong it is (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub step: f64,
    pub strength: f32,
}

/// The groove of `hits` over a cycle of `bars` bars of `bar_steps` 16ths: each hit counts for its
/// nearest grid step, with the strength-weighted mean of the deviations as the step's timing and
/// the mean strength, against the whole groove's, as its velocity. A step nothing plays on stays
/// neutral. The groove's id is 0: whoever adds it to the pool gives it one.
pub fn extract(hits: &[Hit], base: GrooveBase, bars: u32, bar_steps: f64, name: &str) -> Result<Groove, String> {
    let grid = base.steps();
    let cycle = f64::from(bars) * bar_steps / grid;
    let n = cycle.round();
    if bars == 0 || (cycle - n).abs() > 1e-6 || n < 1.0 {
        return Err("this grid doesn't fit whole bars of the song's signature: pick another grid".into());
    }
    if n > GROOVE_POINTS_MAX as f64 {
        return Err(format!("a groove has at most {GROOVE_POINTS_MAX} steps: take fewer bars or a coarser grid"));
    }
    let n = n as usize;
    // per step: strength, strength × deviation, hits
    let mut slots = vec![(0.0f64, 0.0f64, 0u32); n];
    for h in hits.iter().filter(|h| h.step.is_finite() && h.strength > 0.0) {
        let u = h.step / grid;
        let k = u.round();
        let s = &mut slots[(k as i64).rem_euclid(n as i64) as usize];
        let w = f64::from(h.strength);
        *s = (s.0 + w, s.1 + w * (u - k), s.2 + 1);
    }
    let filled = slots.iter().filter(|s| s.2 > 0).count();
    if filled == 0 || filled * 4 < n {
        return Err("too few hits to read a groove: try a busier loop or a lower threshold".into());
    }
    let mean = slots.iter().filter(|s| s.2 > 0).map(|s| s.0 / f64::from(s.2)).sum::<f64>() / filled as f64;
    let points = slots
        .iter()
        .map(|&(w, d, c)| {
            if c == 0 {
                return GroovePoint { shift: 0.0, vel: 1.0 };
            }
            GroovePoint { shift: (d / w).clamp(-0.5, 0.5) as f32, vel: (w / f64::from(c) / mean).clamp(0.0, 2.0) as f32 }
        })
        .collect();
    Ok(Groove { id: 0, name: name.chars().take(GROOVE_NAME_MAX).collect(), base, points })
}

/// The cycle a groove is taken over when none is asked for: the whole bars there are, at most
/// four, and no more than the grid's points hold.
pub(crate) fn default_bars(whole: f64, base: GrooveBase, bar_steps: f64) -> u32 {
    let fits = (GROOVE_POINTS_MAX as f64 * base.steps() / bar_steps + 1e-6).floor();
    whole.min(fits).clamp(1.0, 4.0) as u32
}

/// The groove a pattern's notes are written with (of channel `ch` alone, when given): the same
/// statistics as from a recording, from the notes' starts and velocities.
pub fn from_pattern(p: &Project, pattern: Id, ch: Option<Id>, base: GrooveBase, bars: Option<u32>) -> Result<Groove, String> {
    let pt = p.patterns.iter().find(|x| x.id == pattern).ok_or_else(|| format!("no pattern with id {pattern}"))?;
    let bar_steps = pt.bar_beats() * 4.0;
    let end = pt.len * 4.0;
    let hits: Vec<Hit> = pt
        .notes
        .iter()
        .filter(|n| !n.muted && !n.slide && ch.is_none_or(|c| n.ch == c) && f64::from(n.step) < end - 1e-4)
        .map(|n| Hit { step: f64::from(n.step), strength: n.v })
        .collect();
    let bars = bars.unwrap_or_else(|| default_bars((end / bar_steps).floor(), base, bar_steps));
    extract(&hits, base, bars, bar_steps, &format!("{} groove", pt.name))
}
