//! Legacy: the engine's old Tune, Voice, Vocal Leveler, Denoiser and Vocoder, run unchanged, so
//! a project saved with `tune`, `voice`, `rider`, `denoise` or `vocoder` sounds bit-identical
//! inside Lyric. The old processors are held as they are; their parameters come from Lyric's
//! `ltune.*`, `lvoice.*`, `lrider.*`, `ldenoise.*` and `lvocoder.*` rows (the catalog's rows, in
//! the catalog's order) and reach them through their own `set_params`, exactly as the engine
//! sends them. The Vocoder also gets the song's key and scale in the slots after its rows, as
//! `catalog::param_block_in` writes them.

use super::params::{idx, legacy_rows, N};
use crate::denoise::Denoise;
use crate::dsp::vocoder::{self, Vocoder};
use crate::processor::{ParamBlock, ProcessCtx, Processor, Sidechain};
use crate::rider::Rider;
use crate::vocal::{Tune, Voice};

pub struct Legacy {
    pub tune: Box<Tune>,
    pub voice: Box<Voice>,
    pub rider: Box<Rider>,
    pub denoise: Box<Denoise>,
    pub vocoder: Box<Vocoder>,
    prepared: bool,
}

impl Default for Legacy {
    fn default() -> Self {
        Legacy {
            tune: Box::default(),
            voice: Box::default(),
            rider: Box::default(),
            denoise: Box::default(),
            vocoder: Box::default(),
            prepared: false,
        }
    }
}

impl Legacy {
    pub fn proc(&mut self, flavour: usize) -> &mut dyn Processor {
        match flavour {
            0 => self.tune.as_mut(),
            1 => self.voice.as_mut(),
            2 => self.rider.as_mut(),
            3 => self.denoise.as_mut(),
            _ => self.vocoder.as_mut(),
        }
    }

    pub fn proc_ref(&self, flavour: usize) -> &dyn Processor {
        match flavour {
            0 => self.tune.as_ref(),
            1 => self.voice.as_ref(),
            2 => self.rider.as_ref(),
            3 => self.denoise.as_ref(),
            _ => self.vocoder.as_ref(),
        }
    }

    pub fn prepare(&mut self, sr: f32, max_block: usize) {
        for f in 0..5 {
            self.proc(f).prepare(sr, max_block);
        }
        self.prepared = true;
    }

    /// Sends flavour `f`'s rows of `v` to its old processor (audio-thread safe: the block is
    /// built on the stack).
    pub fn push(&mut self, f: usize, v: &[f32; N]) {
        if !self.prepared {
            return;
        }
        let (at, n) = legacy_rows(f);
        let mut pb = ParamBlock::default();
        pb.values[..n].copy_from_slice(&v[at..at + n]);
        if f == 4 {
            // as `catalog::param_block_in`: 0 = no song key / unknown scale, else index + 1
            pb.values[vocoder::idx::SONG_KEY] = v[idx::SONG_KEY].round().clamp(0.0, 12.0);
            pb.values[vocoder::idx::SONG_SCALE] = v[idx::SONG_SCALE].round().clamp(0.0, 12.0);
        }
        self.proc(f).set_params(&pb);
    }

    pub fn push_all(&mut self, v: &[f32; N]) {
        for f in 0..5 {
            self.push(f, v);
        }
    }

    /// Runs flavour `f` on the block as the engine runs the old effect.
    pub fn run(&mut self, f: usize, l: &mut [f32], r: &mut [f32], key: Option<Sidechain<'_>>, ctx: &ProcessCtx) {
        let p = self.proc(f);
        match key {
            Some(k) => p.process_sidechain(l, r, k, ctx),
            None => p.process(l, r, ctx),
        }
    }

    pub fn reset(&mut self, f: usize) {
        self.proc(f).reset();
    }

    pub fn reset_all(&mut self) {
        for f in 0..5 {
            self.proc(f).reset();
        }
    }
}
