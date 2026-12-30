//! One-shot previews and auditions: clips, files, sources, notes and patterns.

use super::*;
use crate::poly::{self, params::ix, Patch, SynthInst};

const PRESET_PREVIEW_SR: u32 = 48_000;
const PRESET_PREVIEW_BPM: f64 = 120.0;

/// (Start and length in milliseconds, MIDI key, velocity). The same phrase makes
/// presets in each family easy to compare, including before a project has notes.
fn preset_phrase(category: &str, mono: bool) -> &'static [(u32, u32, u8, f32)] {
    match (category, mono) {
        ("808", _) => &[(0, 410, 43, 0.83), (500, 300, 46, 0.73)],
        ("Bas", _) => &[(0, 210, 43, 0.83), (250, 140, 43, 0.68), (500, 340, 50, 0.77)],
        ("Pad" | "Pads" | "Dęte/Smyczki", false) => &[(0, 1100, 60, 0.74), (0, 1100, 63, 0.69), (0, 1100, 67, 0.71)],
        ("Pad" | "Pads" | "Dęte/Smyczki" | "FX", _) => &[(0, 1100, 60, 0.8)],
        ("Arp" | "Pluck" | "Plucks" | "Dzwonki" | "Bells", _) => {
            &[(0, 100, 60, 0.78), (125, 100, 67, 0.65), (250, 100, 72, 0.74), (375, 200, 75, 0.7)]
        }
        ("Klawisze" | "Keys" | "Lo-fi", false) => &[(0, 620, 60, 0.73), (0, 620, 63, 0.69), (0, 620, 67, 0.74)],
        _ => &[(0, 180, 60, 0.77), (250, 170, 63, 0.68), (500, 290, 67, 0.8)],
    }
}

fn render_preset_preview(chan: Id, category: &str, patch: Patch, keys: Option<&crate::keys::KeysBank>) -> Audio {
    let sr = PRESET_PREVIEW_SR;
    let notes = preset_phrase(category, patch[ix::V_MODE] != 0.0);
    let frames = |ms| ms * (sr / 1000);
    let mut synth = SynthInst::new(chan, patch, sr as f32);
    let mut end_ms = 0;
    for &(start, len, key, vel) in notes {
        synth.note(frames(start), frames(len), key, vel, crate::synth::Dest::Insert(0));
        end_ms = end_ms.max(start + len);
    }
    let n = frames(end_ms + 350) as usize;
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    synth.render_layered(&mut l, &mut r, PRESET_PREVIEW_BPM, keys);
    let pcm = l.into_iter().zip(r).flat_map(|(l, r)| [l, r]).collect();
    Audio::from_stereo(pcm, sr, 2)
}

/// Most [min,max] pairs a preview's waveform carries: enough for a status line, small on the wire.
pub const PREVIEW_WAVE_PAIRS: usize = 1024;

/// What a previewed file or source looks like, for the toolbar's status line: its length and its
/// waveform as [min,max] pairs over the whole length (at most [`PREVIEW_WAVE_PAIRS`]).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct PreviewWave {
    pub secs: f64,
    pub peaks: Vec<f32>,
}

/// The waveform of `a` in at most `PREVIEW_WAVE_PAIRS` pairs: neighbouring peak bins merged (min of
/// mins, max of maxes), so a short click keeps its 100/s detail and a long loop stays small.
pub(crate) fn preview_wave(a: &Audio) -> PreviewWave {
    let n = a.peaks.len() / 2;
    let secs = if a.sr > 0 { a.frames as f64 / a.sr as f64 } else { 0.0 };
    if n <= PREVIEW_WAVE_PAIRS {
        return PreviewWave { secs, peaks: a.peaks[..n * 2].to_vec() };
    }
    let mut peaks = Vec::with_capacity(PREVIEW_WAVE_PAIRS * 2);
    for i in 0..PREVIEW_WAVE_PAIRS {
        let (lo, hi) = (i * n / PREVIEW_WAVE_PAIRS, ((i + 1) * n / PREVIEW_WAVE_PAIRS).max(i * n / PREVIEW_WAVE_PAIRS + 1));
        let (mut mn, mut mx) = (0f32, 0f32);
        for j in lo..hi.min(n) {
            mn = mn.min(a.peaks[j * 2]);
            mx = mx.max(a.peaks[j * 2 + 1]);
        }
        peaks.push(mn);
        peaks.push(mx);
    }
    PreviewWave { secs, peaks }
}

impl Engine {
    /// Plays one clip alone on the output. `from` (seconds of the source) starts there and plays
    /// the take with its pitch edits at the source's own speed (the pitch editor's Solo), to the
    /// end of the clip's region; without it the whole clip plays as the playlist would.
    pub fn preview_clip(&self, clip_id: Id, from: Option<f64>) -> Result<(), EngineError> {
        let mut c = self.core.lock();
        let clip = c.project.any_clip(clip_id).cloned().ok_or(EngineError::Msg("no such clip".into()))?;
        let bpm = c.project.bpm;
        // a time-stretch that is not rendered yet previews the source at its own speed
        let ready = if from.is_none() && clip.needs_stretch() {
            c.sources.stretch_request(&clip, true, bpm).and_then(Result::ok).filter(|x| x.1 == clip.rendered_rate())
        } else {
            None
        };
        let (audio, (a, b)) = match ready {
            Some((a, rate)) => {
                let r = crate::sources::clip_region(&clip, bpm, rate, a.seconds());
                (a, r)
            }
            None => {
                (c.sources.clip_source_audio(&clip, false, bpm).ok_or(EngineError::Msg("audio not loaded".into()))?, clip.source_span(bpm))
            }
        };
        let sr = audio.sr as f64;
        let end = (b * sr).min(audio.frames as f64);
        let pos = from.map_or(a, |f| f.clamp(a, b)) * sr;
        if pos >= end {
            return Err(EngineError::Msg("nothing to play after that point".into()));
        }
        let pv = Preview {
            pos,
            start: a * sr,
            end,
            gain: 10f32.powf(clip.gain / 20.0),
            // a start inside the clip is not its beginning: no fade-in there
            fade_in: if from.is_some_and(|f| f > a + 1e-3) { 0.0 } else { clip.fade_in as f64 },
            fade_out: clip.fade_out as f64,
            rate: 1.0,
            audio,
            preset: false,
            invert: clip.polarity,
            flip: clip.swap_stereo,
            chord_mix: None,
        };
        send(&mut c, Cmd::Preview(Some(Box::new(pv))));
        Ok(())
    }

    /// Plays an audio clip's sample at MIDI `key`, like a sampler would (the sample editor's
    /// keyboard, FL's audio clip channel): from the start of the clip's region to its end, read
    /// faster or slower by the distance from the clip's root key plus its pitch knob. Its own
    /// speed — the clip's time-stretch does not apply. Not an edit.
    pub fn preview_clip_key(&self, clip_id: Id, key: u8, vel: f32) -> Result<(), EngineError> {
        let mut c = self.core.lock();
        let clip = c.project.any_clip(clip_id).cloned().ok_or(EngineError::Msg("no such clip".into()))?;
        if clip.kind != crate::model::ClipKind::Audio {
            return Err(EngineError::Msg("not an audio clip".into()));
        }
        let bpm = c.project.bpm;
        let audio = c.sources.clip_source_audio(&clip, false, bpm).ok_or(EngineError::Msg("audio not loaded".into()))?;
        let (a, b) = clip.source_span(bpm);
        let sr = audio.sr as f64;
        let end = (b * sr).min(audio.frames as f64);
        if a * sr >= end {
            return Err(EngineError::Msg("the clip's region is empty".into()));
        }
        let semis = key.min(127) as f64 - clip.root as f64 + clip.pitch as f64;
        let pv = Preview {
            pos: a * sr,
            start: a * sr,
            end,
            gain: 10f32.powf(clip.gain / 20.0) * vel.clamp(0.0, 1.0),
            fade_in: clip.fade_in as f64,
            fade_out: clip.fade_out as f64,
            rate: 2f64.powf(semis / 12.0),
            audio,
            preset: false,
            invert: clip.polarity,
            flip: clip.swap_stereo,
            chord_mix: None,
        };
        send(&mut c, Cmd::Preview(Some(Box::new(pv))));
        Ok(())
    }

    /// Plays a file alone on the output (the Browser's preview); returns its waveform for the toolbar.
    pub fn preview_file(&self, path: &Path) -> Result<PreviewWave, EngineError> {
        let audio = Arc::new(match path.to_str() {
            Some(s) if s.starts_with(crate::factory::SCHEME) => Audio::load_path(s, Path::new("."))?,
            _ => Audio::load(path)?,
        });
        let wave = preview_wave(&audio);
        let mut c = self.core.lock();
        let end = audio.frames as f64;
        send(
            &mut c,
            Cmd::Preview(Some(Box::new(Preview {
                audio,
                pos: 0.0,
                start: 0.0,
                end,
                gain: 0.8,
                fade_in: 0.0,
                fade_out: 0.0,
                rate: 1.0,
                preset: false,
                invert: false,
                flip: false,
                chord_mix: None,
            }))),
        );
        Ok(wave)
    }

    /// Plays an in-memory audio buffer from `from_s` seconds (e.g. A/B preview in *Clean up recording*).
    pub fn preview_audio(&self, audio: Arc<Audio>, from_s: f64, gain: f32) -> Result<(), EngineError> {
        if audio.frames == 0 || audio.sr == 0 {
            return Err(EngineError::Msg("nothing to preview".into()));
        }
        let sr = f64::from(audio.sr);
        let end = audio.frames as f64;
        let pos = (from_s.max(0.0) * sr).min((end - 1.0).max(0.0));
        let mut c = self.core.lock();
        send(
            &mut c,
            Cmd::Preview(Some(Box::new(Preview {
                audio,
                pos,
                start: 0.0,
                end,
                gain: gain.clamp(0.0, 4.0),
                fade_in: 0.005,
                fade_out: 0.005,
                rate: 1.0,
                preset: false,
                invert: false,
                flip: false,
                chord_mix: None,
            }))),
        );
        Ok(())
    }

    /// Installs a live-only, pre-measured reference monitor. It never enters project sources,
    /// undo history, recording or the independent export renderer.
    pub fn prepare_reference_monitor(
        &self,
        audio: Arc<Audio>,
        mix_gain: f32,
        ref_gain: f32,
        revision: u64,
        stream: &Arc<crate::rt::Shared>,
        epoch: u64,
    ) -> Result<(), EngineError> {
        let mut c = self.core.lock();
        if c.revision != revision || !Arc::ptr_eq(&self.shared(), stream) || stream.reference_epoch() != epoch {
            return Err(EngineError::Msg("The project or audio device changed; reload your reference.".into()));
        }
        if !c.transport.playing || c.transport.rec || c.transport.monitor || c.transport.metro || stream.session_overridden() {
            return Err(EngineError::Msg("Play the arrangement with recording, input monitoring and metronome off.".into()));
        }
        if audio.frames == 0 || audio.sr == 0 || ![mix_gain, ref_gain].iter().all(|g| (0.0..=1.0).contains(g)) {
            return Err(EngineError::Msg("No valid reference level.".into()));
        }
        let w = c.wires.as_mut().ok_or_else(|| EngineError::Msg("No active audio device.".into()))?;
        let m = crate::rt::ReferenceMonitor { audio, epoch, mix_gain, ref_gain, cursor: 0.0, side: 1.0, gain: 1.0 };
        stream.mark_reference_revision(revision);
        if w.cmds.push(Cmd::ReferenceMonitor(Box::new(m))).is_err() {
            stream.clear_reference();
            return Err(EngineError::Msg("Audio device is busy; try again.".into()));
        }
        Ok(())
    }

    /// Audition a prepared loop without inserting a clip or touching undo.
    pub fn preview_loop(&self, audio: Arc<Audio>, beats: f64, anchor: Option<f64>) -> Result<(), EngineError> {
        self.preview_loop_at_gain(audio, beats, anchor, 0.8)
    }

    pub fn preview_loop_at_gain(&self, audio: Arc<Audio>, beats: f64, anchor: Option<f64>, gain: f32) -> Result<(), EngineError> {
        if !gain.is_finite()
            || !(0.0..=4.0).contains(&gain)
            || audio.frames == 0
            || !beats.is_finite()
            || beats <= 0.0
            || anchor.is_some_and(|x| !x.is_finite())
        {
            return Err(EngineError::Msg("invalid loop preview".into()));
        }
        let end = audio.frames as f64;
        let p = Preview {
            audio,
            pos: 0.0,
            start: 0.0,
            end,
            gain,
            rate: 1.0,
            fade_in: 0.002,
            fade_out: 0.002,
            preset: false,
            invert: false,
            flip: false,
            chord_mix: None,
        };
        send(&mut self.core.lock(), Cmd::LoopPreview(Box::new(p), beats, anchor));
        Ok(())
    }

    pub fn preview_stop(&self) {
        let mut c = self.core.lock();
        send(&mut c, Cmd::Preview(None));
    }

    /// Plays a project source alone (Browser ▸ Project ▸ Audio), from its loaded audio: no
    /// file I/O, and a recorded take with no file of its own yet plays too.
    pub fn preview_source(&self, id: Id) -> Result<PreviewWave, EngineError> {
        self.preview_source_span(id, None)
    }

    /// `preview_source` over `span` (seconds of the source, clamped to it): a comp take's part
    /// of its recording, without the lead-in and tail a loop pass keeps around it.
    pub fn preview_source_span(&self, id: Id, span: Option<(f64, f64)>) -> Result<PreviewWave, EngineError> {
        let mut c = self.core.lock();
        let audio = c.sources.get(id).cloned().ok_or(EngineError::Msg("audio not loaded".into()))?;
        let frames = audio.frames as f64;
        let sr = audio.sr as f64;
        let (start, end) = match span {
            Some((a, b)) if a.is_finite() && b.is_finite() => ((a * sr).clamp(0.0, frames), (b * sr).clamp(0.0, frames)),
            Some(_) => return Err(EngineError::Msg("invalid preview range".into())),
            None => (0.0, frames),
        };
        if end <= start {
            return Err(EngineError::Msg("nothing to play in that range".into()));
        }
        let wave = preview_wave(&audio);
        send(
            &mut c,
            Cmd::Preview(Some(Box::new(Preview {
                audio,
                pos: start,
                start,
                end,
                gain: 0.8,
                // a part cut out of a recording starts and ends mid-wave: no click at either edge
                fade_in: if span.is_some() { 0.004 } else { 0.0 },
                fade_out: if span.is_some() { 0.004 } else { 0.0 },
                rate: 1.0,
                preset: false,
                invert: false,
                flip: false,
                chord_mix: None,
            }))),
        );
        Ok(wave)
    }

    /// Auditions the selected factory preset in isolation while the transport is stopped.
    /// Rendering does not hold the project lock or touch the live synth, mixer, or history.
    pub fn preview_synth_preset(&self, chan: Id, name: &str) {
        let (category, patch, keys, revision, request) = {
            let mut c = self.core.lock();
            if c.wires.is_none() || c.transport.playing || c.pat_loop.is_some() {
                return;
            }
            let Some(ch) = c.project.channel(chan) else { return };
            let (category, patch, keys) = match &ch.src {
                ChannelSrc::Synth { synth } if synth.preset.as_deref() == Some(name) => {
                    let Some(p) = poly::presets::by_name(name) else { return };
                    (p.category, p.patch, None)
                }
                ChannelSrc::Hybrid { hybrid } if hybrid.synth.preset.as_deref() == Some(name) => {
                    let Some(p) = poly::hybrid::by_name(name) else { return };
                    (p.category, p.patch, c.keys.get(p.instrument).cloned())
                }
                _ => return,
            };
            c.preview_generation += 1;
            (category, patch, keys, c.revision, c.preview_generation)
        };
        let audio = render_preset_preview(chan, category, patch, keys.as_deref());
        let peak = audio.peaks.iter().fold(0.0f32, |p, x| p.max(x.abs()));
        let mut c = self.core.lock();
        if c.revision != revision || c.preview_generation != request || c.transport.playing || c.pat_loop.is_some() {
            return;
        }
        let end = audio.frames as f64;
        let preview = Preview {
            audio: Arc::new(audio),
            pos: 0.0,
            start: 0.0,
            end,
            gain: 0.65 / peak.max(1.0),
            fade_in: 0.003,
            fade_out: 0.035,
            rate: 1.0,
            preset: true,
            invert: false,
            flip: false,
            chord_mix: None,
        };
        send(&mut c, Cmd::Preview(Some(Box::new(preview))));
    }

    /// Panic: cut everything still ringing after a stop (see [`Cmd::Silence`]). Not an edit.
    pub fn silence(&self) {
        let mut c = self.core.lock();
        send(&mut c, Cmd::Silence);
    }

    /// Plays one note of a channel right away (step clicks, the piano-roll keyboard, Ctrl+click
    /// on a channel). `pattern`: the pattern being edited, so a channel that follows its clip's
    /// track is heard through that track. Not an edit.
    pub fn note_audition(&self, chan: Id, key: Option<u8>, vel: f32, pattern: Option<Id>) -> Result<(), EngineError> {
        let mut c = self.core.lock();
        let ch = c.project.channel(chan).ok_or(EngineError::Msg(format!("no channel {chan}")))?;
        let key = key.unwrap_or(ch.root).min(127);
        // a one-shot rings out by itself; held sounds get a short note
        let len = 0.35;
        send(&mut c, Cmd::Audition { chan, key, vel: vel.clamp(0.0, 1.0), len, pattern });
        Ok(())
    }

    /// Loops one pattern on its own (`None` stops), from `from` beats into it and within
    /// `range` (beats; `None` = the whole pattern; kept inside the pattern). Starting it stops
    /// the song; starting the song stops it (they are exclusive, like FL Studio's PAT / SONG).
    /// Starting the pattern that plays again jumps to `from`. Not an edit.
    pub fn pattern_play(&self, pattern: Option<Id>, from: f64, range: Option<(f64, f64)>) -> Result<(), EngineError> {
        let mut c = self.core.lock();
        if let Some(id) = pattern {
            if !c.project.patterns.iter().any(|p| p.id == id) {
                return Err(EngineError::Msg(format!("no pattern {id}")));
            }
            let song_notes = {
                let t = self.midi_take.lock();
                t.rec.is_some() && t.pat.is_none()
            };
            if c.take.is_some() || song_notes {
                return Err(EngineError::Msg("recording: stop it first".into()));
            }
        }
        if !from.is_finite() || range.is_some_and(|(a, b)| !a.is_finite() || !b.is_finite()) {
            return Err(EngineError::Msg("pattern position: not a number".into()));
        }
        // a jump inside the loop that plays (a click on the ruler) carries on at once: only a
        // loop starting from silence counts in
        if pattern.is_some() {
            self.midi_capture_clear();
        }
        let jump = pattern.is_some() && c.pat_loop.map(|p| p.0) == pattern;
        // notes recorded over the loop so far join their pattern before it stops or restarts
        let recorded = self.finish_pat_take(&mut c);
        c.pat_gen += 1; // the recorder armed below accepts notes only once this loop is live
        let gen = c.pat_gen;
        c.pat_loop = pattern.map(|id| (id, range));
        let take = self.begin_pat_take(&mut c);
        // a pattern recording counts in like the song's: one bar of the pattern's own meter
        let count_in = match (take, pattern) {
            (Some(_), Some(id)) if c.transport.count_in && !jump => {
                c.project.patterns.iter().find(|p| p.id == id).map_or(0.0, |p| p.bar_beats())
            }
            _ => 0.0,
        };
        let grow = take.unwrap_or(false);
        send(&mut c, Cmd::PatPlay { id: pattern, from: from.max(0.0), range, gen, count_in, grow });
        if pattern.is_some() && c.transport.playing {
            c.transport.playing = false;
            self.changed(c);
        } else if recorded {
            self.changed(c);
        }
        Ok(())
    }

    /// Changes the range the pattern loop plays (`None` = the whole pattern) without
    /// restarting it: the position stays, or goes to the range's start when outside it.
    /// Does nothing while no pattern loops. Not an edit.
    pub fn pattern_loop(&self, range: Option<(f64, f64)>) -> Result<(), EngineError> {
        if range.is_some_and(|(a, b)| !a.is_finite() || !b.is_finite()) {
            return Err(EngineError::Msg("pattern loop: not a number".into()));
        }
        let mut c = self.core.lock();
        // notes recorded over the old range are folded into it before the range changes
        let recorded = self.finish_pat_take(&mut c);
        c.pat_gen += 1;
        let gen = c.pat_gen;
        if let Some(p) = c.pat_loop.as_mut() {
            p.1 = range;
        }
        let grow = self.begin_pat_take(&mut c).unwrap_or(false);
        send(&mut c, Cmd::PatRange(range, gen, grow));
        if recorded {
            self.changed(c);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio_of_secs(secs: f64, sr: u32) -> Audio {
        let frames = (secs * sr as f64) as usize;
        // a decaying 1 kHz tone: loud at the start, quiet at the end
        let mut data = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let t = i as f64 / sr as f64;
            let v = ((t * 1000.0 * std::f64::consts::TAU).sin() * (-t * 2.0).exp()) as f32;
            data.push(v);
            data.push(v);
        }
        Audio::from_stereo(data, sr, 2)
    }

    #[test]
    fn a_short_file_keeps_every_peak() {
        let a = audio_of_secs(1.5, 44_100);
        let w = preview_wave(&a);
        assert!((w.secs - 1.5).abs() < 1e-3);
        assert_eq!(w.peaks, a.peaks, "under the bound the 100/s peaks go as they are");
    }

    #[test]
    fn a_long_file_is_merged_down_keeping_the_loudest() {
        let a = audio_of_secs(30.0, 8_000);
        let w = preview_wave(&a);
        assert_eq!(w.peaks.len(), PREVIEW_WAVE_PAIRS * 2);
        let max_src = a.peaks.chunks(2).map(|p| p[1]).fold(0f32, f32::max);
        let max_w = w.peaks.chunks(2).map(|p| p[1]).fold(0f32, f32::max);
        assert!((max_src - max_w).abs() < 1e-6, "merging keeps the loudest peak ({max_src} vs {max_w})");
        assert!(w.peaks[1] > w.peaks[w.peaks.len() - 1], "the decay still reads left to right");
    }
}
