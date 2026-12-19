//! The song's key as the project sounds now: the notes its pitched channels play in the
//! patterns on the Playlist, together with what its audio clips sound like.
//!
//! The project key is the musician's choice (the toolbar's key badge); this module only
//! *suggests* one. The suggestion stands when the material is enough to tell (a melody or
//! chords, not a drum beat) and the key it finds fits the music clearly better than the key
//! that is set — so a song written in C major is not pestered with "A minor" (the same notes)
//! unless the music really leans there. The badge shows an update mark while a suggestion
//! stands; nothing changes until the user takes it.

use serde::Serialize;

use crate::model::{ChannelSrc, ClipKind, FxKind, Id, Project};
use crate::music::{self, KeyEstimate};

/// Fewer pitched notes than this, over fewer pitch classes, says too little about a key.
const MIN_NOTES: usize = 8;
const MIN_PITCH_CLASSES: usize = 4;
/// The detection's own confidence below this is not offered.
const MIN_CONFIDENCE: f32 = 0.3;
/// How much better (profile correlation, −1..1) the found key must fit than the set one.
const MARGIN: f32 = 0.08;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyName {
    pub root: u8,
    pub minor: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectKey {
    /// The best key for the material, when there is material.
    pub key: Option<KeyEstimate>,
    /// The key worth suggesting instead of the current one (`None`: keep what is set).
    pub suggestion: Option<KeyName>,
    /// The key in use now: the project's, else a Pitch Correct's (as the badge shows it).
    pub current: Option<KeyName>,
    /// Pitched notes counted (each note once, however often its pattern plays).
    pub notes: usize,
    /// Audio clips listened to.
    pub audio_clips: usize,
}

/// Mode of a scale id (`pitch::scale_mask`) by its third: major (1, 3, 9 phrygian dominant,
/// 10 lydian, 11 mixolydian) or minor (2, 4, 5 harmonic minor, 6 blues, 7 dorian,
/// 8 phrygian); 0 chromatic has none.
pub fn mode_of(scale: u32) -> Option<bool> {
    match scale {
        1 | 3 | 9 | 10 | 11 => Some(false),
        2 | 4 | 5 | 6 | 7 | 8 => Some(true),
        _ => None,
    }
}

/// The key in use: the project's, else the first Pitch Correct with a scale (its detected key).
/// Returns (root, mode by the third, scale id).
fn current_key(p: &Project) -> Option<(u8, Option<bool>, u32)> {
    if let Some(k) = p.key {
        return Some((k % 12, mode_of(p.scale), p.scale));
    }
    // a Pitch Correct, or a Lyric playing one in Legacy (its rows under `ltune.`)
    let tune = |f: &crate::model::Fx| match f.kind {
        FxKind::Tune => Some(""),
        FxKind::Lyric if crate::dsp::suite::studio::lyric_legacy_kind(f) == Some(FxKind::Tune) => Some("ltune."),
        _ => None,
    };
    p.inserts.iter().flat_map(|i| i.fx.iter()).find_map(|f| {
        let pre = tune(f)?;
        let get = |id: &str| f.params.get(&format!("{pre}{id}")).copied();
        (get("scale").unwrap_or(0.0) > 0.0).then(|| {
            let k = get("key").unwrap_or(0.0).round() as i64;
            let scale = get("scale").unwrap_or(1.0) as u32;
            (k.rem_euclid(12) as u8, mode_of(scale), scale)
        })
    })
}

/// The key a note on a channel sounds, when the channel plays pitches: synths, instruments and
/// plugins play the key; a sampler only when its sample is a pitched one of the standard
/// library (its own note is known); drum and unknown samples say nothing.
pub fn sounding_key(p: &Project, ch: &crate::model::Channel, key: u8) -> Option<u8> {
    match &ch.src {
        ChannelSrc::Sample { source, sampler, slices, .. } => {
            if !slices.is_empty() {
                return None;
            }
            let src = p.sources.iter().find(|s| s.id == *source)?;
            let f = crate::factory::embedded(&src.path).filter(|f| f.pitched)?;
            Some((f.root as i32 + key as i32 - ch.root as i32 + sampler.semi as i32).clamp(0, 127) as u8)
        }
        _ => Some(key),
    }
}

/// [`sounding_key`]'s pitch class.
fn pitch_class(p: &Project, ch: &crate::model::Channel, key: u8) -> Option<u8> {
    sounding_key(p, ch, key).map(|k| k % 12)
}

/// Most pattern repeats counted per clip (a 1-step pattern under a 512-bar clip would
/// otherwise walk tens of thousands of repeats for no new information).
const MAX_REPEATS: f64 = 256.0;

/// Pitch-class weights of the notes the song plays, as playback hears them: each pattern clip
/// on an audible track counts the notes inside its own range (its offset and length, the
/// pattern repeating, channel loops expanded — [`crate::model::played_notes`]), each weighted by
/// length × velocity. Muted notes, muted channels and channels silenced by another channel's
/// Solo are left out. Only while the Playlist has no pattern clip at all does every pattern
/// count once (the song is still being written in the Rack); muted or silent clips never bring
/// the Rack back in. Returns (weights, distinct pitched notes, distinct pitch classes).
pub fn note_chroma(p: &Project) -> ([f32; 12], usize, usize) {
    let any_track_solo = p.tracks.iter().any(|t| t.solo);
    let any_chan_solo = p.channels.iter().any(|c| c.solo);
    let audible_ch = |ch: &crate::model::Channel| !ch.mute && (!any_chan_solo || ch.solo);
    let mut w = [0f32; 12];
    let mut seen: std::collections::HashSet<(Id, u32, u32)> = Default::default();
    let mut add = |pat: &crate::model::Pattern, notes: &[crate::model::Note], from: f64, to: f64, w: &mut [f32; 12]| {
        let plen = pat.len.max(0.25);
        let k0 = (from / plen).floor();
        let k1 = (to / plen).ceil().min(k0 + MAX_REPEATS);
        let mut k = k0;
        while k < k1 {
            for (i, n) in notes.iter().enumerate() {
                let at = k * plen + n.step as f64 / 4.0;
                if at < from || at >= to {
                    continue;
                }
                let Some(ch) = p.channels.iter().find(|c| c.id == n.ch) else { continue };
                if !audible_ch(ch) {
                    continue;
                }
                let Some(pc) = pitch_class(p, ch, n.p.unwrap_or(ch.root)) else { continue };
                let beats = (n.len as f64 / 4.0).clamp(0.25, 8.0);
                w[pc as usize] += beats as f32 * n.v.max(0.05);
                seen.insert((pat.id, i as u32, pc as u32));
            }
            k += 1.0;
        }
    };
    let has_pattern_clips = p.clips.iter().any(|c| c.kind == ClipKind::Pat);
    if has_pattern_clips {
        for c in p.clips.iter().filter(|c| c.kind == ClipKind::Pat && !c.muted) {
            let Some(tr) = p.tracks.get(c.track as usize) else { continue };
            if !p.track_audible_with(tr, any_track_solo) {
                continue;
            }
            let Some(pat) = p.patterns.iter().find(|x| x.id == c.source) else { continue };
            let notes = crate::model::played_notes(pat);
            add(pat, &notes, c.offset.max(0.0), c.offset.max(0.0) + c.len.max(0.0), &mut w);
        }
    } else {
        for pat in &p.patterns {
            let notes = crate::model::played_notes(pat);
            add(pat, &notes, 0.0, pat.len.max(0.25), &mut w);
        }
    }
    let notes = seen.len();
    let classes = w.iter().filter(|v| **v > 0.0).count();
    (w, notes, classes)
}

/// Combines the notes' weights with the audio's chroma (`audio`: summed chroma frames and how
/// many there were) and decides whether to suggest a key over the current one.
pub fn decide(p: &Project, notes: ([f32; 12], usize, usize), audio: ([f32; 12], usize, usize), tuning: f32) -> ProjectKey {
    let (nw, n_notes, classes) = notes;
    let (aw, frames, audio_clips) = audio;
    let enough_notes = n_notes >= MIN_NOTES && classes >= MIN_PITCH_CLASSES;
    let enough_audio = frames >= 20;
    let current = current_key(p);
    let current_name = current.and_then(|(root, minor, _)| minor.map(|minor| KeyName { root, minor }));
    let none = ProjectKey { key: None, suggestion: None, current: current_name, notes: n_notes, audio_clips };
    if !enough_notes && !enough_audio {
        return none;
    }
    // each kind of material counts as much as the other, whatever its scale
    let mut chroma = [0f32; 12];
    let norm = |x: &[f32; 12]| x.iter().sum::<f32>().max(1e-9);
    let (ns, as_) = (norm(&nw), norm(&aw));
    for k in 0..12 {
        if enough_notes {
            chroma[k] += nw[k] / ns;
        }
        if enough_audio {
            chroma[k] += aw[k] / as_;
        }
    }
    let Some(est) = music::estimate_key(&chroma, tuning) else { return none };
    let best = KeyName { root: est.root, minor: est.minor };
    let suggestion = if est.confidence < MIN_CONFIDENCE {
        None
    } else {
        match current {
            None => Some(best),
            Some((root, mode, scale)) => {
                // the keys the set scale already is: its own root and mode, and for a mode of the
                // major scale its parent major and that major's relative minor (D dorian: C major,
                // A minor) — the same notes, so suggesting them would only nag
                let mut same_keys: Vec<(u8, bool)> = match mode {
                    Some(m) => vec![(root, m)],
                    None => vec![(root, false), (root, true)],
                };
                if let Some(up) = crate::pitch::parent_major(scale) {
                    let major = (root + up) % 12;
                    same_keys.extend([(major, false), ((major + 9) % 12, true)]);
                }
                let same = same_keys.contains(&(best.root, best.minor));
                // the set key's own fit: the best of what it already is
                let fit = same_keys.iter().map(|&(r, m)| music::key_score(&chroma, r, m)).fold(f32::MIN, f32::max);
                let best_fit = music::key_score(&chroma, best.root, best.minor);
                (!same && best_fit - fit >= MARGIN).then_some(best)
            }
        }
    };
    ProjectKey { key: Some(est), suggestion, current: current_name, notes: n_notes, audio_clips }
}

#[cfg(test)]
#[path = "project_key_tests.rs"]
mod tests;
