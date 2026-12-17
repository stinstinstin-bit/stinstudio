//! Compat voices: the engine's old **Reverb** (Reverb v2) is Room's "Classic v2" algorithm and
//! its old **Delay** is Echo's "Classic" voice. Both are the untouched processors from
//! `dsp/reverb_v2.rs` and `dsp/delay.rs`, wrapped: same calls in the same order (prepare, then
//! the parameter block, then whole host blocks with the host's context), so a project moved
//! onto Expanse renders bit for bit what it rendered before (`tests.rs` proves it on every
//! factory preset of both).
//!
//! They keep their own parameter blocks (12 and 29 values, `ParamBlock` as the catalog builds
//! them); moving a saved `FxKind::Reverb` / `FxKind::Delay` onto Expanse is the project
//! migration listed under "Plugging in".

use crate::processor::{ParamBlock, ProcessCtx, Processor};

use super::super::super::delay::Delay;
use super::super::super::reverb_v2::ReverbV2;

/// One wrapped processor and its parameter block.
pub struct Classic<P: Processor + Default> {
    pub fx: P,
    pb: Option<ParamBlock>,
    prepared: bool,
}

impl<P: Processor + Default> Default for Classic<P> {
    fn default() -> Self {
        Classic { fx: P::default(), pb: None, prepared: false }
    }
}

impl<P: Processor + Default> Classic<P> {
    /// Off the audio thread: prepares the processor, then hands it its parameters (if any).
    pub fn prepare(&mut self, sr: f32, max_block: usize) {
        self.fx.prepare(sr, max_block);
        self.prepared = true;
        if let Some(pb) = self.pb {
            self.fx.set_params(&pb);
        }
    }

    /// The parameter block (audio thread: copy only).
    pub fn set_params(&mut self, pb: &ParamBlock) {
        self.pb = Some(*pb);
        if self.prepared {
            self.fx.set_params(pb);
        }
    }

    pub fn has_params(&self) -> bool {
        self.pb.is_some()
    }

    #[inline]
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        self.fx.process(l, r, ctx);
    }

    pub fn reset(&mut self) {
        self.fx.reset();
    }

    pub fn park(&mut self) {
        self.fx.park();
    }

    pub fn tail_samples(&self) -> Option<usize> {
        self.fx.tail_samples()
    }
}

pub type ClassicReverb = Classic<ReverbV2>;
pub type ClassicDelay = Classic<Delay>;
