//! Pump mode: sidechain-style ducking from the 32 curves of [`crate::dsp::shared::pumpcurve`],
//! synced to the song (every RATE, moved by NUDGE) or triggered by a note or a kick (one cycle
//! per trigger), with the low and high bands ducking by their own amounts and an optional pan
//! swing. MIX sets how deep it ducks (the design's "in Pump: MIX sets duck depth"); the wet/dry
//! mix stays at 100 %. The old engine Pump plays as the compat voice "Classic" (`compat.rs`).

use super::clock::Tick;
use super::params::*;
use super::util::Lat;
use crate::dsp::shared::pumpcurve::{phase, PumpEngine, PumpFrame};
use crate::dsp::suite::kit::choice;

#[derive(Clone, Copy, Debug, Default)]
pub struct PumpSet {
    pub curve: usize,
    pub rate: f64,
    pub slope: f32,
    pub low: f32,
    pub high: f32,
    pub nudge: f64,
    pub xover: f32,
    pub pan: f32,
    pub depth: f32,
    pub triggered: bool,
}

impl PumpSet {
    pub fn from(v: &[f32; N]) -> Self {
        let speed = [2.0, 1.0, 0.5][choice(v[idx::PU_SPEED], 3)];
        PumpSet {
            curve: choice(v[idx::PU_CURVE], PUMP_CURVES.len()),
            rate: PUMP_RATE_BEATS[choice(v[idx::PU_RATE], PUMP_RATE_BEATS.len())] * speed,
            slope: v[idx::PU_SLOPE] / 100.0,
            low: v[idx::PU_LOW] / 100.0,
            high: v[idx::PU_HIGH] / 100.0,
            nudge: v[idx::PU_NUDGE] as f64 / 100.0,
            xover: v[idx::PU_XOVER],
            pan: v[idx::PU_PAN] / 100.0,
            depth: v[idx::MIX] / 100.0,
            triggered: choice(v[idx::TRIGGER], TRIGGERS.len()) != TRIG_SYNC,
        }
    }
}

#[derive(Default)]
pub struct PumpMode {
    pub eng: PumpEngine,
    lat: Lat<{ super::draw::LAT }>,
    xo: f32,
    sr: f32,
}

impl PumpMode {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.xo = 120.0;
        self.eng.prepare(sr, self.xo);
        self.lat.reset();
    }

    pub fn reset(&mut self) {
        self.eng.reset();
        self.lat.reset();
    }

    pub fn control(&mut self, s: &PumpSet) {
        if (s.xover - self.xo).abs() > 0.002 * self.xo {
            self.xo = s.xover;
            self.eng.set_crossover(self.xo);
        }
    }

    /// The curve's phase for a clock tick (`None` = no duck).
    #[inline]
    pub fn phase_at(s: &PumpSet, ck: &Tick) -> Option<f64> {
        if !ck.active || (s.triggered && ck.t >= s.rate) {
            None
        } else {
            Some(phase(ck.t, s.rate, s.nudge))
        }
    }

    #[inline]
    pub fn tick(&mut self, x: [f32; 2], ck: &Tick, s: &PumpSet) -> [f32; 2] {
        let x = self.lat.tick(x);
        let f = PumpFrame {
            curve: s.curve,
            phase: Self::phase_at(s, ck),
            depth: s.depth * ck.vel,
            slope: s.slope,
            low: s.low,
            high: s.high,
            pan: s.pan,
        };
        self.eng.tick(x, &f)
    }
}
