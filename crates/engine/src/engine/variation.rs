//! AI variations of a range of a clip (audio, comp or pattern): the clip is rendered alone
//! around the range, ACE-Step repaints the range, and the chosen take replaces that range
//! of the clip with a plain audio clip on the same track. Comps are not involved.
use super::render::{clip_sources, crop_clip, keep_keys};
use super::*;
use crate::engine::tempo::TempoMap;

/// Seconds of the clip rendered on each side of the range, so the model hears what it continues.
const CONTEXT_S: f64 = 6.0;
/// A short fade at each seam of the replacement, against a click where the new audio meets the old.
const SEAM_FADE_S: f32 = 0.003;

/// The clip's audio around the range, rendered once when the variation window first generates.
/// Holds the clip and tempo it was made for: a replace refuses if either changed since.
pub struct VariationInput {
    clip: Clip,
    /// What the clip plays, as it was rendered: a replace refuses if any of it changed since
    /// (notes, comp regions, a relinked file), not only the clip itself.
    content: Content,
    tempo: TempoMap,
    project_epoch: u64,
    pub from: f64,
    pub to: f64,
    /// The insert the replacement clip plays into (`None`: the track's, like the original).
    insert: Option<Id>,
    /// Interleaved stereo at 48 kHz from the context's start.
    context: Vec<f32>,
    /// The range in seconds of `context`.
    pub mask: [f64; 2],
    pub duration: f64,
    pub name: String,
    /// What the part is, from its track, clip or channel names (see [`instrument_of`]).
    instrument: Option<&'static str>,
}

struct Content {
    pattern: Option<Pattern>,
    channels: Vec<Channel>,
    comp: Option<Comp>,
    audio: Vec<(Id, Arc<Audio>)>,
}

impl Content {
    fn of(c: &Core, clip: &Clip) -> Self {
        let p = &c.project;
        let pattern = (clip.kind == ClipKind::Pat).then(|| p.patterns.iter().find(|x| x.id == clip.source).cloned()).flatten();
        let channels = pattern
            .as_ref()
            .map(|pat| p.channels.iter().filter(|ch| pat.notes.iter().any(|n| n.ch == ch.id)).cloned().collect())
            .unwrap_or_default();
        let comp = (clip.kind == ClipKind::Comp).then(|| p.comp(clip.source).cloned()).flatten();
        let mut audio: Vec<(Id, Arc<Audio>)> = match &comp {
            Some(cp) => comp_audio(&c.sources, std::slice::from_ref(cp)).into_iter().collect(),
            None if clip.kind == ClipKind::Audio => c.sources.get(clip.source).map(|a| (clip.source, a.clone())).into_iter().collect(),
            None => vec![],
        };
        audio.sort_by_key(|x| x.0);
        Content { pattern, channels, comp, audio }
    }

    /// The same music: equal notes, channels and comp, and the very same loaded audio (a
    /// relink or reload loads a new one).
    fn same(&self, o: &Content) -> bool {
        self.pattern == o.pattern
            && self.channels == o.channels
            && self.comp == o.comp
            && self.audio.len() == o.audio.len()
            && self.audio.iter().zip(&o.audio).all(|(a, b)| a.0 == b.0 && Arc::ptr_eq(&a.1, &b.1))
    }
}

/// Name words that tell what a part is, and how the prompt calls it. ACE-Step drops a part it
/// cannot place (a bass line under a generic prompt came back nearly silent from the Turbo
/// models twice in three tries), so the prompt names the instrument when the project does.
const INSTRUMENTS: &[(&[&str], &str)] = &[
    (&["bass", "808", "sub"], "bass line"),
    (&["drum", "kick", "snare", "hat", "hihat", "clap", "perc", "tom", "cymbal", "ride", "crash", "rim", "shaker", "break"], "drum beat"),
    (&["piano", "keys", "rhodes", "organ", "wurli"], "keys part"),
    (&["guitar", "gtr"], "guitar part"),
    (&["string", "violin", "cello"], "string part"),
    (&["pad"], "synth pad"),
    (&["lead", "pluck", "arp", "synth"], "synth part"),
];

/// The instrument the first matching name points at; names are matched word by word, so
/// "Hats 2" is a drum and "Subtle" is not a sub bass.
fn instrument_of<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<&'static str> {
    names.into_iter().find_map(|n| {
        let lower = n.to_lowercase();
        lower.split(|c: char| !c.is_alphanumeric()).find_map(|w| {
            INSTRUMENTS.iter().find(|(words, _)| words.iter().any(|k| w == *k || w.strip_suffix('s') == Some(k))).map(|(_, p)| *p)
        })
    })
}

impl VariationInput {
    /// Writes the context scaled so its peak sits at −1 dBFS (the model hears a quiet part at a
    /// normal level) and returns that gain, which [`Self::match_level`] takes back off.
    pub fn write_context(&self, path: &Path) -> Result<f32, EngineError> {
        let peak = self.context.iter().fold(0f32, |m, v| m.max(v.abs())).max(1e-6);
        // at most +40 dB, so a near-silent part is not turned into its noise floor
        let gain = (0.89 / peak).min(100.0);
        let scaled: Vec<f32> = self.context.iter().map(|v| v * gain).collect();
        write_wav(path, &scaled, 48000)?;
        Ok(gain)
    }

    /// A take back at the original's level: the context gain is taken off, then the take's
    /// loudness (RMS) is matched to the range it replaces, within ±12 dB (the model does not
    /// keep the level it was given), and at most to a −0.5 dBFS peak.
    /// Refuses a take more than 24 dB quieter than the part it replaces (the model dropped the
    /// part), or one that goes silent for a fifth of the time the original plays (see [`dropped_out`]).
    pub fn match_level(&self, take: &mut [f32], context_gain: f32) -> Result<(), EngineError> {
        let rms = |x: &[f32]| (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt();
        for v in take.iter_mut() {
            *v /= context_gain;
        }
        let (want, got) = (rms(&self.original()), rms(take));
        if want > 1e-5 && got < want / 16.0 {
            return Err(EngineError::Msg("ACE-Step returned a nearly silent take. Try again.".into()));
        }
        let mut gain = if want > 1e-7 && got > 1e-9 { (want / got).clamp(0.25, 4.0) as f32 } else { 1.0 };
        let peak = take.iter().fold(0f32, |m, v| m.max(v.abs())) * gain;
        if peak > 0.944 {
            gain *= 0.944 / peak;
        }
        for v in take.iter_mut() {
            *v *= gain;
        }
        if dropped_out(&self.original(), take) {
            return Err(EngineError::Msg("ACE-Step dropped part of the phrase. Try again.".into()));
        }
        Ok(())
    }

    /// The range as the clip plays it now (what Replace swaps out), for A/B listening.
    pub fn original(&self) -> Vec<f32> {
        let b = ((self.mask[1] * 48000.0).round() as usize * 2).min(self.context.len());
        let a = ((self.mask[0] * 48000.0).round() as usize * 2).min(b);
        self.context[a..b].to_vec()
    }

    /// The prompt for an empty direction: a variation of the part, named when known. A part with
    /// no telling name whose energy sits low (spectral centroid under 350 Hz) is called a bass line.
    pub fn default_caption(&self) -> String {
        let part = self.instrument.unwrap_or_else(|| {
            let x = self.original();
            let mono: Vec<f32> = x.chunks(2).map(|f| f.iter().sum::<f32>() * 0.5).collect();
            if centroid_hz(&mono, 48000.0) < 350.0 {
                "bass line"
            } else {
                "phrase"
            }
        });
        format!("A variation of this instrumental {part}, retaining its instrument, tone and groove.")
    }

    pub fn clip_id(&self) -> Id {
        self.clip.id
    }
}

/// Whether `take` stops while `original` plays: in 50 ms windows where the original is within
/// 12 dB of its overall level, the take is more than 30 dB under it for a fifth of them. On
/// the takes measured, a clean take had no such window and every take heard to cut out had
/// 0.9 s or more of them.
fn dropped_out(original: &[f32], take: &[f32]) -> bool {
    const W: usize = 4800; // 50 ms of stereo at 48 kHz
    let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt();
    let overall = rms(original);
    let (mut playing, mut silent) = (0usize, 0usize);
    for (o, t) in original.chunks(W).zip(take.chunks(W)).filter(|(o, _)| o.len() == W) {
        let level = rms(o);
        if level > overall / 4.0 {
            playing += 1;
            if rms(t) < level / 32.0 {
                silent += 1;
            }
        }
    }
    playing > 0 && silent * 5 >= playing && silent > 1
}

/// Copies the clip gain and pan automations of clip `from` to clip `to`, with the automation
/// clips that play them, so the copy moves exactly as the original does.
fn copy_clip_automation(p: &mut Project, from: Id, to: Id) {
    let autos: Vec<Automation> = p
        .automations
        .iter()
        .filter(|a| matches!(a.target, AutoTarget::ClipGain { id } | AutoTarget::ClipPan { id } if id == from))
        .cloned()
        .collect();
    for mut a in autos {
        let old = a.id;
        a.id = p.alloc_id();
        a.target = match a.target {
            AutoTarget::ClipGain { .. } => AutoTarget::ClipGain { id: to },
            _ => AutoTarget::ClipPan { id: to },
        };
        let players: Vec<Clip> = p.clips.iter().filter(|x| x.kind == ClipKind::Auto && x.source == old).cloned().collect();
        for mut x in players {
            x.id = p.alloc_id();
            x.source = a.id;
            // a copy is a new clip, not a member of the original's clip group
            x.group = None;
            p.clips.push(x);
        }
        p.automations.push(a);
    }
}

/// Spectral centroid of `x` (zero-crossing rate is not enough: a bass with a bright attack
/// crosses often), from the mean magnitude of 4096-sample Hann frames.
fn centroid_hz(x: &[f32], sr: f32) -> f32 {
    const N: usize = 4096;
    let fft = realfft::RealFftPlanner::<f32>::new().plan_fft_forward(N);
    let (mut buf, mut spec) = (fft.make_input_vec(), fft.make_output_vec());
    let mut mag = vec![0f32; spec.len()];
    for frame in x.as_chunks::<N>().0.iter().step_by(2) {
        for (i, (b, v)) in buf.iter_mut().zip(frame).enumerate() {
            *b = v * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos());
        }
        if fft.process(&mut buf, &mut spec).is_err() {
            return f32::INFINITY;
        }
        for (m, b) in mag.iter_mut().zip(&spec) {
            *m += b.norm();
        }
    }
    let total: f32 = mag.iter().sum();
    if total <= 0.0 {
        return f32::INFINITY;
    }
    mag.iter().enumerate().map(|(i, m)| i as f32 * sr / N as f32 * m).sum::<f32>() / total
}

impl Engine {
    /// Renders clip `id` alone over `from..to` beats plus up to [`CONTEXT_S`] on each side (inside
    /// the clip). When everything the clip plays goes into one mixer insert, the render is taken
    /// before that insert (its effects, fader and sends are not in it) and the replacement plays
    /// into the same insert again; a pattern spread over several inserts renders through them and
    /// its replacement plays straight into the master. Slow: call off the UI thread.
    pub fn variation_input(
        &self,
        id: Id,
        from: f64,
        to: f64,
        if_revision: Option<u64>,
        cancel: &AtomicBool,
    ) -> Result<VariationInput, EngineError> {
        let err = |s: &str| EngineError::Msg(s.into());
        let (clip, content, tempo, epoch, dests, own, name, instrument) = {
            let c = self.core.lock();
            if let Some(r) = if_revision {
                if r != c.revision {
                    return Err(err(&format!("{ERR_REVISION_CONFLICT} project is at revision {}, not {r}", c.revision)));
                }
            }
            let clip = c.project.clips.iter().find(|x| x.id == id).cloned().ok_or(err("Clip no longer exists."))?;
            if clip.kind == ClipKind::Auto {
                return Err(err("Select an audio, comp or pattern clip."));
            }
            if !from.is_finite() || !to.is_finite() || from < clip.start - 1e-8 || to > clip.start + clip.len + 1e-8 || from >= to {
                return Err(err("Select a range inside the clip."));
            }
            let dests = clip_sources(&c.project, &clip);
            let own = c.project.clip_insert(&clip);
            let name = clip_name(&c.project, &clip);
            let p = &c.project;
            let track = p.tracks.get(clip.track as usize).map(|t| t.name.as_str());
            // a pattern is named by its channels too ("Kick", "Hat" make a drum beat)
            let channels: Vec<&str> = match clip.kind {
                ClipKind::Pat => p
                    .patterns
                    .iter()
                    .find(|x| x.id == clip.source)
                    .map(|pat| p.channels.iter().filter(|ch| pat.notes.iter().any(|n| n.ch == ch.id)).map(|ch| ch.name.as_str()).collect())
                    .unwrap_or_default(),
                _ => vec![],
            };
            let instrument = instrument_of(track.into_iter().chain([name.as_str()]).chain(channels));
            let content = Content::of(&c, &clip);
            (clip, content, c.project.tempo_map(), c.replaced_at, dests, own, name, instrument)
        };
        let (from, to) = (from.max(clip.start), to.min(clip.start + clip.len));
        let (a, b) = (tempo.seconds_at(from), tempo.seconds_at(to));
        if !(0.1..=60.0).contains(&(b - a)) {
            return Err(err("Select between 0.1 and 60 seconds inside the clip."));
        }
        let start_s = (a - CONTEXT_S).max(tempo.seconds_at(clip.start));
        let end_s = (b + CONTEXT_S).min(tempo.seconds_at(clip.start + clip.len));
        let (cfrom, cto) = (tempo.beat_at(start_s).max(clip.start), tempo.beat_at(end_s).min(clip.start + clip.len));
        // one destination: render before it, and the replacement goes back into it
        let dry = dests.len() <= 1;
        let insert = match dests.first() {
            Some(&d) if dry && d != own => Some(d),
            _ if dry => clip.insert,
            _ => Some(0),
        };
        let only: HashSet<Id> = [clip.id].into();
        let scope = |mut p: Project| {
            if dry {
                p.clips.retain(|x| x.id == clip.id || x.kind == ClipKind::Auto);
            } else {
                keep_keys(&mut p, &only);
            }
            for x in p.clips.iter_mut().filter(|x| x.id == clip.id) {
                x.muted = false;
                crop_clip(x, cfrom, cto);
            }
            // the replacement plays on the same track (and, dry, into the same insert): what
            // comes after the clip there is left out of the render, automation included, so
            // playback applies it once
            for t in p.tracks.iter_mut() {
                t.solo = false;
                t.muted = false;
                t.vol = crate::model::VOL_UNITY;
            }
            let downstream: HashSet<Id> = p.inserts.iter().filter(|m| dry || m.id == 0).map(|m| m.id).collect();
            let fx_downstream: HashSet<Id> =
                p.inserts.iter().filter(|m| downstream.contains(&m.id)).flat_map(|m| m.all_fx().map(|f| f.id)).collect();
            p.automations.retain(|a| match &a.target {
                AutoTarget::TrackVol { .. } => false,
                AutoTarget::InsertVol { id }
                | AutoTarget::InsertPan { id }
                | AutoTarget::InsertEq { id, .. }
                | AutoTarget::InsertWidth { id } => !downstream.contains(id),
                AutoTarget::Fx { fx_id, .. } | AutoTarget::Mix { fx_id } | AutoTarget::Plugin { fx_id, .. } => {
                    !fx_downstream.contains(fx_id)
                }
                AutoTarget::Macro { owner, .. } => !fx_downstream.contains(owner),
                _ => true,
            });
            for ch in p.channels.iter_mut() {
                ch.solo = false;
            }
            for m in p.inserts.iter_mut() {
                m.solo = false;
                if dry || m.id == 0 {
                    m.fx.clear();
                    m.vol = crate::model::VOL_UNITY;
                    m.pan = 0.0;
                    m.width = 1.0;
                    m.muted = false;
                    m.eq.on = false;
                }
                if dry && m.id != 0 {
                    m.sends.clear();
                    m.master = true;
                }
            }
            p
        };
        let mut context = self.render_scoped(&scope, cfrom, cto, RenderTail::Seconds(0.0), 48000, cancel, &mut |_| {}, None)?.0;
        let frames = ((end_s - start_s) * 48000.0).round() as usize;
        context.resize(frames * 2, 0.0);
        if context.iter().all(|v| v.abs() < 1e-6) {
            return Err(err("This part of the clip is silent: there is nothing to vary."));
        }
        Ok(VariationInput {
            clip,
            content,
            tempo,
            project_epoch: epoch,
            from,
            to,
            insert,
            context,
            mask: [a - start_s, b - start_s],
            duration: end_s - start_s,
            name,
            instrument,
        })
    }

    /// Replaces `input`'s range of its clip with the audio in `file` (the range's exact length at
    /// 48 kHz): the clip is cut at the range's edges, the part inside goes and a new audio clip
    /// plays the file there, on the same track and into the same insert. One undo step.
    pub fn replace_with_variation(&self, input: &VariationInput, file: &Path) -> Result<Id, EngineError> {
        let err = |s: &str| EngineError::Msg(s.into());
        let audio = Audio::load(file).map_err(EngineError::Msg)?;
        let want = ((input.mask[1] - input.mask[0]) * 48000.0).round() as usize;
        if audio.sr != 48000 || audio.frames.abs_diff(want) > 1 {
            return Err(err("Variation length does not match the selection."));
        }
        // let an unrelated fader drag finish its undo gesture first, so the undo steps stay in order
        let started = std::time::Instant::now();
        let mut c = loop {
            let c = self.core.lock();
            if c.gesture.is_none() || c.replaced_at != input.project_epoch {
                break c;
            }
            drop(c);
            if started.elapsed() > Duration::from_secs(60) {
                return Err(err("Finish the current edit and try again."));
            }
            thread::sleep(Duration::from_millis(40));
        };
        if c.replaced_at != input.project_epoch
            || c.project.tempo_map() != input.tempo
            || c.project.clips.iter().find(|x| x.id == input.clip.id) != Some(&input.clip)
            || !Content::of(&c, &input.clip).same(&input.content)
        {
            return Err(err(crate::errors::VARY_CLIP_CHANGED));
        }
        let name = format!("{} variation", input.name);
        let path = fresh_path(&audio_dir(&c), &sanitize(&name));
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| EngineError::Msg(e.to_string()))?;
        }
        std::fs::copy(file, &path).map_err(|e| EngineError::Msg(e.to_string()))?;
        let before = c.project.clone();
        let color = clip_color(&c.project, &input.clip);
        let source = c.project.alloc_id();
        c.project.sources.push(Source {
            id: source,
            name,
            color,
            path: path.display().to_string(),
            dur: audio.seconds(),
            sr: audio.sr,
            ch: audio.channels,
            peak_db: crate::dsp::gain_to_db(audio.peak()),
        });
        c.sources.insert(source, Arc::new(audio));
        let (from, to) = (input.from, input.to);
        let orig = &input.clip;
        let (start, end) = (orig.start, orig.start + orig.len);
        let mut parts = vec![];
        if start < from - 1e-6 {
            let mut x = orig.clone();
            crop_clip(&mut x, start, from);
            x.fade_out = SEAM_FADE_S;
            parts.push(x);
        }
        if end > to + 1e-6 {
            let mut x = orig.clone();
            crop_clip(&mut x, to, end);
            x.fade_in = SEAM_FADE_S;
            parts.push(x);
        }
        // the first part left keeps the original's id and its clip gain/pan automation; the
        // part after the range gets a copy of that automation, and of the clips that play it
        c.project.clips.retain(|x| x.id != orig.id);
        for (i, mut x) in parts.into_iter().enumerate() {
            if i > 0 {
                x.id = c.project.alloc_id();
                copy_clip_automation(&mut c.project, orig.id, x.id);
            }
            c.project.clips.push(x);
        }
        let id = c.project.alloc_id();
        c.project.clips.push(Clip {
            id,
            track: orig.track,
            start: from,
            len: to - from,
            offset: 0.0,
            kind: ClipKind::Audio,
            source,
            muted: orig.muted,
            gain: 0.0,
            fade_in: if from > start + 1e-6 { SEAM_FADE_S } else { 0.0 },
            fade_out: if to < end - 1e-6 { SEAM_FADE_S } else { 0.0 },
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
            insert: input.insert,
            root: crate::model::CLIP_ROOT,
            warp: Vec::new(),
            polarity: false,
            swap_stereo: false,
            group: None,
        });
        push_undo(&mut c, before, Some("Replace with variation".into()));
        c.revision += 1;
        self.sync(&mut c, Dirty { timeline: true, ..Default::default() });
        self.changed(c);
        Ok(id)
    }
}
