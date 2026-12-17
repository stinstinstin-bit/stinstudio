//! Envelopes and LFOs for the suite's instruments and modulated effects (Vertex first).
//!
//! Both are stepped by a sample count (`advance(n)`) and computed from their position in time,
//! not by accumulating per-sample increments, so running them at control rate (Vertex steps
//! them every 32 samples) gives the same values wherever the host's blocks fall. Nothing here
//! allocates.

#![allow(clippy::needless_range_loop, clippy::should_implement_trait)] // DSP index loops over parallel arrays read clearer; `next()` is a sample tick, not an iterator

use std::f32::consts::TAU;

use super::super::flush;

/// A segment shape on 0..1 → 0..1. `c` in −1..1: 0 is a straight line; above 0 the segment
/// moves fast first and slows (an RC charge: the analog attack and the exponential decay),
/// below 0 it starts slowly and speeds up.
#[inline]
pub fn curve(x: f32, c: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let k = 6.0 * c.clamp(-1.0, 1.0);
    if k.abs() < 1e-3 {
        x
    } else {
        (1.0 - (-k * x).exp()) / (1.0 - (-k).exp())
    }
}

/// Envelope settings, in samples (sustain 0..1, curves −1..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnvParams {
    pub delay: f32,
    pub attack: f32,
    pub hold: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    pub a_curve: f32,
    pub d_curve: f32,
    pub r_curve: f32,
}

impl Default for EnvParams {
    fn default() -> Self {
        EnvParams {
            delay: 0.0,
            attack: 48.0,
            hold: 0.0,
            decay: 4800.0,
            sustain: 1.0,
            release: 4800.0,
            a_curve: 0.0,
            d_curve: 0.6,
            r_curve: 0.6,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Stage {
    #[default]
    Idle,
    Delay,
    Attack,
    Hold,
    Decay,
    Sustain,
    Release,
}

/// A delay–attack–hold–decay–sustain–release envelope with a curve per segment. A retrigger
/// starts the attack from the current level (no jump); a release starts from wherever it is.
#[derive(Clone, Copy, Debug, Default)]
pub struct Env {
    pub stage: Stage,
    /// Samples spent in the current stage.
    t: f32,
    /// Level the attack or release started from.
    from: f32,
    v: f32,
}

impl Env {
    pub fn value(&self) -> f32 {
        self.v
    }

    pub fn idle(&self) -> bool {
        self.stage == Stage::Idle
    }

    pub fn released(&self) -> bool {
        matches!(self.stage, Stage::Release | Stage::Idle)
    }

    /// Gate on: from the current level (a retrigger of a sounding note does not jump).
    pub fn trigger(&mut self) {
        self.from = self.v;
        self.t = 0.0;
        self.stage = Stage::Delay;
    }

    /// Gate on from zero (a new voice).
    pub fn start(&mut self) {
        self.v = 0.0;
        self.trigger();
    }

    pub fn release(&mut self) {
        if self.stage != Stage::Idle && self.stage != Stage::Release {
            self.from = self.v;
            self.t = 0.0;
            self.stage = Stage::Release;
        }
    }

    pub fn kill(&mut self) {
        *self = Env::default();
    }

    /// Moves `n` samples on and returns the level there.
    pub fn advance(&mut self, n: f32, p: &EnvParams) -> f32 {
        let mut left = n;
        // each pass either finishes the step inside a stage or moves to the next stage
        for _ in 0..8 {
            let len = match self.stage {
                Stage::Idle => {
                    self.v = 0.0;
                    return 0.0;
                }
                Stage::Delay => p.delay,
                Stage::Attack => p.attack,
                Stage::Hold => p.hold,
                Stage::Decay => p.decay,
                Stage::Sustain => f32::INFINITY,
                Stage::Release => p.release,
            };
            let room = len - self.t;
            if left < room {
                self.t += left;
                break;
            }
            left -= room.max(0.0);
            self.t = 0.0;
            self.stage = match self.stage {
                Stage::Delay => Stage::Attack,
                Stage::Attack => {
                    self.from = 1.0;
                    Stage::Hold
                }
                Stage::Hold => Stage::Decay,
                Stage::Decay => Stage::Sustain,
                Stage::Release => Stage::Idle,
                s => s,
            };
        }
        let s = p.sustain.clamp(0.0, 1.0);
        self.v = match self.stage {
            Stage::Idle => 0.0,
            Stage::Delay => self.from,
            Stage::Attack => {
                let x = self.t / p.attack.max(1.0);
                self.from + (1.0 - self.from) * curve(x, p.a_curve)
            }
            Stage::Hold => 1.0,
            Stage::Decay => 1.0 - (1.0 - s) * curve(self.t / p.decay.max(1.0), p.d_curve),
            Stage::Sustain => s,
            Stage::Release => self.from * (1.0 - curve(self.t / p.release.max(1.0), p.r_curve)),
        };
        self.v = flush(self.v);
        self.v
    }
}

/// LFO shapes.
pub mod shape {
    pub const SINE: u8 = 0;
    pub const TRIANGLE: u8 = 1;
    pub const SAW_UP: u8 = 2;
    pub const SAW_DOWN: u8 = 3;
    pub const SQUARE: u8 = 4;
    pub const SAMPLE_HOLD: u8 = 5;
    pub const SMOOTH_RANDOM: u8 = 6;
    pub const CHAOS: u8 = 7;
    pub const NAMES: [&str; 8] = ["Sine", "Triangle", "Saw up", "Saw down", "Square", "S&H", "Smooth random", "Chaos"];
}

/// A low-frequency oscillator in −1..1 (the one-shot runs a single cycle and holds).
#[derive(Clone, Copy, Debug)]
pub struct Lfo {
    /// Phase in cycles (0..1).
    pub phase: f64,
    rng: u32,
    sh: f32,
    sh_prev: f32,
    /// Chaos: a logistic map's state, stepped once per cycle and smoothed between steps.
    chaos: f32,
    out: f32,
    done: bool,
}

impl Lfo {
    pub fn new(seed: u32) -> Self {
        let mut l = Lfo { phase: 0.0, rng: seed | 1, sh: 0.0, sh_prev: 0.0, chaos: 0.37, out: 0.0, done: false };
        l.sh = l.rand();
        l.sh_prev = l.sh;
        l
    }

    fn rand(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Restart at `phase` (a retriggered LFO's note-on).
    pub fn reset(&mut self, phase: f32) {
        self.phase = (phase as f64).rem_euclid(1.0);
        self.done = false;
    }

    pub fn value(&self) -> f32 {
        self.out
    }

    fn at(&self, shape: u8, ph: f32) -> f32 {
        match shape {
            shape::SINE => (TAU * ph).sin(),
            shape::TRIANGLE => {
                if ph < 0.25 {
                    4.0 * ph
                } else if ph < 0.75 {
                    2.0 - 4.0 * ph
                } else {
                    4.0 * ph - 4.0
                }
            }
            shape::SAW_UP => 2.0 * ph - 1.0,
            shape::SAW_DOWN => 1.0 - 2.0 * ph,
            shape::SQUARE => {
                if ph < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            shape::SAMPLE_HOLD => self.sh,
            shape::SMOOTH_RANDOM => {
                let s = ph * ph * (3.0 - 2.0 * ph);
                self.sh_prev + (self.sh - self.sh_prev) * s
            }
            _ => {
                let s = ph * ph * (3.0 - 2.0 * ph);
                self.sh_prev + (self.sh - self.sh_prev) * s
            }
        }
    }

    /// Moves `n` samples on at `hz` and returns the value there. `one_shot`: stop at the end of
    /// the first cycle. `smooth` 0..1 slews the output (steps of the square and S&H round off).
    pub fn advance(&mut self, n: u32, hz: f32, sr: f32, shape: u8, one_shot: bool, smooth: f32) -> f32 {
        let hz = if hz.is_finite() { hz.clamp(0.0, sr * 0.45) } else { 0.0 };
        if !self.done {
            self.phase += hz as f64 * n as f64 / sr as f64;
            if self.phase >= 1.0 {
                if one_shot {
                    self.phase = 1.0 - 1e-7;
                    self.done = true;
                } else {
                    let wraps = self.phase.floor();
                    self.phase -= wraps;
                    // new random targets once per cycle (several cycles inside one step: the last)
                    self.sh_prev = self.sh;
                    if shape == shape::CHAOS {
                        // a logistic map at r = 3.95: deterministic chaos, bounded in 0..1
                        self.chaos = (3.95 * self.chaos * (1.0 - self.chaos)).clamp(1e-4, 1.0 - 1e-4);
                        self.sh = self.chaos * 2.0 - 1.0;
                    } else {
                        self.sh = self.rand();
                    }
                }
            }
        }
        let v = self.at(shape, self.phase as f32);
        let k = if smooth <= 0.0 { 1.0 } else { 1.0 - (-(n as f32) / (smooth.clamp(0.0, 1.0) * 0.05 * sr).max(1.0)).exp() };
        self.out = flush(self.out + (v - self.out) * k).clamp(-1.0, 1.0);
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p() -> EnvParams {
        EnvParams {
            delay: 10.0,
            attack: 100.0,
            hold: 50.0,
            decay: 200.0,
            sustain: 0.5,
            release: 300.0,
            a_curve: 0.0,
            d_curve: 0.5,
            r_curve: 0.5,
        }
    }

    #[test]
    fn envelope_runs_its_stages_and_does_not_depend_on_step_size() {
        let mut a = Env::default();
        let mut b = Env::default();
        a.start();
        b.start();
        let pa = p();
        for k in 0..50 {
            let va = a.advance(32.0, &pa);
            let mut vb = 0.0;
            for _ in 0..4 {
                vb = b.advance(8.0, &pa);
            }
            assert!((va - vb).abs() < 1e-5, "step {k}: {va} vs {vb}");
            if k == 30 {
                a.release();
                b.release();
            }
        }
        assert!(a.idle());
    }

    #[test]
    fn retrigger_starts_from_the_current_level() {
        let mut e = Env::default();
        let pp = p();
        e.start();
        e.advance(400.0, &pp);
        let before = e.value();
        e.trigger();
        let after = e.advance(1.0, &pp);
        assert!((before - after).abs() < 0.02);
    }

    #[test]
    fn lfos_stay_in_range() {
        for s in 0..8 {
            let mut l = Lfo::new(3);
            for _ in 0..10_000 {
                let v = l.advance(32, 7.3, 48_000.0, s, false, 0.0);
                assert!((-1.0..=1.0).contains(&v));
            }
        }
    }

    #[test]
    fn one_shot_holds_after_a_cycle() {
        let mut l = Lfo::new(1);
        l.reset(0.0);
        for _ in 0..100 {
            l.advance(480, 1.0, 48_000.0, shape::SAW_UP, true, 0.0);
        }
        assert!(l.value() > 0.99);
    }

    #[test]
    fn curves_meet_their_ends() {
        for c in [-1.0, -0.3, 0.0, 0.4, 1.0] {
            assert!(curve(0.0, c).abs() < 1e-6);
            assert!((curve(1.0, c) - 1.0).abs() < 1e-5);
        }
        assert!(curve(0.2, 0.8) > 0.2);
        assert!(curve(0.2, -0.8) < 0.2);
    }
}
