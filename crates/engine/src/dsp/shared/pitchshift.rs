//! A small real-time pitch shifter for loops (shimmer in a reverb tank, a pitch voicing in an
//! echo): two read heads sweep a delay line at the speed the ratio asks for and crossfade with
//! sin² windows that always sum to 1, so a constant input comes out constant. It adds no gain,
//! so it can sit inside a feedback loop. Bloom's splice shifter (grain-aligned, higher quality
//! for solo material) remains the one for pitch shifting as a job; this one is for washes and
//! repeats, where its slight chorus is part of the sound.
//!
//! No allocation after [`PitchShift::new`]; block-size independent.

#![allow(clippy::needless_range_loop, clippy::should_implement_trait)] // DSP index loops over parallel arrays read clearer; `next()` is a sample tick, not an iterator

use std::f32::consts::PI;

use super::delayline::DelayLine;

pub struct PitchShift {
    line: DelayLine,
    /// Window length (samples).
    win: f32,
    phase: f32,
    ratio: f32,
}

impl Default for PitchShift {
    fn default() -> Self {
        PitchShift { line: DelayLine::empty(), win: 4.0, phase: 0.0, ratio: 1.0 }
    }
}

impl PitchShift {
    /// A shifter for `sr` with windows of `win_ms` (off the audio thread).
    pub fn new(sr: f32, win_ms: f32) -> Self {
        let win = (win_ms.max(5.0) / 1000.0 * sr).max(8.0);
        PitchShift { line: DelayLine::new(win as usize + 8), win, phase: 0.0, ratio: 1.0 }
    }

    /// Pitch change in semitones (±36).
    pub fn set_semitones(&mut self, st: f32) {
        self.ratio = 2f32.powf(st.clamp(-36.0, 36.0) / 12.0);
    }

    pub fn ratio(&self) -> f32 {
        self.ratio
    }

    pub fn clear(&mut self) {
        self.line.clear();
        self.phase = 0.0;
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        // the read point moves away (ratio < 1) or closer (ratio > 1) by (1 − ratio) per sample
        self.phase += (1.0 - self.ratio) / self.win;
        self.phase -= self.phase.floor();
        let p2 = (self.phase + 0.5).fract();
        let a = self.line.read_lin(2.0 + self.phase * self.win);
        let b = self.line.read_lin(2.0 + p2 * self.win);
        let ga = (PI * self.phase).sin();
        let gb = (PI * p2).sin();
        self.line.push(x);
        a * ga * ga + b * gb * gb
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zero_crossings(x: &[f32]) -> usize {
        x.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count()
    }

    #[test]
    fn octave_up_doubles_the_frequency_and_keeps_the_level() {
        let sr = 48_000.0;
        let mut p = PitchShift::new(sr, 40.0);
        p.set_semitones(12.0);
        let n = 48_000;
        let y: Vec<f32> = (0..n).map(|i| p.tick((2.0 * PI * 220.0 * i as f32 / sr).sin())).collect();
        let zc = zero_crossings(&y[8000..]) as f32 / ((n - 8000) as f32 / sr);
        assert!((zc - 440.0).abs() < 25.0, "{zc}");
        let peak = y.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak <= 1.01);
    }
}
