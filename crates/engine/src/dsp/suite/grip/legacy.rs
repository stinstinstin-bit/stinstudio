//! Legacy: the engine's old Compressor, FET Compressor, Gate and De-esser, run unchanged, so a
//! project saved with `comp`, `fet`, `gate` or `deess` sounds bit-identical inside Grip. The
//! old processors are held as they are; their parameters come from Grip's `comp.*`, `fet.*`,
//! `gate.*` and `deess.*` rows (the catalog's own rows, in the catalog's order) and reach them
//! through their own `set_params`, exactly as the engine sends them.

use super::params::{legacy_rows, N};
use crate::dsp::gate::Gate;
use crate::dsp::Comp;
use crate::processor::{ParamBlock, ProcessCtx, Processor, Sidechain};
use crate::vocal::{DeEss, Fet};

#[derive(Default)]
pub struct Legacy {
    pub comp: Comp,
    pub fet: Fet,
    pub gate: Gate,
    pub deess: DeEss,
    prepared: bool,
}

impl Legacy {
    pub fn proc(&mut self, flavour: usize) -> &mut dyn Processor {
        match flavour {
            0 => &mut self.comp,
            1 => &mut self.fet,
            2 => &mut self.gate,
            _ => &mut self.deess,
        }
    }

    pub fn proc_ref(&self, flavour: usize) -> &dyn Processor {
        match flavour {
            0 => &self.comp,
            1 => &self.fet,
            2 => &self.gate,
            _ => &self.deess,
        }
    }

    pub fn prepare(&mut self, sr: f32, max_block: usize) {
        self.comp.prepare(sr, max_block);
        self.fet.prepare(sr, max_block);
        self.gate.prepare(sr, max_block);
        self.deess.prepare(sr, max_block);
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
        self.proc(f).set_params(&pb);
    }

    pub fn push_all(&mut self, v: &[f32; N]) {
        for f in 0..4 {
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

    pub fn reset(&mut self) {
        self.comp.reset();
        self.fet.reset();
        self.gate.reset();
        self.deess.reset();
    }
}
