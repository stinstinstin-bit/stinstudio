//! Auto chords: chords for what the Playlist plays between two beats — the notes of the melodic
//! channels in the pattern clips and the pitch classes heard in the audio clips — through the
//! same harmonizer as the Piano roll's Harmonize ([`crate::harmonize`]). Read-only like it: the
//! UI applies an alternative as an ordinary op batch (a piano channel, a pattern, its clip).

use super::*;
use crate::harmonize::{HarmonyStyle, KeyChoice, MelodyNote, Plan, PlanNote};

/// The audition's render rate (as the other chord auditions).
const RATE: u32 = 48_000;

/// Seconds rendered past the range's end (releases), outside the audition's loop.
const TAIL_S: f64 = 0.2;
/// A pitch class counts in an audio frame from this share of the frame's strongest one.
const AUDIO_CLASS: f32 = 0.5;
/// Frames with more clear pitch classes than this are noise or drums, not notes.
const AUDIO_MAX_CLASSES: usize = 4;
/// Audio has no octave in its pitch classes: its notes are placed from C5, so the chords
/// stay in their usual register under them.
const AUDIO_OCTAVE: u8 = 72;

impl Engine {
    /// The melody heard between song beats `from..to`, in beats from `from`: every audible
    /// pattern clip's notes on channels that play pitches (drum samples, muted and solo-silenced
    /// channels and chord channels — the ones Harmonize or Auto chords wrote — left out), and
    /// the clear pitch classes of every audible audio clip's frames. Analysis of a long audio
    /// source the first time takes a moment (call off the UI thread).
    pub fn song_melody(&self, from: f64, to: f64) -> Vec<MelodyNote> {
        let p = self.project();
        let mut out = Vec::new();
        let any_track_solo = p.tracks.iter().any(|t| t.solo);
        let any_chan_solo = p.channels.iter().any(|c| c.solo);
        let audible = |c: &Clip| !c.muted && p.tracks.get(c.track as usize).is_some_and(|t| p.track_audible_with(t, any_track_solo));
        for c in p.clips.iter().filter(|c| c.start < to && c.start + c.len > from && audible(c)) {
            match c.kind {
                ClipKind::Pat => {
                    let Some(pat) = p.patterns.iter().find(|x| x.id == c.source) else { continue };
                    let notes = crate::model::played_notes(pat);
                    let plen = pat.len.max(0.25);
                    // the part of the clip inside the range, in pattern beats
                    let (a, b) = (c.offset.max(0.0) + (from - c.start).max(0.0), c.offset.max(0.0) + (to.min(c.start + c.len) - c.start));
                    // one repetition earlier too: a note held over the range's start is heard in it
                    let mut k = (a / plen).floor() - 1.0;
                    while k * plen < b {
                        for n in &notes {
                            let held = f64::from(if n.len > 0.0 { n.len } else { 1.0 }) / 4.0;
                            let onset = k * plen + f64::from(n.step) / 4.0;
                            // what of the note sounds inside the range (the clip plays from its offset)
                            let at = onset.max(a);
                            if onset < c.offset.max(0.0) || onset + held <= a || at >= b {
                                continue;
                            }
                            let Some(ch) = p.channels.iter().find(|x| x.id == n.ch) else { continue };
                            if ch.mute || (any_chan_solo && !ch.solo) || ch.harmony_of.is_some() || n.slide || n.v <= 0.0 {
                                continue;
                            }
                            let Some(key) = crate::project_key::sounding_key(&p, ch, n.p.unwrap_or(ch.root)) else { continue };
                            let start = c.start + at - c.offset.max(0.0) - from;
                            // playback cuts a note at its clip's end
                            let len = (onset + held - at).min(to.min(c.start + c.len) - from - start);
                            out.push(MelodyNote { start, len, key, vel: f64::from(n.v).max(0.05) });
                        }
                        k += 1.0;
                    }
                }
                ClipKind::Audio => {
                    let Some(m) = self.source_music(c.source, c.norm, c.rev) else { continue };
                    let (a, b) = self.heard_span(c, p.bpm);
                    if b <= a || m.chroma_rate <= 0.0 {
                        continue;
                    }
                    // source seconds to song beats, through the warp map when one shapes the clip
                    let spb = 60.0 / p.bpm.max(1.0);
                    let dur = if c.warp_active() { self.core.lock().sources.get(c.source).map(|a| a.seconds()) } else { None };
                    let beat_of = |s: f64| c.start - c.offset + dur.map_or(s * c.stretch, |d| c.warped_to(s, d)) / spb;
                    let clip_end = to.min(c.start + c.len);
                    // a resampled clip is heard at its read rate's pitch as well as its transposition
                    let rate_semis = if c.resample { 12.0 * c.rendered_rate().log2() } else { 0.0 };
                    let semis = (f64::from(c.pitch) + rate_semis).round() as i32;
                    let i0 = (a * m.chroma_rate).floor().max(0.0) as usize;
                    let i1 = ((b * m.chroma_rate).ceil() as usize).min(m.chroma.len());
                    for (i, f) in m.chroma.iter().enumerate().take(i1).skip(i0) {
                        let at = beat_of(i as f64 / m.chroma_rate);
                        if at < from || at >= clip_end {
                            continue;
                        }
                        let frame = beat_of((i + 1) as f64 / m.chroma_rate) - at;
                        let clear: Vec<usize> = (0..12).filter(|&k| f[k] >= AUDIO_CLASS).collect();
                        if clear.is_empty() || clear.len() > AUDIO_MAX_CLASSES {
                            continue;
                        }
                        for k in clear {
                            let pc = (k as i32 + semis).rem_euclid(12) as u8;
                            out.push(MelodyNote {
                                start: at - from,
                                len: frame.min(clip_end - at),
                                key: AUDIO_OCTAVE + pc,
                                vel: f64::from(f[k]),
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        out.retain(|n| n.len > 1e-9 && n.start >= 0.0);
        out
    }

    /// Chord progression alternatives for the Playlist between song beats `from..to` (`from` a
    /// bar line): [`Self::song_melody`] harmonized in the key `key_choice` resolves — the song's
    /// key when none is set ([`Self::project_key`], which hears the audio and reads key-named
    /// loops). The plan's beats and steps count from `from`, as the chord pattern will.
    pub fn harmonize_song(
        &self,
        from: f64,
        to: f64,
        key_choice: KeyChoice,
        style: HarmonyStyle,
        density: u32,
    ) -> Result<Plan, EngineError> {
        if !(1..=2).contains(&density) {
            return Err(EngineError::Msg("auto chords density is 1 (per bar) or 2 (per half bar)".into()));
        }
        if !(from.is_finite() && to.is_finite() && from >= 0.0 && to > from) {
            return Err(EngineError::Msg("auto chords: the range must run forward from beat 0".into()));
        }
        let p = self.project();
        let bar = p.sig_map().bar_beats_at(from);
        // the harmonizer plans at most MAX_SLOTS chords: a longer range is refused, not cut short
        let slot = bar / f64::from(density);
        if ((to - from) / slot).ceil() > crate::harmonize::MAX_SLOTS as f64 {
            let bars = (crate::harmonize::MAX_SLOTS as f64 * slot / bar).floor();
            return Err(EngineError::Msg(format!("auto chords: the range is too long — at most {bars} bars at a time")));
        }
        let melody = self.song_melody(from, to);
        if melody.is_empty() {
            return Err(EngineError::Msg("auto chords: nothing melodic plays in that range".into()));
        }
        // the song is listened to only when it has no key set (a set key is used as it is)
        let heard = (matches!(key_choice, KeyChoice::Project) && p.key.is_none())
            .then(|| self.project_key().key.map(|k| (k.root, k.minor)))
            .flatten();
        let (key, offsets, inferred) = super::analysis::harmony_key(&p, key_choice, &melody, heard)?;
        let mut plan = crate::harmonize::plan(&melody, key, &offsets, style, density, bar)
            .ok_or_else(|| EngineError::Msg("auto chords: the melody is too short to chord".into()))?;
        plan.inferred = inferred;
        Ok(plan)
    }

    /// Loops the song between `from..to` with an alternative's chords (`notes`, steps from
    /// `from`) on a temporary grand piano: Auto chords' audition. Nothing is edited. `exclude`
    /// silences the chord channel a re-run will replace, so the old chords are not heard under
    /// the new ones. Cancelled and superseded like [`Self::harmonize_preview`].
    pub fn harmonize_song_preview(
        &self,
        token: Option<u64>,
        from: f64,
        to: f64,
        exclude: Option<Id>,
        notes: &[PlanNote],
        load_keys: impl FnOnce(&str) -> Result<Arc<crate::keys::KeysBank>, EngineError>,
    ) -> Result<f64, EngineError> {
        if notes.is_empty() {
            return Err(EngineError::Msg("the harmonization has no chords to audition".into()));
        }
        if !(from.is_finite() && to.is_finite() && from >= 0.0 && to > from) {
            return Err(EngineError::Msg("auto chords: the range must run forward from beat 0".into()));
        }
        let request = self.begin_chord_audition(token, false)?;
        let mut standalone = {
            let c = self.core.lock();
            request.check(&c)?;
            c.project.clone()
        };
        let bank = load_keys(crate::keys::DEFAULT_INSTRUMENT)?;
        let ch = standalone.alloc_id();
        let mut piano = crate::model::Channel::new(ch, "Chords", "#eba9cf", crate::model::ChannelSrc::Keys { keys: Default::default() });
        piano.root = 60;
        // heard beside a soloed backing: the song plays as it is, the chords on top of it
        piano.solo = standalone.channels.iter().any(|c| c.solo);
        standalone.channels.push(piano);
        if let Some(x) = exclude.and_then(|x| standalone.channels.iter_mut().find(|c| c.id == x)) {
            x.mute = true;
        }
        let pid = standalone.alloc_id();
        let bar = standalone.sig_map().bar_beats_at(from);
        standalone.patterns.push(crate::model::Pattern {
            id: pid,
            name: "Chords".into(),
            color: "#eba9cf".into(),
            len: to - from,
            min_len: bar,
            bar,
            notes: notes
                .iter()
                .map(|n| {
                    let mut note = crate::model::Note::new(ch, n.step as f32, n.len as f32, Some(n.key));
                    note.v = if n.v > 0.0 { n.v as f32 } else { 0.8 };
                    note
                })
                .collect(),
            swing: 0.0,
            channel_loops: Default::default(),
            channel_rates: Default::default(),
            channel_loop_modes: Default::default(),
            cc: Vec::new(),
            feel: Default::default(),
        });
        let track = standalone.tracks.len() as u32;
        let tid = standalone.alloc_id();
        let mut chords_track = crate::model::Track::new(tid, "Chords", "#eba9cf", 0);
        chords_track.solo = standalone.tracks.iter().any(|t| t.solo);
        standalone.tracks.push(chords_track);
        let cid = standalone.alloc_id();
        standalone.clips.push(Clip {
            id: cid,
            track,
            start: from,
            len: to - from,
            offset: 0.0,
            kind: ClipKind::Pat,
            source: pid,
            muted: false,
            gain: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            pan: 0.0,
            norm: false,
            rev: false,
            tune: None,
            stretch: 1.0,
            resample: false,
            stretch_mode: Default::default(),
            stretch_amount: crate::model::STRETCH_AMOUNT,
            follow_tempo: false,
            pitch: 0.0,
            insert: None,
            root: crate::model::CLIP_ROOT,
            warp: Vec::new(),
            polarity: false,
            swap_stereo: false,
            group: None,
        });
        standalone.loop_range = None;
        let beats = to - from;
        let (pcm, _) = self.render_projection(
            |_| {
                self.snapshot_plugin_states(&mut standalone);
                Ok((standalone, Some((crate::keys::DEFAULT_INSTRUMENT.to_owned(), bank))))
            },
            from,
            to,
            RenderTail::Seconds(TAIL_S),
            RATE,
            &request.cancel,
            &mut |_| {},
            None,
            true,
        )?;
        request.check(&self.core.lock())?;
        let audio = Arc::new(Audio::from_stereo(pcm, RATE, 2));
        // the loop repeats the range exactly; the release tail after it is not part of the period
        let end = (audio.frames as f64 - TAIL_S * f64::from(RATE)).max(1.0);
        let mut c = self.core.lock();
        request.check(&c)?;
        send(
            &mut c,
            Cmd::LoopPreview(
                Box::new(Preview {
                    audio,
                    pos: 0.0,
                    start: 0.0,
                    end,
                    gain: 1.0,
                    rate: 1.0,
                    fade_in: 0.002,
                    fade_out: 0.002,
                    preset: false,
                    invert: false,
                    flip: false,
                    chord_mix: None,
                }),
                beats,
                None,
            ),
        );
        Ok(beats)
    }
}
