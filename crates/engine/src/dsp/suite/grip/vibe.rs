//! "Match the vibe": Grip listens for 8 bars and picks the model, threshold, ratio and release
//! so the average reduction lands where the track's role wants it (2 dB on a bus, 4 dB on a
//! vocal).
//!
//! The listening runs on the audio thread ([`VibeListener`]: a 1 dB histogram of the input's
//! peak level, no allocation); the pick runs off it ([`suggest`]): it searches the threshold
//! whose static reduction, averaged over what was heard, meets the target.

use super::params::*;
use crate::dsp::shared::detector::{coef, hinge, to_db};

/// Histogram bins: 1 dB each from −90 dBFS.
pub const BINS: usize = 90;
/// Beats listened (8 bars of 4/4).
pub const BEATS: f64 = 32.0;

/// What the listener heard.
#[derive(Clone, Copy, Debug)]
pub struct Heard {
    pub hist: [u32; BINS],
    pub done: bool,
}

impl Default for Heard {
    fn default() -> Self {
        Heard { hist: [0; BINS], done: false }
    }
}

/// The audio-thread half.
#[derive(Clone, Copy, Debug, Default)]
pub struct VibeListener {
    pub heard: Heard,
    on: bool,
    start: Option<f64>,
    env: f32,
    rel: f32,
    samples: u64,
    limit: u64,
}

impl VibeListener {
    pub fn prepare(&mut self, sr: f32) {
        self.rel = coef(10.0, sr);
        // without a running transport: 8 bars at 120 BPM
        self.limit = (BEATS * 0.5 * sr as f64) as u64;
    }

    /// Starts listening from the next sample (clears what was heard).
    pub fn start(&mut self) {
        self.heard = Heard::default();
        self.on = true;
        self.start = None;
        self.env = 0.0;
        self.samples = 0;
    }

    pub fn listening(&self) -> bool {
        self.on
    }

    /// One sample of the input (the louder channel's magnitude) at playhead `beat`.
    #[inline]
    pub fn tick(&mut self, a: f32, beat: f64, playing: bool) {
        if !self.on {
            return;
        }
        self.env = if a > self.env { a } else { self.env + (a - self.env) * self.rel };
        let db = to_db(self.env);
        if db > -90.0 {
            let b = ((db + 90.0) as usize).min(BINS - 1);
            self.heard.hist[b] = self.heard.hist[b].saturating_add(1);
        }
        self.samples += 1;
        let start = *self.start.get_or_insert(beat);
        if (playing && beat - start >= BEATS) || (!playing && self.samples >= self.limit) {
            self.on = false;
            self.heard.done = true;
        }
    }
}

/// The track's role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Bus,
    Vocal,
}

/// Average static reduction (dB, ≥ 0) over `hist` at threshold `thr`, ratio `r`, knee `k`.
pub fn mean_reduction(hist: &[u32; BINS], thr: f32, r: f32, k: f32) -> f32 {
    let (mut sum, mut n) = (0.0f64, 0u64);
    for (b, c) in hist.iter().enumerate() {
        if *c == 0 {
            continue;
        }
        let x = b as f32 - 90.0 + 0.5;
        sum += -(hinge(x - thr, 1.0 / r - 1.0, k)) as f64 * *c as f64;
        n += *c as u64;
    }
    if n == 0 {
        0.0
    } else {
        (sum / n as f64) as f32
    }
}

/// The rows to set (row, value) for `role` from what was heard, at `bpm`. Off the audio thread.
pub fn suggest(h: &Heard, role: Role) -> Vec<(usize, f32)> {
    let (model, ratio, target, att) = match role {
        // bus: linked VCA glue, 2:1, about 2 dB, release locked to the 1/8
        Role::Bus => (10.0, 2.0, 2.0, 10.0),
        // vocal: RMS vocal model, 3:1, about 4 dB
        Role::Vocal => (8.0, 3.0, 4.0, 5.0),
    };
    let knee = 6.0 + super::models::model(model as usize).knee_add;
    let (mut lo, mut hi) = (-60.0f32, 0.0f32);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if mean_reduction(&h.hist, mid, ratio, knee) > target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let thr = (0.5 * (lo + hi)).clamp(-60.0, 0.0);
    let mut out = vec![(MODE, MODE_COMP as f32), (MODEL, model), (RATIO, ratio), (THR, thr), (ATT, att), (KNEE, 6.0)];
    match role {
        Role::Bus => out.push((REL_BEAT, 2.0)),
        Role::Vocal => {
            out.push((REL_BEAT, 0.0));
            out.push((REL, 120.0));
        }
    }
    out
}
