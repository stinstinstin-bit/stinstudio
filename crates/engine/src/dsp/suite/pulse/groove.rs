//! The groove pool: templates (timing offsets and velocity scales on the 16th grid over two
//! bars), applying one to hits or to any channel's notes, Classic swing (the old pattern
//! maths, exact), Extract (a template from played onsets) and Commit (bake into notes).
//!
//! A template entry is per 16th position over two bars (32 positions): `timing` is how late
//! the hit lands, in 16th steps (negative = early), `vel` scales its velocity. Hits off the
//! 16th grid (triplet lanes, nudged steps beyond the quantise window) take no template offset.

use crate::model::{swing_offset, Note};

#[derive(Clone, Copy, Debug)]
pub struct Template {
    pub name: &'static str,
    pub timing: [f32; 32],
    pub vel: [f32; 32],
}

/// A user groove (from Extract), swapped in as data; plays as the template list's "User".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UserGroove {
    pub timing: [f32; 32],
    pub vel: [f32; 32],
}

impl Default for UserGroove {
    fn default() -> Self {
        UserGroove { timing: [0.0; 32], vel: [1.0; 32] }
    }
}

const fn rep4(a: [f32; 4]) -> [f32; 32] {
    let mut o = [0.0; 32];
    let mut i = 0;
    while i < 32 {
        o[i] = a[i % 4];
        i += 1;
    }
    o
}

const fn rep8(a: [f32; 8]) -> [f32; 32] {
    let mut o = [0.0; 32];
    let mut i = 0;
    while i < 32 {
        o[i] = a[i % 8];
        i += 1;
    }
    o
}

const fn rep16(a: [f32; 16]) -> [f32; 32] {
    let mut o = [0.0; 32];
    let mut i = 0;
    while i < 32 {
        o[i] = a[i % 16];
        i += 1;
    }
    o
}

const fn t(name: &'static str, timing: [f32; 32], vel: [f32; 32]) -> Template {
    Template { name, timing, vel }
}

const ONES: [f32; 32] = [1.0; 32];
const ZEROS: [f32; 32] = [0.0; 32];

/// Index of Classic swing (the old pattern and channel swing maths).
pub const CLASSIC: usize = 10;

pub const TEMPLATES: [Template; 29] = [
    t("Straight", ZEROS, ONES),
    t("House shuffle", rep4([0.0, 0.16, 0.0, 0.16]), rep4([1.0, 0.75, 0.9, 0.8])),
    t("Deep swing", rep4([0.0, 0.28, 0.0, 0.28]), rep4([1.0, 0.7, 0.85, 0.75])),
    t("UKG 2-step", rep4([0.0, 0.33, 0.0, 0.31]), rep4([1.0, 0.7, 0.8, 0.95])),
    t("Speed garage", rep4([0.0, 0.22, 0.06, 0.22]), rep4([1.0, 0.7, 0.95, 0.75])),
    t("Bassline", rep4([0.0, 0.18, 0.0, 0.18]), rep4([1.0, 0.65, 0.9, 0.8])),
    t("Broken", rep8([0.0, 0.2, -0.05, 0.25, 0.02, 0.15, 0.0, 0.3]), rep8([1.0, 0.7, 0.85, 0.9, 0.95, 0.75, 0.8, 0.85])),
    t("Triplet", rep4([0.0, 0.333, 0.667, 0.5]), rep4([1.0, 0.75, 0.9, 0.7])),
    t(
        "Lazy snares",
        rep16([0.0, 0.1, 0.0, 0.1, 0.12, 0.1, 0.0, 0.1, 0.0, 0.1, 0.0, 0.1, 0.12, 0.1, 0.0, 0.1]),
        rep4([1.0, 0.75, 0.85, 0.8]),
    ),
    t(
        "Human",
        rep16([0.0, 0.03, -0.02, 0.04, 0.01, 0.02, -0.03, 0.05, 0.0, 0.04, -0.01, 0.03, 0.02, 0.01, -0.02, 0.04]),
        rep16([1.0, 0.82, 0.9, 0.86, 0.96, 0.8, 0.92, 0.84, 0.98, 0.83, 0.9, 0.85, 0.95, 0.81, 0.91, 0.87]),
    ),
    t("Classic swing", ZEROS, ONES),
    t("Samba push", rep8([0.0, -0.05, 0.03, -0.06, 0.08, -0.05, 0.03, -0.06]), rep8([1.0, 0.8, 0.85, 0.9, 1.0, 0.75, 0.85, 0.95])),
    t(
        "Bossa clave",
        rep16([0.0, 0.02, 0.0, 0.05, 0.0, 0.02, 0.04, 0.0, 0.0, 0.02, 0.05, 0.0, 0.03, 0.02, 0.0, 0.0]),
        rep16([1.0, 0.7, 0.75, 1.0, 0.75, 0.7, 1.0, 0.7, 0.75, 0.7, 1.0, 0.7, 1.0, 0.7, 0.75, 0.7]),
    ),
    t(
        "Baile bounce",
        rep16([0.0, 0.1, 0.0, 0.05, 0.0, 0.1, 0.03, 0.1, 0.0, 0.1, 0.0, 0.05, 0.0, 0.1, 0.03, 0.1]),
        rep16([1.0, 0.6, 0.7, 1.0, 0.7, 0.6, 1.0, 0.65, 0.8, 0.6, 1.0, 0.65, 0.7, 1.0, 0.7, 0.65]),
    ),
    t(
        "Afro 3-2",
        rep4([0.0, 0.15, 0.02, 0.15]),
        rep16([1.0, 0.7, 0.75, 1.0, 0.75, 0.7, 1.0, 0.7, 0.8, 0.7, 1.0, 0.7, 1.0, 0.7, 0.75, 0.7]),
    ),
    t("Afro 12/8", rep4([0.0, 0.333, 0.667, 0.5]), rep4([1.0, 0.7, 0.9, 0.6])),
    t("Amapiano lazy", rep4([0.0, 0.14, 0.08, 0.16]), rep4([1.0, 0.6, 0.75, 0.65])),
    t("Jersey bounce", rep4([0.0, 0.25, 0.5, 0.333]), rep8([1.0, 0.7, 0.9, 0.95, 1.0, 0.7, 0.95, 0.8])),
    t(
        "Jungle break",
        rep16([0.0, 0.06, -0.02, 0.08, 0.02, 0.05, 0.0, 0.1, 0.0, 0.07, -0.03, 0.06, 0.03, 0.04, 0.0, 0.09]),
        rep16([1.0, 0.55, 0.8, 0.6, 1.0, 0.5, 0.75, 0.65, 0.9, 0.55, 0.85, 0.6, 1.0, 0.5, 0.7, 0.6]),
    ),
    t(
        "Half-time 174",
        rep4([0.0, 0.05, 0.0, 0.05]),
        rep16([1.0, 0.7, 0.85, 0.7, 0.9, 0.7, 0.85, 0.7, 1.0, 0.7, 0.85, 0.7, 0.9, 0.7, 0.85, 0.7]),
    ),
    t(
        "Rominimal skip",
        rep4([0.0, 0.07, 0.03, 0.07]),
        rep16([1.0, 0.6, 0.8, 0.7, 0.95, 0.6, 0.8, 0.7, 0.8, 0.55, 0.7, 0.65, 0.75, 0.55, 0.7, 0.6]),
    ),
    t("Acid 909", ZEROS, rep4([1.0, 0.7, 0.85, 0.75])),
    t("Boom bap", rep16([0.0, 0.2, 0.0, 0.2, 0.06, 0.2, 0.0, 0.2, 0.0, 0.2, 0.0, 0.2, 0.06, 0.2, 0.0, 0.2]), rep4([1.0, 0.7, 0.85, 0.75])),
    t(
        "Drunk",
        rep16([0.0, 0.18, -0.04, 0.22, 0.1, 0.16, -0.02, 0.25, 0.0, 0.2, -0.05, 0.18, 0.12, 0.15, 0.0, 0.24]),
        rep16([1.0, 0.7, 0.8, 0.75, 0.95, 0.65, 0.8, 0.7, 0.9, 0.7, 0.85, 0.75, 0.95, 0.6, 0.8, 0.7]),
    ),
    t("Dembow", rep8([0.0, 0.03, 0.0, 0.04, 0.0, 0.03, 0.0, 0.03]), rep8([1.0, 0.7, 0.7, 1.0, 0.9, 0.7, 1.0, 0.7])),
    t("Footwork", rep4([0.0, 0.333, 0.667, 0.333]), rep8([1.0, 0.65, 0.85, 0.9, 0.8, 0.65, 0.95, 0.7])),
    t(
        "Gqom",
        rep16([0.0, 0.1, 0.0, 0.15, 0.0, 0.05, 0.1, 0.0, 0.0, 0.12, 0.0, 0.15, 0.05, 0.0, 0.1, 0.0]),
        rep16([1.0, 0.6, 0.7, 1.0, 0.65, 0.7, 1.0, 0.6, 0.9, 0.6, 0.7, 1.0, 0.7, 0.65, 0.95, 0.6]),
    ),
    t("Trap", ZEROS, rep4([1.0, 0.75, 0.9, 0.75])),
    t("Drill", rep4([0.0, 0.333, 0.667, 0.4]), rep8([1.0, 0.7, 0.85, 0.75, 0.95, 0.7, 0.9, 0.7])),
];

/// Template names in pick order, with "User" (the extracted groove) last.
pub const TEMPLATE_NAMES: &[&str] = &[
    "Straight",
    "House shuffle",
    "Deep swing",
    "UKG 2-step",
    "Speed garage",
    "Bassline",
    "Broken",
    "Triplet",
    "Lazy snares",
    "Human",
    "Classic swing",
    "Samba push",
    "Bossa clave",
    "Baile bounce",
    "Afro 3-2",
    "Afro 12/8",
    "Amapiano lazy",
    "Jersey bounce",
    "Jungle break",
    "Half-time 174",
    "Rominimal skip",
    "Acid 909",
    "Boom bap",
    "Drunk",
    "Dembow",
    "Footwork",
    "Gqom",
    "Trap",
    "Drill",
    "User",
];

pub const USER: usize = TEMPLATES.len();

/// Index of a template by name.
pub fn template_index(name: &str) -> Option<usize> {
    TEMPLATE_NAMES.iter().position(|n| *n == name)
}

/// How far a hit may be from a 16th to take the template (in steps).
pub const GRID_WINDOW: f64 = 1e-6;

/// Classic swing: exactly the old pattern and channel swing maths
/// ([`crate::model::swing_offset`]), in steps.
#[inline]
pub fn classic_offset(step: f32, swing: f32) -> f32 {
    swing_offset(step, swing)
}

/// The template's (timing in steps, velocity factor) at 16th position `pos16` (from the song
/// start), scaled by `amount` (timing) and `vel_amt`; (0, 1) off the 16th grid.
#[inline]
pub fn offset_at(timing: &[f32; 32], vel: &[f32; 32], pos16: f64, amount: f32, vel_amt: f32) -> (f64, f32) {
    let g = pos16.round();
    if (pos16 - g).abs() > GRID_WINDOW {
        return (0.0, 1.0);
    }
    let i = (g as i64).rem_euclid(32) as usize;
    (timing[i] as f64 * amount as f64, 1.0 + (vel[i] - 1.0) * vel_amt)
}

/// The Swing face's offset (in steps) at 16th position `pos16`: odd 16ths late, 50 % (0) to
/// 75 % (half a step).
#[inline]
pub fn swing_steps(pos16: f64, swing: f32) -> f64 {
    let g = pos16.round();
    if (pos16 - g).abs() > GRID_WINDOW || (g as i64).rem_euclid(2) != 1 {
        return 0.0;
    }
    0.5 * swing.clamp(0.0, 1.0) as f64
}

/// The groove pool for any channel: moves `notes` (steps = 16ths) by template `tpl` at
/// `amount` (and velocities by `vel_amt`), as the live groove would play them. `user` is the
/// extracted groove for [`USER`]. Notes off the 16th grid stay.
pub fn apply_to_notes(notes: &mut [Note], tpl: usize, amount: f32, vel_amt: f32, user: &UserGroove) {
    for n in notes.iter_mut() {
        let pos = n.step as f64;
        if tpl == CLASSIC {
            n.step += classic_offset(n.step, amount);
            continue;
        }
        let (tm, vl) = if tpl < USER { (&TEMPLATES[tpl].timing, &TEMPLATES[tpl].vel) } else { (&user.timing, &user.vel) };
        let (off, vf) = offset_at(tm, vl, pos, amount, vel_amt);
        n.step = (pos + off) as f32;
        n.v = (n.v * vf).clamp(0.0, 1.0);
    }
}

/// Extract: a groove from played onsets `(beat, velocity)` against the 16th grid. Each grid
/// position takes the mean offset (in steps) and the mean velocity of the onsets nearest it,
/// relative to the loudest position; positions with no onset stay straight.
pub fn extract(onsets: &[(f64, f32)]) -> UserGroove {
    let mut sum = [0.0f64; 32];
    let mut vs = [0.0f64; 32];
    let mut cnt = [0u32; 32];
    for &(b, v) in onsets {
        if !b.is_finite() {
            continue;
        }
        let p = b * 4.0;
        let g = p.round();
        let i = (g as i64).rem_euclid(32) as usize;
        sum[i] += p - g;
        vs[i] += v.clamp(0.0, 1.0) as f64;
        cnt[i] += 1;
    }
    let mut out = UserGroove::default();
    let mut vmax = 0.0f64;
    for i in 0..32 {
        if cnt[i] > 0 {
            vmax = vmax.max(vs[i] / cnt[i] as f64);
        }
    }
    for i in 0..32 {
        if cnt[i] > 0 {
            out.timing[i] = (sum[i] / cnt[i] as f64) as f32;
            out.vel[i] = if vmax > 0.0 { (vs[i] / cnt[i] as f64 / vmax) as f32 } else { 1.0 };
        }
    }
    out
}
