//! Nebula's audition: a candidate instrument heard on the selected channel's own notes (or one
//! note), rendered offline through the real engines and played on the preview voice. Nothing
//! reaches the project, the live channel graph or the history until the musician keeps a sound.
//!
//! The render is bounded (the pattern once, its tail folded onto the start so the loop is
//! seamless), level-matched so sounds compare by character and not by volume, cancellable
//! (a newer audition, Stop or a project edit supersedes it between blocks) and cached by
//! everything that shapes it. Switching sounds on a loop keeps the loop's position: the
//! audio engine carries the playhead over to the new render and crossfades.

use super::*;
use std::collections::VecDeque;

const RATE: u32 = 48_000;
/// Renders kept: a musician flicks between a handful of neighbours.
const CACHE_ENTRIES: usize = 8;
/// Seconds rendered past the pattern's end: what still rings when the loop comes round.
const LOOP_TAIL: f64 = 4.0;
/// Beats a Note audition holds its key, and the seconds after it that still sound.
const NOTE_HOLD_BEATS: f64 = 2.0;
const NOTE_TAIL: f64 = 2.5;
/// Integrated loudness every audition is matched to (the chord audition's song level).
const TARGET_LUFS: f64 = -18.0;

/// What the candidate plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SoundMode {
    /// The selected channel's notes in the pattern, looped at the project's tempo.
    Pattern,
    /// One held note, once.
    Note,
}

/// Why a Pattern audition played a Note instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SoundFallback {
    /// No channel is selected, or it no longer exists.
    NoChannel,
    /// No pattern is open, or it no longer exists.
    NoPattern,
    /// The channel has no unmuted notes in the pattern.
    NoNotes,
}

pub struct SoundAudition {
    /// The channel as it would be made: what "Add channel" adds and "Replace" keeps the
    /// identity, mix and routing of. Its own mixer routing is ignored here.
    pub candidate: Channel,
    /// The channel whose notes play (Pattern mode).
    pub channel: Option<Id>,
    pub pattern: Option<Id>,
    pub mode: SoundMode,
    /// The key a Note audition plays (default: C4).
    pub key: Option<u8>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundPlayed {
    /// The preview's id, the engine's preview generation.
    pub id: u32,
    /// What actually plays: a Pattern request may fall back to a Note.
    pub mode: SoundMode,
    pub fallback: Option<SoundFallback>,
    /// Loop length in beats (Pattern) or the note's length (Note).
    pub beats: f64,
    pub secs: f64,
    /// Notes heard.
    pub notes: usize,
    /// Served from the cache, without rendering.
    pub cached: bool,
    /// Milliseconds spent rendering (0 when cached).
    pub render_ms: f64,
    /// The render was silent (an instrument that cannot play these keys).
    pub silent: bool,
}

#[derive(PartialEq)]
struct SoundKey {
    revision: u64,
    candidate: String,
    notes: Vec<Note>,
    pattern: Option<Id>,
    mode: SoundMode,
    beats: f64,
    bank: Option<usize>,
}

pub(super) struct SoundRender {
    audio: Arc<Audio>,
    beats: f64,
    silent: bool,
}

#[derive(Default)]
pub(super) struct SoundCache {
    entries: VecDeque<(SoundKey, Arc<SoundRender>)>,
}

/// The pattern, notes and loop length a request plays, or the reason it falls back.
fn phrase(project: &Project, a: &SoundAudition, cand: Id) -> (SoundMode, Option<SoundFallback>, Option<Pattern>, f64) {
    let note = |fallback| {
        let key = a.key.unwrap_or(60).min(127);
        let mut p = Pattern {
            id: 0,
            name: "Nebula".into(),
            color: "#888888".into(),
            len: NOTE_HOLD_BEATS.max(crate::model::BAR_BEATS),
            bar: crate::model::BAR_BEATS,
            min_len: crate::model::BAR_BEATS,
            notes: vec![Note {
                ch: cand,
                step: 0.0,
                len: (NOTE_HOLD_BEATS * 4.0) as f32,
                p: Some(key),
                v: 0.8,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            }],
            swing: 0.0,
            channel_loops: Default::default(),
            channel_rates: Default::default(),
            channel_loop_modes: Default::default(),
            cc: Vec::new(),
            feel: Default::default(),
        };
        p.id = 0;
        (SoundMode::Note, fallback, Some(p), NOTE_HOLD_BEATS)
    };
    if a.mode == SoundMode::Note {
        return note(None);
    }
    let Some(ch) = a.channel.and_then(|id| project.channel(id)) else { return note(Some(SoundFallback::NoChannel)) };
    let Some(pat) = a.pattern.and_then(|id| project.patterns.iter().find(|p| p.id == id)) else {
        return note(Some(SoundFallback::NoPattern));
    };
    let mut p = pat.clone();
    p.notes.retain(|n| n.ch == ch.id && !n.muted);
    if p.notes.is_empty() {
        return note(Some(SoundFallback::NoNotes));
    }
    // the candidate stands in for the channel: its per-channel loop and step rate stay
    let keep = |m: &mut std::collections::BTreeMap<Id, u32>| {
        let v = m.get(&ch.id).copied();
        m.clear();
        if let Some(v) = v {
            m.insert(cand, v);
        }
    };
    keep(&mut p.channel_loops);
    keep(&mut p.channel_rates);
    let mode = p.channel_loop_modes.get(&ch.id).cloned();
    p.channel_loop_modes.clear();
    if let Some(m) = mode {
        p.channel_loop_modes.insert(cand, m);
    }
    let quantize = p.feel.quantize.get(&ch.id).copied();
    p.feel.quantize.clear();
    if let Some(q) = quantize {
        p.feel.quantize.insert(cand, q);
    }
    for n in &mut p.notes {
        n.ch = cand;
    }
    let beats = p.len;
    (SoundMode::Pattern, None, Some(p), beats)
}

impl Engine {
    /// Renders `a.candidate` playing the selected channel's notes (or one note) and plays it on
    /// the preview voice: looped for a pattern, once for a note. `request` comes from
    /// [`Engine::begin_chord_audition`]; a newer request, Stop, Play or an edit cancels this one.
    /// Refused while the transport or a pattern plays, so the original is never doubled.
    pub fn audition_sound(
        &self,
        request: AuditionRequest,
        a: SoundAudition,
        load_keys: impl FnOnce(&str) -> Result<Arc<crate::keys::KeysBank>, EngineError>,
    ) -> Result<SoundPlayed, EngineError> {
        if matches!(a.candidate.src, ChannelSrc::Plugin { .. } | ChannelSrc::Sample { .. }) {
            return Err(EngineError::Msg("Nebula auditions factory instruments only".into()));
        }
        let (project, bank_id, bank) = {
            let c = self.core.lock();
            request.check(&c)?;
            if c.transport.playing || c.pat_loop.is_some() {
                return Err(EngineError::Msg("stop playback to audition a sound".into()));
            }
            let instrument = match &a.candidate.src {
                ChannelSrc::Keys { keys } => Some(keys.instrument.clone()),
                // a built-in texture (`tex:`) needs no recordings
                ChannelSrc::Hybrid { hybrid } if hybrid.sample.is_none() && crate::keys::instrument(&hybrid.instrument).is_some() => {
                    Some(hybrid.instrument.clone())
                }
                _ => None,
            };
            let bank = instrument.as_ref().and_then(|id| c.keys.get(id).cloned());
            (c.project.clone(), instrument, bank)
        };
        let cand_id = a.channel.filter(|id| project.channel(*id).is_some()).unwrap_or(u64::MAX >> 12);
        let (mode, fallback, pattern, beats) = phrase(&project, &a, cand_id);
        let pattern = pattern.expect("a phrase always has a pattern");
        let bank = match (bank_id, bank) {
            (Some(id), Some(bank)) => Some((id, bank)),
            (Some(id), None) => Some((id.clone(), load_keys(&id)?)),
            _ => None,
        };
        let key = SoundKey {
            revision: request.revision,
            candidate: serde_json::to_string(&a.candidate.src).unwrap_or_default()
                + &format!("|{}|{}", a.candidate.root, serde_json::to_string(&a.candidate.func).unwrap_or_default()),
            notes: pattern.notes.clone(),
            pattern: (mode == SoundMode::Pattern).then_some(pattern.id),
            mode,
            beats,
            bank: bank.as_ref().map(|(_, b)| Arc::as_ptr(b) as *const u8 as usize),
        };
        let notes = key.notes.len();
        let cached = {
            let mut cache = self.sound_auditions.lock();
            cache.entries.retain(|(k, _)| k.revision == request.revision);
            cache.entries.iter().position(|(k, _)| *k == key).map(|i| {
                let e = cache.entries.remove(i).unwrap();
                let r = e.1.clone();
                cache.entries.push_front(e);
                r
            })
        };
        let began = std::time::Instant::now();
        let (render, was_cached) = match cached {
            Some(r) => (r, true),
            None => {
                let r = Arc::new(self.render_sound(&request, project, a.candidate, cand_id, pattern, mode, beats, bank)?);
                let mut cache = self.sound_auditions.lock();
                cache.entries.push_front((key, r.clone()));
                cache.entries.truncate(CACHE_ENTRIES);
                (r, false)
            }
        };
        let render_ms = if was_cached { 0.0 } else { began.elapsed().as_secs_f64() * 1000.0 };
        let end = render.audio.frames as f64;
        let p = Box::new(Preview {
            audio: render.audio.clone(),
            pos: 0.0,
            start: 0.0,
            end,
            gain: 1.0,
            rate: 1.0,
            // short fades: a switch crossfades, a stop does not click
            fade_in: 0.004,
            fade_out: 0.012,
            // starting the transport stops it, so the original is never doubled
            preset: true,
            invert: false,
            flip: false,
            chord_mix: None,
        });
        let mut c = self.core.lock();
        request.check(&c)?;
        if c.transport.playing || c.pat_loop.is_some() {
            return Err(EngineError::Cancelled);
        }
        send(&mut c, if mode == SoundMode::Pattern { Cmd::LoopPreview(p, render.beats, None) } else { Cmd::Preview(Some(p)) });
        Ok(SoundPlayed {
            id: request.generation as u32,
            mode,
            fallback,
            beats: render.beats,
            secs: end / f64::from(RATE),
            notes,
            cached: was_cached,
            render_ms,
            silent: render.silent,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn render_sound(
        &self,
        request: &AuditionRequest,
        project: Project,
        candidate: Channel,
        cand_id: Id,
        pattern: Pattern,
        mode: SoundMode,
        beats: f64,
        bank: Option<(String, Arc<crate::keys::KeysBank>)>,
    ) -> Result<SoundRender, EngineError> {
        let project = dry_project(project, candidate, cand_id, pattern);
        let tail = if mode == SoundMode::Pattern { LOOP_TAIL } else { NOTE_TAIL };
        let loop_secs = project.tempo_map().seconds_between(0.0, beats);
        let (mut pcm, _) = self.render_projection(
            |c| {
                request.check(c)?;
                Ok((project, bank))
            },
            0.0,
            beats,
            RenderTail::Seconds(tail),
            RATE,
            &request.cancel,
            &mut |_| {},
            None,
            true,
        )?;
        if mode == SoundMode::Pattern {
            fold_tail(&mut pcm, (loop_secs * f64::from(RATE)).round() as usize);
        }
        let silent = pcm.iter().all(|x| x.abs() < 1e-5);
        if !silent {
            match_level(&mut pcm);
        }
        Ok(SoundRender { audio: Arc::new(Audio::from_stereo(pcm, RATE, 2)), beats, silent })
    }
}

/// The candidate alone, dry, playing `pattern` from the project's start: no other channel, no
/// effect, no automation, every mixer strip at unity.
fn dry_project(mut project: Project, mut candidate: Channel, cand_id: Id, pattern: Pattern) -> Project {
    candidate.id = cand_id;
    candidate.mute = false;
    candidate.solo = false;
    candidate.insert = None;
    candidate.midi_out = None;
    project.channels = vec![candidate];
    for m in &mut project.inserts {
        m.fx.clear();
        m.sends.clear();
        m.eq = Default::default();
        m.muted = false;
        m.solo = false;
        m.vol = VOL_UNITY;
        m.pan = 0.0;
    }
    let id = pattern.id;
    project.patterns = vec![pattern];
    project.tracks.clear();
    pattern_project(project, id)
}

impl Engine {
    /// Nebula's probe: `candidate` playing `notes` (pattern steps) alone and dry, through the
    /// same render as an audition, `tail` seconds past `beats`. Interleaved stereo at 48 kHz,
    /// not level-matched. The `nebula_gen` example measures factory sounds with it.
    pub fn render_probe(
        &self,
        candidate: Channel,
        notes: Vec<Note>,
        beats: f64,
        tail: f64,
        bank: Option<(String, Arc<crate::keys::KeysBank>)>,
    ) -> Result<Vec<f32>, EngineError> {
        let project = self.project();
        let id = candidate.id;
        let pattern = Pattern {
            id: project.next_id + 1,
            name: "Probe".into(),
            color: "#888888".into(),
            len: beats,
            bar: crate::model::BAR_BEATS,
            min_len: crate::model::BAR_BEATS,
            notes: notes.into_iter().map(|n| Note { ch: id, ..n }).collect(),
            swing: 0.0,
            channel_loops: Default::default(),
            channel_rates: Default::default(),
            channel_loop_modes: Default::default(),
            cc: Vec::new(),
            feel: Default::default(),
        };
        let mut project = dry_project(project, candidate, id, pattern);
        project.next_id = project.next_id.max(id + 2);
        let cancel = AtomicBool::new(false);
        let (pcm, _) =
            self.render_projection(|_| Ok((project, bank)), 0.0, beats, RenderTail::Seconds(tail), RATE, &cancel, &mut |_| {}, None, true)?;
        Ok(pcm)
    }
}

/// Brings a render to [`TARGET_LUFS`], or as close as a 0.98 peak allows: a quiet pluck and
/// a loud pad are heard at one loudness.
fn match_level(pcm: &mut [f32]) {
    let peak = pcm.iter().fold(0f32, |m, x| m.max(x.abs()));
    // short renders do not fill a LUFS window: plain power
    let loudness = if pcm.len() >= (RATE as usize * 4 / 10) * 2 {
        crate::autovocal::stereo_lufs(pcm, RATE)
    } else {
        10.0 * (pcm.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / pcm.len().max(1) as f64).log10()
    };
    let gain = (10f64.powf((TARGET_LUFS - loudness) / 20.0) as f32).min(0.98 / peak.max(1e-6)).min(32.0);
    for x in pcm {
        *x *= gain;
    }
}

/// A loop of `frames` stereo frames from a render that runs past it: what rings past the end
/// is added onto the start, as it sounds when the pattern comes round again.
fn fold_tail(pcm: &mut Vec<f32>, frames: usize) {
    let n = frames.max(1) * 2;
    if pcm.len() <= n {
        pcm.resize(n, 0.0);
        return;
    }
    let tail: Vec<f32> = pcm.drain(n..).collect();
    for (i, x) in tail.into_iter().enumerate() {
        pcm[i % n] += x;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(ch: Id, step: f32, p: u8) -> Note {
        Note {
            ch,
            step,
            len: 2.0,
            p: Some(p),
            v: 0.8,
            trig: Some(false),
            pan: 0.0,
            fine: 0.0,
            slide: false,
            muted: false,
            lyric: None,
            mch: 0,
        }
    }

    /// A project with a Music Box channel playing four notes in a one-bar pattern.
    fn fixture() -> (Arc<Engine>, Id, Id) {
        let mut project = Project::empty();
        project.bpm = 120.0;
        let ch = project.alloc_id();
        project.channels.push(Channel::new(ch, "Box", "#ffffff", ChannelSrc::MusicBox { music_box: Default::default() }));
        let pat = project.alloc_id();
        project.patterns.push(Pattern {
            id: pat,
            name: "Melody".into(),
            color: "#ffffff".into(),
            len: 4.0,
            bar: 4.0,
            min_len: 4.0,
            notes: vec![note(ch, 0.0, 60), note(ch, 4.0, 64), note(ch, 8.0, 67), note(ch, 12.0, 72)],
            swing: 0.0,
            channel_loops: Default::default(),
            channel_rates: Default::default(),
            channel_loop_modes: Default::default(),
            cc: Vec::new(),
            feel: Default::default(),
        });
        (Engine::new(project, Arc::new(NoPlugins)), ch, pat)
    }

    fn synth(name: &str) -> Channel {
        let state = crate::poly::preset_state(name).expect("a factory preset");
        Channel::new(0, name, "#ffffff", ChannelSrc::Synth { synth: state })
    }

    fn no_bank(_: &str) -> Result<Arc<crate::keys::KeysBank>, EngineError> {
        panic!("no sampled instrument here")
    }

    fn play(e: &Engine, a: SoundAudition) -> Result<SoundPlayed, EngineError> {
        e.audition_sound(e.begin_chord_audition(None, false)?, a, no_bank)
    }

    fn pattern(ch: Id, pat: Id, cand: Channel) -> SoundAudition {
        SoundAudition { candidate: cand, channel: Some(ch), pattern: Some(pat), mode: SoundMode::Pattern, key: None }
    }

    fn first_preset() -> String {
        crate::poly::presets::all().iter().find(|p| p.category == "Pluck").expect("a pluck").name.to_string()
    }

    #[test]
    fn plays_the_channels_notes_on_the_candidate_without_touching_the_project() {
        let (e, ch, pat) = fixture();
        let before = e.project();
        let revision = e.revision();
        let got = play(&e, pattern(ch, pat, synth(&first_preset()))).unwrap();
        assert_eq!(got.mode, SoundMode::Pattern);
        assert_eq!(got.fallback, None);
        assert_eq!(got.notes, 4);
        assert_eq!(got.beats, 4.0);
        assert!((got.secs - 2.0).abs() < 1e-3, "one bar at 120 BPM: {}", got.secs);
        assert!(!got.silent);
        assert_eq!(e.project(), before);
        assert_eq!(e.revision(), revision);
        assert!(!e.undo(), "no history entry");
    }

    #[test]
    fn falls_back_to_a_note_with_a_reason() {
        let (e, ch, pat) = fixture();
        let empty = play(&e, SoundAudition { channel: None, ..pattern(ch, pat, synth(&first_preset())) }).unwrap();
        assert_eq!((empty.mode, empty.fallback), (SoundMode::Note, Some(SoundFallback::NoChannel)));
        let mut p = e.project().patterns.into_iter().find(|p| p.id == pat).unwrap();
        p.notes.iter_mut().for_each(|n| n.muted = true);
        e.apply(&[Op::PutPattern { pattern: p }], false, None).unwrap();
        let muted = play(&e, pattern(ch, pat, synth(&first_preset()))).unwrap();
        assert_eq!((muted.mode, muted.fallback, muted.notes), (SoundMode::Note, Some(SoundFallback::NoNotes), 1));
        let gone = play(&e, SoundAudition { pattern: Some(pat + 99), ..pattern(ch, pat, synth(&first_preset())) }).unwrap();
        assert_eq!(gone.fallback, Some(SoundFallback::NoPattern));
    }

    #[test]
    fn is_level_matched_and_cached_until_the_project_changes() {
        let (e, ch, pat) = fixture();
        let names: Vec<_> = crate::poly::presets::all().iter().filter(|p| p.category == "Pad" || p.category == "Pluck").take(2).collect();
        let mut loud = vec![];
        for p in &names {
            play(&e, pattern(ch, pat, synth(p.name))).unwrap();
            let audio = e.sound_auditions.lock().entries[0].1.audio.clone();
            let pcm: Vec<f32> = (0..audio.frames)
                .flat_map(|i| {
                    let (l, r) = audio.sample(i as f64);
                    [l, r]
                })
                .collect();
            let peak = pcm.iter().fold(0f32, |m, x| m.max(x.abs()));
            loud.push((crate::autovocal::stereo_lufs(&pcm, RATE), peak));
        }
        // matched to the target, unless that would clip: then as loud as the peak allows
        for (l, p) in &loud {
            assert!((l - TARGET_LUFS).abs() < 0.5 || (*p > 0.95 && *l < TARGET_LUFS), "level-matched: {loud:?}");
        }
        let again = play(&e, pattern(ch, pat, synth(names[1].name))).unwrap();
        assert!(again.cached && again.render_ms == 0.0);
        e.apply(&[Op::SetBpm { bpm: 90.0 }], false, None).unwrap();
        let slower = play(&e, pattern(ch, pat, synth(names[1].name))).unwrap();
        assert!(!slower.cached, "a tempo change renders again");
        assert!((slower.secs - 4.0 * 60.0 / 90.0).abs() < 1e-3, "{}", slower.secs);
    }

    #[test]
    fn a_newer_request_or_stop_cancels_and_playback_refuses() {
        let (e, ch, pat) = fixture();
        let stale = e.begin_chord_audition(None, false).unwrap();
        let _newer = e.begin_chord_audition(None, false).unwrap();
        assert!(matches!(e.audition_sound(stale, pattern(ch, pat, synth(&first_preset())), no_bank), Err(EngineError::Cancelled)));
        let stopped = e.begin_chord_audition(None, false).unwrap();
        e.preview_stop();
        assert!(matches!(e.audition_sound(stopped, pattern(ch, pat, synth(&first_preset())), no_bank), Err(EngineError::Cancelled)));
        // Stop with the audition's token before its worker reserved a request: it never starts
        e.stop_chord_audition(77);
        assert!(matches!(e.begin_chord_audition(Some(77), false), Err(EngineError::Cancelled)));
        e.core.lock().transport.playing = true;
        let err = play(&e, pattern(ch, pat, synth(&first_preset()))).unwrap_err();
        assert!(err.to_string().contains("stop playback"), "{err}");
    }

    #[test]
    fn switching_sounds_keeps_the_loop_position() {
        let (e, ch, pat) = fixture();
        let mut rt = e.create_rt(RATE as f32, 512);
        let pads: Vec<_> = crate::poly::presets::all().iter().filter(|p| p.category == "Pad").take(2).collect();
        play(&e, pattern(ch, pat, synth(pads[0].name))).unwrap();
        let (mut l, mut r) = (vec![0.0; 512], vec![0.0; 512]);
        for _ in 0..40 {
            rt.process(&mut l, &mut r, None);
        }
        assert!(l.iter().any(|x| x.abs() > 1e-4), "the first sound plays");
        play(&e, pattern(ch, pat, synth(pads[1].name))).unwrap();
        rt.process(&mut l, &mut r, None);
        rt.process(&mut l, &mut r, None);
        let audio = e.sound_auditions.lock().entries[0].1.audio.clone();
        // past the crossfade, the new sound plays from 41 blocks in, not from its start
        let at = 41.0 * 512.0;
        for i in [100, 300, 511] {
            assert!((l[i] - audio.sample(at + i as f64).0).abs() < 1e-5, "sample {i}: {} vs {}", l[i], audio.sample(at + i as f64).0);
        }
        assert!(l.iter().any(|x| x.abs() > 1e-4));
    }

    #[test]
    fn a_note_audition_keeps_its_release_and_a_loop_folds_its_tail() {
        let (e, ch, pat) = fixture();
        let pad = crate::poly::presets::all().iter().find(|p| p.category == "Pad").expect("a pad").name;
        let one = play(&e, SoundAudition { mode: SoundMode::Note, ..pattern(ch, pat, synth(pad)) }).unwrap();
        let held = NOTE_HOLD_BEATS * 60.0 / 120.0;
        assert!((one.secs - (held + NOTE_TAIL)).abs() < 1e-2, "the release is rendered: {} s", one.secs);
        let audio = e.sound_auditions.lock().entries[0].1.audio.clone();
        let after = (held * f64::from(RATE)) as usize + 2400;
        assert!((after..after + 2400).any(|i| audio.sample(i as f64).0.abs() > 1e-4), "the pad still sounds after the key is let go");

        // a note held across the loop end: its tail is folded onto the loop start
        let mut p = e.project().patterns.into_iter().find(|p| p.id == pat).unwrap();
        p.notes = vec![note(ch, 15.0, 60)];
        e.apply(&[Op::PutPattern { pattern: p }], false, None).unwrap();
        play(&e, pattern(ch, pat, synth(pad))).unwrap();
        let audio = e.sound_auditions.lock().entries[0].1.audio.clone();
        assert!((0..2400).any(|i| audio.sample(i as f64).0.abs() > 1e-4), "the loop start hears the note that crossed the end");
    }

    #[test]
    fn the_tail_folds_onto_the_loop_start() {
        let mut pcm = vec![1.0; 10];
        fold_tail(&mut pcm, 3);
        assert_eq!(pcm, vec![2.0, 2.0, 2.0, 2.0, 1.0, 1.0]);
        let mut short = vec![1.0; 2];
        fold_tail(&mut short, 3);
        assert_eq!(short.len(), 6);
    }
}
