//! Compat voices: the engine's old **Pump**, **Warp**, **Half** (Half-Speed) and **Filter** are
//! Contour's Pump "Classic", Time "Classic Warp" and "Half-Speed", and Filter "Classic"
//! voices. Each is the untouched processor from `dsp/pump.rs`, `dsp/warp.rs`,
//! `dsp/halftime.rs` and `dsp/filter.rs`, wrapped: the same calls in the same order (prepare,
//! the parameter block, Warp's maps through `swap_data`, note-ons, whole host blocks with the
//! host's context and the key), so an old project renders bit for bit what it rendered before
//! (`tests.rs` proves it on every factory preset, keyed and note-triggered included).

use crate::processor::{FxData, ParamBlock, ProcessCtx, Processor};

use crate::dsp::filter::Filter;
use crate::dsp::halftime::HalfTime;
use crate::dsp::pump::Pump;
use crate::dsp::warp::Warp;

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

    #[inline]
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], key: Option<&[f32]>, ctx: &ProcessCtx) {
        match key {
            Some(k) => self.fx.process_keyed(l, r, k, ctx),
            None => self.fx.process(l, r, ctx),
        }
    }

    pub fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        self.fx.swap_data(data)
    }

    pub fn note_ons(&mut self, offsets: &[u32]) {
        self.fx.note_ons(offsets);
    }

    pub fn reset(&mut self) {
        self.fx.reset();
    }

    pub fn latency(&self) -> usize {
        self.fx.latency_samples()
    }

    pub fn tail(&self) -> Option<usize> {
        self.fx.tail_samples()
    }
}

/// Which compat voice: none, Pump, Warp, Half-Speed, Filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Voice {
    #[default]
    None,
    Pump,
    Warp,
    Half,
    Filter,
}

/// The four voices.
#[derive(Default)]
pub struct Compat {
    pub pump: Classic<Pump>,
    pub warp: Classic<Warp>,
    pub half: Classic<HalfTime>,
    pub filter: Classic<Filter>,
}

impl Compat {
    pub fn prepare(&mut self, sr: f32, max_block: usize) {
        self.pump.prepare(sr, max_block);
        self.warp.prepare(sr, max_block);
        self.half.prepare(sr, max_block);
        self.filter.prepare(sr, max_block);
    }

    pub fn process(&mut self, v: Voice, l: &mut [f32], r: &mut [f32], key: Option<&[f32]>, ctx: &ProcessCtx) {
        match v {
            Voice::Pump => self.pump.process(l, r, key, ctx),
            Voice::Warp => self.warp.process(l, r, key, ctx),
            Voice::Half => self.half.process(l, r, key, ctx),
            Voice::Filter => self.filter.process(l, r, key, ctx),
            Voice::None => {}
        }
    }

    pub fn reset(&mut self, v: Voice) {
        match v {
            Voice::Pump => self.pump.reset(),
            Voice::Warp => self.warp.reset(),
            Voice::Half => self.half.reset(),
            Voice::Filter => self.filter.reset(),
            Voice::None => {}
        }
    }

    pub fn latency(&self, v: Voice) -> usize {
        match v {
            Voice::Pump => self.pump.latency(),
            // Warp reports its latency through the catalog (`warp::LATENCY`), not the trait
            Voice::Warp => crate::dsp::warp::LATENCY,
            Voice::Half => self.half.latency(),
            Voice::Filter => self.filter.latency(),
            Voice::None => 0,
        }
    }

    pub fn tail(&self, v: Voice) -> Option<usize> {
        match v {
            Voice::Pump => self.pump.tail(),
            Voice::Warp => self.warp.tail(),
            Voice::Half => self.half.tail(),
            Voice::Filter => self.filter.tail(),
            Voice::None => Some(0),
        }
    }

    pub fn set_params(&mut self, v: Voice, pb: &ParamBlock) {
        match v {
            Voice::Pump => self.pump.set_params(pb),
            Voice::Warp => self.warp.set_params(pb),
            Voice::Half => self.half.set_params(pb),
            Voice::Filter => self.filter.set_params(pb),
            Voice::None => {}
        }
    }
}
