//! Match's key and tempo rules: DJ key codes (1A–12B, the wheel harmonic-mixing DJs use),
//! friendly keys, the smallest shift that puts a sound in the song's key, and tempo fit with
//! half and double time.
//!
//! The codes: a number for the place on the circle of fifths, `A` for minor keys and `B` for
//! major ones, so that the same number is the relative key (same notes) and one number either
//! way is a fifth away. 8A is A minor, 8B C major.

use serde::{Deserialize, Serialize};

use crate::sample_info::fold_tempo;

/// A key: tonic pitch class (0 = C) and minor.
pub type Key = (u8, bool);

/// The DJ key code of a key: (1–12, minor).
pub fn code(k: Key) -> (u8, bool) {
    let r = u32::from(k.0 % 12);
    let n = (7 * r + if k.1 { 5 } else { 8 }) % 12;
    (if n == 0 { 12 } else { n as u8 }, k.1)
}

/// The key of a DJ key code; `None` for a number outside 1–12.
pub fn from_code(number: u8, minor: bool) -> Option<Key> {
    if !(1..=12).contains(&number) {
        return None;
    }
    let off = if minor { 5 } else { 8 };
    // 7 is its own inverse mod 12
    let r = ((i32::from(number) - off).rem_euclid(12) * 7).rem_euclid(12);
    Some((r as u8, minor))
}

/// "8A", "12B".
pub fn code_text(k: Key) -> String {
    let (n, m) = code(k);
    format!("{n}{}", if m { 'A' } else { 'B' })
}

/// Reads "8A" / "12b".
pub fn parse_code(s: &str) -> Option<Key> {
    let s = s.trim();
    let (num, letter) = s.split_at(s.len().checked_sub(1)?);
    let minor = match letter {
        "A" | "a" => true,
        "B" | "b" => false,
        _ => return None,
    };
    from_code(num.parse().ok()?, minor)
}

/// The note name with the code: "8A · A minor".
pub fn label(k: Key) -> String {
    format!("{} · {}", code_text(k), crate::music::key_name(k.0 % 12, k.1))
}

/// The relative key (same notes): A minor ↔ C major.
pub fn relative(k: Key) -> Key {
    ((k.0 + if k.1 { 3 } else { 9 }) % 12, !k.1)
}

/// How two keys go together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Fit {
    /// The same key, or its relative (the same notes).
    Same,
    /// One step either way on the wheel (a fifth up or down, same mode).
    Friendly,
    /// Two steps up, same mode: the "energy lift" DJs mix into.
    Lift,
    /// Anything else.
    Clash,
}

/// How a sound's key `a` sits with the song's key `b`.
pub fn fit(a: Key, b: Key) -> Fit {
    let (an, am) = code(a);
    let (bn, bm) = code(b);
    let step = (i32::from(an) - i32::from(bn)).rem_euclid(12);
    if step == 0 {
        Fit::Same
    } else if am == bm && (step == 1 || step == 11) {
        Fit::Friendly
    } else if am == bm && step == 2 {
        Fit::Lift
    } else {
        Fit::Clash
    }
}

/// The keys that count as friendly with `k` (same, relative, one step either way).
pub fn friendly(k: Key) -> Vec<Key> {
    let (n, m) = code(k);
    let around = |d: i32| from_code(((i32::from(n) - 1 + d).rem_euclid(12) + 1) as u8, m);
    [Some(k), Some(relative(k)), around(1), around(-1)].into_iter().flatten().collect()
}

/// Whether pitch class `pc` is a note of key `k` (natural minor or major scale).
pub fn in_key(pc: u8, k: Key) -> bool {
    const MAJOR: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];
    let tonic = if k.1 { relative(k).0 } else { k.0 };
    MAJOR.contains(&((pc + 12 - tonic % 12) % 12))
}

/// Folds a semitone difference into −6 … +5 (a tritone goes down: pitching down sounds less
/// strained than up).
fn nearest(d: i32) -> i32 {
    let d = d.rem_euclid(12);
    if d >= 6 {
        d - 12
    } else {
        d
    }
}

/// The smallest shift (semitones, −6 … +5) that puts a loop in key `a` into the song's key `b`
/// (its own mode: a minor loop lands on the song's relative minor when the song is major).
pub fn shift_to(a: Key, b: Key) -> i32 {
    let target = if a.1 == b.1 { b } else { relative(b) };
    nearest(i32::from(target.0) - i32::from(a.0))
}

/// The shift that tunes a one-shot whose note is `pc` to the song's tonic (how a sampler plays
/// a kick, a bass hit or a stab in key).
pub fn shift_note(pc: u8, b: Key) -> i32 {
    nearest(i32::from(b.0) - i32::from(pc))
}

/// A loop at `bpm` played in a song at `song` BPM: the rate it is stretched by (song over the
/// loop's tempo halved or doubled to the nearest).
pub fn tempo_ratio(bpm: f64, song: f64) -> f64 {
    if !(bpm > 0.0 && song > 0.0) {
        return 1.0;
    }
    song / fold_tempo(bpm, song)
}

/// Whether a loop at `bpm` sits within `tol` (a fraction) of the song's tempo, half and double
/// time allowed.
pub fn tempo_fits(bpm: f64, song: f64, tol: f64) -> bool {
    (tempo_ratio(bpm, song) - 1.0).abs() <= tol + 1e-9
}

/// The FITS KEY control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyMode {
    #[default]
    Off,
    /// The song's key or its relative.
    Same,
    /// Same, relative and one step either way.
    Friendly,
    /// Any key, pitched to fit on audition and drop.
    Any,
}

/// Whether a sound with key `k` (or none: drums fit any key) passes `mode` for song key `song`.
pub fn passes(mode: KeyMode, k: Option<Key>, song: Option<Key>) -> bool {
    let (Some(k), Some(s)) = (k, song) else { return true };
    match mode {
        KeyMode::Off | KeyMode::Any => true,
        KeyMode::Same => fit(k, s) == Fit::Same,
        KeyMode::Friendly => matches!(fit(k, s), Fit::Same | Fit::Friendly),
    }
}
