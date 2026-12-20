//! Where Build's Pump, Motion and Stutter modules plug into the suite's shared engines.
//!
//! The approved suite plan has these three run on engines other devices own, so the sound is the
//! same everywhere and nothing is written twice: Pump on Contour's pump engine, Motion (phaser,
//! flanger, chorus) on Gyre's engines, Stutter (slices, tape stop, the half-time fake drop) on
//! Contour's time engine. Build works out everything each module should do at every sample (the
//! targets below, from its BUILD amount, entry, curve and detail controls) and calls its slot at
//! the right place in the chain:
//!
//! ```text
//! Sweep ─ Crush ─ Stutter ─ Pitch ─ Pump ─ Motion ─ Space ─ Width ─ Glue
//!                                  (Pump can also sit after Space)
//! ```
//!
//! - Pump: [`PumpEngine`] with the curve `BUILD_SHAPE_CURVES[shape]` (smooth pump, hard gate,
//!   tremolo), phased on the song's beat, the low band left alone with Highs only.
//! - Motion: Gyre's all-pass core (phaser, six stages) and its flanger core (flanger; chorus is
//!   the same core with a longer, feedback-free delay), one LFO per side a quarter apart, mixed
//!   in by `mix`.
//! - Stutter: [`BuildStutter`] on the time engine. It reads 2 samples behind the input (the
//!   interpolator), which is inaudible and left out of Build's reported latency.
//!
//! The targets also feed Build's meters.

/// What Pump should do at one sample. Depth 0 = off.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PumpTargets {
    /// 0..1: how deep the volume dips.
    pub depth: f32,
    /// Length of one pump, beats (1/4 note = 1.0, down to 1/32 = 0.125 at the top).
    pub rate_beats: f64,
    /// 0..1: how far it also swings left and right at the same rate.
    pub pan: f32,
    /// 0 smooth pump, 1 hard gate, 2 tremolo (see `params::PUMP_SHAPES`).
    pub shape: usize,
    /// Pump only above the low end.
    pub highs_only: bool,
}

/// What Motion should do at one sample. Mix 0 = off.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MotionTargets {
    /// 0..0.4: wet share.
    pub mix: f32,
    /// LFO rate, Hz (0.2 → 4 Hz as it rises), or, with `sync`, beats per cycle.
    pub rate: f32,
    pub sync: bool,
    /// 0..1: sweep depth.
    pub depth: f32,
    /// 0 phaser, 1 flanger, 2 chorus (see `params::MOTION_TYPES`).
    pub kind: usize,
}

/// What Stutter should do at one sample. `slice_beats` 0 = off.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StutterTargets {
    /// Length of the repeated slice, beats: 1/4 note (1.0) down to 1/64 (0.0625) at the drop.
    pub slice_beats: f64,
    /// 0..1 through the tape stop (1 = stopped), 0 when there is none.
    pub tape: f32,
    /// Play every second slice backwards.
    pub reverse: bool,
    /// This sample is in the half-time fake-drop bar.
    pub half_time: bool,
    /// Beat the current slices are counted from (the start of the stutter), for the time map.
    pub from_beat: f64,
}

use crate::dsp::shared::pumpcurve::{PumpEngine, PumpFrame, BUILD_SHAPE_CURVES};
use crate::dsp::shared::timefx::BuildStutter;
use crate::dsp::suite::gyre::flange::{FlangeCore, FlangeIn, FlangeStyle};
use crate::dsp::suite::gyre::phase::{PhaseCore, MAX_STAGES};

/// Where Pump's Highs only splits off the low end, Hz.
const PUMP_CROSSOVER_HZ: f32 = 150.0;
/// Phaser stages.
const PHASER_STAGES: usize = 6;
/// The phaser's sweep moves every this many samples (its coefficients glide in between).
const SWEEP_STEP: usize = 32;

/// Pump's slot (Contour's pump engine).
#[derive(Clone, Copy, Debug, Default)]
pub struct PumpSlot {
    engine: PumpEngine,
}

impl PumpSlot {
    pub fn prepare(&mut self, sr: f32) {
        self.engine.prepare(sr, PUMP_CROSSOVER_HZ);
    }
    /// One frame at `beat`.
    #[inline]
    pub fn tick(&mut self, x: [f32; 2], t: &PumpTargets, beat: f64) -> [f32; 2] {
        let phase = (t.depth > 0.0 && t.rate_beats > 0.0).then(|| beat.rem_euclid(t.rate_beats) / t.rate_beats);
        let frame = PumpFrame {
            curve: BUILD_SHAPE_CURVES[t.shape.min(BUILD_SHAPE_CURVES.len() - 1)],
            phase,
            depth: t.depth,
            slope: 0.0,
            low: if t.highs_only { 0.0 } else { 1.0 },
            high: 1.0,
            pan: t.pan,
        };
        self.engine.tick(x, &frame)
    }
    pub fn reset(&mut self) {
        self.engine.reset();
    }
}

/// Motion's slot (Gyre's phaser and flanger cores; chorus on the flanger core).
#[derive(Clone, Debug)]
pub struct MotionSlot {
    sr: f32,
    phase: [PhaseCore; 2],
    flange: [FlangeCore; 2],
    /// Free-running LFO position, cycles (unsynced rates).
    lfo: f64,
    /// Samples until the phaser's sweep moves again.
    step_left: usize,
}

impl Default for MotionSlot {
    fn default() -> Self {
        MotionSlot { sr: 48_000.0, phase: [PhaseCore::default(); 2], flange: Default::default(), lfo: 0.0, step_left: 0 }
    }
}

impl MotionSlot {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        for c in &mut self.phase {
            c.prepare(sr);
        }
        for c in &mut self.flange {
            c.prepare(sr);
        }
        self.reset();
    }
    /// One frame at `beat`.
    #[inline]
    pub fn tick(&mut self, x: [f32; 2], t: &MotionTargets, beat: f64) -> [f32; 2] {
        let mix = t.mix.clamp(0.0, 1.0);
        // the LFO: synced, beats per cycle on the song's beat; free, Hz
        let pos = if t.sync {
            beat / f64::from(t.rate.max(1e-3))
        } else {
            self.lfo = (self.lfo + f64::from(t.rate.max(0.0)) / f64::from(self.sr)).fract();
            self.lfo
        };
        let lfo = |off: f64| ((pos + off) * std::f64::consts::TAU).sin() as f32;
        let sweep = [lfo(0.0), lfo(0.25)];
        let depth = t.depth.clamp(0.0, 1.0);
        let wet: [f32; 2] = match t.kind {
            0 => {
                if self.step_left == 0 {
                    let drift = [1.0f32; MAX_STAGES];
                    for (core, s) in self.phase.iter_mut().zip(sweep) {
                        core.set_sweep(700.0 * (2.0 * depth * s).exp2(), 1.0, &drift, PHASER_STAGES, SWEEP_STEP);
                    }
                    self.step_left = SWEEP_STEP;
                }
                self.step_left -= 1;
                // the all-passed signal summed with the dry makes the notches
                let [a, b] = &mut self.phase;
                [0.5 * (x[0] + a.tick(x[0], 0.5, 0.0)), 0.5 * (x[1] + b.tick(x[1], 0.5, 0.0))]
            }
            1 => {
                let p = FlangeIn {
                    style: FlangeStyle::Classic,
                    center_s: 0.0025,
                    depth,
                    fb: 0.5,
                    voices: 1,
                    spacing: 0.0,
                    range_s: 0.012,
                    diffuse: 0.0,
                };
                let [a, b] = &mut self.flange;
                [a.tick(x[0], sweep[0], 0.0, &p), b.tick(x[1], sweep[1], 0.0, &p)]
            }
            _ => {
                let p = FlangeIn {
                    style: FlangeStyle::Classic,
                    center_s: 0.012,
                    depth: 0.3 * depth,
                    fb: 0.0,
                    voices: 1,
                    spacing: 0.0,
                    range_s: 0.03,
                    diffuse: 0.0,
                };
                let [a, b] = &mut self.flange;
                [a.tick(x[0], sweep[0], 0.0, &p), b.tick(x[1], sweep[1], 0.0, &p)]
            }
        };
        [x[0] + (wet[0] - x[0]) * mix, x[1] + (wet[1] - x[1]) * mix]
    }
    pub fn reset(&mut self) {
        for c in &mut self.phase {
            c.reset();
        }
        for c in &mut self.flange {
            c.reset();
        }
        self.lfo = 0.0;
        self.step_left = 0;
    }
}

/// Stutter's slot (Contour's time engine).
#[derive(Default)]
pub struct StutterSlot {
    engine: BuildStutter,
}

impl StutterSlot {
    pub fn prepare(&mut self, sr: f32) {
        self.engine.prepare(sr);
    }
    /// One frame at `beat`, at the song's `bpm`.
    #[inline]
    pub fn tick(&mut self, x: [f32; 2], t: &StutterTargets, beat: f64, bpm: f64) -> [f32; 2] {
        self.engine.tick(x, t.slice_beats, t.tape, t.reverse, t.half_time, t.from_beat, beat, bpm)
    }
    pub fn reset(&mut self) {
        self.engine.reset();
    }
    /// The time engine's own read delay (2 samples), inaudible: not added to Build's latency.
    pub fn latency_samples(&self) -> usize {
        self.engine.latency_samples()
    }
}
