//! Legacy: the engine's Limit (`dsp::limiter_v2`) and Master (`dsp::master`, with its
//! whole-song assistant `mastering::listen`), running their own code unchanged so projects
//! from before Crest sound bit-identical. The old parameter block arrives through
//! `set_params` exactly as the old device got it; Crest passes the host's block straight to
//! the old processor (no chunking, no extra stage but the output guard, which never touches a
//! finite signal under +12 dBFS), and reports the old latency.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;

use crate::dsp::limiter_v2::{self, LimiterV2};
use crate::dsp::master::Master;
use crate::processor::{ParamBlock, ProcessCtx, Processor, METERS};

pub const ENGINE_LIMITER: usize = 0;
pub const ENGINE_MASTER: usize = 1;

pub struct Legacy {
    sr: f32,
    pub kind: usize,
    pub limiter: LimiterV2,
    pub master: Master,
    look_ms: f32,
    last: Option<ParamBlock>,
}

impl Default for Legacy {
    fn default() -> Self {
        Legacy { sr: 48_000.0, kind: ENGINE_LIMITER, limiter: LimiterV2::default(), master: Master::default(), look_ms: 3.0, last: None }
    }
}

impl Legacy {
    pub fn prepare(&mut self, sr: f32, max_block: usize) {
        self.sr = sr;
        self.limiter.prepare(sr, max_block);
        self.master.prepare(sr, max_block);
    }

    /// The old device's parameter block, for the old device `kind` (kept, and handed again
    /// to the right processor when the kind changes).
    pub fn set_params(&mut self, kind: usize, p: &ParamBlock) {
        self.last = Some(*p);
        if kind == ENGINE_MASTER {
            self.master.set_params(p);
        } else {
            self.look_ms = p.values[limiter_v2::idx::LOOK];
            self.limiter.set_params(p);
        }
    }

    /// Switches the old device (Crest ducks around this).
    pub fn set_kind(&mut self, kind: usize) {
        if kind != self.kind {
            self.kind = kind;
            if let Some(p) = self.last {
                self.set_params(kind, &p);
            }
            self.reset();
        }
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        if self.kind == ENGINE_MASTER {
            self.master.process(l, r, ctx);
        } else {
            self.limiter.process(l, r, ctx);
        }
    }

    pub fn reset(&mut self) {
        self.limiter.reset();
        self.master.reset();
    }

    pub fn park(&mut self) {
        self.limiter.park();
        self.master.park();
    }

    /// What `catalog::latency` reports for the old device.
    pub fn latency(&self) -> usize {
        if self.kind == ENGINE_MASTER {
            self.master.latency_samples()
        } else {
            limiter_v2::latency_samples(self.look_ms, self.sr)
        }
    }

    /// Engine Limiter's latency at its last look-ahead.
    pub fn latency_for_limiter(&self) -> usize {
        limiter_v2::latency_samples(self.look_ms, self.sr)
    }

    pub fn tail(&self) -> Option<usize> {
        if self.kind == ENGINE_MASTER {
            self.master.tail_samples()
        } else {
            self.limiter.tail_samples()
        }
    }

    pub fn gain_reduction_db(&self) -> f32 {
        if self.kind == ENGINE_MASTER {
            self.master.gain_reduction_db()
        } else {
            self.limiter.gain_reduction_db()
        }
    }

    pub fn meters(&self, out: &mut [f32; METERS]) {
        if self.kind == ENGINE_MASTER {
            self.master.meters(out);
        }
    }
}

/// Engine Master's assistant, unchanged: `mastering::listen` on the song as it reaches the
/// device (off the audio thread).
pub fn engine_master_listen(
    l: &[f32],
    r: &[f32],
    sr: f32,
    current: &BTreeMap<String, f64>,
    target: usize,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<crate::mastering::Listened, String> {
    crate::mastering::listen(l, r, sr, current, target, cancel, progress)
}
