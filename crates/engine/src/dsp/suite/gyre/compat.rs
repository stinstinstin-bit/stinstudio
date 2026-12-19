//! Compat voices: the engine's old **Chorus** and **Phaser** (`dsp/modulation.rs`) and **Stereo**
//! (`dsp/stereo.rs`) are Gyre's Chorus, Phase and Width modes with `voice` = Classic. They are
//! the untouched processors, wrapped: the same calls in the same order (prepare, the parameter
//! block, whole host blocks with the host's context), so a project moved onto Gyre renders bit
//! for bit what it rendered before (`tests.rs` proves it on every factory preset of the three,
//! synced and free), and Stereo's window keeps its readings through [`Classic::meters`].
//!
//! They keep their own parameter blocks (11, 9 and 9 values, `ParamBlock` as the catalog builds
//! them); moving a saved `FxKind::Chorus` / `Phaser` / `Stereo` onto Gyre is the project
//! migration listed under "Plugging in".

use crate::processor::{ParamBlock, ProcessCtx, Processor, METERS};

use super::super::super::modulation::{Chorus, Phaser};
use super::super::super::stereo::Stereo;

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

    pub fn meters(&self, out: &mut [f32; METERS]) {
        self.fx.meters(out);
    }
}

pub type ClassicChorus = Classic<Chorus>;
pub type ClassicPhaser = Classic<Phaser>;
pub type ClassicStereo = Classic<Stereo>;
