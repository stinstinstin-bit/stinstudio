//! Sample playback for Found and Sample layers, behind a small trait.
//!
//! The design has Grove's Sample layers play through **Chop's voice core** (start, reverse,
//! loop, Loop play, Multi). Chop lives on another branch, so Grove plays through
//! [`LayerSampler`], and [`Basic`] is a minimal core that does what Grove needs today (start
//! point, reverse, seamless loop or one-shot, Hermite reads). At plug-in time Chop's
//! `LaneSampler`-style core implements the trait and [`Sampler`] points at it; nothing else in
//! Grove changes.

use super::found::SourceBuf;

/// How a note starts its sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaySpec {
    /// Start point 0..1 of the source.
    pub start: f32,
    pub reverse: bool,
    /// Wrap at the ends (the source must be a seamless loop to sound right).
    pub looped: bool,
}

/// A sample voice core: one playing position in one source.
pub trait LayerSampler: Default + Send {
    /// A new note (or a source swap) on `src`.
    fn start(&mut self, src: &SourceBuf, spec: PlaySpec);
    /// One sample at read speed `inc` (source frames per output frame, > 0).
    fn next(&mut self, src: &SourceBuf, inc: f64) -> f32;
    /// Moves on `n` frames without reading (a layer skipped while silent).
    fn skip(&mut self, src: &SourceBuf, inc: f64, n: usize);
    /// A one-shot that ran off its end.
    fn done(&self) -> bool;
}

/// Grove's sample core until Chop's is plugged in.
pub type Sampler = Basic;

#[derive(Clone, Copy, Debug, Default)]
pub struct Basic {
    pos: f64,
    dir: f64,
    looped: bool,
    done: bool,
}

impl LayerSampler for Basic {
    fn start(&mut self, src: &SourceBuf, spec: PlaySpec) {
        let n = src.frames() as f64;
        let s = spec.start.clamp(0.0, 1.0) as f64 * (n - 1.0).max(0.0);
        self.dir = if spec.reverse { -1.0 } else { 1.0 };
        self.pos = if spec.reverse { (n - 1.0 - s).max(0.0) } else { s };
        self.looped = spec.looped;
        self.done = n < 4.0;
    }

    #[inline]
    fn next(&mut self, src: &SourceBuf, inc: f64) -> f32 {
        if self.done {
            return 0.0;
        }
        let y = src.read(self.pos, self.looped);
        self.advance(src, inc);
        y
    }

    fn skip(&mut self, src: &SourceBuf, inc: f64, n: usize) {
        if !self.done {
            self.pos += self.dir * inc * n as f64;
            self.advance(src, 0.0);
        }
    }

    fn done(&self) -> bool {
        self.done
    }
}

impl Basic {
    #[inline]
    fn advance(&mut self, src: &SourceBuf, inc: f64) {
        self.pos += self.dir * inc;
        let n = src.frames() as f64;
        if self.looped {
            if self.pos >= n || self.pos < 0.0 {
                self.pos = self.pos.rem_euclid(n.max(1.0));
            }
        } else if self.pos >= n - 2.0 || self.pos < 0.0 {
            self.done = true;
        }
    }
}
