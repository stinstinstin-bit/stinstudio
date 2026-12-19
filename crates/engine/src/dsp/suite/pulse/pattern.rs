//! Pulse's step data: patterns A–P of 32 lanes, each lane with its own length (1–64) and rate,
//! steps with velocity, probability, trig condition, ratchet, flam, ghost, accent, micro-timing
//! and up to 8 parameter locks; the stateless condition logic; and the grid tools (Euclid,
//! fill every N, rotate, randomise, Beat Blend, Commit).
//!
//! In the studio these steps ride on the shared pattern notes (one note source for the grid and
//! the Piano Roll); here a [`PatternBank`] is built off the audio thread and swapped in whole.

use crate::model::{Id, Note};
use crate::transform::euclidean_fill;

use super::params::N_LANES;

pub const MAX_STEPS: usize = 64;
pub const MAX_LOCKS: usize = 8;
pub const N_PATTERNS: usize = 16;
pub const MAX_CHAIN: usize = 64;

pub const RATES: [&str; 6] = ["1/8", "1/16", "1/32", "1/8T", "1/16T", "1/32T"];
pub const RATE_BEATS: [f64; 6] = [0.5, 0.25, 0.125, 1.0 / 3.0, 1.0 / 6.0, 1.0 / 12.0];
pub const RATE_16: u8 = 1;

/// A trig condition (Elektron-style).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cond {
    Always,
    /// Fires on loop `a` of every `b` (1-based `a`).
    Ratio(u8, u8),
    NotRatio(u8, u8),
    Fill,
    NotFill,
    /// The lane's previous conditional step fired.
    Pre,
    NotPre,
    /// The lane above fires at the same time.
    Nei,
    NotNei,
    First,
    NotFirst,
    /// The last loop before the next fill cycle (Fill every N bars).
    Last,
    NotLast,
}

/// A parameter lock: lane field (an index of [`super::params::l`]) to a value in row units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lock {
    pub field: u8,
    pub value: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub on: bool,
    /// 0..1
    pub vel: f32,
    /// 0..1
    pub prob: f32,
    pub cond: Cond,
    /// 1..16 hits.
    pub ratchet: u8,
    /// [`super::roll::RETRIG`] index.
    pub rrate: u8,
    pub rvel: f32,
    pub rpitch: f32,
    /// Grace hit this many ms before (0 = none, up to 30).
    pub flam: f32,
    pub ghost: bool,
    pub accent: bool,
    /// Micro-timing, ±half a step.
    pub nudge: f32,
    /// Semitones on the lane's pitch.
    pub pitch: f32,
    /// Locks glide from the previous value over the step.
    pub slide: bool,
    /// Locks apply without a hit.
    pub trigless: bool,
    pub locks: [Lock; MAX_LOCKS],
    pub nlocks: u8,
}

impl Default for Step {
    fn default() -> Self {
        Step {
            on: false,
            vel: 0.8,
            prob: 1.0,
            cond: Cond::Always,
            ratchet: 1,
            rrate: 0,
            rvel: 0.0,
            rpitch: 0.0,
            flam: 0.0,
            ghost: false,
            accent: false,
            nudge: 0.0,
            pitch: 0.0,
            slide: false,
            trigless: false,
            locks: [Lock { field: 0, value: 0.0 }; MAX_LOCKS],
            nlocks: 0,
        }
    }
}

impl Step {
    pub fn hit(vel: f32) -> Self {
        Step { on: true, vel, ..Step::default() }
    }
    pub fn lock(mut self, field: usize, value: f32) -> Self {
        if (self.nlocks as usize) < MAX_LOCKS {
            self.locks[self.nlocks as usize] = Lock { field: field as u8, value };
            self.nlocks += 1;
        }
        self
    }
    pub fn locks(&self) -> &[Lock] {
        &self.locks[..self.nlocks as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneSeq {
    /// 1..64
    pub len: u8,
    /// [`RATES`] index.
    pub rate: u8,
    pub steps: [Step; MAX_STEPS],
}

impl Default for LaneSeq {
    fn default() -> Self {
        LaneSeq { len: 16, rate: RATE_16, steps: [Step::default(); MAX_STEPS] }
    }
}

impl LaneSeq {
    pub fn step_beats(&self) -> f64 {
        RATE_BEATS[(self.rate as usize).min(RATES.len() - 1)]
    }
    pub fn len(&self) -> usize {
        (self.len as usize).clamp(1, MAX_STEPS)
    }
    pub fn is_empty(&self) -> bool {
        !self.steps[..self.len()].iter().any(|s| s.on || s.trigless)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    pub lanes: [LaneSeq; N_LANES],
    /// Seeds probability, Life and Age (bounces repeat exactly).
    pub seed: u32,
    /// Length for the chain, in beats.
    pub beats: f64,
}

impl Default for Pattern {
    fn default() -> Self {
        Pattern { lanes: [LaneSeq::default(); N_LANES], seed: 0x5EED, beats: 4.0 }
    }
}

/// Patterns A–P and the chain; swapped in whole (move only on the audio thread).
#[derive(Clone, Debug, PartialEq)]
pub struct PatternBank {
    pub pats: Vec<Pattern>,
    pub chain: [u8; MAX_CHAIN],
    pub chain_len: usize,
}

impl Default for PatternBank {
    fn default() -> Self {
        PatternBank { pats: vec![Pattern::default()], chain: [0; MAX_CHAIN], chain_len: 0 }
    }
}

impl PatternBank {
    pub fn single(p: Pattern) -> Self {
        PatternBank { pats: vec![p], ..PatternBank::default() }
    }

    /// The pattern playing at `beat`: the chain when `chain` is on and set, else `sel`.
    pub fn at(&self, beat: f64, sel: usize, chain: bool) -> usize {
        let n = self.pats.len().max(1);
        if chain && self.chain_len > 0 {
            let total: f64 = (0..self.chain_len).map(|i| self.pats[(self.chain[i] as usize).min(n - 1)].beats.max(0.25)).sum();
            let mut b = beat.rem_euclid(total);
            for i in 0..self.chain_len {
                let p = (self.chain[i] as usize).min(n - 1);
                let len = self.pats[p].beats.max(0.25);
                if b < len {
                    return p;
                }
                b -= len;
            }
            return (self.chain[self.chain_len - 1] as usize).min(n - 1);
        }
        sel.min(n - 1)
    }
}

/// Fill state for conditions.
#[derive(Clone, Copy, Debug, Default)]
pub struct FillCtx {
    pub fill: bool,
    /// Fill every N bars (0 = off).
    pub every: u32,
}

impl FillCtx {
    /// Fill active at `beat` (4/4 bars).
    pub fn at(&self, beat: f64) -> bool {
        if self.fill {
            return true;
        }
        if self.every == 0 {
            return false;
        }
        let bar = (beat / 4.0).floor() as i64;
        bar.rem_euclid(self.every as i64) == self.every as i64 - 1
    }
}

/// A stateless hash in 0..1 from a seed, lane and step count (probability, Life, Age).
#[inline]
pub fn hash01(seed: u32, lane: usize, k: i64, salt: u32) -> f32 {
    let mut z = (seed as u64) ^ ((lane as u64) << 40) ^ (k as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ ((salt as u64) << 20);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u64 << 24) as f32
}

/// Whether step count `k` (from beat 0) of `lane` in pattern `p` plays: on, passes its
/// probability and its condition. Stateless (the same answer whichever block asks), bounded
/// (Pre and Nei look back or across at most `depth` levels).
pub fn fires(p: &Pattern, lane: usize, k: i64, fill: &FillCtx, depth: u32) -> bool {
    let ls = &p.lanes[lane];
    let len = ls.len() as i64;
    let s = &ls.steps[k.rem_euclid(len) as usize];
    if !s.on {
        return false;
    }
    if s.prob < 1.0 && hash01(p.seed, lane, k, 1) >= s.prob {
        return false;
    }
    cond_ok(p, lane, k, s.cond, fill, depth)
}

fn cond_ok(p: &Pattern, lane: usize, k: i64, c: Cond, fill: &FillCtx, depth: u32) -> bool {
    let ls = &p.lanes[lane];
    let len = ls.len() as i64;
    let lp = k.div_euclid(len);
    let beat = k as f64 * ls.step_beats();
    match c {
        Cond::Always => true,
        Cond::Ratio(a, b) => lp.rem_euclid(b.max(1) as i64) == (a.max(1) as i64 - 1),
        Cond::NotRatio(a, b) => lp.rem_euclid(b.max(1) as i64) != (a.max(1) as i64 - 1),
        Cond::Fill => fill.at(beat),
        Cond::NotFill => !fill.at(beat),
        Cond::First => lp == 0,
        Cond::NotFirst => lp != 0,
        Cond::Last | Cond::NotLast => {
            let last = if fill.every > 0 {
                let lpc = ((fill.every as f64 * 4.0) / (len as f64 * ls.step_beats())).round().max(1.0) as i64;
                lp.rem_euclid(lpc) == lpc - 1
            } else {
                false
            };
            last == (c == Cond::Last)
        }
        Cond::Pre | Cond::NotPre => {
            if depth >= 4 {
                return false;
            }
            let mut res = false;
            for j in 1..=len {
                let kk = k - j;
                let s = &ls.steps[kk.rem_euclid(len) as usize];
                if s.on && s.cond != Cond::Always {
                    res = fires(p, lane, kk, fill, depth + 1);
                    break;
                }
            }
            res == (c == Cond::Pre)
        }
        Cond::Nei | Cond::NotNei => {
            if depth >= 4 || lane == 0 {
                return c == Cond::NotNei;
            }
            let n = &p.lanes[lane - 1];
            let kn = beat / n.step_beats();
            let res = (kn - kn.round()).abs() < 1e-9 && fires(p, lane - 1, kn.round() as i64, fill, depth + 1);
            res == (c == Cond::Nei)
        }
    }
}

// ------------------------------------------------------------------ grid tools (off-thread)

/// Euclid fill through the existing generator ([`crate::transform::euclidean_fill`]): the
/// same onsets and accents the Channel Rack's Euclid writes, as steps (`len_steps` 16ths).
pub fn euclid(lane: &mut LaneSeq, k: u32, n: u32, rotate: i32, vel: f32, len_steps: u32) {
    let mut notes: Vec<Note> = Vec::new();
    euclidean_fill(&mut notes, 0 as Id, k, n, rotate, vel, len_steps);
    lane.len = len_steps.clamp(1, MAX_STEPS as u32) as u8;
    lane.rate = RATE_16;
    for s in lane.steps.iter_mut() {
        *s = Step::default();
    }
    for nt in &notes {
        let i = nt.step.round() as usize;
        if i < MAX_STEPS && (nt.step - i as f32).abs() < 1e-4 {
            lane.steps[i] = Step::hit(nt.v);
        } else if i < MAX_STEPS {
            lane.steps[i] = Step { nudge: nt.step - i as f32, ..Step::hit(nt.v) };
        }
    }
}

/// A hit every `n` steps from `offset`.
pub fn fill_every(lane: &mut LaneSeq, n: usize, offset: usize, vel: f32) {
    let len = lane.len();
    for i in 0..len {
        if n > 0 && i >= offset && (i - offset) % n == 0 {
            lane.steps[i] = Step::hit(vel);
        }
    }
}

/// Rotates the lane's steps by `by` (positive = later).
pub fn rotate(lane: &mut LaneSeq, by: i32) {
    let len = lane.len();
    let old = lane.steps;
    for i in 0..len {
        let j = (i as i32 - by).rem_euclid(len as i32) as usize;
        lane.steps[i] = old[j];
    }
}

/// Seeded random hits at `density` (0..1).
pub fn randomize(lane: &mut LaneSeq, density: f32, seed: u32, lane_i: usize) {
    let len = lane.len();
    for i in 0..len {
        let r = hash01(seed, lane_i, i as i64, 7);
        lane.steps[i] = if r < density { Step::hit(0.6 + 0.4 * hash01(seed, lane_i, i as i64, 8)) } else { Step::default() };
    }
}

/// Beat Blend: each lane's step comes from `a` or `b`, chosen per step from the seed with
/// `amount` the chance of `b`.
pub fn blend(a: &Pattern, b: &Pattern, amount: f32, seed: u32) -> Pattern {
    let mut o = a.clone();
    for l in 0..N_LANES {
        if hash01(seed, l, -1, 3) < 0.5 && b.lanes[l].len != a.lanes[l].len {
            o.lanes[l].len = b.lanes[l].len;
            o.lanes[l].rate = b.lanes[l].rate;
        }
        for i in 0..MAX_STEPS {
            if hash01(seed, l, i as i64, 4) < amount {
                o.lanes[l].steps[i] = b.lanes[l].steps[i];
            }
        }
    }
    o
}
