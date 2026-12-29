//! Offline rendering: plain renders, stems, bounce, export in place and stem
//! extraction, plus pattern- and stem-scoped project projections.

use super::*;

/// Normal-priority offline work yields to any active live transport, including an armed
/// take, a monitored input, and a pattern preview. A bounded pause never changes what is rendered.
#[derive(Clone, Copy, Debug, PartialEq)]
struct OfflineBudget {
    live: bool,
    load: f32,
}

impl OfflineBudget {
    fn delay_ms(self) -> u64 {
        if !self.live {
            0
        } else if !self.load.is_finite() || self.load >= 0.85 {
            12
        } else if self.load >= 0.65 {
            6
        } else {
            1
        }
    }
    fn pause(self) {
        let ms = self.delay_ms();
        if ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
    }
}

impl Engine {
    /// Both the control-side intent (before a Play/Record command reaches the device) and
    /// the currently published callback state matter. Never wait on a busy control mutex
    /// just to decide the offline pool size: err on the side of protecting the live thread.
    fn offline_budget(&self) -> OfflineBudget {
        let conservative = OfflineBudget { live: true, load: 1.0 };
        let Some(c) = self.core.try_lock() else { return conservative };
        if c.wires.is_none() {
            return OfflineBudget { live: false, load: 0.0 };
        }
        let intended = c.transport.playing || c.transport.rec || c.transport.monitor || c.pat_loop.is_some() || c.take.is_some();
        drop(c);
        let Some(shared) = self.shared.try_lock() else { return conservative };
        let live = intended
            || shared.playing.load(Relaxed)
            || shared.recording.load(Relaxed)
            || shared.finishing_take.load(Relaxed)
            || shared.pat_beat() >= 0.0;
        OfflineBudget { live, load: shared.cpu() }
    }

    /// Beat range the UI and CLI use for a song or loop bounce.
    ///
    /// `song` is always `0..song_end`. `loop` uses the project's loop when one
    /// exists; otherwise it falls back to the song so a missing loop never yields
    /// an empty range.
    pub fn export_range(project: &Project, use_loop: bool) -> (f64, f64) {
        if use_loop {
            if let Some(l) = project.loop_range {
                if l.b > l.a {
                    return (l.a, l.b);
                }
            }
        }
        (0.0, project.song_end())
    }

    /// Renders `[from, to)` beats (plus `tail` seconds) of the current project to
    /// interleaved stereo at `sample_rate`, independently of the live device.
    /// Test support: marks a clip's warp render as failed — the failed cache a real
    /// background failure leaves behind. Not part of the public surface.
    #[doc(hidden)]
    pub fn debug_fail_warp_render(&self, clip_id: Id) {
        let mut c = self.core.lock();
        let Some(clip) = c.project.clips.iter().find(|x| x.id == clip_id).cloned() else {
            return;
        };
        let bpm = c.project.bpm;
        if let Some(Err(job)) = c.sources.stretch_request(&clip, false, bpm) {
            c.sources.put_stretch(job.key, Err("injected failure".into()));
        }
    }

    pub fn render(&self, from: f64, to: f64, tail: f64, sample_rate: u32) -> Result<Vec<f32>, EngineError> {
        self.render_cancelable(from, to, tail, sample_rate, &AtomicBool::new(false))
    }

    /// Same as [`Self::render`], but returns [`EngineError::Cancelled`] as soon as
    /// `cancel` is set. Checked between DSP blocks so a long bounce can stop without
    /// waiting for the whole file.
    pub fn render_cancelable(&self, from: f64, to: f64, tail: f64, sample_rate: u32, cancel: &AtomicBool) -> Result<Vec<f32>, EngineError> {
        self.render_export(None, from, to, RenderTail::Seconds(tail), sample_rate, cancel)
    }

    /// The mixer inserts a stem export writes a file for, in mixer order: every insert except the
    /// master that is not muted and has something routed into it (a track with an unmuted clip, or a
    /// channel sent to it). Like FL Studio's *Split mixer tracks*, unused and muted inserts are left
    /// out; a candidate that still renders silent is dropped by the caller.
    pub fn stem_inserts(project: &Project) -> Vec<(Id, String)> {
        let playing: Vec<Id> = project
            .inserts
            .iter()
            .filter(|m| m.id != 0 && !m.muted)
            .filter(|m| {
                let on_track = project.tracks.iter().enumerate().any(|(i, t)| {
                    !t.muted && project.clips.iter().any(|c| c.track as usize == i && !c.muted && project.clip_insert(c) == m.id)
                });
                let on_channel = project
                    .channels
                    .iter()
                    .any(|c| !c.mute && (c.insert == Some(m.id) || crate::dsp::suite::cstudio::part_out_ids(c).any(|id| id == m.id)));
                on_track || on_channel
            })
            .map(|m| m.id)
            .collect();
        // a bus has nothing of its own: it has a stem when something playing is routed into it
        project
            .inserts
            .iter()
            .filter(|m| m.id != 0 && !m.muted && playing.iter().any(|&src| crate::routing::reaches(project, src, m.id)))
            .map(|m| (m.id, m.name.clone()))
            .collect()
    }

    /// Renders insert `insert` alone as a stem: what it plays after its own effects, fader, pan and
    /// width, before the master (the master's effects, fader, pan and width are skipped). Same range,
    /// tail, sample rate and delay compensation as [`Self::render`], so every stem lines up with the
    /// others and with the mix. Mute is respected (a muted track or channel stays silent); solo is
    /// ignored, so a soloed insert does not silence the other stems.
    pub fn render_stem(
        &self,
        insert: Id,
        from: f64,
        to: f64,
        tail: f64,
        sample_rate: u32,
        cancel: &AtomicBool,
    ) -> Result<Vec<f32>, EngineError> {
        self.render_export(Some(insert), from, to, RenderTail::Seconds(tail), sample_rate, cancel)
    }

    /// Render a mix or stem, optionally keeping the effect state from a previous loop pass.
    pub fn render_export(
        &self,
        stem: Option<Id>,
        from: f64,
        to: f64,
        tail: RenderTail,
        sample_rate: u32,
        cancel: &AtomicBool,
    ) -> Result<Vec<f32>, EngineError> {
        self.render_export_with(stem, from, to, tail, sample_rate, cancel, &mut |_| {})
    }

    /// [`Self::render_export`] that reports its progress to `progress` after every block.
    #[allow(clippy::too_many_arguments)]
    pub fn render_export_with(
        &self,
        stem: Option<Id>,
        from: f64,
        to: f64,
        tail: RenderTail,
        sample_rate: u32,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(RenderProgress),
    ) -> Result<Vec<f32>, EngineError> {
        self.render_bounce(stem, None, from, to, tail, sample_rate, cancel, progress)
    }

    /// [`Self::render_export_with`] of one pattern alone (`pattern`: FL Studio's pattern export,
    /// what PAT mode plays) or of the song (`None`). See [`pattern_project`] for what a pattern
    /// bounce hears; [`Self::pattern_range`] is its range. The project itself is not changed.
    #[allow(clippy::too_many_arguments)]
    pub fn render_bounce(
        &self,
        stem: Option<Id>,
        pattern: Option<Id>,
        from: f64,
        to: f64,
        tail: RenderTail,
        sample_rate: u32,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(RenderProgress),
    ) -> Result<Vec<f32>, EngineError> {
        self.render_bounce_report(stem, pattern, from, to, tail, sample_rate, cancel, progress).map(|r| r.0)
    }

    /// [`Self::render_bounce`] with how its tail ended ([`TailReport`]).
    #[allow(clippy::too_many_arguments)]
    pub fn render_bounce_report(
        &self,
        stem: Option<Id>,
        pattern: Option<Id>,
        from: f64,
        to: f64,
        tail: RenderTail,
        sample_rate: u32,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(RenderProgress),
    ) -> Result<(Vec<f32>, TailReport), EngineError> {
        if let Some(id) = pattern {
            if !self.core.lock().project.patterns.iter().any(|p| p.id == id) {
                return Err(EngineError::Msg(format!("no pattern {id}")));
            }
        }
        let scope = move |p: Project| {
            let p = match pattern {
                // a pattern bounce plays at one constant tempo, the base BPM (like PAT mode):
                // the song's map would apply to pattern-local beats
                Some(id) => {
                    let mut p = pattern_project(p, id);
                    p.tempo_points.clear();
                    p
                }
                None => p,
            };
            match stem {
                Some(id) => stem_project(p, id),
                None => p,
            }
        };
        self.render_scoped(&scope, from, to, tail, sample_rate, cancel, progress, None)
    }

    /// How long [`Self::render_bounce`] of `from..to` plays before its tail, in seconds: the
    /// song walks its tempo map, a pattern plays at the base BPM.
    pub fn bounce_seconds(&self, pattern: Option<Id>, from: f64, to: f64) -> f64 {
        let p = self.project();
        if pattern.is_some() {
            return (to - from).max(0.0) * 60.0 / p.bpm;
        }
        super::tempo::TempoMap::compile(&p.tempo_points, p.bpm).seconds_between(from, to)
    }

    /// The mix assistant over `[from, to)` beats, offline (what a live run reports after playing
    /// that span once): renders the project at 48 kHz and analyses every insert. For the CLI and
    /// the agent API, where no stream is running.
    pub fn masking_scan(&self, from: f64, to: f64, cancel: &AtomicBool) -> Result<Vec<crate::masking::Collision>, EngineError> {
        self.listen_scan(from, to, cancel).map(|d| d.collisions())
    }

    /// One offline listen over `from`..`to`: what collides (as [`Self::masking_scan`]) and each
    /// insert's loudness while it sounds ([`crate::masking::Detector::levels`]).
    #[allow(clippy::type_complexity)]
    pub fn mix_scan(
        &self,
        from: f64,
        to: f64,
        cancel: &AtomicBool,
    ) -> Result<(Vec<crate::masking::Collision>, Vec<(Id, f32)>), EngineError> {
        self.listen_scan(from, to, cancel).map(|d| (d.collisions(), d.levels()))
    }

    /// One offline listen over `from`..`to`, as the detector that heard it: collisions, levels and
    /// single sounds that are muddy or harsh ([`crate::masking::Detector::spots`]).
    pub fn listen_scan(&self, from: f64, to: f64, cancel: &AtomicBool) -> Result<crate::masking::Detector, EngineError> {
        let mut d = crate::masking::Detector::new(48000.0);
        self.render_scoped(&|p| p, from, to, RenderTail::Seconds(0.0), 48000, cancel, &mut |_| {}, Some(&mut d))?;
        Ok(d)
    }

    /// What reaches effect `fx_id` over the whole song (`0..song_end`, 2 s of tail): the project
    /// with that effect and everything after it on its insert taken out, the insert's fader,
    /// pan and width at unity (they come after the effects in the chain). On the master that is
    /// the mix; on another insert its stem as the effect hears it. Interleaved stereo at 48 kHz.
    pub fn render_fx_input(
        &self,
        fx_id: Id,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(RenderProgress),
    ) -> Result<Vec<f32>, EngineError> {
        let (insert, end) = {
            let c = self.core.lock();
            let insert = c.project.find_fx(fx_id).map(|(m, _)| m.id).ok_or_else(|| EngineError::Msg(format!("no effect {fx_id}")))?;
            (insert, c.project.song_end())
        };
        if end <= 0.0 {
            return Err(EngineError::Msg("the song is empty: there is nothing to listen to".into()));
        }
        let scope = move |p: Project| {
            let mut p = if insert == 0 { p } else { stem_project(p, insert) };
            if let Some(m) = p.inserts.iter_mut().find(|m| m.id == insert) {
                // inside a rack: its chain alone, up to the effect
                if let Some(at) = m.fx.iter().position(|f| f.inner().any(|x| x.id == fx_id)) {
                    m.fx.truncate(at + 1);
                    let f = &mut m.fx[at];
                    (f.mix, f.bypass) = (1.0, false);
                    let r = f.rack.as_mut().expect("it holds the effect");
                    r.chains.retain(|c| c.fx.iter().any(|x| x.id == fx_id));
                    for c in &mut r.chains {
                        (c.vol, c.pan, c.muted) = (crate::model::VOL_UNITY, 0.0, false);
                        c.fx.truncate(c.fx.iter().position(|x| x.id == fx_id).unwrap_or(0));
                    }
                } else if let Some(at) = m.fx.iter().position(|f| f.id == fx_id) {
                    m.fx.truncate(at);
                }
                m.vol = crate::model::VOL_UNITY;
                m.pan = 0.0;
                m.width = 1.0;
                m.muted = false;
            }
            p
        };
        self.render_scoped(&scope, 0.0, end, RenderTail::Seconds(2.0), 48000, cancel, progress, None).map(|r| r.0)
    }

    /// The Master's assistant on effect `fx_id` (`mastering::listen`): renders what reaches it
    /// over the whole song, then measures and sets it. `target`: index into
    /// `dsp::master::TARGETS` (`None` = the effect's own Target). Read-only: the caller applies
    /// the returned params and report with `PutFx`.
    pub fn master_listen(
        &self,
        fx_id: Id,
        target: Option<usize>,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(f32),
    ) -> Result<crate::mastering::Listened, EngineError> {
        // a Crest in Legacy Master listens as the Master it plays (its `c.mst.` rows)
        let (params, own_target, crest) = {
            let c = self.core.lock();
            let (_, fx) = c.project.find_fx(fx_id).ok_or_else(|| EngineError::Msg(format!("no effect {fx_id}")))?;
            let crest = fx.kind == FxKind::Crest && crate::dsp::suite::studio::classic_kind(fx) == Some(FxKind::Master);
            let params = if crest {
                crate::dsp::suite::studio::classic_fx(fx, FxKind::Master).params
            } else if fx.kind == FxKind::Master {
                fx.params.clone()
            } else {
                return Err(EngineError::Msg(format!("effect {fx_id} is not a Master")));
            };
            let own_target = params.get("target").copied().unwrap_or(1.0).round().max(0.0) as usize;
            (params, own_target, crest.then(|| fx.params.clone()))
        };
        // the render is the first ~40 % of the work, the assistant's own renders the rest
        let mut on_render = |r: RenderProgress| {
            if let RenderProgress::Rendering { done, total, .. } = r {
                progress(0.4 * done as f32 / total.max(1) as f32);
            }
        };
        let x = self.render_fx_input(fx_id, cancel, &mut on_render)?;
        let (l, r): (Vec<f32>, Vec<f32>) = x.as_chunks::<2>().0.iter().map(|f| (f[0], f[1])).unzip();
        let mut got =
            crate::mastering::listen(&l, &r, 48000.0, &params, target.unwrap_or(own_target), cancel, &mut |p| progress(0.4 + 0.6 * p))
                .map_err(|e| if e == "cancelled" { EngineError::Cancelled } else { EngineError::Msg(e) })?;
        if let Some(mut all) = crest {
            let prefix = crate::dsp::suite::studio::classic_prefix(FxKind::Master).unwrap_or_default();
            for (k, v) in std::mem::take(&mut got.params) {
                all.insert(format!("{prefix}{k}"), v);
            }
            got.params = all;
        }
        Ok(got)
    }

    /// Beat range of a pattern export: the whole pattern from its first beat (`None`: no such pattern).
    pub fn pattern_range(project: &Project, pattern: Id) -> Option<(f64, f64)> {
        project.patterns.iter().find(|p| p.id == pattern).map(|p| (0.0, p.len.max(p.bar)))
    }

    /// Renders what `scope` makes of the current project (a stem, the selected clips alone …).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_scoped(
        &self,
        scope: &dyn Fn(Project) -> Project,
        from: f64,
        to: f64,
        tail: RenderTail,
        sample_rate: u32,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(RenderProgress),
        mask: Option<&mut crate::masking::Detector>,
    ) -> Result<(Vec<f32>, TailReport), EngineError> {
        self.render_projection(
            |c| {
                self.snapshot_plugin_states(&mut c.project);
                Ok((scope(c.project.clone()), None))
            },
            from,
            to,
            tail,
            sample_rate,
            cancel,
            progress,
            mask,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_projection(
        &self,
        project: impl FnOnce(&mut Core) -> Result<(Project, Option<(String, Arc<crate::keys::KeysBank>)>), EngineError>,
        from: f64,
        to: f64,
        tail: RenderTail,
        sample_rate: u32,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(RenderProgress),
        mut mask: Option<&mut crate::masking::Detector>,
        audition: bool,
    ) -> Result<(Vec<f32>, TailReport), EngineError> {
        if !from.is_finite() || !to.is_finite() || to <= from {
            return Err(EngineError::Msg("render range must be finite and `to` must be after `from`".into()));
        }
        if sample_rate < 8000 {
            return Err(EngineError::Msg("sample rate must be at least 8000 Hz".into()));
        }
        if cancel.load(Relaxed) {
            return Err(EngineError::Cancelled);
        }
        let (project, mut store_snapshot, stretches, takes, keys, mut smp_ready, smp_jobs, held) = {
            let mut guard = self.core.lock();
            let c = &mut *guard;
            let (project, piano) = project(c)?;
            let mut map = HashMap::new();
            let mut stretches = vec![];
            let bpm = project.bpm;
            for clip in &project.clips {
                if clip.kind == ClipKind::Audio {
                    // a warp render that already failed (cached) would play unwarped here:
                    // the bounce refuses instead of exporting the wrong timing silently
                    if c.sources.warp_render_failed(clip, false, bpm) {
                        return Err(EngineError::Msg(format!(
                            "clip {}: its warp markers could not be rendered, so the bounce would not match what you hear — clear the markers or retry the render first",
                            clip.id
                        )));
                    }
                    match c.sources.stretch_request(clip, false, bpm) {
                        Some(Ok(a)) => {
                            map.insert(clip.id, a);
                        }
                        Some(Err(job)) => stretches.push((clip.id, job)),
                        None => {}
                    }
                }
            }
            let mut audio = comp_audio(&c.sources, &project.comps);
            audio.extend(sample_audio(&c.sources, &project.channels));
            // samplers fitted to the tempo at their own pitch: the stretches that are ready, and
            // the ones to render here (a job already in the background is rendered here too)
            let mut smp_ready = HashMap::new();
            let mut smp_jobs = vec![];
            for ch in &project.channels {
                let ChannelSrc::Sample { source, sampler, slices, .. } = &ch.src else { continue };
                if !slices.is_empty() {
                    continue;
                }
                match c.sources.sampler_stretch_request(*source, sampler, bpm) {
                    Some(Ok(x)) => {
                        smp_ready.insert(ch.id, x);
                    }
                    Some(Err(Some(job))) => smp_jobs.push((ch.id, job)),
                    // the background renderer is on it: the export renders the same part itself
                    Some(Err(None)) => smp_jobs.extend(c.sources.sampler_stretch_job(*source, sampler, bpm).map(|j| (ch.id, j))),
                    None => {}
                }
            }
            let mut keys = c.keys.clone();
            if let Some((id, bank)) = piano {
                keys.insert(id, bank);
            }
            // Chop zone maps' recordings held as stream files: the bounce reads the files
            let held = c.sources.held_files(project.channels.iter().flat_map(crate::dsp::suite::cstudio::multi_sources));
            (project, map, stretches, audio, keys, smp_ready, smp_jobs, held)
        };
        // time-stretches nobody played yet are rendered here, without holding the project
        let mut rendered: HashMap<crate::sources::StretchKey, (Arc<Audio>, f64)> = HashMap::new();
        let stretch_total = stretches.len() + smp_jobs.len();
        for (i, (clip_id, job)) in stretches.into_iter().enumerate() {
            progress(RenderProgress::Preparing { done: i, total: stretch_total });
            if cancel.load(Relaxed) {
                return Err(EngineError::Cancelled);
            }
            if !audition {
                self.offline_budget().pause();
            }
            let got = match rendered.get(&job.key) {
                Some(x) => x.clone(),
                None => {
                    let r = crate::sources::render_stretch(&job);
                    let got = match &r {
                        Ok(a) => (a.clone(), job.rate),
                        // a warp render that failed would export the wrong timing
                        // silently: the bounce refuses instead of guessing
                        Err(e) if !job.anchors.is_empty() => {
                            return Err(EngineError::Msg(format!("clip {clip_id}: its warp markers could not be rendered: {e}")));
                        }
                        Err(_) => (job.audio.clone(), job.fallback_rate),
                    };
                    self.core.lock().sources.put_stretch(job.key, r);
                    rendered.insert(job.key, got.clone());
                    got
                }
            };
            store_snapshot.insert(clip_id, got);
        }
        let mut smp_rendered: HashMap<crate::sources::StretchKey, Option<Arc<Audio>>> = HashMap::new();
        let first = stretch_total - smp_jobs.len();
        for (i, (ch, job)) in smp_jobs.into_iter().enumerate() {
            progress(RenderProgress::Preparing { done: first + i, total: stretch_total });
            if cancel.load(Relaxed) {
                return Err(EngineError::Cancelled);
            }
            if !audition {
                self.offline_budget().pause();
            }
            let got = match smp_rendered.get(&job.key) {
                Some(x) => x.clone(),
                None => {
                    let r = crate::sources::render_stretch(&job);
                    let got = r.as_ref().ok().cloned();
                    // a failed stretch plays resampled, as it does live
                    self.core.lock().sources.put_stretch(job.key, r);
                    smp_rendered.insert(job.key, got.clone());
                    got
                }
            };
            if let Some(a) = got {
                smp_ready.insert(ch, (a, job.ratio));
            }
        }
        let sr = sample_rate as f32;
        let block = 512;
        let (mut cmd_tx, cmd_rx) = rtrb::RingBuffer::<Cmd>::new(64 + project.channels.len());
        let (gb_tx, mut gb_rx) = rtrb::RingBuffer::<Garbage>::new(64);
        let (rec_tx, _rec_rx) = rtrb::RingBuffer::<f32>::new(16);
        let mut taps = Taps { input: vec![], output: vec![] };
        let mut keep = vec![];
        for _ in 0..WATCH_SLOTS {
            let (a, b) = rtrb::RingBuffer::<f32>::new(16);
            let (c2, d) = rtrb::RingBuffer::<f32>::new(16);
            taps.input.push(a);
            taps.output.push(c2);
            keep.push((b, d));
        }
        let shared = Arc::new(Shared::new());
        shared.parts.set_off(self.shared.lock().parts.all_off());
        let mut rt = Rt::new(sr, block, cmd_rx, gb_tx, shared, taps, rec_tx);
        let mut mask_rx = vec![];
        if let Some(d) = mask.as_deref_mut() {
            d.configure(&project);
            let mut tx = vec![];
            for _ in 0..project.inserts.len() {
                let (a, b) = rtrb::RingBuffer::<f32>::new(block * 2);
                tx.push(a);
                mask_rx.push(b);
            }
            rt.set_mask_taps(tx);
        }
        rt.set_skip_silent(self.skip_silent.load(Relaxed));
        // An audition keeps its existing single-source path. Offline jobs never request
        // realtime priority; defer creating their pool until a stopped, disarmed stream.
        let offline_threads = self.render_workers.load(Relaxed);
        let mut offline_pool_ready = false;
        // a plugin instance of this render that fails away from it (in its own process) fails the render
        let watch = crate::processor::OfflineWatch::start();
        let mut errs = HashMap::new();
        let mut hosted = HashMap::new();
        // plugin instruments: the render's own instances, from the saved state, in offline mode
        // (a frozen channel plays nothing: its consolidated clip is what is heard). Made before
        // the graph, which has to know how late they are
        let mut plugs = vec![];
        for ch in project.channels.iter().filter(|c| !c.frozen) {
            if let ChannelSrc::Plugin { plugin } = &ch.src {
                if !audition {
                    self.offline_budget().pause();
                }
                match self.factory.create_instrument(ch.id, plugin, sr, block, false) {
                    Ok(inst) => {
                        hosted.insert(ch.id, inst.latency_samples());
                        plugs.push((ch.id, inst));
                    }
                    Err(e) if audition => {
                        return Err(EngineError::Msg(format!("could not audition instrument '{}': {e}", plugin.name)));
                    }
                    Err(e) => log::warn!("render: plugin instrument '{}' is silent: {e}", plugin.name),
                }
            }
        }
        if !audition {
            self.offline_budget().pause();
        }
        let graph = build_graph(&project, &HashMap::new(), sr, block, &*self.factory, false, &mut errs, &mut hosted, &mut HashSet::new());
        // the offline render is the song itself: a live tweak's override does not apply to it,
        // and neither do the app-level global bindings (a render has no controller, no selection)
        let mut tl = build_timeline(
            &project,
            &project.cc_maps,
            None,
            &mut |clip| store_snapshot.get(&clip.id).cloned(),
            &takes,
            &HashMap::new(),
            &keys,
            &HashSet::new(),
            &smp_ready,
        );
        let wrap = matches!(tail, RenderTail::Wrap);
        let decay = matches!(tail, RenderTail::Decay { .. });
        tl.loop_range = wrap.then_some((from, to));
        tl.song_end = TOTAL_BEATS;
        let _ = cmd_tx.push(Cmd::Graph(Box::new(graph)));
        let routes = super::graph::resonator_routes(&project);
        if !routes.is_empty() {
            let _ = cmd_tx.push(Cmd::ResFx(super::graph::make_resonator_fx(&routes, &[], sr, block)));
        }
        // the render's own Link bus: a Leader's chords reach its Followers here too
        let link = Arc::new(crate::dsp::suite::keystone::LinkBus::default());
        for ch in &project.channels {
            if !audition {
                self.offline_budget().pause();
            }
            // a Chop instance: the render's own, its data worked out here
            if let Some(v) = crate::dsp::suite::cstudio::full(ch) {
                let src = ch.sample_source().unwrap_or_default();
                if let (false, Some(a)) = (ch.frozen, takes.get(&src)) {
                    let v = crate::dsp::suite::cstudio::values(v, Some(&project));
                    let peak = project.sources.iter().find(|s| s.id == src).map(|s| s.peak_db);
                    // the song plays only its own keys: Purge keeps them; offline, streams never drop out
                    let plan = crate::dsp::suite::cstudio::plan(&project, ch, &[0; 2], true);
                    let rec = |id| {
                        use crate::dsp::suite::chop::multi::Recording;
                        match held.get(&id) {
                            Some(f) => Some(Recording::Frames(f.clone())),
                            None => takes.get(&id).cloned().map(Recording::Audio),
                        }
                    };
                    let d =
                        crate::dsp::suite::cstudio::build_data_held(ch, a.clone(), &v, project.bpm, peak, &plan, &rec).unwrap_or_default();
                    let inst = crate::dsp::suite::cstudio::create(&v, d, sr, block);
                    let _ = cmd_tx.push(Cmd::PlugAdd(crate::dsp::suite::kstudio::instance(ch.id, inst, block, &project, &link)));
                }
                continue;
            }
            // Grove: the render's own instance
            if let Some(v) = crate::dsp::suite::gstudio::full(ch) {
                if !ch.frozen {
                    let x = crate::dsp::suite::gstudio::values(v, Some(&project));
                    let inst = crate::dsp::suite::gstudio::create(&x, project.bpm, sr, block);
                    let mut pi = crate::dsp::suite::kstudio::instance(ch.id, inst, block, &project, &link);
                    pi.input = v.input;
                    let _ = cmd_tx.push(Cmd::PlugAdd(pi));
                }
                continue;
            }
            // Pulse: the render's own instance
            if let Some(v) = crate::dsp::suite::pstudio::full(ch) {
                if !ch.frozen {
                    let x = crate::dsp::suite::pstudio::values(v, Some(&project));
                    let loaded = v
                        .samples
                        .iter()
                        .filter_map(|(l, s)| takes.get(s).map(|a| (*l as usize, crate::dsp::suite::pstudio::lane_data(a.clone()))))
                        .collect();
                    let mut inst = crate::dsp::suite::pstudio::create(&x, crate::dsp::suite::pstudio::bank(v), loaded, sr, block);
                    let _ = inst.swap_data(crate::dsp::suite::pstudio::user_groove(v));
                    let _ = cmd_tx.push(Cmd::PlugAdd(crate::dsp::suite::kstudio::instance(ch.id, inst, block, &project, &link)));
                }
                continue;
            }
            // Vertex's Full engine: the render's own instance (a frozen channel plays its clip)
            if let Some(v) = crate::dsp::suite::vstudio::full(ch) {
                if !ch.frozen {
                    let (x, layer) = crate::dsp::suite::vstudio::sent(v, &project);
                    let mut inst = crate::dsp::suite::vstudio::create_layered(ch.id, &x, layer.as_deref(), sr, block);
                    for d in crate::dsp::suite::vstudio::suite_slots(&x, &project, sr) {
                        let _ = inst.swap_data(d);
                    }
                    for d in crate::dsp::suite::vstudio::files_data(v, &|s| takes.get(&s).cloned()) {
                        let _ = inst.swap_data(d);
                    }
                    let mut pi = crate::dsp::suite::kstudio::instance(ch.id, inst, block, &project, &link);
                    pi.input = v.input;
                    let _ = cmd_tx.push(Cmd::PlugAdd(pi));
                }
                continue;
            }
            // a Synth channel with a Keystone: its synth as an instrument, Keystone in front
            if let Some(patch) = crate::dsp::suite::kstudio::synth_patch(ch, &project) {
                if !ch.frozen {
                    let inst = Box::new(crate::dsp::suite::kstudio::SynthInstrument::new(crate::poly::SynthInst::new(ch.id, patch, sr)));
                    let _ = cmd_tx.push(Cmd::PlugAdd(crate::dsp::suite::kstudio::instance(ch.id, inst, block, &project, &link)));
                }
                continue;
            }
            let patch = match &ch.src {
                ChannelSrc::Synth { synth } => crate::poly::params::resolve(synth),
                ChannelSrc::Hybrid { hybrid } => crate::poly::params::resolve_hybrid(hybrid),
                _ => continue,
            };
            let _ = cmd_tx.push(Cmd::SynthAdd(Box::new(crate::poly::SynthInst::new(ch.id, patch, sr))));
        }
        for (id, inst) in plugs {
            let _ = cmd_tx.push(Cmd::PlugAdd(crate::dsp::suite::kstudio::instance(id, inst, block, &project, &link)));
        }
        let _ = cmd_tx.push(Cmd::Timeline(Box::new(tl)));
        let _ = cmd_tx.push(Cmd::Play { from, count_in: 0.0, rec: false, rec_loop: false });
        // the render walks the tempo map: the duration is the map's integral over the range
        // (a constant project compiles to one point, so nothing changes for it)
        let tempo = super::tempo::TempoMap::compile(&project.tempo_points, project.bpm);
        let duration = tempo.seconds_between(from, to);
        let play_frames = (duration * f64::from(sample_rate)) as usize;
        let (frames, warmup) = match tail {
            // Same nearest-sample period as a wrapped bounce, no warmup, plus the tail asked for
            // (a chord audition asks for none; a sound audition keeps its release).
            RenderTail::Seconds(tail) if audition => (((duration + tail.max(0.0)) * f64::from(sample_rate)).round() as usize, 0),
            RenderTail::Seconds(tail) | RenderTail::Decay { max: tail } => {
                (((duration + tail.max(0.0)) * f64::from(sample_rate)) as usize, 0)
            }
            RenderTail::Wrap => {
                let period = (duration * f64::from(sample_rate)).round() as usize;
                if period == 0 {
                    return Err(EngineError::Msg("loop is shorter than one sample".into()));
                }
                (period, period)
            }
        };
        // plugin delay compensation delays everything by `pdc` frames: render that much
        // longer and drop it from the front, so the file starts on `from` and the last
        // `pdc` frames of the song are not cut off
        let pdc = playback_latency_with(&project, sr, &hosted);
        let too_long = || EngineError::Msg("render is too long".into());
        let discard = warmup.checked_add(pdc).ok_or_else(too_long)?;
        // the silence that ends a decaying tail outlasts the gap before the first echo of the
        // longest chain of delays the project could form (each up to MAX_DELAY_S). A decay may
        // render up to that much past its limit, only to hear whether its sound has ended:
        // what plays there is never kept (the file ends on the last audible frame, and at
        // most at the limit)
        let hold = if decay { (decay_hold_s(&project) * f64::from(sample_rate)) as usize } else { 0 };
        let total = frames.checked_add(discard).and_then(|t| t.checked_add(hold)).ok_or_else(too_long)?;
        let mut out = Vec::new();
        out.try_reserve_exact(frames.checked_add(hold).and_then(|f| f.checked_mul(2)).ok_or_else(too_long)?).map_err(|_| too_long())?;
        let mut l = vec![0f32; block];
        let mut r = vec![0f32; block];
        let mut done = 0;
        let mut stopped = false;
        let mut ended_on_silence = false;
        let mut quiet = 0usize;
        let beat_at = |done: usize| {
            let rendered = done.saturating_sub(pdc);
            let at = if wrap { rendered % frames } else { rendered };
            if tempo.is_constant() {
                // the effective tempo of the compiled map (a beat-0 point can differ from
                // the project's base BPM), and seconds → beats is ×bpm/60
                from + at as f64 / f64::from(sample_rate) * (tempo.bpm_at(from) / 60.0)
            } else {
                // the seconds position inside the (possibly wrapped) pass → the beat
                tempo.beat_at(tempo.seconds_between(0.0, from) + at as f64 / f64::from(sample_rate))
            }
        };
        let peak_of = |l: &[f32], r: &[f32]| l.iter().chain(r).fold(0f32, |m, x| if x.abs() > m { x.abs() } else { m });
        let keep = |out: &mut Vec<f32>, at: usize, l: &[f32], r: &[f32]| {
            for i in discard.saturating_sub(at)..l.len() {
                out.push(l[i]);
                out.push(r[i]);
            }
        };
        while done < total {
            if cancel.load(Relaxed) {
                return Err(EngineError::Cancelled);
            }
            if !audition {
                let budget = self.offline_budget();
                if !budget.live && !offline_pool_ready {
                    rt.set_offline_workers(offline_threads);
                    offline_pool_ready = true;
                }
                // No worker is executing a prior block here. If playback started mid-export,
                // park the pool; resume all configured workers when the live job ends.
                rt.set_offline_serial(budget.live);
                budget.pause();
            }
            let mut n = block.min(total - done);
            if wrap {
                let pos = done % frames;
                if done != 0 && pos == 0 {
                    let _ = cmd_tx.push(Cmd::LoopTo(from));
                }
                n = n.min(frames - pos);
            } else if !stopped && done + n > play_frames {
                // stop exactly at `to`: render up to it, then let tails ring
                let k = play_frames.saturating_sub(done);
                if k > 0 {
                    rt.process(&mut l[..k], &mut r[..k], None);
                    if let Some(d) = mask.as_deref_mut() {
                        d.drain(&mut mask_rx);
                    }
                    keep(&mut out, done, &l[..k], &r[..k]);
                    done += k;
                    progress(RenderProgress::Rendering { done, total, peak: peak_of(&l[..k], &r[..k]), beat: beat_at(done) });
                }
                let _ = cmd_tx.push(Cmd::Stop);
                stopped = true;
                continue;
            }
            rt.process(&mut l[..n], &mut r[..n], None);
            // every ~1 s of audio: a stopped plugin process ends the render early
            if (done / block) % 96 == 0 {
                if let Some(why) = watch.failure() {
                    return Err(EngineError::Msg(why));
                }
            }
            if let Some(d) = mask.as_deref_mut() {
                d.drain(&mut mask_rx);
            }
            keep(&mut out, done, &l[..n], &r[..n]);
            done += n;
            // the discarded warm-up and delay-compensation frames do not reach the file
            let peak = if done > discard { peak_of(&l[..n], &r[..n]) } else { 0.0 };
            progress(RenderProgress::Rendering { done, total, peak, beat: beat_at(done) });
            while gb_rx.pop().is_ok() {}
            if decay && stopped && done > discard {
                quiet = if peak < DECAY_FLOOR { quiet + n } else { 0 };
                if quiet >= hold {
                    ended_on_silence = true;
                    break;
                }
                // still sounding at (or past) the limit: the tail is cut there
                if peak >= DECAY_FLOOR && done >= discard + frames {
                    break;
                }
            }
        }
        if decay {
            // end on the last audible frame of the tail, but never before `to` nor past the limit
            let last = out.iter().rposition(|x| x.abs() >= DECAY_FLOOR).map_or(0, |i| i / 2 + 1);
            out.truncate(last.max(play_frames).min(frames).min(out.len() / 2) * 2);
        }
        // the final progress callback can still cancel: then the finished audio is not a result
        if cancel.load(Relaxed) {
            return Err(EngineError::Cancelled);
        }
        if let Some(why) = watch.failure() {
            return Err(EngineError::Msg(why));
        }
        // a decay that rendered all it may without its closing silence was cut at its limit
        Ok((out, TailReport { play_s: duration, limited: decay && !ended_on_silence }))
    }
}

/// How a render's tail ended ([`Engine::render_bounce_report`]): how long the range played,
/// seconds, measured on the render's own project (a tempo edit during an export does not
/// change it), and whether a [`RenderTail::Decay`] was cut at its limit while something sounded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TailReport {
    pub play_s: f64,
    pub limited: bool,
}

/// The silence that ends a decaying render: longer than the longest gap before an echo the
/// project's Delays could make in series (each up to `MAX_DELAY_S`), plus half a second — at
/// most [`DECAY_HOLD_MAX_DELAYS`] of them: an echo that only comes after more fully wet delays
/// in a row than that is not waited for (each delay's own dry or feedback path is heard sooner).
pub fn decay_hold_s(p: &Project) -> f64 {
    let delays = p.inserts.iter().flat_map(|m| m.all_fx()).filter(|f| f.kind == crate::model::FxKind::Delay).count();
    delays.clamp(1, DECAY_HOLD_MAX_DELAYS) as f64 * f64::from(crate::dsp::delay::MAX_DELAY_S) + 0.5
}

/// Most Delays in series whose silent gaps [`decay_hold_s`] waits through (12.5 s).
pub const DECAY_HOLD_MAX_DELAYS: usize = 3;

impl Engine {
    /// FL's *Export in place* (consolidate): renders the selected clips — through their mixer
    /// inserts and effects, without the master's — over the span they cover, saves the audio
    /// with the project's media and puts it as one audio clip on a new track right below the
    /// selection, routed to the master; the originals are muted. One undo step. Automation
    /// still applies; other clips are left out. Like FL's *Render to audio in place*, effect
    /// tails and releases are kept: the clip runs past the span until the decay has died away
    /// (at most [`IN_PLACE_MAX_TAIL_S`]); on its own new track it overlaps nothing.
    ///
    /// With a `range` (the playlist's time selection, in beats) only that part is rendered, like
    /// FL's consolidate of a time selection: the clips are the selected ones that overlap it, or
    /// — with no clip selected — every clip that plays there (not muted, on an audible track).
    /// A clip crossing an edge of the range is split there: only its inside part is rendered and
    /// muted, the parts outside keep playing.
    pub fn export_in_place(
        &self,
        clip_ids: &[Id],
        range: Option<(f64, f64)>,
        sample_rate: u32,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(RenderProgress),
    ) -> Result<InPlace, EngineError> {
        self.bounce_in_place(clip_ids, range, None, sample_rate, cancel, progress)
    }

    /// FL's *Consolidate this track* with Ableton's Freeze: every clip that plays on track
    /// `track` (not muted, not automation) rendered — through the mixer inserts and effects,
    /// automation active, without the master's — into one audio clip on a new track right
    /// below, routed to the master; the clips are muted, and every channel that now plays from
    /// no unmuted clip anywhere is frozen ([`crate::model::Channel::frozen`]): it plays no notes
    /// and a plugin instrument is unloaded, so the frozen track stops costing CPU. The new track
    /// remembers what it replaced ([`crate::model::Consolidated`]) for [`Self::unfreeze_track`].
    /// One undo step. `from_song_start`: the clip starts at the start of the song (bar 1, FL's
    /// "from song start", for stems), else at the track's first clip.
    pub fn consolidate_track(
        &self,
        track: u32,
        from_song_start: bool,
        sample_rate: u32,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(RenderProgress),
    ) -> Result<InPlace, EngineError> {
        let (ids, track_id) = {
            let c = self.core.lock();
            let t = c.project.tracks.get(track as usize).ok_or_else(|| EngineError::Msg(format!("there is no track {}", track + 1)))?;
            let ids = consolidate_clips(&c.project, track);
            if ids.is_empty() {
                return Err(EngineError::Msg(format!("nothing plays on track '{}' to consolidate", t.name)));
            }
            (ids, t.id)
        };
        self.bounce_in_place(&ids, None, Some((track_id, from_song_start)), sample_rate, cancel, progress)
    }

    /// *Unfreeze* of a consolidated track: `track` is the consolidated track or the track it
    /// was made from. The clips it muted play again, the channels it froze (and any other frozen
    /// channel those clips play) are unfrozen — a plugin instrument loads again from its saved
    /// state — and the consolidated track goes, with its audio when nothing else uses it.
    /// One undo step.
    pub fn unfreeze_track(&self, track: u32) -> Result<u64, EngineError> {
        let ops = unfreeze_ops(&self.project(), track).map_err(EngineError::Msg)?;
        self.apply_labeled(&ops, false, None, Some("Unfreeze track"))
    }

    /// [`Self::export_in_place`], or with `freeze` (the source track's id and "from song
    /// start") [`Self::consolidate_track`].
    #[allow(clippy::too_many_arguments)]
    fn bounce_in_place(
        &self,
        clip_ids: &[Id],
        range: Option<(f64, f64)>,
        freeze: Option<(Id, bool)>,
        sample_rate: u32,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(RenderProgress),
    ) -> Result<InPlace, EngineError> {
        let err = |m: &str| EngineError::Msg(m.into());
        if let Some((a, b)) = range {
            if !a.is_finite() || !b.is_finite() || b - a < 1e-6 || a < 0.0 {
                return Err(err("the time selection is empty"));
            }
        }
        let (picked, from, to, tempo, at_rev) = {
            let c = self.core.lock();
            let p = &c.project;
            let any_solo = p.tracks.iter().any(|t| t.solo);
            let audible = |x: &Clip| !x.muted && p.tracks.get(x.track as usize).is_some_and(|t| p.track_audible_with(t, any_solo));
            let inside = |x: &Clip| range.is_none_or(|(a, b)| x.start < b - 1e-6 && x.start + x.len > a + 1e-6);
            let picked: Vec<Clip> = p
                .clips
                .iter()
                .filter(|x| x.kind != ClipKind::Auto && inside(x))
                .filter(|x| if clip_ids.is_empty() && range.is_some() { audible(x) } else { clip_ids.contains(&x.id) })
                .cloned()
                .collect();
            if picked.is_empty() {
                return Err(err(if range.is_some() {
                    "nothing plays in the time selection to export in place"
                } else {
                    "select the clips to export in place (automation clips alone make no sound)"
                }));
            }
            let mut from = picked.iter().map(|x| x.start).fold(f64::INFINITY, f64::min);
            let mut to = picked.iter().map(|x| x.start + x.len).fold(f64::NEG_INFINITY, f64::max);
            if let Some((a, b)) = range {
                from = from.max(a);
                to = to.min(b);
            }
            // FL's "from song start": the clip lines up with bar 1, for stems
            if freeze.is_some_and(|f| f.1) {
                from = 0.0;
            }
            (picked, from, to, p.tempo_map(), c.revision)
        };
        let ids: HashSet<Id> = picked.iter().map(|x| x.id).collect();
        let tracks: HashSet<u32> = picked.iter().map(|x| x.track).collect();
        let scope = |mut p: Project| {
            // only the selection sounds (automation keeps moving its targets), and the sidechain
            // keys its effects listen to; what the user muted or soloed elsewhere does not
            // decide what an explicit selection renders
            keep_keys(&mut p, &ids);
            for x in p.clips.iter_mut() {
                if ids.contains(&x.id) {
                    x.muted = false;
                    // only the part inside the time selection sounds: what plays before it must
                    // not ring into the render (the part before keeps playing live)
                    if range.is_some() {
                        crop_clip(x, from, to);
                    }
                }
            }
            in_place_mix(&mut p, &tracks);
            p
        };
        let tail = RenderTail::Decay { max: IN_PLACE_MAX_TAIL_S };
        let data = self.render_scoped(&scope, from, to, tail, sample_rate, cancel, progress, None)?.0;
        // the render's own tempo turns its length into beats: the span plus the tail, laid
        // on the map from where the selection plays (not the base tempo)
        let len = (tempo.beat_at(tempo.seconds_at(from) + (data.len() / 2) as f64 / f64::from(sample_rate)) - from).max(to - from);
        let audio = Audio::from_stereo(data.clone(), sample_rate, 2);
        if audio.peak() < 1e-6 {
            return Err(err("the selection renders silent: nothing to export"));
        }
        let mut c = self.core.lock();
        // the bounce answers for the project it rendered: any edit after the snapshot (a clip
        // moved, its gain or sample changed, a track added) refuses the export — it must not
        // mute clips over audio that is not theirs
        if c.revision != at_rev {
            return Err(err("the project changed while the selection was rendered; export it again"));
        }
        for x in &picked {
            let now = c
                .project
                .clips
                .iter()
                .find(|y| y.id == x.id)
                .ok_or(err("the selection changed while it was rendered (a clip was deleted); export it again"))?;
            if now.start != x.start || now.len != x.len || now.track != x.track {
                return Err(err("the selection changed while it was rendered (a clip moved); export it again"));
            }
        }
        let first = picked.iter().min_by(|a, b| a.track.cmp(&b.track).then(a.start.total_cmp(&b.start))).unwrap();
        let low = picked.iter().map(|x| x.track).max().unwrap();
        let from_track = freeze.and_then(|(id, _)| c.project.tracks.iter().find(|t| t.id == id)).cloned();
        if freeze.is_some() && from_track.as_ref().is_none_or(|t| c.project.tracks.get(low as usize).is_none_or(|u| u.id != t.id)) {
            return Err(err("the track changed while it was rendered; consolidate it again"));
        }
        let name = match (&from_track, &picked[..]) {
            (Some(t), _) => format!("{} (consolidated)", t.name),
            (None, [one]) => format!("{} (in place)", clip_name(&c.project, one)),
            _ => format!("{} + {} (in place)", clip_name(&c.project, first), picked.len() - 1),
        };
        let color = from_track.as_ref().map_or_else(|| clip_color(&c.project, first), |t| t.color.clone());
        if freeze.is_some() {
            // a plugin about to be unloaded keeps what its editor changed: saved into the channel first
            self.snapshot_plugin_states(&mut c.project);
        }
        let path = fresh_path(&audio_dir(&c), &sanitize(&name));
        write_wav(&path, &data, sample_rate)?;
        let before = c.project.clone();
        let source_id = c.project.alloc_id();
        c.project.sources.push(Source {
            id: source_id,
            name: name.clone(),
            color: color.clone(),
            path: path.display().to_string(),
            dur: audio.seconds(),
            sr: sample_rate,
            ch: 2,
            peak_db: crate::dsp::gain_to_db(audio.peak()),
        });
        c.sources.insert(source_id, Arc::new(audio));
        // the project may have changed while rendering: the track goes under where the selection is now
        let at = (low + 1).min(c.project.tracks.len() as u32);
        let h = c.project.tracks.get(low as usize).map_or(60.0, |t| t.h);
        let track_id = c.project.alloc_id();
        let icon = from_track.as_ref().and_then(|t| t.icon.clone());
        // landing inside a track group (the track below it is a sub-track), the new track joins that group:
        // left ungrouped it would take the group's remaining sub-tracks away from their first track
        let grouped = c.project.tracks.get(at as usize).is_some_and(|t| t.grouped);
        c.project.tracks.insert(at as usize, Track { h, icon, grouped, ..Track::new(track_id, name.clone(), color.clone(), 0) });
        let mut outside = vec![];
        for x in c.project.clips.iter_mut() {
            if x.track >= at {
                x.track += 1;
            }
            if ids.contains(&x.id) {
                // a clip crossing an edge of the time selection is split there: the parts
                // outside keep playing as they were, the rendered part inside is muted
                if range.is_some() {
                    let (start, end) = (x.start, x.start + x.len);
                    if start < from - 1e-6 {
                        let mut before = x.clone();
                        crop_clip(&mut before, start, from);
                        outside.push(before);
                    }
                    if end > to + 1e-6 {
                        let mut after = x.clone();
                        crop_clip(&mut after, to, end);
                        outside.push(after);
                    }
                    crop_clip(x, from, to);
                }
                x.muted = true;
            }
        }
        for mut x in outside {
            x.id = c.project.alloc_id();
            c.project.clips.push(x);
        }
        let clip_id = c.project.alloc_id();
        c.project.clips.push(Clip {
            id: clip_id,
            track: at,
            start: from,
            len,
            offset: 0.0,
            kind: ClipKind::Audio,
            source: source_id,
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
        // the freeze: channels that play from no unmuted clip any more stop playing, so their
        // instruments (a plugin is unloaded) and the inserts only they fed cost no CPU
        let mut frozen = vec![];
        if let Some(t) = &from_track {
            frozen = freezable_channels(&c.project, &picked);
            for ch in c.project.channels.iter_mut().filter(|ch| frozen.contains(&ch.id)) {
                ch.frozen = true;
            }
            c.project.tracks[at as usize].consolidated =
                Some(crate::model::Consolidated { track: t.id, clips: picked.iter().map(|x| x.id).collect(), channels: frozen.clone() });
        }
        push_undo(&mut c, before, Some(if freeze.is_some() { "Consolidate track" } else { "Export in place" }.into()));
        c.revision += 1;
        self.sync(&mut c, Dirty { timeline: true, mixer: true, ..Default::default() });
        self.changed(c);
        Ok(InPlace { source_id, clip_id, track: at, frozen })
    }
}

/// The mix a bounce in place renders: nothing soloed, the bounced `tracks` on, and the master a
/// plain sum. The result plays into the master: rendering its chain too would apply it twice.
fn in_place_mix(p: &mut Project, tracks: &HashSet<u32>) {
    for (i, t) in p.tracks.iter_mut().enumerate() {
        t.solo = false;
        if tracks.contains(&(i as u32)) {
            t.muted = false;
        }
    }
    for ch in p.channels.iter_mut() {
        ch.solo = false;
    }
    for m in p.inserts.iter_mut() {
        m.solo = false;
        if m.id == 0 {
            m.fx.clear();
            m.vol = crate::model::VOL_UNITY;
            m.pan = 0.0;
            m.width = 1.0;
            m.muted = false;
        }
    }
}

/// What a slot bounce renders: slot clip `x` alone, once from beat 0, at the song's opening tempo.
/// The arrangement and its automation have no fixed place against a launched clip: left out.
fn slot_project(mut p: Project, x: &Clip) -> Project {
    p.bpm = p.tempo_map().bpm_at(0.0);
    p.tempo_points.clear();
    p.loop_range = None;
    p.clips = vec![Clip { muted: false, start: 0.0, ..x.clone() }];
    p.stin.session.slots.clear();
    in_place_mix(&mut p, &HashSet::from([x.track]));
    p
}

/// What [`Engine::bounce_slot`] made: the new source, its slot's clip, track and scene.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotBounce {
    pub source_id: Id,
    pub clip_id: Id,
    pub track: u32,
    pub scene: Id,
}

impl Engine {
    /// *Bounce to audio* of the Session slot holding clip `clip_id`: [`Self::export_in_place`]
    /// for a slot. Its loop region is rendered once, through the mixer inserts and effects but not
    /// the master's, into the first empty slot below it in the same column (a new scene when there
    /// is none); the slot itself stays as it is. The new slot plays into the master past the
    /// track's insert, whose sound it holds already; the track's volume fader still moves it. It
    /// loops over the same region (what rings on after it stays in the file). One undo step.
    pub fn bounce_slot(
        &self,
        clip_id: Id,
        sample_rate: u32,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(RenderProgress),
    ) -> Result<SlotBounce, EngineError> {
        let err = |m: &str| EngineError::Msg(m.into());
        let (slot, gain, at_rev) = {
            let c = self.core.lock();
            let slot = c.project.stin.session.slots.iter().find(|s| s.clip.id == clip_id).cloned();
            let slot = slot.ok_or_else(|| EngineError::Msg(format!("no Session slot holds clip {clip_id}")))?;
            let track = c.project.tracks.get(slot.clip.track as usize).ok_or(err("the slot's track is gone"))?;
            (slot, crate::model::fader_gain(track.vol), c.revision)
        };
        if gain < 1e-4 {
            return Err(err("the track's volume is all the way down: nothing to bounce"));
        }
        let x = &slot.clip;
        let tail = RenderTail::Decay { max: IN_PLACE_MAX_TAIL_S };
        let scope = |p: Project| slot_project(p, x);
        let mut data = self.render_scoped(&scope, 0.0, x.len, tail, sample_rate, cancel, progress, None)?.0;
        // the track scales the new clip as it scaled this render: once is enough
        for v in data.iter_mut() {
            *v /= gain;
        }
        let audio = Audio::from_stereo(data.clone(), sample_rate, 2);
        if audio.peak() < 1e-6 {
            return Err(err("the slot renders silent: nothing to bounce"));
        }
        let mut c = self.core.lock();
        // as an export in place: the audio answers for the project it was rendered from
        if c.revision != at_rev {
            return Err(err("the project changed while the slot was rendered; bounce it again"));
        }
        let g = &c.project.stin.session;
        let row = g.scenes.iter().position(|s| s.id == slot.scene).ok_or(err("the slot's scene is gone"))?;
        let filled = |scene: Id| g.slots.iter().any(|s| s.scene == scene && s.clip.track == x.track);
        let free = g.scenes[row + 1..].iter().map(|s| s.id).find(|&s| !filled(s));
        if free.is_none() && g.scenes.len() >= crate::model::SESSION_SCENES_MAX {
            return Err(err("no empty slot below, and the Session view has no room for another scene"));
        }
        if g.slots.len() >= crate::model::SESSION_SLOTS_MAX {
            return Err(err("the Session view has no room for another clip"));
        }
        let name = format!("{} (bounce)", clip_name(&c.project, x));
        let color = clip_color(&c.project, x);
        let path = fresh_path(&audio_dir(&c), &sanitize(&name));
        write_wav(&path, &data, sample_rate)?;
        let before = c.project.clone();
        let source_id = c.project.alloc_id();
        c.project.sources.push(Source {
            id: source_id,
            name,
            color: color.clone(),
            path: path.display().to_string(),
            dur: audio.seconds(),
            sr: sample_rate,
            ch: 2,
            peak_db: crate::dsp::gain_to_db(audio.peak()),
        });
        c.sources.insert(source_id, Arc::new(audio));
        let scene = match free {
            Some(s) => s,
            None => {
                let id = c.project.alloc_id();
                let n = c.project.stin.session.scenes.len() + 1;
                c.project.stin.session.scenes.push(crate::model::Scene { id, name: format!("Scene {n}"), color });
                id
            }
        };
        let new_id = c.project.alloc_id();
        c.project.stin.session.slots.push(crate::model::SessionSlot {
            scene,
            clip: Clip {
                id: new_id,
                track: x.track,
                start: 0.0,
                len: x.len,
                offset: 0.0,
                kind: ClipKind::Audio,
                source: source_id,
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
                insert: Some(0),
                root: crate::model::CLIP_ROOT,
                warp: Vec::new(),
                polarity: false,
                swap_stereo: false,
                group: None,
            },
        });
        push_undo(&mut c, before, Some("Bounce slot to audio".into()));
        c.revision += 1;
        self.sync(&mut c, Dirty { timeline: true, ..Default::default() });
        self.changed(c);
        Ok(SlotBounce { source_id, clip_id: new_id, track: x.track, scene })
    }
}

/// The clips *Consolidate track* renders on track `track`: those that play there (not muted,
/// not automation — automation still moves its targets in the render).
pub fn consolidate_clips(p: &Project, track: u32) -> Vec<Id> {
    p.clips.iter().filter(|x| x.track == track && !x.muted && x.kind != ClipKind::Auto).map(|x| x.id).collect()
}

/// The channels a consolidate of `picked` (already muted in `p`) freezes: those with notes in
/// a picked pattern clip that no unmuted pattern clip plays any more, not frozen already.
fn freezable_channels(p: &Project, picked: &[Clip]) -> Vec<Id> {
    let notes_of = |pid: Id| p.patterns.iter().find(|pt| pt.id == pid).map(|pt| pt.notes.as_slice()).unwrap_or(&[]);
    // StinStudio: a Session slot still plays the channel too
    let plays = |ch: Id| {
        p.clips.iter().chain(p.stin.session.slots.iter().map(|s| &s.clip)).any(|x| {
            x.kind == ClipKind::Pat && !x.muted && p.tracks.get(x.track as usize).is_some() && notes_of(x.source).iter().any(|n| n.ch == ch)
        })
    };
    let mut out: Vec<Id> = vec![];
    for x in picked.iter().filter(|x| x.kind == ClipKind::Pat) {
        for n in notes_of(x.source) {
            if !out.contains(&n.ch) && p.channel(n.ch).is_some_and(|c| !c.frozen) && !plays(n.ch) {
                out.push(n.ch);
            }
        }
    }
    out
}

/// The consolidated track `track` stands for: itself when it is one, else the last track
/// consolidated from it.
pub fn consolidated_track(p: &Project, track: u32) -> Option<usize> {
    let t = p.tracks.get(track as usize)?;
    if t.consolidated.is_some() {
        return Some(track as usize);
    }
    p.tracks.iter().rposition(|u| u.consolidated.as_ref().is_some_and(|c| c.track == t.id))
}

/// The edit [`Engine::unfreeze_track`] applies (the UI mock mirrors it).
pub fn unfreeze_ops(p: &Project, track: u32) -> Result<Vec<Op>, String> {
    let name = p.tracks.get(track as usize).map(|t| t.name.clone()).ok_or_else(|| format!("there is no track {}", track + 1))?;
    let k = consolidated_track(p, track).ok_or_else(|| format!("track '{name}' was not consolidated: nothing to unfreeze"))?;
    let t = &p.tracks[k];
    let rec = t.consolidated.as_ref().expect("a consolidated track");
    let back: Vec<Clip> =
        p.clips.iter().filter(|x| rec.clips.contains(&x.id) && x.muted).map(|x| Clip { muted: false, ..x.clone() }).collect();
    // a channel those clips play cannot stay frozen: it would be silent with its clips unmuted
    let notes_of = |pid: Id| p.patterns.iter().find(|pt| pt.id == pid).map(|pt| pt.notes.as_slice()).unwrap_or(&[]);
    let plays = |ch: Id| back.iter().any(|x| x.kind == ClipKind::Pat && notes_of(x.source).iter().any(|n| n.ch == ch));
    let thaw: Vec<Op> = p
        .channels
        .iter()
        .filter(|c| c.frozen && (rec.channels.contains(&c.id) || plays(c.id)))
        .map(|c| Op::PutChannel { channel: Channel { frozen: false, ..c.clone() }, index: None })
        .collect();
    let mut ops = vec![];
    if !back.is_empty() {
        ops.push(Op::PutClips { clips: back });
    }
    ops.extend(thaw);
    ops.push(Op::RemoveTrack { id: t.id });
    // its audio goes too when nothing else plays it (a copy of the clip elsewhere keeps it)
    let k32 = k as u32;
    let mine: Vec<Id> = p.clips.iter().filter(|x| x.track == k32 && x.kind == ClipKind::Audio).map(|x| x.source).collect();
    for sid in mine.iter().copied().collect::<HashSet<Id>>() {
        let elsewhere = p.clips.iter().any(|x| x.track != k32 && x.kind == ClipKind::Audio && x.source == sid)
            || p.channels.iter().any(|c| {
                c.sample_source() == Some(sid)
                    || matches!(&c.src, ChannelSrc::Hybrid { hybrid } if hybrid.sample == Some(sid))
                    || crate::dsp::suite::pstudio::full(c).is_some_and(|v| v.samples.values().any(|s| *s == sid))
            })
            || p.comps.iter().any(|cp| cp.takes.iter().any(|tk| tk.source == sid));
        if !elsewhere {
            ops.push(Op::RemoveSource { id: sid });
        }
    }
    Ok(ops)
}

/// Longest effect tail [`Engine::export_in_place`] keeps after the selection (a feedback
/// delay set to never die out would otherwise ring forever).
pub const IN_PLACE_MAX_TAIL_S: f64 = super::AUTO_TAIL_MAX_S;

/// `x` cut down to the beats `a..b` of the timeline (both inside it), the way the playlist's
/// slice tool cuts a clip: the content stays where it plays, a fade at a cut edge goes.
pub(super) fn crop_clip(x: &mut Clip, a: f64, b: f64) {
    let (start, end) = (x.start, x.start + x.len);
    let (a, b) = (a.max(start), b.min(end));
    if a > start {
        x.offset += a - start;
        x.fade_in = 0.0;
    }
    if b < end {
        x.fade_out = 0.0;
    }
    x.start = a;
    x.len = b - a;
}

/// The inserts clip `x` plays into: its own or its track's, and for a pattern each of its
/// channels' own (the track's only for a channel without one).
pub(super) fn clip_sources(p: &Project, x: &Clip) -> Vec<Id> {
    let pat = (x.kind == ClipKind::Pat).then(|| p.patterns.iter().find(|pt| pt.id == x.source)).flatten();
    let Some(pt) = pat else { return vec![p.clip_insert(x)] };
    let mut v: Vec<Id> = vec![];
    for c in p.channels.iter().filter(|c| pt.notes.iter().any(|n| n.ch == c.id)) {
        let i = c.insert.filter(|i| p.insert(*i).is_some()).unwrap_or_else(|| p.clip_insert(x));
        if !v.contains(&i) {
            v.push(i);
        }
    }
    v
}

/// Keeps only the clips `picked` (and automation), and the sidechains they need: the clips play through effects
/// keyed from other inserts (a bass ducked by the kick), and those keys must sound in the render
/// as they do in the mix, heard nowhere (like a stem's, see [`stem_project`]). Adds back the
/// clips that only feed such keys, and mutes every insert neither path needs.
pub(super) fn keep_keys(p: &mut Project, picked: &HashSet<Id>) {
    let reach = |p: &Project, from: &[Id]| -> Vec<Id> {
        p.inserts.iter().filter(|m| from.iter().any(|&a| crate::routing::reaches(p, a, m.id))).map(|m| m.id).collect()
    };
    let sources: Vec<Id> = p.clips.iter().filter(|x| picked.contains(&x.id)).flat_map(|x| clip_sources(p, x)).collect();
    let path = reach(p, &sources);
    // the inserts feeding the keys of the path's effects, and of theirs in turn
    let mut need = path.clone();
    let mut silent: Vec<Id> = vec![];
    let mut i = 0;
    while i < need.len() {
        let keys: Vec<Id> = p.insert(need[i]).map(|m| m.all_fx().filter_map(|f| f.key).collect()).unwrap_or_default();
        for k in keys {
            for x in p.inserts.iter().filter(|m| m.id != 0 && crate::routing::reaches(p, m.id, k)).map(|m| m.id) {
                if !need.contains(&x) {
                    need.push(x);
                    silent.push(x);
                }
            }
        }
        i += 1;
    }
    if silent.is_empty() {
        p.clips.retain(|x| picked.contains(&x.id) || x.kind == ClipKind::Auto);
        return;
    }
    // a clip that feeds only those keys plays again; one heard anywhere else stays out
    let feeds_key = |x: &Clip, p: &Project| {
        let src = clip_sources(p, x);
        src.iter().any(|i| silent.contains(i)) && src.iter().all(|i| *i != 0 && !path.contains(i))
    };
    let keep: HashSet<Id> =
        p.clips.iter().filter(|x| !picked.contains(&x.id) && x.kind != ClipKind::Auto && feeds_key(x, p)).map(|x| x.id).collect();
    p.clips.retain(|x| picked.contains(&x.id) || keep.contains(&x.id) || x.kind == ClipKind::Auto);
    for m in p.inserts.iter_mut().filter(|m| m.id != 0) {
        if silent.contains(&m.id) {
            m.master = false;
            m.sends.retain(|s| silent.contains(&s.to));
        } else if !path.contains(&m.id) {
            m.muted = true;
        }
    }
}

/// What [`Engine::export_in_place`] made: the new source, its clip and the track it is on.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InPlace {
    pub source_id: Id,
    pub clip_id: Id,
    pub track: u32,
    /// Channels *Consolidate track* froze (empty for *Export in place*).
    pub frozen: Vec<Id>,
}

/// Longest region "Extract stems" separates: what [`Audio::load`] decodes again when the project
/// is reopened (longer stems would come back cut).
pub const STEMS_MAX_S: f64 = 1800.0;

/// The audio an audio clip plays, for stem separation ([`Engine::stem_region`]): the source
/// region under the clip with `lead` seconds of context before it and up to as much after,
/// normalised and/or reversed as the clip plays it (interleaved stereo at the source's rate).
pub struct StemRegion {
    pub clip: Clip,
    /// The clip's name as the playlist shows it (its sample's).
    pub name: String,
    pub data: Vec<f32>,
    pub sr: u32,
    /// Seconds of the (normalised/reversed) source where `data` starts.
    pub from_s: f64,
    /// Length of the whole source in seconds.
    pub source_s: f64,
    /// Where new media of this project are written (the project's audio folder, or the
    /// scratch folder of an unsaved project, which the first save moves next to it).
    pub dir: PathBuf,
    /// The exact audio the region was cut from: a relink that swaps the file under the
    /// same source id rejects the placement ([`Engine::place_stems`]).
    pub source_audio: Arc<Audio>,
}

/// One separated stem for [`Engine::place_stems`]: its label ("Drums"), the WAV written to the
/// project's media and the decoded audio of that file.
pub struct StemFile {
    pub label: String,
    pub color: String,
    pub path: PathBuf,
    pub audio: Audio,
}

/// What [`Engine::place_stems`] made: one source, track and clip per stem (in order), the
/// index of the first new track; the source clip is now muted.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlacedStems {
    pub source_ids: Vec<Id>,
    pub clip_ids: Vec<Id>,
    pub track: u32,
    pub muted_clip: Id,
}

impl Engine {
    /// The audio a clip plays from its source, for "Extract stems": the region under the clip
    /// plus up to `context_s` seconds either side (the separator hears what leads into the
    /// region), with the clip's normalise/reverse applied. Pitch, stretch, gain, fades and pan are
    /// left to the stem clips, which copy them. The lock is held only to copy the clip and the
    /// source's `Arc`.
    pub fn stem_region(&self, clip_id: Id, context_s: f64) -> Result<StemRegion, EngineError> {
        let err = |m: &str| EngineError::Msg(m.into());
        let (clip, name, base, bpm, dir, source_audio) = {
            let c = self.core.lock();
            let clip = c.project.clips.iter().find(|x| x.id == clip_id).cloned().ok_or(err("no such clip"))?;
            if clip.kind != ClipKind::Audio {
                return Err(err("stems can be extracted from audio clips only"));
            }
            if clip.warp_active() {
                // stems are separated from the original audio, linearly — the separated
                // files cannot carry the clip's timing map
                return Err(err(
                    "clear the clip's warp markers before extracting stems (stems are separated from the original, unwarped audio)",
                ));
            }
            let Some(base) = c.sources.get(clip.source).cloned() else {
                let why = c.source_errors.get(&clip.source).cloned().unwrap_or_else(|| "not loaded".into());
                return Err(EngineError::Msg(format!("the clip's audio file is missing ({why}); relink it first")));
            };
            (clip.clone(), clip_name(&c.project, &clip), base.clone(), c.project.bpm, audio_dir(&c), base)
        };
        let audio = if clip.norm || clip.rev { Arc::new(base.derived(clip.norm, clip.rev)) } else { base };
        let sr = f64::from(audio.sr);
        let (sa, sb) = clip.source_span(bpm);
        let sb = sb.min(audio.seconds());
        if sb - sa < 0.05 {
            return Err(err("the clip plays less than 50 ms of its audio: nothing to separate"));
        }
        if sb - sa > STEMS_MAX_S {
            return Err(EngineError::Msg(format!(
                "the clip plays {:.0} minutes of audio; stems can be extracted from at most {:.0} minutes at a time (split the clip first)",
                (sb - sa) / 60.0,
                STEMS_MAX_S / 60.0
            )));
        }
        // the written file is what `Audio::load` decodes again when the project reopens, and
        // that decode stops at STEMS_MAX_S: the context shrinks so the whole region fits
        let (a, b) = stem_region_bounds(sa, sb, context_s, sr, audio.frames);
        Ok(StemRegion {
            data: audio.content()[a * 2..b * 2].to_vec(),
            sr: audio.sr,
            from_s: a as f64 / sr,
            source_s: audio.seconds(),
            clip,
            name,
            dir,
            source_audio,
        })
    }

    /// Puts separated stems into the playlist as one undo step: each stem becomes a source, a new
    /// track right below the source clip's track (in the order given, playing into that track's
    /// insert) and a clip at the same place as the source clip, playing the same part of the audio
    /// the same way (stretch, pitch, gain, fades, pan, mixer insert); the source clip is muted.
    ///
    /// `region` is what was separated. The project may have changed meanwhile: the clip must
    /// still exist, play the same source the same way (normalise/reverse) and stay inside the
    /// separated region, else nothing changes and the files are the caller's to delete.
    pub fn place_stems(&self, region: &StemRegion, stems: Vec<StemFile>) -> Result<PlacedStems, EngineError> {
        let err = |m: &str| EngineError::Msg(m.into());
        if stems.is_empty() {
            return Err(err("no stems to place"));
        }
        let mut c = self.core.lock();
        let now = c
            .project
            .clips
            .iter()
            .find(|x| x.id == region.clip.id)
            .cloned()
            .ok_or(err("the clip was deleted while its stems were extracted; nothing was added"))?;
        let (sa, sb) = now.source_span(c.project.bpm);
        let to_s = region.from_s + region.data.len() as f64 / 2.0 / f64::from(region.sr);
        if now.kind != ClipKind::Audio
            || now.source != region.clip.source
            || now.norm != region.clip.norm
            || now.rev != region.clip.rev
            || sa < region.from_s - 1e-6
            || sb.min(region.source_s) > to_s + 1e-3
            // a relink can swap the audio under the same source id: then the stems came
            // out of audio the clip no longer plays
            || !c.sources.get(region.clip.source).is_some_and(|a| Arc::ptr_eq(a, &region.source_audio))
        {
            return Err(err("the clip changed while its stems were extracted (another sample or region); extract them again"));
        }
        let before = c.project.clone();
        let track = c.project.tracks.get(now.track as usize).cloned().ok_or(err("the clip's track is missing"))?;
        let at = now.track + 1;
        let n = stems.len() as u32;
        for x in c.project.clips.iter_mut() {
            if x.track >= at {
                x.track += n;
            }
            if x.id == now.id {
                x.muted = true;
            }
        }
        let spb = 60.0 / c.project.bpm.max(1.0);
        // the stem file starts at `from_s` of the source: the same second sits that much earlier in it
        let offset = (sa - region.from_s).max(0.0) * now.stretch.max(STRETCH_MIN) / spb;
        let (mut source_ids, mut clip_ids) = (Vec::new(), Vec::new());
        for (k, s) in stems.into_iter().enumerate() {
            let name = format!("{} – {}", region.name, s.label);
            let source_id = c.project.alloc_id();
            c.project.sources.push(Source {
                id: source_id,
                name: name.clone(),
                color: s.color.clone(),
                path: s.path.display().to_string(),
                dur: s.audio.seconds(),
                sr: s.audio.sr,
                ch: s.audio.channels,
                peak_db: crate::dsp::gain_to_db(s.audio.peak()),
            });
            c.sources.insert(source_id, Arc::new(s.audio));
            let track_id = c.project.alloc_id();
            let ti = at + k as u32;
            c.project.tracks.insert(ti as usize, Track { h: track.h, insert: track.insert, ..Track::new(track_id, name, s.color, 0) });
            let clip_id = c.project.alloc_id();
            c.project.clips.push(Clip {
                id: clip_id,
                track: ti,
                source: source_id,
                offset,
                muted: false,
                norm: false,
                rev: false,
                // note edits belong to the analysis of the mix; the stems play the source's pitch
                tune: None,
                // a stem is a new clip, not a member of the original's group
                group: None,
                ..now.clone()
            });
            source_ids.push(source_id);
            clip_ids.push(clip_id);
        }
        push_undo(&mut c, before, Some("Extract stems".into()));
        c.revision += 1;
        self.sync(&mut c, Dirty { timeline: true, mixer: true, ..Default::default() });
        self.changed(c);
        Ok(PlacedStems { source_ids, clip_ids, track: at, muted_clip: now.id })
    }

    /// The whole source audio under an audio clip, for *Clean up recording* (analysis, A/B
    /// preview and apply). Copies only the `Arc` under the lock.
    pub fn cleanup_target(&self, clip_id: Id) -> Result<CleanupTarget, EngineError> {
        let err = |m: &str| EngineError::Msg(m.into());
        let c = self.core.lock();
        let clip = c.project.clips.iter().find(|x| x.id == clip_id).cloned().ok_or(err("no such clip"))?;
        if clip.kind != ClipKind::Audio {
            return Err(err("clean up recording works on audio clips only"));
        }
        let source = c.project.sources.iter().find(|s| s.id == clip.source).cloned().ok_or(err("the clip's source is missing"))?;
        let Some(source_audio) = c.sources.get(clip.source).cloned() else {
            let why = c.source_errors.get(&clip.source).cloned().unwrap_or_else(|| "not loaded".into());
            return Err(EngineError::Msg(format!("the clip's audio file is missing ({why}); relink it first")));
        };
        if source_audio.frames == 0 || source_audio.sr == 0 {
            return Err(err("the clip's audio is empty"));
        }
        let dir = audio_dir(&c);
        let name = clip_name(&c.project, &clip);
        Ok(CleanupTarget { clip, source_id: source.id, color: source.color, name, dir, source_audio, bpm: c.project.bpm })
    }

    /// Commits a cleaned take as a new source and points `target.clip` at it in one undo step.
    /// Timing and clip parameters stay untouched because the cleaned audio has the exact same
    /// length and sample rate as the original source.
    pub fn apply_cleanup(&self, target: &CleanupTarget, path: PathBuf, audio: Audio) -> Result<AppliedCleanup, EngineError> {
        let err = |m: &str| EngineError::Msg(m.into());
        let mut c = self.core.lock();
        let Some(idx) = c.project.clips.iter().position(|x| x.id == target.clip.id) else {
            return Err(err("the clip was deleted while cleaning up; nothing was changed"));
        };
        let now = &c.project.clips[idx];
        if now.kind != ClipKind::Audio
            || now.source != target.source_id
            || !c.sources.get(target.source_id).is_some_and(|a| Arc::ptr_eq(a, &target.source_audio))
        {
            return Err(err("the clip changed while cleaning up; run Clean up recording again"));
        }
        let before = c.project.clone();
        let source_id = c.project.alloc_id();
        let path_str = path.display().to_string();
        let name = format!("{} – Clean", target.name);
        c.project.sources.push(Source {
            id: source_id,
            name,
            color: target.color.clone(),
            path: path_str.clone(),
            dur: audio.seconds(),
            sr: audio.sr,
            ch: audio.channels,
            peak_db: crate::dsp::gain_to_db(audio.peak()),
        });
        c.sources.insert(source_id, Arc::new(audio));
        c.project.clips[idx].source = source_id;
        push_undo(&mut c, before, Some("Clean up recording".into()));
        c.revision += 1;
        self.sync(&mut c, Dirty { timeline: true, ..Default::default() });
        self.changed(c);
        Ok(AppliedCleanup { source_id, clip_id: target.clip.id, path: path_str })
    }
}

/// Snapshot of an audio clip's source taken before *Clean up recording* runs off the engine lock.
pub struct CleanupTarget {
    pub clip: Clip,
    pub source_id: Id,
    pub color: String,
    pub name: String,
    pub dir: PathBuf,
    pub source_audio: Arc<Audio>,
    pub bpm: f64,
}

/// Result of [`Engine::apply_cleanup`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliedCleanup {
    pub source_id: Id,
    pub clip_id: Id,
    pub path: String,
}

/// The project as a pattern export hears it, like PAT mode plays it: pattern `id` once from beat 0
/// and nothing else of the arrangement (no other clip, no automation clip, no take). Its channels play
/// into their own inserts, or the master when they have none, never through a playlist track's insert.
pub fn pattern_project(mut p: Project, id: Id) -> Project {
    let bar = p.patterns.iter().find(|x| x.id == id).map_or(crate::model::BAR_BEATS, |x| x.bar);
    let len = p.patterns.iter().find(|x| x.id == id).map_or(bar, |x| x.len.max(bar));
    p.clips.clear();
    p.comps.clear();
    p.loop_range = None;
    if p.tracks.is_empty() {
        p.tracks.push(Track::new(1, "Pattern", "#e0a3da", 0));
    }
    for (i, t) in p.tracks.iter_mut().enumerate() {
        t.solo = false;
        if i == 0 {
            t.muted = false;
            t.vol = VOL_UNITY;
            t.insert = 0;
        }
    }
    let cid = p.alloc_id();
    p.clips.push(Clip {
        id: cid,
        track: 0,
        start: 0.0,
        len,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: id,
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
    p
}

/// The project as a stem export hears it: only insert `id` is audible, nothing is soloed, and the
/// master is a plain unity sum (no effects, fader at 0 dB, centre, normal width). Inserts keep their
/// effects so delay compensation stays the same as in the mix and every stem lines up.
fn stem_project(mut p: Project, id: Id) -> Project {
    let was_muted: Vec<Id> = p.inserts.iter().filter(|m| m.muted).map(|m| m.id).collect();
    for t in p.tracks.iter_mut() {
        t.solo = false;
    }
    for c in p.channels.iter_mut() {
        c.solo = false;
    }
    // the inserts routed into this one (its sources, through any number of sends): they stay,
    // sending only on the way here; this one goes straight to the master; the rest are muted
    let feeds: Vec<Id> =
        p.inserts.iter().filter(|m| m.id != 0 && m.id != id && crate::routing::reaches(&p, m.id, id)).map(|m| m.id).collect();
    for m in p.inserts.iter_mut() {
        m.solo = false;
        if m.id == 0 {
            m.fx.clear();
            m.vol = crate::model::VOL_UNITY;
            m.pan = 0.0;
            m.width = 1.0;
            m.muted = false;
        } else if m.id == id {
            m.muted = false;
            m.sends.clear();
            m.master = true;
        } else if feeds.contains(&m.id) {
            m.sends.retain(|s| s.to == id || feeds.contains(&s.to));
            m.master = false;
        } else {
            m.muted = true;
        }
    }
    // sidechains the stem's effects listen to keep running, heard nowhere: the stem must sound
    // as it does in the mix (a bass ducked by the kick stays ducked in its stem)
    let mut need: Vec<Id> = feeds.iter().copied().chain([id]).collect();
    let mut silent: Vec<Id> = vec![];
    let mut i = 0;
    while i < need.len() {
        let keys: Vec<Id> = p.insert(need[i]).map(|m| m.all_fx().filter_map(|f| f.key).collect()).unwrap_or_default();
        for k in keys {
            let kfeeds: Vec<Id> = p.inserts.iter().filter(|m| m.id != 0 && crate::routing::reaches(&p, m.id, k)).map(|m| m.id).collect();
            for x in kfeeds {
                if !need.contains(&x) {
                    need.push(x);
                    silent.push(x);
                }
            }
        }
        i += 1;
    }
    for m in p.inserts.iter_mut().filter(|m| silent.contains(&m.id)) {
        m.muted = was_muted.contains(&m.id);
        m.master = false;
        m.sends.retain(|s| silent.contains(&s.to));
    }
    p
}

/// The sample range [`Engine::stem_region`] cuts, in frames: the clip's span with up to
/// `context_s` of context either side, clamped to the source and to what a reopen decodes
/// (`STEMS_MAX_S`, in frames — rounding never grows the region past it).
pub(crate) fn stem_region_bounds(sa: f64, sb: f64, context_s: f64, sr: f64, frames: usize) -> (usize, usize) {
    let context = context_s.min(((STEMS_MAX_S - (sb - sa)) / 2.0).max(0.0)).max(0.0);
    let max_frames = (STEMS_MAX_S * sr).floor() as usize;
    let a = ((sa - context).max(0.0) * sr).floor() as usize;
    let b = (((sb + context) * sr).ceil() as usize).min(frames).min(a.saturating_add(max_frames));
    (a.min(b), b.max(a))
}

#[cfg(test)]
mod stem_bounds_tests {
    use super::*;

    #[test]
    fn offline_budget_protects_pending_play_and_record_arm() {
        let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
        let assert_idle = || {
            // A concurrent housekeeping lock can transiently produce the conservative budget.
            let until = std::time::Instant::now() + std::time::Duration::from_millis(500);
            while e.offline_budget().live {
                assert!(std::time::Instant::now() < until, "idle render stayed throttled");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        assert_idle(); // no device: CLI is not throttled
        let _rt = e.create_rt(48_000.0, 256);
        assert_idle();
        e.set_transport(None, None, Some(true), None);
        assert!(e.offline_budget().live); // arm before callback, even with stopped transport
        e.set_transport(None, None, Some(false), None);
        assert_idle();
        e.play(0.0);
        assert!(e.offline_budget().live); // command has not yet reached the live runtime
        e.stop().unwrap();
        assert_idle();
        e.shared().recording.store(true, Relaxed);
        assert!(e.offline_budget().live); // actual callback state overrides stopped control
        assert_eq!(OfflineBudget { live: false, load: 2.0 }.delay_ms(), 0);
        assert_eq!(OfflineBudget { live: true, load: 0.2 }.delay_ms(), 1);
        assert_eq!(OfflineBudget { live: true, load: 0.7 }.delay_ms(), 6);
        assert_eq!(OfflineBudget { live: true, load: 1.2 }.delay_ms(), 12);
    }

    #[test]
    fn the_region_never_exceeds_the_reopen_limit() {
        let sr = 48_000.0;
        let max = (STEMS_MAX_S * sr) as usize;
        // a clip of exactly the limit: context must shrink to nothing on both sides
        let (a, b) = stem_region_bounds(10.0, 10.0 + STEMS_MAX_S, 30.0, sr, 90_000_000);
        assert_eq!(b - a, max, "exactly at the limit: no context, no frame over");
        // a 2 s clip far into the source with an absurd context: the capped context fills the
        // limit on both sides of the span
        let (a, b) = stem_region_bounds(899.0, 901.0, 100_000.0, sr, 90_000_000);
        assert_eq!(b - a, max, "span plus the capped context fills the limit");
        // the source itself bounds the region
        let (a, b) = stem_region_bounds(0.0, 1.0, 50.0, sr, 48_000);
        assert_eq!((a, b), (0, 48_000));
        // rounding up of the context's end cannot push past the limit
        let (a, b) = stem_region_bounds(0.0, STEMS_MAX_S - 0.001, 0.001, sr, usize::MAX);
        assert!(b - a <= max, "rounded region {} over {}", b - a, max);
    }
}
