//! Gyre's modulation clock: one LFO (eight shapes, drawn included), synced to the song or free,
//! plus the Flange and Phase **move** sources (rhythm steps, random steps, smooth random,
//! envelope, MIDI trigger).
//!
//! **Bar-locked phase.** Synced, the phase is computed from the playhead itself (beats over
//! the division), so a sweep peaks on the same beat every time, also after a jump. The clock
//! keeps its own beat count, advanced per sample, and only takes the host's beat when it
//! differs by more than a sample (a jump): the phase then does not depend on how the host cut
//! its blocks. Free-running, `Bar` retrigger restarts the cycle on each bar line (and on a
//! jump), `Note` on each note-on.
//!
//! Random shapes hash the cycle index, so the same song position always gives the same steps.

use std::f64::consts::TAU as TAU64;

pub const DIVS: [&str; 15] =
    ["1/32", "1/16T", "1/16", "1/16D", "1/8T", "1/8", "1/8D", "1/4T", "1/4", "1/4D", "1/2", "1 bar", "2 bars", "4 bars", "8 bars"];
pub const DIV_BEATS: [f64; 15] = [0.125, 1.0 / 6.0, 0.25, 0.375, 1.0 / 3.0, 0.5, 0.75, 2.0 / 3.0, 1.0, 1.5, 2.0, 4.0, 8.0, 16.0, 32.0];
pub const SHAPES: [&str; 8] = ["Sine", "Triangle", "Saw up", "Saw down", "Square", "Random steps", "Random smooth", "Drawn"];
pub const SHAPE_DRAWN: usize = 7;
/// Points of a drawn LFO shape (one cycle, linearly joined).
pub const DRAWN_POINTS: usize = 32;

/// A deterministic value in -1..1 for cycle `n`.
#[inline]
pub fn hash_bi(n: i64, seed: u32) -> f32 {
    let mut x = (n as u64) ^ ((seed as u64) << 32) ^ 0x9e37_79b9_7f4a_7c15;
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^= x >> 33;
    ((x >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
}

/// The LFO's value (-1..1) at `pos` cycles (whole part = cycle index).
#[inline]
pub fn shape(kind: usize, pos: f64, drawn: &[f32; DRAWN_POINTS]) -> f32 {
    let cyc = pos.floor();
    let p = (pos - cyc) as f32;
    match kind {
        0 => (TAU64 * (pos - cyc)).sin() as f32,
        1 => {
            if p < 0.25 {
                4.0 * p
            } else if p < 0.75 {
                2.0 - 4.0 * p
            } else {
                4.0 * p - 4.0
            }
        }
        2 => 2.0 * p - 1.0,
        3 => 1.0 - 2.0 * p,
        4 => {
            if p < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        5 => hash_bi(cyc as i64, 1),
        6 => {
            let a = hash_bi(cyc as i64, 2);
            let b = hash_bi(cyc as i64 + 1, 2);
            let t = 0.5 - 0.5 * (std::f32::consts::PI * p).cos();
            a + (b - a) * t
        }
        _ => {
            let x = p * DRAWN_POINTS as f32;
            let i = (x as usize).min(DRAWN_POINTS - 1);
            let f = x - i as f32;
            let a = drawn[i];
            let b = drawn[(i + 1) % DRAWN_POINTS];
            (a + (b - a) * f).clamp(-1.0, 1.0)
        }
    }
}

/// The song clock and the free-running phase.
#[derive(Clone, Copy, Debug, Default)]
pub struct Clock {
    /// Beats at the next sample.
    pub beat: f64,
    /// Free-running cycles.
    pub free: f64,
    started: bool,
    /// Set for one block after a jump (retrigger).
    pub jumped: bool,
}

impl Clock {
    /// At a block's start: follow the host's beat when it jumped (or on the first block).
    pub fn block(&mut self, host_beat: f64, bpm: f64, sr: f32, playing: bool) {
        let per_sample = bpm.max(1.0) / 60.0 / sr.max(1.0) as f64;
        self.jumped = false;
        if !self.started || (playing && (host_beat - self.beat).abs() > 1.5 * per_sample) {
            self.jumped = self.started;
            self.beat = host_beat;
            self.started = true;
        }
    }

    /// One sample on: returns whether a bar line was crossed.
    #[inline]
    pub fn advance(&mut self, bpm: f64, sr: f32, free_hz: f64) -> bool {
        let before = self.beat;
        self.beat += bpm.max(1.0) / 60.0 / sr.max(1.0) as f64;
        self.free += free_hz / sr.max(1.0) as f64;
        if self.free >= 1.0e6 {
            self.free -= 1.0e6;
        }
        (before / 4.0).floor() != (self.beat / 4.0).floor()
    }

    pub fn restart_free(&mut self) {
        self.free = 0.0;
    }

    pub fn reset(&mut self) {
        *self = Clock::default();
    }
}

/// A smoothing one-pole for control values (LFO jumps rounded over ~1.5 ms and more).
#[derive(Clone, Copy, Debug, Default)]
pub struct Glide {
    pub v: f32,
}

impl Glide {
    #[inline]
    pub fn tick(&mut self, target: f32, k: f32) -> f32 {
        self.v += (target - self.v) * k;
        self.v = super::super::super::flush(self.v);
        self.v
    }
}

/// Coefficient of a one-pole reaching 63 % in `ms`.
#[inline]
pub fn coef_ms(ms: f32, sr: f32) -> f32 {
    1.0 - (-1.0 / (ms.max(0.01) * 0.001 * sr).max(1.0)).exp()
}

/// A decaying envelope a note-on restarts (the MIDI move source): 3 ms up, then down over
/// `decay_s`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Trigger {
    pub v: f32,
    up: bool,
}

impl Trigger {
    pub fn fire(&mut self) {
        self.up = true;
    }
    #[inline]
    pub fn tick(&mut self, sr: f32, decay_s: f32) -> f32 {
        if self.up {
            self.v += (1.0 - self.v) * coef_ms(3.0, sr);
            if self.v > 0.98 {
                self.up = false;
            }
        } else {
            self.v *= (-1.0 / (decay_s.max(0.01) * sr)).exp();
            self.v = super::super::super::flush(self.v);
        }
        self.v
    }
}
