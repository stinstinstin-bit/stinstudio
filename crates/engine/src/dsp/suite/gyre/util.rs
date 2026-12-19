//! Small pieces every Gyre engine shares: default-constructible wrappers for the shared delay
//! line and SVF coefficients, a DC blocker and the loop limiters.

use std::ops::{Deref, DerefMut};

use super::super::super::shared::delayline::DelayLine;
use super::super::super::shared::svf::SvfCoefs;
use super::super::super::{flush, saturate_tanh};

/// The shared delay line, empty until `prepare` sizes it.
#[derive(Clone, Debug)]
pub struct Line(pub DelayLine);

impl Default for Line {
    fn default() -> Self {
        Line(DelayLine::empty())
    }
}

impl Line {
    pub fn new(max_delay: usize) -> Self {
        Line(DelayLine::new(max_delay))
    }
}

impl Deref for Line {
    type Target = DelayLine;
    fn deref(&self) -> &DelayLine {
        &self.0
    }
}

impl DerefMut for Line {
    fn deref_mut(&mut self) -> &mut DelayLine {
        &mut self.0
    }
}

/// SVF coefficients with a default.
#[derive(Clone, Copy, Debug)]
pub struct Coefs(pub SvfCoefs);

impl Default for Coefs {
    fn default() -> Self {
        Coefs(SvfCoefs::new(1000.0, 0.707, 48_000.0))
    }
}

impl Coefs {
    pub fn new(fc: f32, q: f32, sr: f32) -> Self {
        Coefs(SvfCoefs::new(fc.clamp(10.0, 0.45 * sr), q, sr))
    }
}

/// First-order DC blocker (about 10 Hz).
#[derive(Clone, Copy, Debug, Default)]
pub struct DcBlock {
    x1: f32,
    y1: f32,
    r: f32,
}

impl DcBlock {
    pub fn prepare(&mut self, sr: f32) {
        self.r = (-std::f32::consts::TAU * 10.0 / sr.max(1.0)).exp();
        self.reset();
    }
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = flush(x - self.x1 + self.r * self.y1);
        self.x1 = x;
        self.y1 = y;
        y
    }
    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }
}

/// The feedback soft clip: unity slope at 0, never above ±1 (so `fb · clip` stays under ±1).
#[inline]
pub fn clip(x: f32) -> f32 {
    saturate_tanh(x)
}

/// A loop limiter that lets a loop sit at `ceil` (soft) instead of running away.
#[inline]
pub fn limit(x: f32, ceil: f32) -> f32 {
    ceil * saturate_tanh(x / ceil)
}

/// An equal-sum window for crossfaded ramps: sin² of the ramp position (two windows half a
/// cycle apart, or four a quarter apart halved, add up to one).
#[inline]
pub fn window(p: f32) -> f32 {
    let s = (std::f32::consts::PI * p).sin();
    s * s
}

/// A ceiling for resonant wets: exact below ±1.2, then bending smoothly towards ±2 (a resonant
/// phaser or flanger on a full-scale square stays within the design's ±2).
#[inline]
pub fn ceiling(x: f32) -> f32 {
    const KNEE: f32 = 1.2;
    const ROOM: f32 = 0.8;
    let a = x.abs();
    if a <= KNEE {
        x
    } else {
        (KNEE + ROOM * saturate_tanh((a - KNEE) / ROOM)).copysign(x)
    }
}
