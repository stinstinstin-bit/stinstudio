//! Pitch, melody and music analysis, auto-vocal planning and Rider baking:
//! everything that reads loaded audio and answers questions about it.

use super::*;

/// How far below the best heard key (Pearson score) a file name's key, or its relative, may score
/// and still be trusted. Measured on 2,187 key-named pack loops (`examples/keybench.rs`): 83% of
/// the names pass, every library loop among them, while 88% of names two semitones off (a
/// transposed render that kept its source's name) are turned down.
const NAMED_KEY_TRUST: f32 = 0.15;

impl Engine {
    /// Pitch curve and notes of an audio clip's source (for the note editor).
    pub fn pitch_analysis(&self, clip_id: Id) -> Result<Arc<crate::pitch::PitchAnalysis>, EngineError> {
        let clip = self.audio_clip(clip_id)?;
        self.source_analysis(clip.source, clip.norm, clip.rev).ok_or(EngineError::Msg("audio not loaded".into()))
    }

    fn audio_clip(&self, clip_id: Id) -> Result<Clip, EngineError> {
        let c = self.core.lock();
        let clip = c.project.clips.iter().find(|x| x.id == clip_id).cloned().ok_or(EngineError::Msg("no such clip".into()))?;
        if clip.kind != ClipKind::Audio {
            return Err(EngineError::Msg("only audio clips have pitch".into()));
        }
        Ok(clip)
    }

    /// Analysis of a source variant; slow detectors run without holding the project lock.
    fn source_analysis(&self, id: Id, norm: bool, rev: bool) -> Option<Arc<crate::pitch::PitchAnalysis>> {
        let (audio, est, notes) = {
            let mut c = self.core.lock();
            if let Some(a) = c.sources.cached_analysis(id, norm, rev) {
                return Some(a);
            }
            (c.sources.variant(id, norm, rev)?, c.sources.estimator(), c.sources.note_model())
        };
        let a = Arc::new(crate::pitch::analyze_full(&crate::sources::mono_of(&audio), audio.sr as f32, est.as_deref(), notes.as_deref()));
        let mut c = self.core.lock();
        c.sources.put_analysis(id, norm, rev, a.clone(), notes.as_ref());
        Some(c.sources.cached_analysis(id, norm, rev).unwrap_or(a))
    }

    fn source_content(&self, id: Id, norm: bool, rev: bool) -> Option<Arc<crate::content::ContentFeatures>> {
        let audio = {
            let mut c = self.core.lock();
            if let Some(x) = c.sources.cached_content(id, norm, rev) {
                return Some(x);
            }
            c.sources.variant(id, norm, rev)?
        };
        let x = Arc::new(crate::content::mfcc(&crate::sources::mono_of(&audio), audio.sr as f32));
        self.core.lock().sources.put_content(id, norm, rev, x.clone());
        Some(x)
    }

    /// Tune to Reference target of an audio clip with `params` (the clip's own when `None`).
    /// The slow parts (analysis, features, alignment) run without the project lock and are
    /// cached, so committing the same reference afterwards only renders.
    pub fn pitch_target(&self, clip_id: Id, params: Option<RefTune>) -> Result<Arc<crate::reference::PitchTarget>, EngineError> {
        let clip = self.audio_clip(clip_id)?;
        let p = params
            .or_else(|| clip.tune.as_ref().and_then(|t| t.reference.clone()))
            .ok_or(EngineError::Msg("the clip has no reference".into()))?;
        if let Some(m) = &p.melody {
            let region = clip.source_span(self.core.lock().project.bpm);
            let take = self.source_analysis(clip.source, clip.norm, clip.rev).ok_or(EngineError::Msg("audio not loaded".into()))?;
            let spans = crate::sources::note_spans(&clip, &take);
            let al = crate::melody::alignment(&take, region, &spans, &m.notes);
            return Ok(Arc::new(crate::reference::target(&take, &spans, &al, &p)));
        }
        let key = {
            let mut c = self.core.lock();
            if !c.project.sources.iter().any(|s| s.id == p.source) {
                return Err(EngineError::Msg("the reference source is not in the project".into()));
            }
            let bpm = c.project.bpm;
            c.sources.align_key(&clip, bpm, p.source).ok_or(EngineError::Msg("audio not loaded".into()))?
        };
        let take = self.source_analysis(clip.source, clip.norm, clip.rev).ok_or(EngineError::Msg("audio not loaded".into()))?;
        let cached = self.core.lock().sources.cached_alignment(&key);
        let al = match cached {
            Some(a) => a,
            None => {
                let reference =
                    self.source_analysis(p.source, false, false).ok_or(EngineError::Msg("reference audio not loaded".into()))?;
                let tc = self.source_content(clip.source, clip.norm, clip.rev).ok_or(EngineError::Msg("audio not loaded".into()))?;
                let rc = self.source_content(p.source, false, false).ok_or(EngineError::Msg("reference audio not loaded".into()))?;
                let r = crate::pitch::ANALYSIS_RATE as f64;
                let al = Arc::new(crate::reference::align(
                    &crate::reference::Performance { pitch: &take, content: &tc },
                    (key.2 as f64 / r, key.3 as f64 / r),
                    &crate::reference::Performance { pitch: &reference, content: &rc },
                ));
                self.core.lock().sources.put_alignment(key, al.clone());
                al
            }
        };
        Ok(Arc::new(crate::sources::target_for(&clip, &take, &al, &p)))
    }

    /// Everything the pitch editor shows for an audio clip, read without holding the project
    /// lock during analysis: the clip, its analysis, the Tune to Reference target (if any), the
    /// notes it is edited by (its own, else the analysis' segmentation: `own` says which) and the
    /// pitch every analysis frame will sound at.
    pub fn pitch_view(&self, clip_id: Id) -> Result<PitchView, EngineError> {
        let clip = self.audio_clip(clip_id)?;
        let analysis = self.source_analysis(clip.source, clip.norm, clip.rev).ok_or(EngineError::Msg("audio not loaded".into()))?;
        let target = match clip.tune.as_ref().and_then(|t| t.reference.as_ref()) {
            Some(_) => Some(self.pitch_target(clip_id, None)?),
            None => None,
        };
        let (notes, own) = crate::pitch_api::clip_notes(clip.tune.as_ref(), &analysis);
        let tune = clip.tune.clone().unwrap_or_default();
        let out = crate::tune_render::edited_curve(&analysis, &tune, target.as_deref());
        let (bpm, sr, seconds) = {
            let mut c = self.core.lock();
            let bpm = c.project.bpm;
            let a = c.sources.variant(clip.source, clip.norm, clip.rev).ok_or(EngineError::Msg("audio not loaded".into()))?;
            (bpm, a.sr, a.seconds())
        };
        Ok(PitchView { clip, analysis, target, notes, own, out, bpm, sr, seconds })
    }

    /// Compares an audio clip's singing with another source's (`crate::pitch_api::compare`).
    /// Read-only; seconds per minute of audio (two alignments at most).
    pub fn pitch_compare(&self, clip_id: Id, reference: Id) -> Result<crate::pitch_api::Comparison, EngineError> {
        let view = self.pitch_view(clip_id)?;
        if !self.core.lock().project.sources.iter().any(|s| s.id == reference) {
            return Err(EngineError::Msg(format!("no source {reference}")));
        }
        let tc = self.source_content(view.clip.source, view.clip.norm, view.clip.rev).ok_or(EngineError::Msg("audio not loaded".into()))?;
        let ra = self.source_analysis(reference, false, false).ok_or(EngineError::Msg("reference audio not loaded".into()))?;
        let rc = self.source_content(reference, false, false).ok_or(EngineError::Msg("reference audio not loaded".into()))?;
        let spans: Vec<(f64, f64)> = view.notes.iter().map(|n| (n.start, n.end)).collect();
        Ok(crate::pitch_api::compare(&view.analysis, &tc, view.region(), &spans, &ra, &rc))
    }

    /// What an audio clip plays before time-stretching — with its pitch edits rendered (now, not
    /// in the background) when `edits`, else its plain source — and the part of it the clip
    /// shows (source seconds).
    pub fn clip_tuned_audio(&self, clip_id: Id, edits: bool) -> Result<(Arc<crate::sources::Audio>, (f64, f64)), EngineError> {
        let mut clip = self.audio_clip(clip_id)?;
        if !edits {
            clip.tune = None;
        }
        let mut c = self.core.lock();
        let bpm = c.project.bpm;
        let a = c.sources.clip_source_audio(&clip, false, bpm).ok_or(EngineError::Msg("audio not loaded".into()))?;
        let seconds = a.seconds();
        Ok((a, clip.warped_source_span(bpm, seconds)))
    }

    /// The notes `channel` plays over an audio clip, as a melody reference (`span`: seconds of
    /// the source, only notes overlapping it), and how well they fit what is sung (0..1).
    pub fn melody_reference(&self, clip_id: Id, channel: Id, span: Option<[f64; 2]>) -> Result<(crate::model::Melody, f32), EngineError> {
        let clip = self.audio_clip(clip_id)?;
        let (notes, region) = {
            let c = self.core.lock();
            if c.project.channels.iter().all(|ch| ch.id != channel) {
                return Err(EngineError::Msg("no such channel".into()));
            }
            (crate::melody::collect(&c.project, &clip, channel, span), clip.source_span(c.project.bpm))
        };
        let take = self.source_analysis(clip.source, clip.norm, clip.rev).ok_or(EngineError::Msg("audio not loaded".into()))?;
        let fit = crate::melody::fit(&take, region, &notes);
        Ok((crate::model::Melody { channel, span, notes }, fit))
    }

    /// Channels whose notes play over an audio clip: `(channel, notes, fit 0..1)`, best fit first.
    pub fn melody_channels(&self, clip_id: Id) -> Result<Vec<(Id, usize, f32)>, EngineError> {
        let clip = self.audio_clip(clip_id)?;
        let (sets, region) = {
            let c = self.core.lock();
            let sets: Vec<(Id, Vec<MelodyNote>)> = crate::melody::channels_over(&c.project, &clip)
                .into_iter()
                .map(|(id, _)| (id, crate::melody::collect(&c.project, &clip, id, None)))
                .collect();
            (sets, clip.source_span(c.project.bpm))
        };
        if sets.is_empty() {
            return Ok(vec![]);
        }
        let take = self.source_analysis(clip.source, clip.norm, clip.rev).ok_or(EngineError::Msg("audio not loaded".into()))?;
        let mut out: Vec<(Id, usize, f32)> = sets.iter().map(|(id, ns)| (*id, ns.len(), crate::melody::fit(&take, region, ns))).collect();
        out.sort_by(|a, b| b.2.total_cmp(&a.2).then(b.1.cmp(&a.1)));
        Ok(out)
    }

    /// Uses `est` for pitch analysis from now on (`None` = built-in YIN). Pitch-edited
    /// clips are re-rendered with the new analysis.
    pub fn set_f0_estimator(&self, est: Option<Arc<dyn crate::pitch::F0Estimator>>) {
        let mut c = self.core.lock();
        c.sources.set_estimator(est);
        self.sync(&mut c, Dirty { timeline: true, mixer: false, params: false });
    }

    /// Name of the pitch detector in use ("yin" or the estimator's).
    pub fn f0_backend(&self) -> &'static str {
        self.core.lock().sources.backend()
    }

    /// Uses `m` to find the notes of sung audio from now on (`None` = the built-in note
    /// tracker). Analyses are redone; clips with pitch edits keep their own notes.
    pub fn set_note_model(&self, m: Option<Arc<dyn crate::pitch::NoteEstimator>>) {
        let mut c = self.core.lock();
        c.sources.set_note_model(m);
        self.sync(&mut c, Dirty { timeline: true, mixer: false, params: false });
    }

    /// Name of the note segmenter in use ("tracker" or the model's).
    pub fn note_backend(&self) -> &'static str {
        self.core.lock().sources.note_backend()
    }

    /// Uses `m` for chord detection from now on (`None` = no chord detection).
    pub fn set_chord_model(&self, m: Option<Arc<dyn crate::chords::ChordModel>>) {
        self.core.lock().sources.set_chord_model(m);
    }

    /// Name of the chord model in use, if one is loaded.
    pub fn chord_backend(&self) -> Option<&'static str> {
        self.core.lock().sources.chord_model().map(|m| m.name())
    }

    /// What the chord model hears in a source variant (cached). Slow the first time (about a
    /// second per minute of audio): runs without the engine lock.
    fn source_chords(&self, id: Id, norm: bool, rev: bool) -> Result<Arc<crate::chords::ChordFrames>, EngineError> {
        let model = {
            let c = self.core.lock();
            if let Some(f) = c.sources.cached_chords(id, norm, rev) {
                return Ok(f);
            }
            c.sources.chord_model()
        };
        let model =
            model.ok_or_else(|| EngineError::Msg(format!("{} chord detection needs its model", crate::errors::ERR_NO_CHORD_MODEL)))?;
        let audio = self.core.lock().sources.variant(id, norm, rev).ok_or(EngineError::Msg("audio not loaded".into()))?;
        let f = Arc::new(model.analyze(&crate::sources::mono_of(&audio), audio.sr).map_err(EngineError::Msg)?);
        self.core.lock().sources.put_chords(id, norm, rev, &model, f.clone());
        Ok(f)
    }

    /// Chord progression alternatives under a melody: the notes of `channel` in `pattern`
    /// (a `select` narrows them, the roll's selection), harmonized per [`crate::harmonize`].
    /// Not an edit: the caller turns an alternative's notes into an op batch.
    pub fn harmonize_plan(
        &self,
        pattern: Id,
        channel: Id,
        select: Option<crate::ops::TransformSelect>,
        key_choice: crate::harmonize::KeyChoice,
        style: crate::harmonize::HarmonyStyle,
        density: u32,
    ) -> Result<crate::harmonize::Plan, EngineError> {
        if !(1..=2).contains(&density) {
            return Err(EngineError::Msg("harmonize density is 1 (per bar) or 2 (per half bar)".into()));
        }
        let p = self.project();
        let pat = p.patterns.iter().find(|x| x.id == pattern).ok_or_else(|| EngineError::Msg(format!("no pattern {pattern}")))?;
        let melody: Vec<crate::harmonize::MelodyNote> = {
            // selection indices name the pattern's notes like `transformNotes` does; the melody
            // is whatever of them plays on this channel (muted and velocity-0 notes stay silent)
            // slide notes start no sound of their own: they glide other notes
            let sings = |n: &crate::model::Note| n.ch == channel && !n.muted && !n.slide && n.v > 0.0;
            let picked: Vec<&crate::model::Note> = match &select {
                None => pat.notes.iter().filter(|n| sings(n)).collect(),
                Some(crate::ops::TransformSelect::Indices { indices }) => {
                    if indices.iter().any(|&i| i >= pat.notes.len()) {
                        return Err(EngineError::Msg("harmonize: a note index is out of range".into()));
                    }
                    indices.iter().map(|&i| &pat.notes[i]).filter(|n| sings(n)).collect()
                }
                Some(crate::ops::TransformSelect::Range { from, to, ch }) => {
                    let (from, to) = ((*from).min(*to), (*to).max(*from));
                    pat.notes.iter().filter(|n| n.step >= from && n.step < to && sings(n) && ch.is_none_or(|c| c == channel)).collect()
                }
            };
            picked
                .into_iter()
                .map(|n| crate::harmonize::MelodyNote {
                    // notes are 16th steps; the harmonizer speaks beats. A fractional length
                    // stays as it is: clamping it up would move the melody's analyzed end.
                    start: f64::from(n.step) / 4.0,
                    len: f64::from(if n.len > 0.0 { n.len } else { 1.0 }) / 4.0,
                    key: n.p.unwrap_or_else(|| p.channels.iter().find(|c| c.id == channel).map_or(60, |c| c.root)),
                    vel: f64::from(n.v).max(0.05),
                })
                .collect()
        };
        if melody.is_empty() {
            return Err(EngineError::Msg("harmonize needs melody notes on the channel".into()));
        }
        let (key, offsets, inferred) = harmony_key(&p, key_choice, &melody, None)?;
        let mut plan = crate::harmonize::plan(&melody, key, &offsets, style, density, pat.bar_beats())
            .ok_or_else(|| EngineError::Msg("harmonize: the melody is too short to chord".into()))?;
        plan.inferred = inferred;
        Ok(plan)
    }

    /// The chords an audio clip plays, on the project's beats (see [`crate::chords::decode`]):
    /// transposed with the clip's own pitch shift, spelled for the clip's key.
    pub fn chord_analysis(&self, clip_id: Id, detail: crate::chords::Detail) -> Result<crate::chords::ChordAnalysis, EngineError> {
        self.chord_analysis_with_structure(clip_id, detail, false, &|_, _| true)
    }

    pub fn set_structure_model(&self, model: Arc<dyn crate::structure::StructureModel>) {
        let mut core = self.core.lock();
        if core.sources.structure_model.is_none() {
            core.sources.structure_model = Some(model);
        }
    }

    pub fn has_structure_model(&self) -> bool {
        self.core.lock().sources.structure_model.is_some()
    }

    /// Shares a full-source extraction. A clip-region extraction has different model
    /// context and a different time origin.
    pub fn cache_structure_stems(&self, clip: &Clip, base: &Arc<crate::sources::Audio>, stems: Arc<crate::structure::StructureStems>) {
        if stems.iter().map(|stem| stem.capacity() * size_of::<f32>()).sum::<usize>() > 256 * 1024 * 1024 {
            return;
        }
        let mut core = self.core.lock();
        if core.sources.get(clip.source).is_some_and(|current| Arc::ptr_eq(current, base)) {
            core.sources.structure_stems = Some(((clip.source, clip.norm, clip.rev), stems));
        }
    }

    fn source_structure(
        &self,
        clip: &Clip,
        progress: &crate::structure::Progress<'_>,
    ) -> Result<(&'static str, Arc<crate::structure::SourceStructure>), EngineError> {
        let key = (clip.source, clip.norm, clip.rev);
        let (model, base, audio, stems) = {
            let mut core = self.core.lock();
            let sources = &mut core.sources;
            let model = sources
                .structure_model
                .clone()
                .ok_or_else(|| EngineError::Msg(format!("{} section detection needs its model", crate::errors::ERR_NO_STRUCTURE_MODEL)))?;
            if let Some(result) = sources.structures.get(&key) {
                return Ok((model.name(), result.clone()));
            }
            let missing = || EngineError::Msg("audio not loaded".into());
            let base = sources.get(clip.source).cloned().ok_or_else(missing)?;
            let audio = sources.variant(clip.source, clip.norm, clip.rev).ok_or_else(missing)?;
            let stems = sources.structure_stems.as_ref().filter(|(k, _)| *k == key).map(|(_, stems)| stems.clone());
            (model, base, audio, stems)
        };
        let stems = match stems {
            Some(stems) => stems,
            None => {
                let stems = model.separate(&audio, progress).map_err(EngineError::Msg)?;
                self.cache_structure_stems(clip, &base, stems.clone());
                stems
            }
        };
        let result = Arc::new(model.analyze(&stems, progress).map_err(EngineError::Msg)?);
        let mut core = self.core.lock();
        let sources = &mut core.sources;
        if sources.get(clip.source).is_some_and(|current| Arc::ptr_eq(current, &base)) {
            if sources.structures.len() >= 32 {
                sources.structures.clear();
            }
            sources.structures.insert(key, result.clone());
        }
        Ok((model.name(), result))
    }

    /// The sections and bar lines of an audio clip, project beats.
    pub fn clip_sections(
        &self,
        clip_id: Id,
        progress: &crate::structure::Progress<'_>,
    ) -> Result<crate::structure::Structure, EngineError> {
        let (clip, bpm, dur) = {
            let c = self.core.lock();
            let clip = c.project.clips.iter().find(|x| x.id == clip_id).cloned().ok_or(EngineError::Msg("no such clip".into()))?;
            let dur = c.project.sources.iter().find(|s| s.id == clip.source).map_or(0.0, |s| s.dur);
            (clip, c.project.bpm, dur)
        };
        let (model, source) = self.source_structure(&clip, progress)?;
        Ok(structure_of_clip(&clip, bpm, dur, model, &source).0)
    }

    pub fn chord_analysis_with_structure(
        &self,
        clip_id: Id,
        detail: crate::chords::Detail,
        structure: bool,
        progress: &crate::structure::Progress<'_>,
    ) -> Result<crate::chords::ChordAnalysis, EngineError> {
        let (clip, bpm, sig) = {
            let c = self.core.lock();
            let clip = c.project.clips.iter().find(|x| x.id == clip_id).cloned().ok_or(EngineError::Msg("no such clip".into()))?;
            (clip, c.project.bpm, c.project.sig_map())
        };
        if clip.kind != ClipKind::Audio {
            return Err(EngineError::Msg("only audio clips have chords".into()));
        }
        let frames = self.source_chords(clip.source, clip.norm, clip.rev)?;
        let key = self.music_analysis(Some(clip_id), None).ok().and_then(|m| m.key);
        let flats = key.as_ref().is_some_and(|k| transposed_key_uses_flats(k.root, k.minor, clip_transpose(&clip)));
        // the key as the clip sounds, the root loops start on
        let tonic = key.as_ref().map(|k| (i32::from(k.root) + clip_transpose(&clip)).rem_euclid(12) as u8);
        let model = self.chord_backend().unwrap_or("").to_string();
        let dur = {
            let c = self.core.lock();
            c.project.sources.iter().find(|s| s.id == clip.source).map(|s| s.dur).unwrap_or(0.0)
        };
        let mut an = chords_of_clip(&clip, bpm, dur, &frames, detail, flats, model);
        let (bars, first_bar) = if structure {
            let (model, source) = self.source_structure(&clip, progress)?;
            let (structure, first_bar) = structure_of_clip(&clip, bpm, dur, model, &source);
            let bars = downbeat_bars(&structure.downbeats);
            an.structure = Some(structure);
            (bars, first_bar)
        } else {
            let bars = whole_bars(&sig, an.start, an.end);
            let first_bar = bars.first().map_or(0, |b| sig.bar_at(b.0 + 1e-9).max(0.0) as usize);
            // audio not recorded to the project's grid has its bar lines elsewhere
            (crate::chord_loops::fit_bars(&an.segments, &bars), first_bar)
        };
        an.loops = crate::chord_loops::find_loops(&an.segments, &bars, first_bar, clip.offset > 1e-6, flats, tonic);
        if let Some(structure) = &an.structure {
            crate::chord_loops::name_loops(&mut an.loops, &structure.sections);
            crate::structure::report(progress, "complete", 1.0).map_err(EngineError::Msg)?;
        }
        Ok(an)
    }

    /// The Chords effect's timeline: the chords of everything insert `insert_id` plays
    /// ([`crate::chord_coach`]). Pattern notes are read exactly; audio clips through the chord
    /// model when it is loaded (else `needs_model`). The first call per audio source takes a
    /// second or two (call off the UI thread); later ones are cheap.
    pub fn insert_chords(&self, insert_id: Id, detail: crate::chords::Detail) -> Result<crate::chord_coach::InsertChords, EngineError> {
        use crate::chord_coach as cc;
        let p = self.project();
        if p.insert(insert_id).is_none() {
            return Err(EngineError::Msg("no such insert".into()));
        }
        let any_solo = p.tracks.iter().any(|t| t.solo);
        let heard = crate::routing::audible(&p);
        let mut audio: Vec<Clip> = p
            .clips
            .iter()
            .filter(|c| c.kind == ClipKind::Audio && !c.muted)
            .filter(|c| p.tracks.get(c.track as usize).is_some_and(|t| p.track_audible_with(t, any_solo)))
            .filter(|c| cc::feeds(&p, &heard, p.clip_insert(c), insert_id))
            .cloned()
            .collect();
        // the full song first, a short stem only where nothing longer plays
        audio.sort_by(|a, b| b.len.total_cmp(&a.len));
        let (notes, pattern_clips) = cc::sounding_notes(&p, insert_id);
        // spelling: the project's key, else the longest clip's, else the notes'
        let flats = match (p.key, audio.first()) {
            (Some(k), _) => crate::chords::key_uses_flats(k % 12, crate::project_key::mode_of(p.scale).unwrap_or(false)),
            (None, Some(c)) => self
                .music_analysis(Some(c.id), None)
                .ok()
                .and_then(|m| m.key)
                .is_some_and(|k| transposed_key_uses_flats(k.root, k.minor, clip_transpose(c))),
            (None, None) => {
                let mut w = [0f32; 12];
                for n in &notes {
                    w[(n.key % 12) as usize] += ((n.end - n.start) as f32) * n.vel;
                }
                crate::music::estimate_key(&w, 0.0).is_some_and(|k| crate::chords::key_uses_flats(k.root, k.minor))
            }
        };
        let from_notes = cc::chords_of_notes(&notes, detail, flats, 4.0);
        let mut covered = from_notes.clone();
        let mut timeline: Vec<(crate::chords::ChordSegment, &'static str)> = from_notes.into_iter().map(|s| (s, "notes")).collect();
        let model = self.chord_backend();
        let mut audio_read = 0;
        if let Some(model) = model {
            for c in &audio {
                // a clip whose audio cannot be read (missing file, not decoded yet) leaves the
                // rest standing: `audio_read` < `audio_clips` says so
                let Ok(frames) = self.source_chords(c.source, c.norm, c.rev) else { continue };
                let dur = p.sources.iter().find(|s| s.id == c.source).map(|s| s.dur).unwrap_or(0.0);
                let segs = chords_of_clip(c, p.bpm, dur, &frames, detail, flats, model.to_string()).segments;
                let add = cc::uncovered(&covered, &segs);
                covered.extend(add.iter().cloned());
                timeline.extend(add.into_iter().map(|s| (s, "audio")));
                audio_read += 1;
            }
        }
        timeline.sort_by(|a, b| a.0.start.total_cmp(&b.0.start));
        Ok(cc::InsertChords {
            insert_id,
            detail,
            flats,
            chords: cc::finish(timeline),
            audio_clips: audio.len(),
            audio_read,
            pattern_clips,
            needs_model: model.is_none() && !audio.is_empty(),
        })
    }

    pub(super) fn source_music(&self, id: Id, norm: bool, rev: bool) -> Option<Arc<crate::music::SourceMusic>> {
        if let Some(m) = self.core.lock().sources.cached_music(id, norm, rev) {
            return Some(m);
        }
        let audio = self.core.lock().sources.variant(id, norm, rev)?;
        let m = crate::music::analyze_audio(&audio);
        self.core.lock().sources.put_music(id, norm, rev, m.clone());
        Some(m)
    }

    /// Tempo and key of an audio clip, or key of the project's audio clips
    /// (excluding muted tracks/clips and tracks routed to `exclude_fx`'s insert,
    /// so key detection for Pitch Correct listens to the backing rather than the vocal).
    pub fn music_analysis(&self, clip_id: Option<Id>, exclude_fx: Option<Id>) -> Result<crate::music::MusicAnalysis, EngineError> {
        self.music_analysis_ex(clip_id, exclude_fx, None)
    }

    /// [`Engine::music_analysis`], also excluding the tracks routed to insert `exclude_insert`.
    fn music_analysis_ex(
        &self,
        clip_id: Option<Id>,
        exclude_fx: Option<Id>,
        exclude_insert: Option<Id>,
    ) -> Result<crate::music::MusicAnalysis, EngineError> {
        if let Some(cid) = clip_id {
            let (clip, bpm) = {
                let c = self.core.lock();
                let clip = c.project.clips.iter().find(|x| x.id == cid).cloned().ok_or(EngineError::Msg("no such clip".into()))?;
                (clip, c.project.bpm)
            };
            if clip.kind != ClipKind::Audio {
                return Err(EngineError::Msg("only audio clips have tempo and key".into()));
            }
            let m = self.source_music(clip.source, clip.norm, clip.rev).ok_or(EngineError::Msg("audio not loaded".into()))?;
            let (a, b) = clip.source_span(bpm);
            let (mut cs, n) = m.chroma_sum(a, b);
            if n == 0 {
                (cs, _) = m.chroma_sum(0.0, 1e9);
            }
            let mut key = crate::music::estimate_key(&cs, m.tuning_cents);
            if let Some((root, minor)) = self.named_key(clip.source, &cs) {
                // the key the name states, still showing the pitch classes heard
                let named = crate::music::key_chroma(root, minor, cs.iter().sum::<f32>().max(1.0));
                key = crate::music::estimate_key(&named, m.tuning_cents)
                    .map(|k| crate::music::KeyEstimate { chroma: key.map_or(k.chroma, |h| h.chroma), ..k });
            }
            return Ok(crate::music::MusicAnalysis { tempo: m.tempo.clone(), key });
        }

        let (all_clips, excluded_insert, bpm) = {
            let c = self.core.lock();
            let p = &c.project;
            let ex_ins = exclude_insert.or_else(|| exclude_fx.and_then(|fid| p.find_fx(fid).map(|(ins, _)| ins.id)));
            let any_solo = p.tracks.iter().any(|t| t.solo);
            let active: Vec<(Clip, bool)> = p
                .clips
                .iter()
                .filter(|cl| cl.kind == ClipKind::Audio && !cl.muted)
                .filter_map(|cl| {
                    let tr = p.tracks.get(cl.track as usize)?;
                    if !p.track_audible_with(tr, any_solo) {
                        return None;
                    }
                    let is_excluded = ex_ins == Some(tr.insert);
                    Some((cl.clone(), is_excluded))
                })
                .collect();
            (active, ex_ins, p.bpm)
        };
        let use_non_excluded = excluded_insert.is_some() && all_clips.iter().any(|(_, ex)| !*ex);
        let chosen: Vec<Clip> = all_clips.into_iter().filter(|(_, ex)| !use_non_excluded || !*ex).map(|(cl, _)| cl).collect();
        let mut total_chroma = [0f32; 12];
        let mut tuning_sum = 0f32;
        let mut weight_sum = 0f32;
        let mut best_tempo: Option<(f64, crate::music::TempoEstimate)> = None;
        for cl in chosen {
            let Some(m) = self.source_music(cl.source, cl.norm, cl.rev) else { continue };
            let (a, b) = self.heard_span(&cl, bpm);
            let (mut cs, n) = m.chroma_sum(a, b);
            if let Some((root, minor)) = self.named_key(cl.source, &cs).filter(|_| n > 0) {
                cs = crate::music::key_chroma(root, minor, cs.iter().sum());
            }
            if n > 0 {
                for k in 0..12 {
                    total_chroma[k] += cs[k];
                }
                tuning_sum += m.tuning_cents * n as f32;
                weight_sum += n as f32;
            }
            if let Some(ref t) = m.tempo {
                let score = cl.len * t.confidence.max(0.1) as f64;
                if best_tempo.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                    best_tempo = Some((score, t.clone()));
                }
            }
        }
        let tuning = if weight_sum > 0.0 { tuning_sum / weight_sum } else { 0.0 };
        let key = crate::music::estimate_key(&total_chroma, tuning);
        Ok(crate::music::MusicAnalysis { tempo: best_tempo.map(|(_, t)| t), key })
    }

    /// The song's key as it sounds now (the pitched notes of the patterns on the Playlist and
    /// the audio clips) and whether to suggest it over the key that is set
    /// ([`crate::project_key`]). Audio analysis is cached per source, so after the first call
    /// this is cheap; the first call with long audio takes a moment (call off the UI thread).
    pub fn project_key(&self) -> crate::project_key::ProjectKey {
        let p = self.project();
        let notes = crate::project_key::note_chroma(&p);
        let any_solo = p.tracks.iter().any(|t| t.solo);
        let mut chroma = [0f32; 12];
        let (mut frames, mut clips, mut tuning, mut tw) = (0usize, 0usize, 0f32, 0f32);
        for cl in p.clips.iter().filter(|c| c.kind == ClipKind::Audio && !c.muted) {
            let Some(tr) = p.tracks.get(cl.track as usize) else { continue };
            if !p.track_audible_with(tr, any_solo) {
                continue;
            }
            let Some(m) = self.source_music(cl.source, cl.norm, cl.rev) else { continue };
            let (a, b) = self.heard_span(cl, p.bpm);
            let (mut cs, n) = m.chroma_sum(a, b);
            if n == 0 {
                continue;
            }
            if let Some((root, minor)) = self.named_key(cl.source, &cs) {
                cs = crate::music::key_chroma(root, minor, cs.iter().sum());
            }
            clips += 1;
            frames += n;
            // a transposed clip sounds its notes that many semitones away (the cents part shows as tuning)
            let semis = cl.pitch.round() as i32;
            tuning += (m.tuning_cents + (cl.pitch - semis as f32) * 100.0) * n as f32;
            tw += n as f32;
            for k in 0..12 {
                chroma[(k as i32 + semis).rem_euclid(12) as usize] += cs[k];
            }
        }
        let tuning = if tw > 0.0 { tuning / tw } else { 0.0 };
        crate::project_key::decide(&p, notes, (chroma, frames, clips), tuning)
    }

    /// The key a source's file name states (`Pluck 140 Am`, read as the Library reads it,
    /// [`crate::sample_info::name_tags`]): sample packs label their loops, and that label is
    /// right where hearing the audio can mistake a key for its relative or its fifth. The file
    /// name first, then the source's name.
    /// `None` when the audio (`heard`, its chroma) contradicts the name: see [`NAMED_KEY_TRUST`].
    fn named_key(&self, source: Id, heard: &[f32; 12]) -> Option<(u8, bool)> {
        let c = self.core.lock();
        let s = c.project.sources.iter().find(|s| s.id == source)?;
        let stem = |n: &str| {
            let file = n.rsplit(['/', '\\']).next().unwrap_or(n).to_string();
            file.rsplit_once('.').map_or(file.clone(), |(s, _)| s.to_string())
        };
        let (root, minor) =
            crate::sample_info::name_tags(&stem(&s.path), "").key.or_else(|| crate::sample_info::name_tags(&stem(&s.name), "").key)?;
        // a name the audio contradicts is stale (a transposed render keeps its source's name) or
        // wrong: trusted only while the named key scores near the best key heard
        let best = crate::music::estimate_key(heard, 0.0).and_then(|k| k.candidates.first().map(|c| c.score))?;
        (best - crate::music::named_key_score(heard, root, minor) <= NAMED_KEY_TRUST).then_some((root, minor))
    }

    /// The part of its source an audio clip plays, in source seconds, through its warp map
    /// (a marker moves what is heard, not only when).
    pub(super) fn heard_span(&self, clip: &crate::model::Clip, bpm: f64) -> (f64, f64) {
        if clip.warp.is_empty() {
            return clip.source_span(bpm);
        }
        match self.core.lock().sources.get(clip.source).map(|a| a.seconds()) {
            Some(dur) => clip.warped_source_span(bpm, dur),
            None => clip.source_span(bpm),
        }
    }

    /// The mixer insert the clip is heard on (its own, else its track's); `None` when the
    /// clip does not exist. What Auto Vocal's chain replaces the effects of.
    pub fn clip_insert(&self, clip_id: Id) -> Option<Id> {
        let c = self.core.lock();
        let clip = c.project.clips.iter().find(|x| x.id == clip_id)?;
        Some(c.project.clip_insert(clip))
    }

    /// "Auto vocal": measures the vocal clip (what it plays, its region only) and returns
    /// the calibrated insert chain for its track. The key comes from `beat_clip` when given,
    /// else from the project's other audio (tracks not routed to the vocal's insert); the
    /// level suggestion needs `beat_clip`. Slow (seconds): call off the UI thread.
    ///
    /// `bake_rider`: the plan's rider comes out of the chain into `rider_bake`, for
    /// [`Self::bake_rider`] (no live look-ahead on the insert, so no playback delay).
    pub fn auto_vocal_plan(
        &self,
        clip_id: Id,
        beat_clip: Option<Id>,
        style: crate::autovocal::Style,
        bake_rider: bool,
    ) -> Result<crate::autovocal::AutoVocalPlan, EngineError> {
        self.vocal_plan(clip_id, beat_clip, style, bake_rider, false)
    }

    /// [`Self::auto_vocal_plan`] for everything recorded on the clip's track, takes included as
    /// their comps play them: a verse punched in line by line is one voice. The rider stays live in
    /// the chain, so the recordings are left as they are and lines added later get the same.
    pub fn engineer_plan(
        &self,
        clip_id: Id,
        beat_clip: Option<Id>,
        style: crate::autovocal::Style,
    ) -> Result<crate::autovocal::AutoVocalPlan, EngineError> {
        self.vocal_plan(clip_id, beat_clip, style, false, true)
    }

    /// The key set for the song, as a sure estimate; `None` without one, or in another scale.
    fn song_key(&self) -> Option<crate::music::KeyEstimate> {
        let c = self.core.lock();
        let root = c.project.key.map(|k| k % 12)?;
        let minor = match c.project.scale {
            1 => false,
            2 => true,
            _ => return None,
        };
        Some(crate::music::KeyEstimate { root, minor, confidence: 1.0, candidates: vec![], chroma: Default::default(), tuning_cents: 0.0 })
    }

    /// Everything audible on `track`, one after another, mono (up to two minutes: enough to
    /// measure a voice), at the rate of its first recording.
    fn lane_audio(&self, track: u32) -> Result<(Vec<f32>, f32), EngineError> {
        const MOST_S: f64 = 120.0;
        let mut c = self.core.lock();
        let (bpm, tempo) = (c.project.bpm, c.project.tempo_map());
        let mut clips: Vec<Clip> = c
            .project
            .clips
            .iter()
            .filter(|x| x.track == track && !x.muted && matches!(x.kind, ClipKind::Audio | ClipKind::Comp))
            .cloned()
            .collect();
        clips.sort_by(|a, b| a.start.total_cmp(&b.start));
        let (mut out, mut rate) = (vec![], 0u32);
        for cl in &clips {
            let gain = crate::dsp::db_to_gain(cl.gain);
            let (mono, sr) = if cl.kind == ClipKind::Comp {
                let Some(comp) = c.project.comp(cl.source).cloned() else { continue };
                let map = comp_audio(&c.sources, std::slice::from_ref(&comp));
                let Some(sr) = comp.takes.iter().find_map(|t| map.get(&t.source)).map(|a| a.sr) else { continue };
                let n = (tempo.seconds_between(cl.start, cl.start + cl.len).min(MOST_S) * f64::from(sr)) as usize;
                let (mut l, mut r) = (vec![0f32; n], vec![0f32; n]);
                crate::comp::build(&comp, &tempo, None, &map).render_add(
                    tempo.seconds_at(cl.start),
                    cl.start - cl.offset,
                    f64::from(sr),
                    &mut l,
                    &mut r,
                    &tempo,
                );
                (l.iter().zip(&r).map(|(a, b)| (a + b) * 0.5).collect::<Vec<f32>>(), sr)
            } else {
                let Some((audio, stretch)) = c.sources.clip_audio(cl, false, bpm) else { continue };
                let mono = crate::sources::mono_of(&audio);
                let sr = f64::from(audio.sr);
                let (a, b) = crate::sources::clip_region(cl, bpm, stretch, mono.len() as f64 / sr);
                let (i0, i1) = ((a * sr) as usize, ((b * sr) as usize).min(mono.len()));
                (mono[i0.min(i1)..i1].to_vec(), audio.sr)
            };
            if rate == 0 {
                rate = sr;
            }
            // (recordings of one song share the device's rate; an odd one out is left out)
            if sr == rate {
                out.extend(mono.iter().map(|v| v * gain));
            }
            if out.len() as f64 > MOST_S * f64::from(rate) {
                break;
            }
        }
        if out.is_empty() {
            return Err(EngineError::Msg("nothing is recorded on this track yet".into()));
        }
        Ok((out, rate as f32))
    }

    fn vocal_plan(
        &self,
        clip_id: Id,
        beat_clip: Option<Id>,
        style: crate::autovocal::Style,
        bake_rider: bool,
        lane: bool,
    ) -> Result<crate::autovocal::AutoVocalPlan, EngineError> {
        let clip = if lane {
            let c = self.core.lock();
            c.project.clips.iter().find(|x| x.id == clip_id).cloned().ok_or(EngineError::Msg("no such clip".into()))?
        } else {
            self.audio_clip(clip_id)?
        };
        let region = |cl: &Clip| -> Result<(Vec<f32>, f32), EngineError> {
            let ((audio, rate), bpm) = {
                let mut c = self.core.lock();
                let bpm = c.project.bpm;
                (c.sources.clip_audio(cl, false, bpm).ok_or(EngineError::Msg("audio not loaded".into()))?, bpm)
            };
            let mono = crate::sources::mono_of(&audio);
            let sr = audio.sr as f64;
            let (a, b) = crate::sources::clip_region(cl, bpm, rate, mono.len() as f64 / sr);
            let (i0, i1) = ((a * sr) as usize, ((b * sr) as usize).min(mono.len()));
            let gain = crate::dsp::db_to_gain(cl.gain);
            Ok((mono[i0.min(i1)..i1].iter().map(|v| v * gain).collect(), audio.sr as f32))
        };
        let (vocal, sr) = if lane { self.lane_audio(clip.track)? } else { region(&clip)? };
        if vocal.len() < (sr * 1.0) as usize {
            return Err(EngineError::Msg("the clip is too short to analyse (under 1 s)".into()));
        }
        let vocal_insert = {
            let c = self.core.lock();
            Some(c.project.clip_insert(&clip))
        };
        let key = match beat_clip {
            Some(b) => self.music_analysis(Some(b), None)?.key,
            None => self.music_analysis_ex(None, None, vocal_insert).ok().and_then(|m| m.key),
        };
        // the song's own key, when it has one, is what the singer went by
        let key = self.song_key().or(key);
        let pitch = if lane { None } else { self.pitch_analysis(clip_id).ok() };
        let beat = match beat_clip {
            Some(b) => {
                let bc = {
                    let c = self.core.lock();
                    c.project.clips.iter().find(|x| x.id == b).cloned().ok_or(EngineError::Msg("no such beat clip".into()))?
                };
                Some(region(&bc)?)
            }
            None => None,
        };
        let input = crate::autovocal::PlanInput {
            vocal: &vocal,
            sr,
            style,
            key,
            pitch: pitch.as_deref(),
            beat: beat.as_ref().map(|(x, s)| (x.as_slice(), *s)),
        };
        // Cleanup must run before the calibrated rider. The legacy baked journey
        // retains its prior calibration until both repairs can be baked in order.
        let plan = if bake_rider { crate::autovocal::plan(&input) } else { crate::autovocal::plan_clean(&input) };
        Ok(if bake_rider { plan.baked() } else { plan })
    }

    /// Renders what an audio clip plays (its region, clip gain, normalise/reverse and pitch
    /// edits; not its fades, which stay on the clip) through the Vocal Leveler offline, as
    /// `autovocal::render` does — the rider's latency removed, sample-aligned, any
    /// look-ahead — into a new source, and points the clip at it (gain 0 dB, no
    /// norm/rev/pitch edits, the region's sub-sample start kept as the offset). The original
    /// source stays in the project. One undo step. `params` are Rider params (catalog ids;
    /// missing ones take the catalog defaults), e.g. an auto-vocal plan's `rider_bake`.
    /// Returns (new source id, clip id). Slow (the whole region is rendered): call it off
    /// the UI thread. `if_revision` is checked under the commit lock, so a project that
    /// moved on while the rider was rendering refuses the bake before anything is written.
    pub fn bake_rider(
        &self,
        clip_id: Id,
        params: &std::collections::BTreeMap<String, f64>,
        if_revision: Option<u64>,
    ) -> Result<(Id, Id), EngineError> {
        let (clip, audio, bpm, src_name, color, ends) = {
            let mut c = self.core.lock();
            let clip = c.project.clips.iter().find(|x| x.id == clip_id).cloned().ok_or(EngineError::Msg("no such clip".into()))?;
            if clip.kind != ClipKind::Audio {
                return Err(EngineError::Msg("only audio clips can be baked".into()));
            }
            let bpm = c.project.bpm;
            let (audio, rate) = c.sources.clip_audio(&clip, false, bpm).ok_or(EngineError::Msg("audio not loaded".into()))?;
            if clip.needs_stretch() && rate != clip.rendered_rate() {
                return Err(EngineError::Msg("the clip's time-stretch could not be rendered".into()));
            }
            let src = c.project.sources.iter().find(|s| s.id == clip.source);
            let (name, color) = src.map(|s| (s.name.clone(), s.color.clone())).unwrap_or_else(|| ("Vocal".into(), "#ff8fc4".into()));
            // the edges the timeline declicks for this clip: inside its audio and not carried on by
            // a neighbour (`graph::declick_exposed_edges`)
            let (join_in, join_out) = super::graph::audio_joins(&c.project, &c.audition).get(&clip.id).copied().unwrap_or_default();
            let (expose_in, expose_out) = super::graph::exposed_ends(
                &c.project.tempo_map(),
                clip.start,
                clip.start + clip.len,
                clip.start - clip.offset,
                rate,
                &audio,
            );
            (clip, (audio, rate), bpm, name, color, (expose_in && !join_in, expose_out && !join_out))
        };
        // a resampled clip bakes its source region, and keeps playing it resampled
        let (audio, rate) = audio;
        let sr = audio.sr;
        let (a, b) = crate::sources::clip_region(&clip, bpm, rate, audio.seconds());
        // the same frames `auto_vocal_plan` measures (truncated start); the fraction of a
        // frame the region starts past it stays on the clip as its offset
        let pos = a * sr as f64;
        let i0 = (pos as usize).min(audio.frames);
        let i1 = ((b * sr as f64) as usize).clamp(i0, audio.frames);
        if i1 - i0 < 16 {
            return Err(EngineError::Msg("the clip is empty".into()));
        }
        // two guard frames (as in `flatten_comp`): playback reads a frame or two past the
        // region's last whole frame (interpolation, the clip end landing between frames)
        let i1 = (i1 + 2).min(audio.frames);
        let g = crate::dsp::db_to_gain(clip.gain);
        let content = audio.content();
        let mut l: Vec<f32> = (i0..i1).map(|i| content[2 * i] * g).collect();
        let mut r: Vec<f32> = (i0..i1).map(|i| content[2 * i + 1] * g).collect();
        // the declick the clip's exposed edges got while it played goes into the file: its edges
        // become the file's own, which playback leaves sharp. It lasts DECLICK_S of playback, so
        // `rate` source seconds per second for a clip that stays resampled; where it replaces a
        // shorter fade of the clip, that fade goes (below), so the edge is not faded twice.
        let ramp = ((super::graph::DECLICK_S as f64 * sr as f64 * rate) as usize).max(1);
        let end = ((b * sr as f64) as usize).clamp(i0, audio.frames) - i0;
        let (bake_in, bake_out) = (ends.0 && clip.fade_in < super::graph::DECLICK_S, ends.1 && clip.fade_out < super::graph::DECLICK_S);
        if bake_in {
            for k in 0..ramp.min(l.len()) {
                let w = k as f32 / ramp as f32;
                l[k] *= w;
                r[k] *= w;
            }
        }
        if bake_out {
            for k in 0..ramp.min(end) {
                // the last frame plays a frame before the clip's end: the live fade is not at 0 yet
                let w = (k + 1) as f32 / ramp as f32;
                l[end - 1 - k] *= w;
                r[end - 1 - k] *= w;
            }
            for i in end..l.len() {
                l[i] = 0.0;
                r[i] = 0.0;
            }
        }
        let (yl, yr) = crate::autovocal::render_stereo(FxKind::Rider, params, &l, &r, sr as f32);
        let data: Vec<f32> = yl.iter().zip(&yr).flat_map(|(a, b)| [*a, *b]).collect();
        let spb = 60.0 / bpm;
        // beats of the clip (a resampled clip reads `rate` source beats per clip beat)
        let offset = (pos - i0 as f64) / sr as f64 / spb / rate;
        let (stretch, resample) = if rate != 1.0 { (clip.stretch, clip.resample) } else { (1.0, false) };

        let mut c = self.core.lock();
        if let Some(r) = if_revision {
            if c.revision != r {
                return Err(EngineError::Msg(format!("{ERR_REVISION_CONFLICT} project is at revision {}, not {r}", c.revision)));
            }
        }
        let now = c.project.clips.iter().find(|x| x.id == clip_id).cloned();
        if now.as_ref() != Some(&clip) || c.project.bpm != bpm {
            return Err(EngineError::Msg("the clip changed while the rider was rendering; try again".into()));
        }
        let id = c.project.alloc_id();
        let name = format!("{src_name} (rider)");
        let path = fresh_path(&audio_dir(&c), &format!("{} rider {}", sanitize(&src_name), id));
        write_wav(&path, &data, sr)?;
        let baked = Audio::from_stereo(data, sr, audio.channels);
        let before = c.project.clone();
        c.project.sources.push(Source {
            id,
            name,
            color,
            path: path.display().to_string(),
            dur: baked.seconds(),
            sr,
            ch: audio.channels,
            peak_db: crate::dsp::gain_to_db(baked.peak()),
        });
        c.sources.insert(id, Arc::new(baked));
        if let Some(x) = c.project.clips.iter_mut().find(|x| x.id == clip_id) {
            // a time-stretched bake holds the stretched audio: it plays as it is
            // a fade the baked declick replaced is the file's now
            let fade_in = if bake_in { 0.0 } else { clip.fade_in };
            let fade_out = if bake_out { 0.0 } else { clip.fade_out };
            *x = Clip { source: id, offset, gain: 0.0, norm: false, rev: false, tune: None, stretch, resample, fade_in, fade_out, ..clip };
        }
        push_undo(&mut c, before, Some("Apply Vocal Leveler".into()));
        c.revision += 1;
        self.sync(&mut c, Dirty { timeline: true, ..Default::default() });
        self.changed(c);
        Ok((id, clip_id))
    }
}

/// The inputs of one baked vocal (see [`Engine::bake_voice`]).
pub struct VoiceBake {
    /// Mono phrase audio at `sr` (the voice models render mono; it is filed
    /// as stereo like every other source).
    pub samples: Vec<f32>,
    pub sr: u32,
    /// When the first sung note lands on the song's timeline, in seconds
    /// (through the tempo map — the same clock the notes were timed with).
    pub first_note_sec: f64,
    /// Seconds from the audio's first sample to that first note — the head
    /// pad/consonant lead the model sang before it, which the bake places
    /// before the note on the timeline.
    pub head_seconds: f64,
    /// Display name for the new source (the pattern's name).
    pub name: String,
}

impl Engine {
    /// Points a pattern clip's baked vocal at new audio: the phrase becomes a
    /// source and the clip swaps `pattern → audio`, placed through the tempo
    /// map so the phrase's notes land on their grid positions (the head lead
    /// may reach before the clip's old start — the consonants are part of the
    /// vocal; at the song's very start it is trimmed into the clip's source
    /// offset instead, so the visible start stays at beat 0). The pattern and
    /// its lyrics are untouched: edit and re-bake any time. One undo step.
    /// `if_revision` is checked under the commit lock, so a project that
    /// moved on while the voice was rendering refuses the bake before
    /// anything is written. Returns (new source id, clip id).
    pub fn bake_voice(&self, clip_id: Id, bake: VoiceBake, if_revision: Option<u64>) -> Result<(Id, Id), EngineError> {
        let mut c = self.core.lock();
        let clip = c.project.clips.iter().find(|x| x.id == clip_id).cloned().ok_or(EngineError::Msg("no such clip".into()))?;
        if clip.kind != ClipKind::Pat {
            return Err(EngineError::Msg("only pattern clips can be baked to voice".into()));
        }
        if let Some(r) = if_revision {
            if c.revision != r {
                return Err(EngineError::Msg(format!("{ERR_REVISION_CONFLICT} project is at revision {}, not {r}", c.revision)));
            }
        }
        if bake.samples.len() < 16 {
            return Err(EngineError::Msg("the baked phrase is empty".into()));
        }
        let seconds = bake.samples.len() as f64 / bake.sr as f64;
        // the tempo map, not the base BPM: a ramp or tempo point under the
        // phrase moves both its start and its length
        let map = c.project.tempo_map();
        let audio_start_sec = bake.first_note_sec - bake.head_seconds;
        let end_beat = map.beat_at(audio_start_sec + seconds);
        // before the song's start the map stops: extrapolate the opening
        // tempo backwards, and the lead reaching past beat 0 is trimmed into
        // the clip's source offset (the notes keep their positions) instead
        // of a negative visible start
        let start_beat = if audio_start_sec < 0.0 { audio_start_sec * map.bpm_at(0.0) / 60.0 } else { map.beat_at(audio_start_sec) };
        let offset = (-start_beat).max(0.0);
        let start = start_beat.max(0.0);
        let len = end_beat - start_beat - offset;
        if !start.is_finite() || !len.is_finite() || len <= 0.0 {
            return Err(EngineError::Msg("the baked phrase does not fit the timeline".into()));
        }
        let id = c.project.alloc_id();
        let path = fresh_path(&audio_dir(&c), &format!("{} voice {}", sanitize(&bake.name), id));
        // engine sources are stereo-interleaved; the mono phrase is centred
        let mut data = Vec::with_capacity(bake.samples.len() * 2);
        for s in &bake.samples {
            data.push(*s);
            data.push(*s);
        }
        write_wav(&path, &data, bake.sr)?;
        let baked = crate::sources::Audio::from_stereo(data, bake.sr, 2);
        let before = c.project.clone();
        c.project.sources.push(Source {
            id,
            name: format!("{} (voice)", bake.name),
            color: "#d7b8f0".into(),
            path: path.display().to_string(),
            dur: seconds,
            sr: bake.sr,
            ch: 2,
            peak_db: crate::dsp::gain_to_db(baked.peak()),
        });
        c.sources.insert(id, Arc::new(baked));
        if let Some(x) = c.project.clips.iter_mut().find(|x| x.id == clip_id) {
            *x = Clip { kind: ClipKind::Audio, source: id, start, len, offset, ..clip };
        }
        push_undo(&mut c, before, Some("Bake voice".into()));
        c.revision += 1;
        self.sync(&mut c, Dirty { timeline: true, ..Default::default() });
        self.changed(c);
        Ok((id, clip_id))
    }
}

/// See [`Engine::pitch_view`].
pub struct PitchView {
    pub clip: Clip,
    pub analysis: Arc<crate::pitch::PitchAnalysis>,
    pub target: Option<Arc<crate::reference::PitchTarget>>,
    pub notes: Vec<crate::model::NoteEdit>,
    /// The notes are the clip's own edits (else the analysis' segmentation, unedited).
    pub own: bool,
    /// MIDI per analysis frame as it will sound (NaN = unvoiced).
    pub out: Vec<f32>,
    pub bpm: f64,
    pub sr: u32,
    /// Length of the source, seconds.
    pub seconds: f64,
}

impl PitchView {
    /// The part of the source the clip plays, seconds (clamped to the audio) — through the
    /// clip's warp map, so a sliced or pinned clip analyzes the audio that actually plays.
    pub fn region(&self) -> (f64, f64) {
        let (a, b) = self.clip.warped_source_span(self.bpm, self.seconds);
        (a.clamp(0.0, self.seconds), b.clamp(0.0, self.seconds).max(a.clamp(0.0, self.seconds)))
    }
    /// Timeline beat of a source second of this clip (through the clip's warp map: a
    /// pinned moment appears where it plays, not where the baseline would put it).
    pub fn beat_of(&self, t: f64) -> f64 {
        self.clip.start + self.clip.warped_to(t, self.seconds) / (60.0 / self.bpm.max(1.0)) - self.clip.offset
    }
    pub fn spans(&self) -> Vec<(f64, f64)> {
        self.notes.iter().map(|n| (n.start, n.end)).collect()
    }
}

/// The semitones a clip sounds away from its source: its transposition, and an octave per
/// halving of speed when it is stretched by resampling.
/// Whether chords in a key are spelled with flats once the clip shifts it by `transpose`
/// semitones: the key is detected on the source, but the clip sounds (and its chords are named) in
/// the shifted key, so a C major source pitched up a fourth reads Bb, not A#.
fn transposed_key_uses_flats(root: u8, minor: bool, transpose: i32) -> bool {
    crate::chords::key_uses_flats((i32::from(root) + transpose).rem_euclid(12) as u8, minor)
}

pub fn clip_transpose(clip: &Clip) -> i32 {
    let speed = if clip.resample { -12.0 * clip.stretch.max(crate::model::STRETCH_MIN).log2() } else { 0.0 };
    (clip.pitch as f64 + speed).round() as i32
}

/// [`Engine::chord_analysis`] once the frames are known.
pub fn chords_of_clip(
    clip: &Clip,
    bpm: f64,
    dur: f64,
    frames: &crate::chords::ChordFrames,
    detail: crate::chords::Detail,
    flats: bool,
    model: String,
) -> crate::chords::ChordAnalysis {
    let beat_of = |t| audio_beat(clip, bpm, dur, t);
    let span = (clip.start, clip.start + clip.len);
    let transpose = clip_transpose(clip);
    let segments = crate::chords::decode(frames, clip.warped_source_span(bpm, dur), beat_of, span, detail, transpose, flats);
    crate::chords::ChordAnalysis {
        clip_id: clip.id,
        start: span.0,
        end: span.1,
        detail,
        transpose,
        flats,
        segments,
        loops: vec![],
        model,
        structure: None,
    }
}

fn audio_beat(clip: &Clip, bpm: f64, dur: f64, time: f64) -> f64 {
    clip.start + clip.warped_to(time, dur) / (60.0 / bpm.max(1.0)) - clip.offset
}

fn structure_of_clip(
    clip: &Clip,
    bpm: f64,
    dur: f64,
    model: &str,
    source: &crate::structure::SourceStructure,
) -> (crate::structure::Structure, usize) {
    use crate::structure::{Section, Structure};

    let (from, to) = (clip.start, clip.start + clip.len);
    let beat_of = |t| audio_beat(clip, bpm, dur, t);
    let first_bar = source.downbeats.partition_point(|&t| beat_of(t) < from - 1e-6);
    let downbeats =
        source.downbeats[first_bar..].iter().map(|&t| beat_of(t)).take_while(|&b| b <= to + 1e-6).map(|b| b.clamp(from, to)).collect();
    let sections = source
        .sections
        .iter()
        .filter_map(|s| {
            let start = beat_of(s.start).max(from);
            let end = beat_of(s.end).min(to);
            (end > start).then_some(Section { start, end, ..*s })
        })
        .collect();
    (Structure { model: model.to_owned(), downbeats, sections }, first_bar)
}

fn downbeat_bars(downbeats: &[f64]) -> Vec<(f64, f64)> {
    downbeats
        .windows(2)
        .filter_map(|pair| {
            let len = pair[1] - pair[0];
            (len > 1e-6).then_some((pair[0], len))
        })
        .collect()
}

/// The whole bars of the song inside beats `from..to`, as `(start, len)`.
pub fn whole_bars(sig: &crate::model::SigMap, from: f64, to: f64) -> Vec<(f64, f64)> {
    let mut out = vec![];
    let mut bar = sig.bar_at(from - 1e-6);
    if sig.beat_at_bar(bar) < from - 1e-6 {
        bar += 1.0;
    }
    loop {
        let (a, b) = (sig.beat_at_bar(bar), sig.beat_at_bar(bar + 1.0));
        if b > to + 1e-6 || out.len() > 100_000 {
            break;
        }
        out.push((a, b - a));
        bar += 1.0;
    }
    out
}

#[cfg(test)]
mod spelling_tests {
    use super::transposed_key_uses_flats;

    #[test]
    fn chords_are_spelled_for_the_key_the_clip_sounds_in() {
        // C major: sharps either way; pitched up a fourth it is F major, which uses flats
        assert!(!transposed_key_uses_flats(0, false, 0));
        assert!(transposed_key_uses_flats(0, false, 5));
        // F major pitched down a fourth is C major again; wraps below zero and past an octave
        assert!(!transposed_key_uses_flats(5, false, -5));
        assert!(transposed_key_uses_flats(0, false, 17));
        // A minor (relative of C) up a semitone: Bb minor, flats
        assert!(transposed_key_uses_flats(9, true, 1));
    }
}

#[cfg(test)]
mod voice_bake_tests {
    use super::*;
    use crate::model::{Note, Pattern};

    /// A 120 BPM project with one pattern of two lyric notes and a pattern
    /// clip on track 0 at start 4.0 (the whole pattern, offset 0). Returns
    /// (engine, the baked clip's id).
    fn voice_engine() -> (Arc<Engine>, Id) {
        let mut project = Project::empty();
        project.bpm = 120.0;
        let engine = Engine::new(project, Arc::new(crate::NoPlugins));
        let ch = 1001;
        let notes = vec![
            Note { lyric: Some("sun".into()), ..Note::new(ch, 0.0, 2.0, Some(64)) },
            Note { lyric: Some("shine".into()), ..Note::new(ch, 2.0, 3.0, Some(60)) },
        ];
        let pattern = Pattern {
            id: 501,
            name: "Verse".into(),
            color: "#c0c0c0".into(),
            ..serde_json::from_value(
                serde_json::json!({"id": 501, "name": "Verse", "color": "#c0c0c0", "len": 8.0, "minLen": 4.0, "notes": [], "channels": []}),
            )
            .unwrap()
        };
        let clip: Clip = serde_json::from_value(serde_json::json!({
            "id": 1, "track": 0, "start": 4.0, "len": 8.0, "offset": 0.0, "kind": "pat", "ref": 501,
            "muted": false, "gain": 0.0
        }))
        .unwrap();
        {
            let mut c = engine.core.lock();
            c.project.patterns.push(pattern);
            let p = c.project.patterns.last_mut().unwrap();
            p.notes = notes;
            c.project.clips.push(clip);
        }
        (engine, 1)
    }

    fn bake(first_note_sec: f64) -> VoiceBake {
        VoiceBake { samples: vec![0.1; 44100], sr: 44100, head_seconds: 0.1, first_note_sec, name: "Verse".into() }
    }

    /// The clip swaps to audio placed so the first note's grid position keeps
    /// its timeline spot (the head lead reaches before the clip), and the
    /// pattern — lyrics included — survives untouched.
    #[test]
    fn bake_swaps_the_clip_and_keeps_the_pattern() {
        let (engine, clip) = voice_engine();
        let (source, baked) = engine.bake_voice(clip, bake(2.0), None).unwrap();
        let c = engine.core.lock();
        let x = c.project.clips.iter().find(|x| x.id == baked).unwrap();
        assert_eq!(x.kind, ClipKind::Audio);
        // the first note sits at beat 4.0 = 2.0 s (120 BPM); the 0.1 s head
        // lead starts the audio at 1.9 s = beat 3.8
        let s = (x.start * 1e6).round() / 1e6;
        assert_eq!(s, 3.8);
        assert_eq!(x.len, 2.0, "1 s of audio at 120 BPM = 2 beats");
        assert_eq!(x.offset, 0.0);
        assert_eq!(x.source, source);
        let src = c.project.sources.iter().find(|s| s.id == source).unwrap();
        assert_eq!(src.name, "Verse (voice)");
        assert_eq!(src.sr, 44100);
        // the pattern is untouched (same notes, same lyrics, same pattern)
        let pat = c.project.patterns.iter().find(|p| p.id == 501).unwrap();
        assert_eq!(pat.notes.len(), 2);
        assert_eq!(pat.notes[0].lyric.as_deref(), Some("sun"));
        assert_eq!(pat.notes[1].lyric.as_deref(), Some("shine"));
    }

    /// A second clip of the same pattern keeps singing the pattern; only the
    /// baked clip changes.
    #[test]
    fn other_clips_of_the_pattern_are_untouched() {
        let (engine, clip) = voice_engine();
        {
            let mut c = engine.core.lock();
            let twin: Clip = serde_json::from_value(serde_json::json!({
                "id": 2, "track": 1, "start": 20.0, "len": 8.0, "offset": 0.0, "kind": "pat", "ref": 501,
                "muted": false, "gain": 0.0
            }))
            .unwrap();
            c.project.clips.push(twin);
        }
        engine.bake_voice(clip, bake(0.0), None).unwrap();
        let c = engine.core.lock();
        let twin = c.project.clips.iter().find(|x| x.id == 2).unwrap();
        assert_eq!(twin.kind, ClipKind::Pat, "the pattern still sings elsewhere");
        assert_eq!(twin.source, 501);
    }

    /// Guards: a stale revision and a non-pattern clip refuse before
    /// anything is written.
    #[test]
    fn stale_and_wrong_kind_refuse() {
        let (engine, clip) = voice_engine();
        let rev = engine.revision();
        assert!(engine.bake_voice(clip, bake(0.0), Some(rev + 1)).is_err());
        assert_eq!(engine.revision(), rev, "nothing was written");
        let (source, _) = engine.bake_voice(clip, bake(2.0), None).unwrap();
        assert!(engine.bake_voice(clip, bake(2.0), None).is_err(), "an audio clip refuses a voice bake");
        assert!(engine.core.lock().project.sources.iter().all(|s| s.id <= source));
        let empty = VoiceBake { samples: vec![0.0; 8], ..bake(2.0) };
        assert!(engine.bake_voice(clip, empty, None).is_err(), "a near-silent bake refuses");
    }

    /// A tempo point under the phrase moves both its start and its length:
    /// the placement converts through the tempo map, not the base BPM.
    #[test]
    fn bake_follows_the_tempo_map() {
        let (engine, clip) = voice_engine();
        {
            let mut c = engine.core.lock();
            c.project.tempo_points.push(crate::model::TempoPoint { beat: 0.0, bpm: 60.0, ramp: false });
        }
        // beat 4.0 is now 4.0 s (60 BPM); the audio starts at 3.9 s = beat 3.9
        // and lasts 1.0 s = 1 beat (the base-BPM math would say 3.8 and 2.0)
        engine.bake_voice(clip, bake(4.0), None).unwrap();
        let c = engine.core.lock();
        let x = c.project.clips.iter().find(|x| x.id == clip).unwrap();
        let s = (x.start * 1e6).round() / 1e6;
        assert_eq!(s, 3.9);
        let l = (x.len * 1e6).round() / 1e6;
        assert_eq!(l, 1.0);
    }

    /// A phrase at the song's very start trims its head lead into the clip's
    /// source offset instead of a negative visible start (PutClips refuses
    /// those); the notes keep their positions.
    #[test]
    fn a_negative_start_trims_into_the_offset() {
        let (engine, clip) = voice_engine();
        {
            let mut c = engine.core.lock();
            c.project.clips.iter_mut().for_each(|x| x.start = 0.0);
        }
        // first note at beat 0 = 0.0 s; the 0.1 s lead starts at −0.1 s
        engine.bake_voice(clip, bake(0.0), None).unwrap();
        let c = engine.core.lock();
        let x = c.project.clips.iter().find(|x| x.id == clip).unwrap();
        assert_eq!(x.start, 0.0, "the visible start stays at beat 0");
        let o = (x.offset * 1e6).round() / 1e6;
        assert_eq!(o, 0.2, "the trimmed lead is the source offset (0.1 s = 0.2 beats)");
        let l = (x.len * 1e6).round() / 1e6;
        assert_eq!(l, 1.8, "the audible part of the audio: 0.9 s = 1.8 beats");
    }

    /// One undo step restores the pattern clip; redo re-swaps the audio.
    #[test]
    fn undo_restores_the_pattern_clip() {
        let (engine, clip) = voice_engine();
        engine.bake_voice(clip, bake(2.0), None).unwrap();
        assert!(engine.undo(), "the bake is one undo step");
        {
            let c = engine.core.lock();
            let x = c.project.clips.iter().find(|x| x.id == clip).unwrap();
            assert_eq!(x.kind, ClipKind::Pat);
            assert_eq!(x.start, 4.0);
        }
        assert!(engine.redo());
        let c = engine.core.lock();
        let x = c.project.clips.iter().find(|x| x.id == clip).unwrap();
        assert_eq!(x.kind, ClipKind::Audio);
    }
}

#[cfg(test)]
mod structure_bar_tests {
    use super::*;
    use crate::structure::{Progress, Section, SectionLabel, SourceStructure, StructureModel, StructureStems};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn test_clip() -> Clip {
        serde_json::from_value(serde_json::json!({
            "id": 1, "track": 0, "start": 5.25, "len": 12.0, "offset": 4.0, "kind": "audio", "ref": 10,
            "muted": false, "gain": 0.0, "stretch": 2.0, "warp": [{ "at": 1.0, "to": 2.25 }, { "at": 3.0, "to": 6.25 }]
        }))
        .unwrap()
    }

    #[test]
    fn trims_warped_sections_and_preserves_source_bar_phase() {
        let source = SourceStructure {
            downbeats: vec![0.25, 1.0, 2.0, 3.0],
            sections: vec![Section { start: 0.0, end: 4.0, label: SectionLabel::Verse, confidence: 0.9 }],
        };
        let (mapped, first_bar) = structure_of_clip(&test_clip(), 120.0, 4.0, "test", &source);
        assert_eq!(first_bar, 1);
        assert_eq!(mapped.downbeats, [5.75, 9.75, 13.75]);
        assert_eq!((mapped.sections[0].start, mapped.sections[0].end), (5.25, 17.25));
    }

    #[derive(Default)]
    struct CountingModel {
        separates: AtomicUsize,
        analyzes: AtomicUsize,
    }

    impl StructureModel for CountingModel {
        fn name(&self) -> &'static str {
            "test"
        }
        fn separate(&self, _: &crate::sources::Audio, _: &Progress<'_>) -> Result<Arc<StructureStems>, String> {
            self.separates.fetch_add(1, Ordering::Relaxed);
            Ok(Arc::new(std::array::from_fn(|_| vec![0.0])))
        }
        fn analyze(&self, _: &StructureStems, _: &Progress<'_>) -> Result<SourceStructure, String> {
            self.analyzes.fetch_add(1, Ordering::Relaxed);
            Ok(SourceStructure { downbeats: vec![], sections: vec![] })
        }
    }

    #[test]
    fn reuses_full_source_stems_and_invalidates_on_audio_replacement() {
        use crate::sources::Audio;
        let engine = Engine::new(Project::sketch(), Arc::new(crate::NoPlugins));
        let clip = test_clip();
        let audio = || Arc::new(Audio::from_stereo(vec![0.0; 2], 44100, 2));
        let original = audio();
        engine.core.lock().sources.insert(clip.source, original.clone());
        let model = Arc::new(CountingModel::default());
        engine.set_structure_model(model.clone());
        let stems = || Arc::new(std::array::from_fn(|_| vec![0.0]));
        engine.cache_structure_stems(&clip, &original, stems());
        for _ in 0..2 {
            engine.source_structure(&clip, &|_, _| true).unwrap();
        }
        assert_eq!(model.separates.load(Ordering::Relaxed), 0);
        assert_eq!(model.analyzes.load(Ordering::Relaxed), 1);

        engine.core.lock().sources.insert(clip.source, audio());
        engine.cache_structure_stems(&clip, &original, stems()); // A stale extraction just completed.
        engine.source_structure(&clip, &|_, _| true).unwrap();
        assert_eq!(model.separates.load(Ordering::Relaxed), 1);
        assert_eq!(model.analyzes.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn bars_follow_two_consecutive_detected_downbeats() {
        let actual = super::downbeat_bars(&[1.25, 5.5, 9.5, 13.25]);
        assert_eq!(actual, [(1.25, 4.25), (5.5, 4.0), (9.5, 3.75)]);
        assert!(super::downbeat_bars(&[1.25]).is_empty());
    }
}

/// (key root and minor, the scale's seven offsets, whether the key was inferred)
pub(super) type HarmonyKey = ((u8, bool), [u8; 7], bool);

/// The key a harmonization uses and the scale whose chords are diatonic: a picked key; else the
/// project's key and scale (a modal scale keeps its own chords; a narrower scale, pentatonic or
/// blues, borrows its family's full one); else `heard` (what the song sounds in), else the
/// melody's own key. The last is true when the key was not given (picked or set).
pub(super) fn harmony_key(
    p: &Project,
    key_choice: crate::harmonize::KeyChoice,
    melody: &[crate::harmonize::MelodyNote],
    heard: Option<(u8, bool)>,
) -> Result<HarmonyKey, EngineError> {
    use crate::harmonize::{KeyChoice, MAJOR_OFFSETS, MINOR_OFFSETS};
    let mask = crate::pitch::scale_mask(p.scale);
    let seven: [u8; 7] =
        std::array::from_fn(|d| (0..12u16).filter(|k| mask & (1 << k) != 0).nth(d).map(|k| k as u8).unwrap_or(MAJOR_OFFSETS[d]));
    let scale_ok = (0..12u16).filter(|k| mask & (1 << k) != 0).count() == 7;
    let family = crate::project_key::mode_of(p.scale);
    let plain = |minor: bool| if minor { MINOR_OFFSETS } else { MAJOR_OFFSETS };
    Ok(match (key_choice, p.key) {
        (KeyChoice::Pick { root, minor }, _) => ((root % 12, minor), plain(minor), false),
        (KeyChoice::Project, Some(root)) => {
            let minor = family.unwrap_or(false);
            ((root % 12, minor), if scale_ok { seven } else { plain(minor) }, false)
        }
        _ => {
            let k = heard
                .or_else(|| crate::harmonize::infer_key(melody))
                .ok_or_else(|| EngineError::Msg("harmonize: the melody's key is unclear — pick one".into()))?;
            (k, plain(k.1), true)
        }
    })
}
