//! Keystone absorbs the Piano roll's Tools verbs (`transform.rs`) without changing them: the
//! verbs stay the one implementation, and Keystone's Print path calls them through
//! [`apply_verb`], which runs exactly what `transformNotes` (`ops.rs`) runs on its target notes,
//! in the same order with the same seeding. So a Print with a stage set to a verb's settings is
//! byte-identical to the Tools strip (proved against `ops::apply_all` in the tests).

use crate::model::{Id, Note};
use crate::transform::{self, SplitMix64, TransformVerb};

/// What a verb needs from the project (the same values `transformNotes` derives).
#[derive(Clone, Debug, Default)]
pub struct ToolsCtx {
    /// Project key and scale id (`pitch::scale_mask` ids), if a key is set.
    pub key: Option<u8>,
    pub scale: u32,
    /// Every channel's (id, root key).
    pub roots: Vec<(Id, u8)>,
    /// Steps per bar of the pattern.
    pub spb: u32,
    /// Pattern length in steps.
    pub len_steps: u32,
}

impl ToolsCtx {
    /// The context `transformNotes` builds for pattern `pi` of project `p`.
    pub fn of(p: &crate::model::Project, pi: usize) -> Self {
        let spb = (p.patterns[pi].bar * 4.0).round().max(1.0) as u32;
        let len_steps = (p.patterns[pi].len * 4.0).round().max(f64::from(spb)) as u32;
        Self { key: p.key, scale: p.scale, roots: p.channels.iter().map(|c| (c.id, c.root)).collect(), spb, len_steps }
    }
}

/// Runs `verb` on `target` (the notes it works on; `all` is every note of the pattern, which
/// the Chord verb reads) with `seed`, as `transformNotes` does. Off the audio thread.
pub fn apply_verb(verb: &TransformVerb, target: &mut Vec<Note>, all: &[Note], c: &ToolsCtx, seed: Option<u64>) {
    let ks = c.key.map(|k| (k, c.scale));
    let roots = &c.roots;
    let spb = c.spb;
    let rng = &mut SplitMix64::new(seed.unwrap_or(0));
    match verb {
        TransformVerb::Humanize { timing, velocity } => transform::humanize(target, *timing, *velocity, rng),
        TransformVerb::Lfo { shape, rate, depth, center, phase, fade, lane } => {
            transform::lfo(target, *shape, *rate, *depth, *center, *phase, *fade, *lane, seed.unwrap_or(0))
        }
        TransformVerb::Quantize { grid, amount, scale_aware } => {
            transform::quantize(target, *grid, *amount, if *scale_aware { ks } else { None }, roots)
        }
        TransformVerb::EuclidFill { ch, k, n, rotate, vel } => transform::euclidean_fill(target, *ch, *k, *n, *rotate, *vel, c.len_steps),
        TransformVerb::Strum { width, ramp, keep_ends } => transform::strum(target, *width, *ramp, *keep_ends),
        TransformVerb::EuclidDrums { voices, bars } => {
            let shade = &mut SplitMix64::new(seed.unwrap_or(0));
            for v in voices {
                let vel = (v.vel * (1.0 + shade.pm1() * 0.15)).clamp(0.1, 1.0);
                transform::euclidean_fill(target, v.ch, v.k, v.n, v.rotate, vel, (*bars).max(1) * spb);
            }
        }
        TransformVerb::Melody { ch, bars, density, repeat } => {
            transform::melody(target, *ch, (ks.map(|(k, _)| k).unwrap_or(0), c.scale), *bars, spb, *density, *repeat, seed.unwrap_or(0))
        }
        TransformVerb::Chord { harmony } => transform::chord(target, all, ks, harmony, roots),
        TransformVerb::Chop { len } => transform::chop(target, *len),
        TransformVerb::Glue {} => transform::glue(target, roots),
        TransformVerb::Arpeggiate { mode, rate, gate, octaves } => transform::arpeggiate(target, roots, mode, *rate, *gate, *octaves, rng),
        TransformVerb::Progression { ch, bars, template, voice_lead, degrees } => {
            let degs: Vec<usize> = if degrees.is_empty() {
                let n = transform::scale_offsets(c.scale).len();
                transform::progression_degrees(template, *bars as usize, seed.unwrap_or(0), n).unwrap_or_default()
            } else {
                degrees.iter().map(|&d| d as usize).collect()
            };
            transform::progression(target, *ch, c.key.unwrap_or(0), c.scale, &degs, spb, *voice_lead)
        }
    }
}
