//! The **Suite slot**: up to three of the suite's own engines (Forge, Expanse, Contour, and
//! Gyre's shifter, ring, flanger and rotary modes) hosted inside a Vertex patch, so a patch
//! carries its drive, space or movement with it and no second copy of that DSP exists.
//!
//! A hosted engine is any [`Processor`], built and prepared off the audio thread (at the
//! host's rate, for blocks of [`super::TICK`] samples) and handed over with
//! [`super::Vertex::swap_data`] as a [`SuiteSlotData`]. Each slot has a place (the
//! `suiteN_pos` row: Off, Main — after the Main bus, above the voice split's clean lows —, or
//! the return of Bus A or Bus B) and a dry/wet mix (`suiteN_mix`). Moving a slot fades it out
//! and back in at its new place (20 ms) and resets the engine there, so nothing clicks. The
//! engine's own parameters go to it through [`super::Vertex::set_suite_param`].
//!
//! Bus modules for Gyre's frequency shifter, ring modulator, flanger and rotary and for
//! Expanse's spring and convolver are this slot hosting those plugins' processors (Gyre lives
//! on another branch: plugging in passes its processor here, nothing else changes).

use crate::processor::{ProcessCtx, Processor};

use super::params::{self as pr};

pub const N_SUITE: usize = 3;
/// Places: off, after the Main bus, Bus A's return, Bus B's return.
pub mod place {
    pub const OFF: u8 = 0;
    pub const MAIN: u8 = 1;
    pub const BUS_A: u8 = 2;
    pub const BUS_B: u8 = 3;
}
const FADE_S: f32 = 0.02;
/// Longest piece processed at once (the rack's chunk).
pub const MAX_CHUNK: usize = 256;

/// A hosted engine for slot `slot` (0–2), or `None` to empty it. Returned engines are
/// dropped off the audio thread.
pub struct SuiteSlotData {
    pub slot: usize,
    pub engine: Option<Box<dyn Processor>>,
}

#[derive(Default)]
pub struct SuiteSlots {
    engines: [Option<Box<dyn Processor>>; N_SUITE],
    /// The place each slot runs at, the one it is asked for, its fade gain and mix.
    cur: [u8; N_SUITE],
    want: [u8; N_SUITE],
    g: [f32; N_SUITE],
    mix: [f32; N_SUITE],
    mix_t: [f32; N_SUITE],
    sr: f32,
}

impl SuiteSlots {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.cur = [place::OFF; N_SUITE];
        self.g = [0.0; N_SUITE];
    }

    /// Takes slot data; returns what it replaced.
    pub fn swap(&mut self, mut d: Box<SuiteSlotData>) -> Box<SuiteSlotData> {
        let k = d.slot.min(N_SUITE - 1);
        std::mem::swap(&mut d.engine, &mut self.engines[k]);
        // a new engine starts from silence at its place
        self.g[k] = 0.0;
        d
    }

    /// Whether slot `k` holds an engine.
    pub fn has(&self, k: usize) -> bool {
        self.engines.get(k).is_some_and(|e| e.is_some())
    }

    pub fn engine_mut(&mut self, k: usize) -> Option<&mut (dyn Processor + 'static)> {
        self.engines.get_mut(k).and_then(|e| e.as_deref_mut())
    }

    /// The rows' places and mixes (smoothed values).
    pub fn set(&mut self, p: &[f32]) {
        for k in 0..N_SUITE {
            let b = pr::M3 + pr::m3::SUITE + 2 * k;
            self.want[k] = if self.engines[k].is_some() { p[b].round().clamp(0.0, 3.0) as u8 } else { place::OFF };
            self.mix_t[k] = (p[b + 1] * 0.01).clamp(0.0, 1.0);
            // a slot moving away fades out where it was first; then it starts at its new
            // place from a reset
            if self.cur[k] != self.want[k] && self.g[k] <= 0.0 {
                self.cur[k] = self.want[k];
                if let Some(e) = self.engines[k].as_deref_mut() {
                    e.reset();
                }
            }
        }
    }

    /// Whether anything runs (or is fading) at `at`.
    pub fn busy(&self, at: u8) -> bool {
        (0..N_SUITE).any(|k| self.engines[k].is_some() && (self.cur[k] == at && (self.g[k] > 0.0 || self.want[k] == at)))
    }

    /// Runs the slots placed at `at` over one piece (`l.len() <= MAX_CHUNK`), in slot order.
    pub fn process_at(&mut self, at: u8, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        let n = l.len().min(r.len()).min(MAX_CHUNK);
        let step = 1.0 / (FADE_S * self.sr.max(1.0));
        for k in 0..N_SUITE {
            if self.cur[k] != at {
                continue;
            }
            let Some(e) = self.engines[k].as_deref_mut() else { continue };
            let mut wl = [0f32; MAX_CHUNK];
            let mut wr = [0f32; MAX_CHUNK];
            wl[..n].copy_from_slice(&l[..n]);
            wr[..n].copy_from_slice(&r[..n]);
            e.process(&mut wl[..n], &mut wr[..n], ctx);
            let target = if self.want[k] == at { 1.0 } else { 0.0 };
            let mstep = 1.0 / (FADE_S * self.sr.max(1.0));
            for i in 0..n {
                self.g[k] = if target > self.g[k] { (self.g[k] + step).min(1.0) } else { (self.g[k] - step).max(0.0) };
                let m = &mut self.mix[k];
                *m = if self.mix_t[k] > *m { (*m + mstep).min(self.mix_t[k]) } else { (*m - mstep).max(self.mix_t[k]) };
                let (yl, yr) = (if wl[i].is_finite() { wl[i] } else { 0.0 }, if wr[i].is_finite() { wr[i] } else { 0.0 });
                let w = *m * self.g[k];
                l[i] += (yl - l[i]) * w;
                r[i] += (yr - r[i]) * w;
            }
        }
    }
}
