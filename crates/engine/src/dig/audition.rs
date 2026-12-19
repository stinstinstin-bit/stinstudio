//! What an audition plays: a loop stretched to the song's tempo and shifted to its key, phase
//! locked to the song's beat grid while the song plays (so it lands in time from the first
//! beat heard); a one-shot tuned to the song's tonic when it is pitched; both level-matched to
//! [`TARGET_LUFS`]. All of it prepared here, off the audio thread; the audio thread only gets
//! the finished buffer through the existing preview path (swapped in without locks, the old
//! one faded and dropped on the garbage queue).

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::search::fit_hit;
use super::{Song, Sound};
use crate::sample_info::{fold_tempo, SampleKind};
use crate::sources::Audio;

/// Auditions sit at this loudness (short-term), so a quiet clap and a slammed loop compare by
/// sound, not by level.
pub const TARGET_LUFS: f32 = -18.0;
/// The most an audition turns a sound up or down, dB.
const MAX_BOOST: f32 = 12.0;
const MAX_CUT: f32 = 24.0;

/// How a sound is auditioned in this song.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// Output length over input length (1 = as recorded).
    pub stretch: f64,
    /// Semitones up (negative: down).
    pub semis: f32,
    /// Linear gain.
    pub gain: f32,
    /// A loop: its length in song beats; `None` for a one-shot (plays once).
    pub beats: Option<f64>,
}

/// The plan for `s` in `song`. `fit_key` false (FITS KEY off) leaves the pitch alone,
/// `tempo` false (TEMPO MATCH off) the tempo.
pub fn plan(s: &Sound, song: &Song, fit_key: bool, tempo: bool) -> Plan {
    let h = fit_hit(0, s, song);
    let semis = if fit_key { h.shift as f32 } else { 0.0 };
    let gain_db = s.facts().map_or(0.0, |f| (TARGET_LUFS - f.loud).clamp(-MAX_CUT, MAX_BOOST));
    let gain = 10f32.powf(gain_db / 20.0);
    match (s.info.kind, s.info.tempo, song.bpm) {
        (SampleKind::Loop, Some(t), Some(sb)) if tempo && t.bpm > 0.0 => {
            let folded = fold_tempo(t.bpm, sb);
            let stretch = folded / sb;
            Plan { stretch, semis, gain, beats: Some(s.info.dur * folded / 60.0) }
        }
        (SampleKind::Loop, Some(t), _) => Plan { stretch: 1.0, semis, gain, beats: Some(t.beats.max(0.25)) },
        _ => Plan { stretch: 1.0, semis, gain, beats: None },
    }
}

/// The audio `plan` asks for (interleaved stereo at `audio`'s rate). Off the audio thread.
pub fn render(audio: &Audio, p: &Plan) -> Result<Arc<Audio>, String> {
    if (p.stretch - 1.0).abs() < 1e-6 && p.semis == 0.0 {
        return Ok(Arc::new(Audio::from_stereo(audio.content().to_vec(), audio.sr, 2)));
    }
    let semis = p.semis.clamp(-wave_stretch::MAX_SEMITONES, wave_stretch::MAX_SEMITONES);
    let out = wave_stretch::stretch_shift_stereo(audio.content(), audio.sr, p.stretch, semis)?;
    Ok(Arc::new(Audio::from_stereo(out, audio.sr, 2)))
}

/// Where a loop's audition is locked to the song: beat 0 of the song (its bars), so beat `k` of
/// the loop plays with beat `k` of every phrase of that length. `None` while the song is
/// stopped (the loop plays from its top).
pub fn anchor(playing: bool) -> Option<f64> {
    playing.then_some(0.0)
}

/// Where in the loop (0…1) the audition reads when the song is heard at `beat`: the phase the
/// engine's loop preview uses ([`anchor`]).
pub fn phase_at(beat: f64, beats: f64) -> f64 {
    if beats <= 0.0 {
        return 0.0;
    }
    (beat / beats).rem_euclid(1.0)
}
