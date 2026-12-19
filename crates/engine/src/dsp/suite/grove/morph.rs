//! Morph mode, Variations and Roll.
//!
//! - **Morph**: four complete Layers patches ([`MorphSet`]) sit in the Field's corners (A top
//!   left, B top right, C bottom left, D bottom right). The Field's position weights them
//!   bilinearly (the weights add to one): every continuous row is their weighted mean (log
//!   rows in the log domain), every choice comes from the nearest corner. At a corner the
//!   result *is* that snapshot. The snapshots' own Field rows become the layer blend.
//! - **Variations** (Long, Short, Soft, Air): a preset's one-tap alternatives, made from its
//!   values ([`variation`]); [`variation_morph`] puts all four on the Field.
//! - **Roll**: seeded randomising of sources, settings and effects, layer by layer with locks
//!   ([`roll`]); undo is the browser keeping the previous set.

use super::super::kit::{sanitize, ParamDef};
use super::params::{l, r, table, COUNT, KIND_SAMPLE, L, LAYERS, R};

/// Four snapshots for Morph mode (arrives through `swap_data`).
#[derive(Clone, Debug)]
pub struct MorphSet {
    pub snaps: [[f32; COUNT]; 4],
}

/// Rows a snapshot never moves: the Field (it is the morph position), the mode and the song's
/// key and scale (the studio's, not the patch's).
pub fn live_row(i: usize) -> bool {
    i == r(R::FieldX) || i == r(R::FieldY) || i == r(R::Mode) || i == r(R::SongKey) || i == r(R::SongScale)
}

/// Bilinear weights for corners A, B, C, D.
#[inline]
pub fn weights(x: f32, y: f32) -> [f32; 4] {
    let x = x.clamp(0.0, 1.0);
    let y = y.clamp(0.0, 1.0);
    [(1.0 - x) * y, x * y, (1.0 - x) * (1.0 - y), x * (1.0 - y)]
}

/// The morphed value set at Field (`x`, `y`) into `out`; live rows are taken from `live`.
/// The snapshot's Field rows land in `out`'s Field rows (the layer blend in Morph mode).
pub fn morph_into(defs: &[ParamDef], set: &MorphSet, x: f32, y: f32, live: &[f32], out: &mut [f32]) {
    let w = weights(x, y);
    let mut near = 0;
    for k in 1..4 {
        if w[k] > w[near] {
            near = k;
        }
    }
    let exact = w[near] >= 1.0 - 1e-7;
    for (i, d) in defs.iter().enumerate() {
        if i == r(R::Mode) || i == r(R::SongKey) || i == r(R::SongScale) {
            out[i] = live[i];
            continue;
        }
        if exact || d.options.is_some() {
            out[i] = set.snaps[near][i];
        } else if d.log && d.min > 0.0 {
            let mut acc = 0.0f32;
            for k in 0..4 {
                acc += w[k] * set.snaps[k][i].max(d.min as f32).ln();
            }
            out[i] = acc.exp();
        } else {
            let mut acc = 0.0f32;
            for k in 0..4 {
                acc += w[k] * set.snaps[k][i];
            }
            out[i] = acc;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variation {
    Long,
    Short,
    Soft,
    Air,
}

pub const VARIATIONS: [Variation; 4] = [Variation::Long, Variation::Short, Variation::Soft, Variation::Air];

/// One Variation of `base` into `out` (off the audio thread).
pub fn variation(base: &[f32], v: Variation, out: &mut [f32]) {
    let n = base.len().min(out.len()).min(COUNT);
    out[..n].copy_from_slice(&base[..n]);
    let add = |out: &mut [f32], i: usize, d: f32| out[i] += d;
    let mul = |out: &mut [f32], i: usize, k: f32| out[i] *= k;
    match v {
        Variation::Long => {
            add(out, r(R::Shape), 55.0);
            mul(out, r(R::AmpR), 2.0);
            add(out, r(R::Swell), 15.0);
            for k in 0..LAYERS {
                mul(out, l(k, L::Decay), 1.8);
            }
        }
        Variation::Short => {
            add(out, r(R::Shape), -55.0);
            mul(out, r(R::AmpR), 0.4);
            out[r(R::AmpS)] = out[r(R::AmpS)].min(25.0);
            mul(out, r(R::AmpD), 0.6);
            add(out, r(R::Swell), -10.0);
            for k in 0..LAYERS {
                mul(out, l(k, L::Decay), 0.5);
            }
        }
        Variation::Soft => {
            add(out, r(R::Tone), -35.0);
            mul(out, r(R::F1Cut), 0.55);
            for k in 0..LAYERS {
                add(out, l(k, L::Vel), 20.0);
                add(out, l(k, L::Bright), -20.0);
            }
        }
        Variation::Air => {
            add(out, r(R::Tone), 25.0);
            add(out, r(R::Swell), 30.0);
            add(out, r(R::Drift), 15.0);
            mul(out, r(R::F1Cut), 1.5);
        }
    }
    sanitize(table(), &mut out[..n]);
}

/// The four Variations of `base` on the Field (A Long, B Short, C Soft, D Air).
pub fn variation_morph(base: &[f32]) -> Box<MorphSet> {
    let mut m = Box::new(MorphSet { snaps: [[0.0; COUNT]; 4] });
    for (k, v) in VARIATIONS.iter().enumerate() {
        variation(base, *v, &mut m.snaps[k]);
    }
    m
}

/// A seeded random patch from `base`: every unlocked layer gets a new source and settings, the
/// face and filters move; intervals stay consonant (unison, fifths, octaves) so a roll stays in
/// key. A layer playing the user's own sample keeps it.
pub fn roll(base: &[f32], seed: u32, locks: [bool; LAYERS], out: &mut [f32]) {
    let n = base.len().min(out.len()).min(COUNT);
    out[..n].copy_from_slice(&base[..n]);
    let mut s = seed | 1;
    let mut rnd = move || {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        (s >> 8) as f32 / (1u32 << 24) as f32
    };
    const PITCHES: [f32; 7] = [0.0, 0.0, 0.0, 12.0, -12.0, 7.0, 19.0];
    for k in 0..LAYERS {
        if locks[k] || out[l(k, L::Kind)] as u8 == KIND_SAMPLE {
            continue;
        }
        let u = rnd();
        out[l(k, L::Kind)] = if u < 0.55 {
            0.0
        } else if u < 0.75 {
            1.0
        } else {
            2.0
        };
        out[l(k, L::Src)] = (rnd() * super::found::FOUND.len() as f32).floor();
        out[l(k, L::Play)] = if rnd() < 0.25 { 1.0 } else { 0.0 };
        out[l(k, L::Level)] = -14.0 + 14.0 * rnd();
        out[l(k, L::Pan)] = -60.0 + 120.0 * rnd();
        out[l(k, L::Pitch)] = PITCHES[(rnd() * PITCHES.len() as f32) as usize % PITCHES.len()];
        out[l(k, L::Tone)] = -40.0 + 80.0 * rnd();
        out[l(k, L::Exc)] = (rnd() * 4.0).floor();
        out[l(k, L::Mat)] = 100.0 * rnd();
        out[l(k, L::Decay)] = 0.3 * 20f32.powf(rnd());
        out[l(k, L::Wave)] = (rnd() * 5.0).floor();
        out[l(k, L::GSize)] = 40.0 * 8f32.powf(rnd());
        out[l(k, L::GDens)] = 6.0 * 8f32.powf(rnd());
        out[l(k, L::GSpray)] = 40.0 * rnd();
    }
    out[r(R::FieldX)] = 15.0 + 70.0 * rnd();
    out[r(R::FieldY)] = 15.0 + 70.0 * rnd();
    out[r(R::Shape)] = -60.0 + 120.0 * rnd();
    out[r(R::Haze)] = 30.0 * rnd() * rnd();
    out[r(R::Swell)] = 10.0 + 50.0 * rnd();
    out[r(R::Drift)] = 50.0 * rnd();
    out[r(R::F1Cut)] = 2000.0 * 8f32.powf(rnd());
    sanitize(table(), &mut out[..n]);
}
