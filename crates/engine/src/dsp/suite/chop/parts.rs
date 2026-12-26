//! Multitimbral parts (Multi, design §4 "Multitimbral parts"): up to eight zone maps in one
//! Chop, each a part with its own map, chosen by MIDI channel (any, or 1–16) and key range,
//! with its own level, pan, transpose, mute and solo. Part 1 is the map Multi always had
//! (`ChopMulti::sfz`), so an older project is one neutral part and plays exactly as before.
//!
//! Each part plays through its own hosted multisample channel ([`super::data::Hosted`]'s
//! `chans[i]` is part `i`); parts mix into Chop's output, or a part with its own output
//! ([`ChopPartSet::out`]) plays into Chop's extra output `i`
//! ([`crate::processor::Instrument::aux_out`]), which the host routes to that part's mixer
//! insert (`rt::ChanRt::outs`). The settings ([`Parts`], plain data) reach the audio
//! thread with the data, or alone through [`super::Chop::swap_data`] when only they change,
//! so a level or mute move never rebuilds a map.

use std::sync::Arc;

use super::multi::{self, MultiInfo};
use crate::keys::KeysBank;
use crate::model::{ChopMulti, ChopPartSet};
use crate::sources::Audio;

/// Most parts one Chop holds.
pub const MAX_PARTS: usize = 8;
// part `i` with its own output plays into the instrument's extra output `i`
const _: () = assert!(MAX_PARTS <= crate::processor::MAX_AUX_OUTS);
/// Level range of a part (dB).
pub const LEVEL_MIN: f32 = -60.0;
pub const LEVEL_MAX: f32 = 12.0;
/// Transpose range of a part (semitones).
pub const TRANSPOSE_MAX: i8 = 48;

/// One part's settings as the audio thread reads them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    /// MIDI channel 1..16, or 0 for any.
    pub chan: u8,
    pub lokey: u8,
    pub hikey: u8,
    /// Linear gain (from the part's level in dB).
    pub gain: f32,
    pub pan: f32,
    pub transpose: i8,
    pub mute: bool,
    pub solo: bool,
    /// The part plays into its own output (extra output `i` for part `i`), not Main.
    pub own: bool,
}

impl Default for Part {
    fn default() -> Self {
        Part { chan: 0, lokey: 0, hikey: 127, gain: 1.0, pan: 0.0, transpose: 0, mute: false, solo: false, own: false }
    }
}

impl Part {
    fn from_set(s: &ChopPartSet) -> Part {
        let level = if s.level.is_finite() { s.level.clamp(LEVEL_MIN, LEVEL_MAX) } else { 0.0 };
        Part {
            chan: s.chan.min(16),
            lokey: s.lokey.min(127),
            hikey: s.hikey.min(127),
            gain: if level == 0.0 { 1.0 } else { crate::dsp::db_to_gain(level) },
            pan: if s.pan.is_finite() { s.pan.clamp(-1.0, 1.0) } else { 0.0 },
            transpose: s.transpose.clamp(-TRANSPOSE_MAX, TRANSPOSE_MAX),
            mute: s.mute,
            solo: s.solo,
            own: s.out.is_some(),
        }
    }
}

/// Every part's settings (`n` of them in use): plain data, copied on the audio thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parts {
    pub n: usize,
    pub p: [Part; MAX_PARTS],
}

impl Default for Parts {
    fn default() -> Self {
        Parts { n: 1, p: [Part::default(); MAX_PARTS] }
    }
}

impl Parts {
    /// The parts of a saved Multi (part 1, then the others).
    pub fn of(m: &ChopMulti) -> Parts {
        let mut x = Parts { n: 1 + m.parts.len().min(MAX_PARTS - 1), ..Parts::default() };
        x.p[0] = Part::from_set(&m.part);
        for (i, q) in m.parts.iter().take(MAX_PARTS - 1).enumerate() {
            x.p[i + 1] = Part::from_set(&q.set);
        }
        x
    }

    fn any_solo(&self) -> bool {
        self.p[..self.n].iter().any(|p| p.solo)
    }

    /// Whether part `i` is heard (not muted, and soloed when any part is).
    pub fn audible(&self, i: usize) -> bool {
        i < self.n && !self.p[i].mute && (!self.any_solo() || self.p[i].solo)
    }

    /// The gain part `i` should sound at now (0 when it is not heard).
    pub fn target_gain(&self, i: usize) -> f32 {
        if self.audible(i) {
            self.p[i].gain
        } else {
            0.0
        }
    }

    /// The key part `i` plays for incoming `key` on MIDI channel `ch` (0..15), or `None` when
    /// the note is not for it (channel, key range, muted, or transposed off the keyboard).
    #[inline]
    pub fn key_for(&self, i: usize, key: u8, ch: u8) -> Option<u8> {
        if !self.audible(i) {
            return None;
        }
        let p = &self.p[i];
        if p.chan != 0 && p.chan != (ch & 15) + 1 {
            return None;
        }
        if key < p.lokey || key > p.hikey {
            return None;
        }
        let t = key as i32 + p.transpose as i32;
        (0..=127).contains(&t).then_some(t as u8)
    }
}

impl Parts {
    /// The key part `i` plays for incoming `key` whatever the MIDI channel, mute and solo say
    /// (what Purge keeps: a muted part's keys stay loaded, so unmuting it needs no load).
    pub fn part_key(&self, i: usize, key: u8) -> Option<u8> {
        let p = self.p.get(i)?;
        if key < p.lokey || key > p.hikey {
            return None;
        }
        let t = key as i32 + p.transpose as i32;
        (0..=127).contains(&t).then_some(t as u8)
    }

    /// Incoming keys `song` (what Purge keeps) as part `i`'s own keys.
    pub fn part_keys(&self, i: usize, song: &[bool; 128]) -> Box<[bool; 128]> {
        let mut k = Box::new([false; 128]);
        for (key, _) in song.iter().enumerate().filter(|(_, on)| **on) {
            if let Some(t) = self.part_key(i, key as u8) {
                k[t as usize] = true;
            }
        }
        k
    }

    /// Part `i`'s own keys `mine` (bit `k` of word `k / 64`) back as the incoming keys that
    /// reach them.
    pub fn song_bits(&self, i: usize, mine: [u64; 2]) -> [u64; 2] {
        let mut w = [0u64; 2];
        for key in 0..128u8 {
            if let Some(t) = self.part_key(i, key) {
                if mine[t as usize / 64] >> (t % 64) & 1 == 1 {
                    w[key as usize / 64] |= 1 << (key % 64);
                }
            }
        }
        w
    }
}

/// Every part's zone map text, part 1 first.
pub fn maps(m: &ChopMulti) -> impl Iterator<Item = &str> {
    std::iter::once(m.sfz.as_str()).chain(m.parts.iter().map(|p| p.sfz.as_str()))
}

/// Whether any part has zones.
pub fn has_zones(m: &ChopMulti) -> bool {
    maps(m).any(|t| !t.trim().is_empty())
}

/// A saved part's settings: in range.
fn check_set(i: usize, s: &ChopPartSet) -> Result<(), String> {
    let n = i + 1;
    if s.chan > 16 {
        return Err(format!("part {n}: MIDI channel must be 0 (any) or 1 to 16"));
    }
    if s.lokey > 127 || s.hikey > 127 || s.lokey > s.hikey {
        return Err(format!("part {n}: key range must be 0..127, low to high"));
    }
    if !s.level.is_finite() || !(LEVEL_MIN..=LEVEL_MAX).contains(&s.level) {
        return Err(format!("part {n}: level must be {LEVEL_MIN} to {LEVEL_MAX} dB"));
    }
    if !s.pan.is_finite() || !(-1.0..=1.0).contains(&s.pan) {
        return Err(format!("part {n}: pan must be -1 to 1"));
    }
    if s.transpose.unsigned_abs() > TRANSPOSE_MAX as u8 {
        return Err(format!("part {n}: transpose must be within ±{TRANSPOSE_MAX} semitones"));
    }
    Ok(())
}

/// What a saved Multi may hold: at most [`MAX_PARTS`] parts, settings in range, each map empty
/// or a valid zone map of project sources, and together within the recording limit.
pub fn check(m: &ChopMulti) -> Result<(), String> {
    if m.parts.len() > MAX_PARTS - 1 {
        return Err(format!("{} parts (most {MAX_PARTS})", m.parts.len() + 1));
    }
    check_set(0, &m.part)?;
    for (i, p) in m.parts.iter().enumerate() {
        check_set(i + 1, &p.set)?;
    }
    let mut ids = Vec::new();
    for (i, t) in maps(m).enumerate() {
        if t.trim().is_empty() {
            continue;
        }
        let s = multi::sources(t).map_err(|e| if m.parts.is_empty() { e } else { format!("part {}: {e}", i + 1) })?;
        ids.extend(s);
    }
    ids.sort_unstable();
    ids.dedup();
    if ids.len() > multi::MAX_SAMPLES {
        return Err(format!("the parts name {} recordings (most {})", ids.len(), multi::MAX_SAMPLES));
    }
    Ok(())
}

/// The project sources every part plays (sorted, each once).
pub fn sources(m: &ChopMulti) -> Vec<u64> {
    let mut ids: Vec<u64> = maps(m).filter(|t| !t.trim().is_empty()).filter_map(|t| multi::sources(t).ok()).flatten().collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// One built part: its playable map, or `None` for a part without zones.
pub type BuiltPart = Option<(KeysBank, MultiInfo)>;

/// Builds every part's map (off the audio thread), every recording decoded and in RAM:
/// `Ok(None)` while a recording one names is not loaded yet; an error when a map cannot play.
pub fn build(m: &ChopMulti, audio: impl Fn(u64) -> Option<Arc<Audio>>) -> Result<Option<Vec<BuiltPart>>, String> {
    build_held(m, &multi::Plan::default(), &|id| audio(id).map(multi::Recording::Audio))
}

/// [`build`] with the maps held as `plan` says: Stream mode for every part, and Purge's keys
/// (the song's keys, as they arrive at the Chop) turned into each part's own keys
/// ([`Parts::part_keys`]), so a part keeps what the song's notes reach through its key range
/// and transpose.
pub fn build_held(
    m: &ChopMulti,
    plan: &multi::Plan,
    rec: &dyn Fn(u64) -> Option<multi::Recording>,
) -> Result<Option<Vec<BuiltPart>>, String> {
    let parts = Parts::of(m);
    let mut out = Vec::with_capacity(1 + m.parts.len());
    for (i, t) in maps(m).take(MAX_PARTS).enumerate() {
        if t.trim().is_empty() {
            out.push(None);
            continue;
        }
        let mine = multi::Plan { keep: plan.keep.as_ref().map(|k| parts.part_keys(i, k)), ..plan.clone() };
        match multi::build_with(t, &mine, rec)? {
            Some(mut b) => {
                b.0.set_unity(m.part_unity(i));
                out.push(Some(b))
            }
            None => return Ok(None),
        }
    }
    Ok(Some(out))
}
