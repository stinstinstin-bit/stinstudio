//! Read-only, time-aligned Playlist and block-chord previews.

use super::*;
use std::collections::VecDeque;
use std::sync::Weak;

const RATE: u32 = 48_000;
const CACHE_ENTRIES: usize = 4;
const RECENT_STOPS: usize = 64;
/// The release the Harmonize preview renders after the pattern; the loop period leaves it out.
const PREVIEW_TAIL_S: f64 = 0.2;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditionMix {
    Song,
    Chords,
    Both,
}

impl AuditionMix {
    fn levels(self, headroom: f32) -> [f32; 2] {
        match self {
            Self::Song => [1.0, 0.0],
            Self::Chords => [0.0, 1.0],
            Self::Both => [headroom, headroom],
        }
    }
}

/// A request reserved before analysis. Stop, transport and newer previews supersede it.
pub struct AuditionRequest {
    pub(super) generation: u64,
    pub(super) revision: u64,
    token: Option<u64>,
    /// Set by Stop and by a newer audition, so a stale render stops between blocks instead of
    /// running to its end while the next request waits for the cache.
    pub(super) cancel: Arc<AtomicBool>,
}

impl AuditionRequest {
    pub(super) fn check(&self, c: &Core) -> Result<(), EngineError> {
        if self.revision != c.revision {
            return Err(EngineError::Msg("the project changed while preparing the chord audition; play it again".into()));
        }
        if self.generation != c.preview_generation {
            return Err(EngineError::Cancelled);
        }
        Ok(())
    }
}

pub struct AuditionSpan {
    pub clip: Id,
    pub channel: Option<Id>,
    pub from: f64,
    pub to: f64,
    pub detail: crate::chords::Detail,
    pub structure: bool,
    /// Notes are relative to the start of the span, in pattern steps.
    pub notes: Vec<Note>,
}

struct AuditionKey {
    // Revision covers clip properties, channel/insert parameters, routing and both time maps.
    // Offline plugin state and decoded assets can change independently of project edits.
    revision: u64,
    clip: Id,
    channel: Option<Id>,
    from: f64,
    to: f64,
    detail: crate::chords::Detail,
    structure: bool,
    notes: Vec<Note>,
    source: Weak<Audio>,
    // A weak reference guards identity without keeping unused sample banks alive.
    bank: Option<Weak<crate::keys::KeysBank>>,
    plugins: Vec<(Id, Option<String>)>,
}

impl AuditionKey {
    fn check(&self, c: &Core, request: &AuditionRequest) -> Result<(), EngineError> {
        request.check(c)?;
        let current = c.project.clips.iter().find(|clip| clip.id == self.clip).and_then(|clip| c.sources.get(clip.source));
        if current.is_some_and(|audio| self.source.as_ptr() == Arc::as_ptr(audio)) {
            Ok(())
        } else {
            Err(EngineError::Msg("the clip audio changed while preparing the chord audition; play it again".into()))
        }
    }

    fn matches(&self, other: &Self) -> bool {
        self.revision == other.revision
            && self.clip == other.clip
            && self.channel == other.channel
            && self.from == other.from
            && self.to == other.to
            && self.detail == other.detail
            && self.structure == other.structure
            && self.notes == other.notes
            && self.source.ptr_eq(&other.source)
            && match (&self.bank, &other.bank) {
                (Some(a), Some(b)) => a.ptr_eq(b),
                (None, None) => true,
                _ => false,
            }
            && self.plugins == other.plugins
    }
}

struct AuditionParts {
    id: u64,
    song: Arc<Audio>,
    chords: Arc<Audio>,
    headroom: f32,
}

#[derive(Default)]
pub(super) struct AuditionCache {
    entries: VecDeque<(AuditionKey, Arc<AuditionParts>)>,
    last_id: u64,
}

impl Engine {
    pub fn begin_chord_audition(&self, token: Option<u64>, replace: bool) -> Result<AuditionRequest, EngineError> {
        let mut c = self.core.lock();
        if token.is_some_and(|id| c.stopped_chord_tokens.contains(&id)) || (replace && (token.is_none() || token != c.chord_preview_token))
        {
            return Err(EngineError::Cancelled);
        }
        c.preview_generation += 1;
        c.pending_chord_token = token;
        let cancel = Arc::new(AtomicBool::new(false));
        std::mem::replace(&mut *self.audition_cancel.lock(), cancel.clone()).store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(AuditionRequest { generation: c.preview_generation, revision: c.revision, token, cancel })
    }

    pub fn stop_chord_audition(&self, token: u64) {
        let mut c = self.core.lock();
        // Stop may arrive before the audition worker has reserved its request.
        if !c.stopped_chord_tokens.contains(&token) {
            if c.stopped_chord_tokens.len() == RECENT_STOPS {
                c.stopped_chord_tokens.pop_front();
            }
            c.stopped_chord_tokens.push_back(token);
        }
        if c.pending_chord_token == Some(token) {
            c.preview_generation += 1;
            c.pending_chord_token = None;
            self.audition_cancel.lock().store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if c.chord_preview_token == Some(token) {
            c.chord_preview_token = None;
            send(&mut c, Cmd::StopChordPreview(token));
        }
    }

    /// The selected note instrument, validated before rendering either part.
    pub fn check_chord_audition_channel(&self, id: Id) -> Result<(), EngineError> {
        melodic_channel(&self.core.lock().project, id).map(|_| ())
    }

    /// Loops a pattern as it plays on its own, plus the harmonization's chord notes on a
    /// temporary grand piano: the Harmonize dialog's audition. Nothing is edited — the
    /// chords arrive as plan notes and are rendered straight into a looping preview.
    /// `exclude` names the channel the apply will replace: its old chords stay out of the
    /// render, so the audition hears the replacement, not both progressions. The render
    /// reserves an audition request like [`Self::audition_chords`]: a stop or a newer
    /// preview cancels it between blocks, and a cancelled one publishes nothing.
    pub fn harmonize_preview(
        &self,
        token: Option<u64>,
        pattern: Id,
        exclude: Option<Id>,
        notes: &[crate::harmonize::PlanNote],
        load_keys: impl FnOnce(&str) -> Result<Arc<crate::keys::KeysBank>, EngineError>,
    ) -> Result<f64, EngineError> {
        let request = self.begin_chord_audition(token, false)?;
        let (mut standalone, beats) = {
            let c = self.core.lock();
            request.check(&c)?;
            let pat =
                c.project.patterns.iter().find(|x| x.id == pattern).ok_or_else(|| EngineError::Msg(format!("no pattern {pattern}")))?;
            if notes.is_empty() {
                return Err(EngineError::Msg("the harmonization has no chords to audition".into()));
            }
            (c.project.clone(), pat.len.max(pat.bar_beats()))
        };
        let bank = load_keys(crate::keys::DEFAULT_INSTRUMENT)?;
        let id = standalone.alloc_id();
        let mut piano = crate::model::Channel::new(id, "Harmony", "#eba9cf", crate::model::ChannelSrc::Keys { keys: Default::default() });
        piano.root = 60;
        // heard beside a soloed melody: a solo on the melody channel would otherwise silence the chords
        piano.solo = standalone.channels.iter().any(|c| c.solo);
        standalone.channels.push(piano);
        let pat = standalone.patterns.iter_mut().find(|x| x.id == pattern).ok_or_else(|| EngineError::Msg("no pattern".into()))?;
        // the progression the apply will replace does not sound in the audition
        if let Some(xc) = exclude {
            pat.notes.retain(|n| n.ch != xc);
        }
        pat.notes.extend(notes.iter().map(|n| {
            let mut note = crate::model::Note::new(id, n.step as f32, n.len as f32, Some(n.key));
            note.v = if n.v > 0.0 { n.v as f32 } else { 0.8 };
            note
        }));
        pat.fit_len();
        let beats = pat.len.max(beats);
        let project = super::render::pattern_project(standalone, pattern);
        let (pcm, _) = self.render_projection(
            |_| Ok((project, Some((crate::keys::DEFAULT_INSTRUMENT.to_owned(), bank)))),
            0.0,
            beats,
            RenderTail::Seconds(PREVIEW_TAIL_S),
            RATE,
            &request.cancel,
            &mut |_| {},
            None,
            true,
        )?;
        request.check(&self.core.lock())?;
        let audio = Arc::new(Audio::from_stereo(pcm, RATE, 2));
        // the loop repeats the pattern exactly; the release tail after it is not part of the period
        let end = (audio.frames as f64 - PREVIEW_TAIL_S * f64::from(RATE)).max(1.0);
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

    /// Plays two scoped offline renders on a single preview clock.
    pub fn audition_chords(
        &self,
        request: AuditionRequest,
        span: AuditionSpan,
        mix: AuditionMix,
        once: bool,
        load_keys: impl FnOnce(&str) -> Result<Arc<crate::keys::KeysBank>, EngineError>,
    ) -> Result<(u32, f64), EngineError> {
        let beats = span.to - span.from;
        let identity = ChordPreviewSpan {
            revision: request.revision,
            clip: span.clip,
            from: span.from,
            to: span.to,
            detail: span.detail,
            structure: span.structure,
        };
        let parts = self.chord_audition_parts(&request, span, load_keys)?;
        let end = parts.song.frames as f64;
        let levels = mix.levels(parts.headroom);
        let audition_id = request.generation as u32;
        let p = Box::new(Preview {
            audio: parts.song.clone(),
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
            chord_mix: Some(ChordPreviewMix {
                parts_id: parts.id,
                audition_id,
                token: request.token,
                span: identity,
                chords: parts.chords.clone(),
                levels,
                target: levels,
                remaining: 0,
            }),
        });
        let mut c = self.core.lock();
        request.check(&c)?;
        send(&mut c, if once { Cmd::Preview(Some(p)) } else { Cmd::LoopPreview(p, beats, None) });
        c.chord_preview_token = request.token;
        Ok((audition_id, end / f64::from(RATE)))
    }

    fn chord_audition_parts(
        &self,
        request: &AuditionRequest,
        span: AuditionSpan,
        load_keys: impl FnOnce(&str) -> Result<Arc<crate::keys::KeysBank>, EngineError>,
    ) -> Result<Arc<AuditionParts>, EngineError> {
        let mut cache = self.chord_auditions.lock();
        let (mut project, source, instrument, bank, needs_bank) = {
            let c = self.core.lock();
            request.check(&c)?;
            let clip = c
                .project
                .clips
                .iter()
                .find(|clip| clip.id == span.clip && clip.kind == ClipKind::Audio)
                .ok_or_else(|| EngineError::Msg("no such audio clip".into()))?;
            let source = c.sources.get(clip.source).ok_or_else(|| EngineError::Msg("audio not loaded".into()))?;
            let (instrument, needs_bank) = match span.channel {
                Some(id) => match &melodic_channel(&c.project, id)?.src {
                    ChannelSrc::Keys { keys } => (Some(keys.instrument.clone()), true),
                    ChannelSrc::Hybrid { hybrid } => (Some(hybrid.layer_source()), false),
                    _ => (None, false),
                },
                None => (Some(crate::keys::DEFAULT_INSTRUMENT.to_owned()), true),
            };
            let bank = instrument.as_ref().and_then(|id| c.keys.get(id).cloned());
            (c.project.clone(), Arc::downgrade(source), instrument, bank, needs_bank)
        };
        if !span.from.is_finite()
            || !span.to.is_finite()
            || span.to <= span.from
            || project.tempo_map().seconds_between(span.from, span.to) * f64::from(RATE) < 1.0
        {
            return Err(EngineError::Msg("the chord audition span is empty".into()));
        }
        let bank = match (instrument, bank) {
            (Some(id), Some(bank)) => Some((id, bank)),
            (Some(id), None) if needs_bank => {
                let bank = load_keys(&id)?;
                Some((id, bank))
            }
            _ => None,
        };
        project.channels.retain(|channel| Some(channel.id) == span.channel);
        self.snapshot_plugin_states(&mut project);
        let plugins = project
            .inserts
            .iter()
            .flat_map(|m| m.all_fx())
            .filter_map(|fx| fx.plugin.as_ref().map(|p| (fx.id, p.state.clone())))
            .chain(project.channels.iter().filter_map(|ch| match &ch.src {
                ChannelSrc::Plugin { plugin } => Some((ch.id, plugin.state.clone())),
                _ => None,
            }))
            .collect();
        let key = AuditionKey {
            revision: request.revision,
            clip: span.clip,
            channel: span.channel,
            from: span.from,
            to: span.to,
            detail: span.detail,
            structure: span.structure,
            notes: span.notes,
            source,
            bank: bank.as_ref().map(|(_, bank)| Arc::downgrade(bank)),
            plugins,
        };
        if let Some(i) = cache.entries.iter().position(|(cached, _)| cached.matches(&key)) {
            let entry = cache.entries.remove(i).unwrap();
            let parts = entry.1.clone();
            cache.entries.push_front(entry);
            return Ok(parts);
        }

        let mut song = project.clone();
        song.clips.retain(|clip| clip.id == span.clip || clip.kind == ClipKind::Auto);
        song.channels.clear();
        song.patterns.clear();
        song.comps.clear();
        let automation: Vec<_> = project.clips.into_iter().filter(|clip| clip.kind == ClipKind::Auto).collect();
        project.clips = vec![];
        project.patterns.clear();
        let channel = match span.channel {
            Some(id) => {
                let channel = &mut project.channels[0];
                // This preview uses the channel's local instrument, even when the Rack
                // is muted or its notes are sent to external MIDI during song playback.
                channel.mute = false;
                channel.midi_out = None;
                id
            }
            None => {
                let id = project.alloc_id();
                let mut piano = Channel::new(id, "Grand Piano", "#eba9cf", ChannelSrc::Keys { keys: Default::default() });
                piano.root = 60;
                project.channels.push(piano);
                id
            }
        };
        let id = project.alloc_id();
        let beats = span.to - span.from;
        project.patterns.push(Pattern {
            id,
            name: "Chords".into(),
            color: "#eba9cf".into(),
            len: beats.max(4.0),
            bar: 4.0,
            min_len: 4.0,
            notes: key.notes.iter().map(|note| Note { ch: channel, ..note.clone() }).collect(),
            swing: 0.0,
            channel_loops: Default::default(),
            channel_rates: Default::default(),
            channel_loop_modes: Default::default(),
            cc: Vec::new(),
            feel: Default::default(),
        });
        // Use the ordinary standalone pattern routing, placed on the original song clock.
        // The extra track leaves automation clips' track settings intact.
        let track_id = project.alloc_id();
        let tracks = std::mem::take(&mut project.tracks);
        let mut chords = pattern_project(project, id);
        chords.tracks[0].id = track_id;
        let pattern_clip = &mut chords.clips[0];
        pattern_clip.start = span.from;
        pattern_clip.len = beats;
        pattern_clip.track = tracks.len() as u32;
        chords.tracks.splice(..0, tracks);
        for track in &mut chords.tracks {
            track.solo = false;
        }
        chords.clips.extend(automation);

        let render = |project, piano, target| {
            let (mut pcm, _) = self.render_projection(
                |c| {
                    key.check(c, request)?;
                    Ok((project, piano))
                },
                span.from,
                span.to,
                RenderTail::Seconds(0.0),
                RATE,
                &request.cancel,
                &mut |_| {},
                None,
                true,
            )?;
            let peak = match_level(&mut pcm, target);
            Ok::<_, EngineError>((Arc::new(Audio::from_stereo(pcm, RATE, 2)), peak))
        };
        // The passes share a clock and snapshot, but do not feed each other. Use
        // at most one extra worker so the short bounce leaves live audio room.
        let ((song, song_peak), (chords, chord_peak)) = thread::scope(|scope| {
            let song = thread::Builder::new()
                .name("wave-audition-song".into())
                .spawn_scoped(scope, || render(song, None, -18.0))
                .map_err(|e| EngineError::Msg(format!("could not start chord audition render: {e}")))?;
            let chords = render(chords, bank, -21.0);
            let song = song.join().map_err(|_| EngineError::Msg("could not render the song for the chord audition".into()))??;
            Ok::<_, EngineError>((song, chords?))
        })?;
        key.check(&self.core.lock(), request)?;
        let headroom = 0.98 / (song_peak + chord_peak).max(0.98);
        cache.last_id += 1;
        let parts = Arc::new(AuditionParts { id: cache.last_id, song, chords, headroom });
        cache.entries.retain(|(cached, _)| cached.revision == key.revision);
        cache.entries.push_front((key, parts.clone()));
        cache.entries.truncate(CACHE_ENTRIES);
        Ok(parts)
    }
}

fn melodic_channel(project: &Project, id: Id) -> Result<&Channel, EngineError> {
    let channel = project.channel(id).ok_or_else(|| EngineError::Msg(format!("no channel {id}")))?;
    if matches!(channel.src, ChannelSrc::Sample { .. }) {
        return Err(EngineError::Msg(format!("channel {id} is a sampler; pick a melodic channel")));
    }
    Ok(channel)
}

fn match_level(pcm: &mut [f32], target: f64) -> f32 {
    let peak = pcm.iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
    // Short one-shot chords do not contain a full LUFS analysis window.
    let loudness = if pcm.len() >= (RATE as usize * 4 / 10) * 2 {
        crate::autovocal::stereo_lufs(pcm, RATE)
    } else {
        let power = pcm.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / pcm.len().max(1) as f64;
        10.0 * power.log10()
    };
    let gain = (10.0_f64.powf((target - loudness) / 20.0) as f32).min(4.0).min(0.98 / peak);
    for sample in pcm {
        *sample *= gain;
    }
    peak * gain
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Instant;

    fn fixture() -> (Arc<Engine>, AuditionSpan) {
        let mut project = Project::empty();
        project.bpm = 100.0;
        let channel = project.alloc_id();
        project.channels.push(Channel::new(channel, "Keys", "#ffffff", ChannelSrc::MusicBox { music_box: Default::default() }));
        let mut audio = vec![];
        for (track, hz) in [(0, 991.0), (1, 1723.0)] {
            let source = project.alloc_id();
            let id = project.alloc_id();
            project.sources.push(Source {
                id: source,
                name: "Tone".into(),
                color: "#ffffff".into(),
                path: String::new(),
                dur: 12.0,
                sr: RATE,
                ch: 2,
                peak_db: -20.0,
            });
            let clip: Clip = serde_json::from_value(json!({
                "id": id, "ref": source, "kind": "audio", "track": track,
                "start": 2.0, "len": 20.0, "offset": 0.0, "muted": false, "gain": 0.0
            }))
            .unwrap();
            project.clips.push(clip);
            let pcm = (0..RATE * 12).flat_map(|i| [0.1 * (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin(); 2]).collect();
            audio.push((source, Arc::new(Audio::from_stereo(pcm, RATE, 2))));
        }
        let span = AuditionSpan {
            clip: project.clips[0].id,
            channel: Some(channel),
            from: 4.0,
            to: 20.0,
            detail: crate::chords::Detail::Full,
            structure: false,
            notes: [60, 64, 67]
                .into_iter()
                .map(|pitch| Note {
                    ch: channel,
                    step: 0.0,
                    len: 64.0,
                    p: Some(pitch),
                    v: 0.8,
                    trig: Some(false),
                    pan: 0.0,
                    fine: 0.0,
                    slide: false,
                    muted: false,
                    lyric: None,
                    mch: 0,
                })
                .collect(),
        };
        let engine = Engine::new(project, Arc::new(NoPlugins));
        for (id, audio) in audio {
            engine.core.lock().sources.insert(id, audio);
        }
        (engine, span)
    }

    fn no_bank(_: &str) -> Result<Arc<crate::keys::KeysBank>, EngineError> {
        panic!("this fixture has no sampled instrument");
    }

    fn play(e: &Engine, span: &AuditionSpan, mix: AuditionMix, once: bool) -> f64 {
        e.audition_chords(
            e.begin_chord_audition(None, false).unwrap(),
            AuditionSpan { notes: span.notes.clone(), ..*span },
            mix,
            once,
            no_bank,
        )
        .unwrap()
        .1
    }

    fn spectrum(pcm: &[f32], hz: f64) -> f64 {
        let (sin, cos) = pcm.iter().enumerate().fold((0.0, 0.0), |(s, c), (i, &v)| {
            let (a, b) = (std::f64::consts::TAU * hz * i as f64 / f64::from(RATE)).sin_cos();
            (s + a * f64::from(v), c + b * f64::from(v))
        });
        2.0 * sin.hypot(cos) / pcm.len() as f64
    }

    #[test]
    fn chord_audition_is_read_only_and_isolates_both_parts() {
        let (e, span) = fixture();
        let mut rt = e.create_rt(RATE as f32, 512);
        let project = e.project();
        let revision = e.revision();
        let began = Instant::now();
        let secs = play(&e, &span, AuditionMix::Both, false);
        let render_time = began.elapsed();
        let mut left = vec![0.0; RATE as usize / 2];
        let mut right = left.clone();
        rt.process(&mut left, &mut right, None);
        eprintln!("4 bars at 100 BPM, cold parts {render_time:?}, first offline callback by {:?}", began.elapsed());
        assert_eq!(secs, 9.6);
        let cached = e.chord_auditions.lock().entries[0].1.clone();
        let left_channel = |audio: &Audio| (0..left.len()).map(|i| audio.sample(i as f64).0).collect::<Vec<_>>();
        let song = left_channel(&cached.song);
        let chords = left_channel(&cached.chords);
        assert!(spectrum(&song, 991.0) > 0.02);
        assert!(spectrum(&song, 1723.0) < 0.001);
        assert!(spectrum(&chords, 991.0) < 0.002);
        for hz in [261.63, 329.63, 392.0] {
            assert!(spectrum(&chords, hz) > 0.002, "no chord energy at {hz} Hz");
            assert!(spectrum(&left, hz) > 0.002, "missing from the mix at {hz} Hz");
        }
        assert!(spectrum(&left, 991.0) > 0.02);
        assert!(spectrum(&left, 1723.0) < 0.001);
        assert_eq!(e.project(), project);
        assert_eq!(e.revision(), revision);
        assert!(!e.undo());
    }

    #[test]
    fn mix_changes_crossfade_at_the_same_position_and_reuse_both_renders() {
        let (e, span) = fixture();
        let mut rt = e.create_rt(RATE as f32, 512);
        play(&e, &span, AuditionMix::Song, false);
        let mut left = [0.0; 512];
        let mut right = left;
        rt.process(&mut left, &mut right, None);
        let shared = e.shared.lock().clone();
        let before = shared.preview_pos();
        let parts = e.chord_auditions.lock().entries[0].1.clone();
        let began = Instant::now();
        play(&e, &span, AuditionMix::Chords, false);
        eprintln!("4-bar mix switch with cached parts {:?}", began.elapsed());
        rt.process(&mut left, &mut right, None);
        assert!(Arc::ptr_eq(&parts, &e.chord_auditions.lock().entries[0].1));
        assert!((shared.preview_pos() - before - 512.0 / RATE as f32).abs() < 1e-6);
        let at = 512.0;
        assert!((left[0] - parts.song.sample(at).0).abs() < 1e-6, "starts at the old mix");
        assert!((left[120] - 0.5 * (parts.song.sample(at + 120.0).0 + parts.chords.sample(at + 120.0).0)).abs() < 1e-6);
        assert!((left[240] - parts.chords.sample(at + 240.0).0).abs() < 1e-6, "lands on the new mix");
        e.preview_stop();
        rt.process(&mut left, &mut right, None);
        assert_eq!(shared.preview_pos(), -1.0);
    }

    #[test]
    fn cache_drops_stale_parts_after_clip_channel_or_source_changes() {
        let (e, mut span) = fixture();
        span.to = 5.0;
        let current_id = || e.chord_auditions.lock().entries[0].1.id;
        play(&e, &span, AuditionMix::Song, false);
        let first = current_id();
        let mut project = e.project();
        project.clips[0].pitch = 2.0;
        let source = project.clips[0].source;
        e.apply(&[Op::PutClips { clips: project.clips }], false, None).unwrap();
        play(&e, &span, AuditionMix::Chords, false);
        let clip_edit = current_id();
        assert_ne!(first, clip_edit);
        let mut channel = project.channels.remove(0);
        channel.pan = 0.5;
        e.apply(&[Op::PutChannel { channel, index: None }], false, None).unwrap();
        play(&e, &span, AuditionMix::Both, true);
        let channel_edit = current_id();
        assert_ne!(clip_edit, channel_edit);
        e.core.lock().sources.insert(source, Arc::new(Audio::from_stereo(vec![0.0; RATE as usize * 4], RATE, 2)));
        play(&e, &span, AuditionMix::Song, true);
        assert_ne!(channel_edit, current_id());
    }

    #[test]
    fn rejects_unknown_and_sample_channels_and_discards_a_stopped_request() {
        let (e, span) = fixture();
        let sample = Channel::new(
            1_000_000,
            "Drum",
            "#ffffff",
            ChannelSrc::Sample { source: e.project().clips[0].source, sampler: Default::default(), slices: vec![], chop: None },
        );
        let id = sample.id;
        e.apply(&[Op::PutChannel { channel: sample, index: None }], false, None).unwrap();
        assert!(e.check_chord_audition_channel(id).unwrap_err().to_string().contains("pick a melodic channel"));
        assert!(e.check_chord_audition_channel(id + 1).unwrap_err().to_string().contains("no channel"));
        let request = e.begin_chord_audition(None, false).unwrap();
        e.preview_stop();
        assert!(matches!(e.audition_chords(request, span, AuditionMix::Song, false, no_bank), Err(EngineError::Cancelled)));
    }

    #[test]
    fn scoped_stop_cancels_pending_and_one_shot_previews_without_stopping_their_replacement() {
        let (e, span) = fixture();
        let mut rt = e.create_rt(RATE as f32, 512);
        let copy_span = || AuditionSpan { notes: span.notes.clone(), ..span };
        e.stop_chord_audition(1);
        assert!(matches!(e.begin_chord_audition(Some(1), false), Err(EngineError::Cancelled)));
        let pending = e.begin_chord_audition(Some(2), false).unwrap();
        e.stop_chord_audition(2);
        assert!(matches!(e.audition_chords(pending, copy_span(), AuditionMix::Chords, false, no_bank), Err(EngineError::Cancelled)));

        let request = e.begin_chord_audition(Some(3), false).unwrap();
        let (id, _) = e.audition_chords(request, copy_span(), AuditionMix::Chords, true, no_bank).unwrap();
        let shared = e.shared.lock().clone();
        let mut left = [0.0; 512];
        let mut right = left;
        rt.process(&mut left, &mut right, None);
        assert_eq!(shared.chord_preview(), (id, 512.0 / RATE as f32));
        e.stop_chord_audition(3);
        rt.process(&mut left, &mut right, None);
        assert_eq!(shared.chord_preview(), (id, -1.0));

        let request = e.begin_chord_audition(Some(4), false).unwrap();
        let (id, _) = e.audition_chords(request, copy_span(), AuditionMix::Chords, false, no_bank).unwrap();
        rt.process(&mut left, &mut right, None);
        assert_eq!(shared.chord_preview().0, id);
        let source = e.project().clips[0].source;
        e.preview_source(source).unwrap();
        assert!(matches!(e.begin_chord_audition(Some(4), true), Err(EngineError::Cancelled)));
        e.stop_chord_audition(4);
        rt.process(&mut left, &mut right, None);
        assert!(shared.preview_pos() >= 0.0, "the Browser preview keeps playing");
        assert_eq!(shared.chord_preview(), (id, -1.0));
    }

    #[test]
    fn changing_the_channel_renders_new_parts_without_restarting_the_loop() {
        let (e, mut span) = fixture();
        let mut channel = e.project().channel(span.channel.unwrap()).unwrap().clone();
        channel.id += 1000;
        channel.pan = 0.8;
        let second_channel = channel.id;
        e.apply(&[Op::PutChannel { channel, index: None }], false, None).unwrap();
        let mut rt = e.create_rt(RATE as f32, 512);
        span.to = 5.0;
        let request = e.begin_chord_audition(Some(1), false).unwrap();
        let (first, _) =
            e.audition_chords(request, AuditionSpan { notes: span.notes.clone(), ..span }, AuditionMix::Chords, false, no_bank).unwrap();
        let mut left = [0.0; 512];
        let mut right = left;
        rt.process(&mut left, &mut right, None);
        let shared = e.shared.lock().clone();
        assert_eq!(shared.chord_preview(), (first, 512.0 / RATE as f32));
        let parts = e.chord_auditions.lock().entries[0].1.id;

        span.channel = Some(second_channel);
        let request = e.begin_chord_audition(Some(1), true).unwrap();
        let (second, _) = e.audition_chords(request, span, AuditionMix::Chords, false, no_bank).unwrap();
        rt.process(&mut left, &mut right, None);
        assert_ne!(parts, e.chord_auditions.lock().entries[0].1.id);
        assert_ne!(first, second);
        assert_eq!(shared.chord_preview(), (second, 1024.0 / RATE as f32));
    }

    #[test]
    fn harmonize_preview_loops_at_the_pattern_length_without_its_release_tail() {
        let (e, _) = fixture();
        let pattern = {
            let mut c = e.core.lock();
            let id = c.project.alloc_id();
            c.project.patterns.push(Pattern {
                id,
                name: "Melody".into(),
                color: "#ffffff".into(),
                len: 4.0,
                bar: 4.0,
                min_len: 4.0,
                notes: vec![],
                swing: 0.0,
                channel_loops: Default::default(),
                channel_rates: Default::default(),
                channel_loop_modes: Default::default(),
                cc: Vec::new(),
                feel: Default::default(),
            });
            id
        };
        let mut rt = e.create_rt(RATE as f32, 512);
        let tone: Vec<f32> = (0..RATE).flat_map(|i| [0.2 * (std::f32::consts::TAU * 220.0 * i as f32 / RATE as f32).sin(); 2]).collect();
        let bank = Arc::new(crate::keys::KeysBank::single(&Audio::from_stereo(tone, RATE, 2), true));
        let notes = [crate::harmonize::PlanNote { key: 60, step: 0.0, len: 16.0, v: 0.8 }];
        let beats = e.harmonize_preview(None, pattern, None, &notes, |_| Ok(bank)).unwrap();
        assert_eq!(beats, 4.0);
        // 4 beats at 100 BPM: the loop period is the pattern, not the pattern plus its release
        let frames = (4.0 * 60.0 / 100.0 * f64::from(RATE)).round() as usize;
        let mut left = vec![0.0; frames + 512];
        let mut right = left.clone();
        rt.process(&mut left, &mut right, None);
        assert!(left[..512].iter().any(|&x| x != 0.0), "the preview sounds");
        assert_eq!(&left[..512], &left[frames..], "each pass starts on the pattern's first sample");
    }

    #[test]
    fn preview_loops_at_the_tempo_map_duration_and_once_stops_there() {
        let (e, mut span) = fixture();
        let mut rt = e.create_rt(RATE as f32, 512);
        e.apply(&[Op::SetTempoPoints { points: vec![TempoPoint { beat: 4.25, bpm: 120.0, ramp: false }] }], false, None).unwrap();
        span.to = 4.5;
        span.notes[0].len = 2.0;
        let secs = play(&e, &span, AuditionMix::Both, false);
        assert!((secs - 0.275).abs() <= 1.0 / f64::from(RATE));
        let frames = (secs * f64::from(RATE)).round() as usize;
        let mut left = vec![0.0; frames + 512];
        let mut right = left.clone();
        rt.process(&mut left, &mut right, None);
        assert_eq!(&left[..512], &left[frames..], "each pass starts at the same sample");
        assert_eq!(e.shared.lock().chord_preview().1, 512.0 / RATE as f32);
        play(&e, &span, AuditionMix::Chords, true);
        rt.process(&mut left, &mut right, None);
        assert!(left[frames..].iter().all(|&x| x == 0.0), "the one-shot never wraps");
        let shared = e.shared.lock();
        assert_eq!(shared.preview_pos(), -1.0);
        assert_eq!(shared.chord_preview().1, -1.0);
    }
}
