//! Turns the project into the structures the audio thread runs: graph and timeline
//! builders, plugin/synth sync, and playback latency (PDC) math.

use super::*;

/// A plugin inside one block for this long is not asked for its state (see `Engine::rescue`).
const STUCK_ASK: std::time::Duration = std::time::Duration::from_millis(250);

impl Engine {
    /// Drops every plugin-instrument instance (the next sync makes new ones from the saved
    /// states). The audio thread's are removed by command (a rebuilt stream has none).
    pub(crate) fn forget_plugs(&self, c: &mut Core) {
        c.plugin_gen += 1; // every hosted instance goes away; in-flight latency reports are stale
        for id in c.plugs.drain().map(|(id, _)| id).collect::<Vec<_>>() {
            self.factory.release(id);
            c.fx_errors.remove(&id);
            c.plugin_lat.remove(&id);
            send(c, Cmd::PlugRemove(id));
            c.keystone.remove(&id); // its Keystone slot goes with it
        }
    }

    pub(crate) fn snapshot_plugin_states(&self, project: &mut Project) {
        // a plugin the audio thread hangs in may never answer: its last saved state stays, so
        // that saving works while the sound does not
        let stuck = self.shared.lock().parts.stuck(STUCK_ASK);
        let factory = &self.factory;
        project.each_fx_mut(|f| {
            if let Some(pl) = f.plugin.as_mut().filter(|_| !stuck.contains(&f.id)) {
                if let Some(st) = factory.state(f.id) {
                    pl.state = Some(st);
                }
            }
        });
        for ch in project.channels.iter_mut() {
            if stuck.contains(&ch.id) {
                continue;
            }
            if let ChannelSrc::Plugin { plugin } = &mut ch.src {
                if let Some(st) = factory.state(ch.id) {
                    plugin.state = Some(st);
                }
            }
        }
    }

    /// Pushes the project to the audio thread.
    pub(crate) fn sync(&self, c: &mut Core, mut d: Dirty) {
        self.shared().invalidate_reference_revision(c.revision);
        self.bring_back(c, &mut d);
        if d.timeline {
            // Evict before building the timeline and before the app checks has_keys_bank
            // to schedule a background reload. Source ids can survive relinks and project swaps.
            c.layer_audio.retain(|key, (id, built)| {
                let source = c.sources.get(*id);
                let fresh = source.is_some_and(|a| Arc::as_ptr(a) == built.as_ptr());
                if !fresh {
                    c.keys.remove(key);
                }
                fresh
            });
            // the bindings may have changed. An anchor is the position of ONE binding: one
            // whose binding is gone or changed (removed, re-learned, undone away) is forgotten
            // here, at every project change, so neither a rebuilt stream nor a later undo can
            // hand it to whatever rides the CC then
            for cc in 0..c.cc_anchors.len() {
                if let Some(a) = c.cc_anchors[cc].clone() {
                    if !a.still_bound(c, cc as u8) {
                        c.cc_anchors[cc] = None;
                    }
                }
            }
        }
        self.refresh_midi(c);
        let Some(w) = c.wires.as_ref() else { return };
        let (sr, max_block) = (w.sr, w.max_block);
        // synth & resonator instances first, so a new timeline never plays a channel without one
        sync_synths(c, sr);
        // a timeline the full queue dropped last time goes out again with this sync
        let retry_timeline = std::mem::take(&mut c.timeline_retry);
        let routes_held = sync_resonators(c, sr, max_block, d.timeline || retry_timeline);
        sync_plugs(c, sr, max_block, &*self.factory);
        sync_vertex(c, sr, max_block);
        sync_pulse(c, sr, max_block);
        sync_grove(c, sr, max_block);
        sync_chop(c, sr, max_block);
        sync_keystone_synths(c, sr, max_block);
        sync_keystone(c);
        // a plugin instrument that is late, or plays into other inserts than before (a moved clip
        // is no mixer edit), changes what everything else waits for
        let late = late_instruments(&c.project, &c.plugin_lat);
        d.mixer |= late != c.sent_late;
        // a take's alignment assumes the latency at its start: hold latency changes back
        let defer = d.mixer && c.take.as_ref().is_some_and(|t| t.pdc != playback_latency_with(&c.project, sr, &c.plugin_lat));
        c.graph_deferred |= defer;
        if d.mixer && !defer {
            c.graph_deferred = false;
            c.sent_late = late;
            // the rebuild can replace hosted instances: a latency report that was being
            // collected while this runs belongs to the old instances (refresh_plugin_latency)
            c.plugin_gen += 1;
            // by id and kind: an id whose kind changed is a different effect, whose processor
            // must be rebuilt, not carried (the builder only skips ids it holds as live)
            let now: HashMap<Id, FxKind> = c.project.inserts.iter().flat_map(|m| m.all_fx().map(|f| (f.id, f.kind))).collect();
            let stale: Vec<Id> = c.live_fx.iter().filter_map(|(id, k)| (now.get(id) != Some(k)).then_some(*id)).collect();
            for gone in stale {
                self.factory.release(gone);
                c.fx_errors.remove(&gone);
            }
            let mut errs = std::mem::take(&mut c.fx_errors);
            let mut hosted = std::mem::take(&mut c.plugin_lat);
            let mut side = std::mem::take(&mut c.plugin_side);
            let mut graph = build_graph(&c.project, &c.live_fx, sr, max_block, &*self.factory, true, &mut errs, &mut hosted, &mut side);
            graph.monitor_track = monitor_of(c);
            graph.live = live_lanes(c);
            for s in graph.inserts.iter_mut().flat_map(|i| i.fx.iter_mut()) {
                s.fresh = c.replace_fx.contains(&s.id);
            }
            c.replace_fx.clear();
            c.fx_errors = errs;
            c.plugin_lat = hosted;
            c.plugin_side = side;
            c.live_fx = graph.inserts.iter().flat_map(|i| i.fx.iter().map(|s| (s.id, s.kind))).collect();
            c.sent_params = c.project.inserts.iter().flat_map(|m| m.all_fx()).map(|f| (f.id, fx_send(f, &c.project))).collect();
            // fresh processors got their maps in `build_graph`; carried ones keep what they had
            let fresh: HashSet<Id> = graph.inserts.iter().flat_map(|i| i.fx.iter()).filter(|s| s.proc.is_some()).map(|s| s.id).collect();
            c.sent_maps.retain(|id, _| now.contains_key(id) && !fresh.contains(id));
            for f in c.project.inserts.iter().flat_map(|m| m.all_fx()) {
                if let (true, Some(m)) = (fresh.contains(&f.id), f.maps.as_ref()) {
                    c.sent_maps.insert(f.id, m.clone());
                }
            }
            // likewise the suite effects' value sets
            c.sent_suite.retain(|id, _| now.contains_key(id) && !fresh.contains(id));
            for f in c.project.inserts.iter().flat_map(|m| m.all_fx()).filter(|f| f.kind.is_suite() && fresh.contains(&f.id)) {
                c.sent_suite.insert(f.id, crate::dsp::suite::studio::values(f, Some(&c.project)));
            }
            // a fresh Forge was built with its Morph B side
            c.sent_morph.retain(|id, _| now.contains_key(id) && !fresh.contains(id));
            for f in c.project.inserts.iter().flat_map(|m| m.all_fx()).filter(|f| fresh.contains(&f.id)) {
                if let Some(b) = crate::dsp::suite::studio::morph_values(f, &c.project) {
                    c.sent_morph.insert(f.id, b);
                }
            }
            // a fresh device was built in the song's key
            c.sent_song.retain(|id, _| now.contains_key(id) && !fresh.contains(id));
            for f in c.project.inserts.iter().flat_map(|m| m.all_fx()).filter(|f| fresh.contains(&f.id)) {
                if let Some(s) = crate::dsp::suite::studio::song_data(f.kind, &c.project) {
                    c.sent_song.insert(f.id, s);
                }
            }
            send(c, Cmd::Graph(Box::new(graph)));
            send_suite(c);
        } else {
            // the values first: an Expanse routes its Classic block by the mode they set (and
            // a song edit, a new key or drop marker, reaches the suite rows that read it)
            send_suite(c);
            if d.params || defer {
                send_mix(c);
            }
        }
        if (d.params || d.timeline) && c.sent_launch_q != c.project.stin.session.quantize {
            c.sent_launch_q = c.project.stin.session.quantize;
            send(c, Cmd::LaunchQuantize(c.sent_launch_q));
        }
        if d.mixer || d.params || defer {
            let changed: Vec<(Id, crate::model::WarpMaps)> = c
                .project
                .inserts
                .iter()
                .flat_map(|m| m.all_fx())
                .filter_map(|f| f.maps.as_ref().map(|m| (f.id, m)))
                .filter(|(id, m)| c.sent_maps.get(id) != Some(*m))
                .map(|(id, m)| (id, m.clone()))
                .collect();
            for (id, m) in changed {
                send(c, Cmd::FxData { fx: id, data: Box::new(m.clone()) });
                c.sent_maps.insert(id, m);
            }
        }
        // A mixer rebuild can shift insert indices without changing the song timeline.
        // Refresh MIDI addresses with that graph before a held controller writes again.
        if d.timeline || retry_timeline || (d.mixer && !defer && (!c.project.cc_maps.is_empty() || !c.global_cc_maps.is_empty())) {
            let gesture_open = c.gesture.is_some();
            let audition = live_audition(c);
            // a resample does not hear the takes already on the track it records to
            let hushed = c.take.as_ref().filter(|t| t.hushes(&c.project)).map(|t| (t.track as u32, t.keep));
            let Core { project, sources, keys, auto_overrides, .. } = c;
            let quiet = hushed.map(|(track, keep)| {
                let mut p = project.clone();
                if let Some(k) = keep {
                    // a redo: the old take drops out for the spot, and the song runs through it
                    p.loop_range = None;
                    p.clips = p.clips.into_iter().flat_map(|x| around_spot(x, track, k.a, k.b)).collect();
                    return p;
                }
                for x in p.clips.iter_mut().filter(|x| x.track == track && matches!(x.kind, ClipKind::Audio | ClipKind::Comp)) {
                    x.muted = true;
                }
                p
            });
            let stale = gesture_open;
            let mut takes = comp_audio(sources, &project.comps);
            takes.extend(sample_audio(sources, &project.channels));
            let bpm = project.bpm;
            let stretched = sampler_stretches(sources, &project.channels, bpm, stale);
            let active_maps = super::midi_cc::active_cc_maps(project, &c.global_cc_maps);
            let mut tl = build_timeline(
                quiet.as_ref().unwrap_or(project),
                &active_maps,
                c.selected_channel,
                &mut |clip| sources.clip_play(clip, stale, bpm),
                &takes,
                &audition,
                keys,
                &*auto_overrides,
                &stretched,
            );
            sources.prune_last_renders(project.clips.iter().chain(project.stin.session.slots.iter().map(|s| &s.clip)));
            mark_swaps(&mut tl, &c.project, &mut c.sent_clip_audio);
            // a dropped timeline is rebuilt at the next sync: the Resonator routes (and anything
            // else sent with it) never run against an older song for longer than that
            // held back with the Resonator routes its notes need: the two go out together
            let sent = !routes_held && c.wires.as_mut().is_some_and(|w| w.cmds.push(Cmd::Timeline(Box::new(tl))).is_ok());
            if !sent {
                log::warn!("audio command queue full; the timeline will be sent again on the next sync");
                c.timeline_retry = true;
            }
        }
        // after the timeline: a binding that is gone from it no longer writes, and only
        // then may its target be put back to the project value (the controller wrote it)
        if d.timeline && super::midi_cc::resend_unbound(c) {
            send_mix(c);
        }
        if d.timeline || d.mixer || d.params {
            super::midi_cc::sync_manual_values(c);
        }
    }

    /// Asks the live hosted plugins for their latency again; when one changed, the
    /// mixer graph is rebuilt (running instances are kept) so the compensation follows.
    /// The factory is asked without the engine lock: it may wait for the UI thread.
    /// Returns whether anything changed.
    pub fn refresh_plugin_latency(&self) -> bool {
        let (ids, gen): (Vec<Id>, u64) = {
            let c = self.core.lock();
            if c.wires.is_none() {
                return false;
            }
            (c.plugin_lat.keys().copied().collect(), c.plugin_gen)
        };
        if ids.is_empty() {
            return false;
        }
        let now: Vec<(Id, usize)> = ids.into_iter().filter_map(|id| self.factory.latency(id).map(|l| (id, l))).collect();
        let mut c = self.core.lock();
        // the query ran without the lock: if the instances were replaced meanwhile, the
        // reports answer for the old ones — drop the whole batch, the next poll re-asks
        if c.plugin_gen != gen {
            return false;
        }
        let mut changed = false;
        for (id, l) in now {
            if let Some(old) = c.plugin_lat.get_mut(&id) {
                if *old != l {
                    log::info!("plugin {id}: latency {old} -> {l} samples; re-planning delay compensation");
                    *old = l;
                    changed = true;
                }
            }
        }
        if changed {
            self.sync(&mut c, Dirty { mixer: true, ..Default::default() });
        }
        changed
    }

    /// Tries every hosted plugin that did not load once more (an effect or a plugin
    /// instrument with an `fx_errors` entry): after the user chose to load one that StinStudio's
    /// safety check refused, or installed what was missing. Running instances are kept.
    pub fn retry_plugins(&self) {
        let mut c = self.core.lock();
        let failed: Vec<Id> = c.fx_errors.keys().copied().collect();
        if failed.is_empty() {
            return;
        }
        for id in failed {
            // an instrument channel is made again by `sync_plugs`; an effect by the graph build,
            // which makes only the slots it does not already hold (a failed one is held empty)
            c.plugs.remove(&id);
            c.live_fx.remove(&id);
        }
        self.sync(&mut c, Dirty { mixer: true, ..Default::default() });
        self.changed(c);
    }

    /// Takes the factory's newly stopped plugins into `fx_errors` (their slots play silence
    /// meanwhile). Returns whether anything was reported.
    pub fn poll_plugin_failures(&self) -> bool {
        // under the lock a reload takes: a stop sampled here belongs to the instance the slot
        // still has, never to an old one a reload replaced in between
        let mut c = self.core.lock();
        let failed = self.factory.failures();
        if failed.is_empty() {
            return false;
        }
        let mut any = false;
        for (id, why) in failed {
            let present = c.project.find_fx(id).is_some() || c.project.channel(id).is_some();
            if present && c.fx_errors.get(&id) != Some(&why) {
                c.fx_errors.insert(id, why);
                any = true;
            }
        }
        if any {
            self.changed(c);
        }
        any
    }

    /// Makes one hosted plugin (an effect, or a plugin instrument's channel) again from its
    /// most recent state (read from the running instance when it still answers, else the last
    /// one read): after its process crashed, or to apply a new hosting choice. Everything
    /// else keeps running; the slot's id, routing and automation stay. `Err` with the slot's
    /// error when the new instance does not start (the slot is silent then).
    pub fn reload_plugin(&self, id: Id) -> Result<(), String> {
        // the state is read without the lock (a separate process may take a while to answer):
        // a project opened meanwhile may reuse the id, and must not get this one's state; a
        // reload that finished meanwhile replaced the instance this state came from
        let (epoch, reloads) = {
            let c = self.core.lock();
            (c.replaced_at, c.reloads.get(&id).copied())
        };
        let last = self.factory.state(id).or_else(|| self.factory.last_state(id));
        let mut c = self.core.lock();
        if c.replaced_at != epoch {
            return Err("another project was opened while the plugin was being reloaded".into());
        }
        if c.reloads.get(&id).copied() != reloads {
            return Err("the plugin was reloaded again meanwhile; try again".into());
        }
        let project = &mut c.project;
        let plugin = match project.find_fx(id).is_some() {
            true => project.fx_mut(id).and_then(|f| f.plugin.as_mut()),
            false => project.channels.iter_mut().find(|ch| ch.id == id).and_then(|ch| match &mut ch.src {
                ChannelSrc::Plugin { plugin } => Some(plugin),
                _ => None,
            }),
        };
        let Some(plugin) = plugin else {
            return Err(format!("{id} is not a hosted plugin effect or instrument"));
        };
        if let Some(st) = last {
            plugin.state = Some(st);
        }
        *c.reloads.entry(id).or_default() += 1;
        if c.off.remove(&id) {
            self.factory.allow(id);
            self.shared.lock().parts.set_off(c.off.iter().copied());
        }
        c.plugin_gen += 1;
        // the old instance goes whether or not the new one starts: a replacement that fails
        // leaves the slot silent with its error, not the old instance playing on
        self.factory.release(id);
        if c.plugs.remove(&id).is_some() {
            send(&mut c, Cmd::PlugRemove(id));
            c.keystone.remove(&id); // its Keystone slot goes with it
        }
        if c.live_fx.remove(&id).is_some() {
            c.replace_fx.insert(id);
        }
        c.fx_errors.remove(&id);
        self.sync(&mut c, Dirty { mixer: true, ..Default::default() });
        let failed = c.fx_errors.get(&id).cloned();
        self.changed(c);
        failed.map_or(Ok(()), Err)
    }

    /// Frames between the timeline and the speakers inside the mixer of the running audio
    /// half, hosted plugins included (`playback_latency` counts built-in effects only).
    pub fn playback_latency(&self) -> usize {
        let c = self.core.lock();
        let sr = c.wires.as_ref().map_or(48_000.0, |w| w.sr);
        playback_latency_with(&c.project, sr, &c.plugin_lat)
    }
}

/// Loaded audio of every take source of `comps`.
pub(crate) fn comp_audio(store: &SourceStore, comps: &[Comp]) -> HashMap<Id, Arc<Audio>> {
    comps.iter().flat_map(|cp| cp.takes.iter()).filter_map(|t| store.get(t.source).map(|a| (t.source, a.clone()))).collect()
}

/// Sampler channels' pitch-keeping fit-to-tempo stretches (channel id → the stretched part and
/// its stretch ratio), see [`SourceStore::sampler_stretch_request`].
pub(crate) type SmpStretches = HashMap<Id, (Arc<Audio>, f64)>;

/// The sampler stretches that are rendered; the missing ones are queued for the background
/// renderer (the samplers play resampled until a rebuild after they are done) — unless
/// `stale` (a drag is in progress: they are queued when it ends).
pub(crate) fn sampler_stretches(store: &mut SourceStore, chans: &[Channel], bpm: f64, stale: bool) -> SmpStretches {
    chans
        .iter()
        .filter_map(|c| match &c.src {
            ChannelSrc::Sample { source, sampler, slices, .. } if slices.is_empty() => {
                store.sampler_stretch(*source, sampler, bpm, !stale).map(|x| (c.id, x))
            }
            _ => None,
        })
        .collect()
}

/// Loaded audio of every sampler channel.
pub(crate) fn sample_audio(store: &SourceStore, chans: &[Channel]) -> HashMap<Id, Arc<Audio>> {
    chans
        .iter()
        .filter_map(|c| match c.src {
            ChannelSrc::Sample { source, .. } => store.get(source).map(|a| (source, a.clone())),
            ChannelSrc::Synth { .. }
            | ChannelSrc::Keys { .. }
            | ChannelSrc::MusicBox { .. }
            | ChannelSrc::Resonator { .. }
            | ChannelSrc::Hybrid { .. }
            | ChannelSrc::Rack { .. }
            | ChannelSrc::Plugin { .. } => None,
        })
        // Chop Multi's zone maps play more recordings of the project (one held as its stream
        // file is read from the file: see `SourceStore::held_files`)
        .chain(
            chans
                .iter()
                .flat_map(crate::dsp::suite::cstudio::multi_sources)
                .filter(|id| !store.is_held(*id))
                .filter_map(|id| store.get(id).map(|a| (id, a.clone()))),
        )
        // Vertex's loaded sample and User wavetables
        .chain(
            chans
                .iter()
                .filter_map(crate::dsp::suite::vstudio::full)
                .flat_map(|v| v.sample.into_iter().chain(v.tables.values().copied()))
                .filter_map(|id| store.get(id).map(|a| (id, a.clone()))),
        )
        // Pulse's lanes play their sample layers' recordings
        .chain(
            chans
                .iter()
                .filter_map(crate::dsp::suite::pstudio::full)
                .flat_map(|v| v.samples.values().copied())
                .filter_map(|id| store.get(id).map(|a| (id, a.clone()))),
        )
        .collect()
}

/// Auditions that still point at an existing take.
pub(crate) fn live_audition(c: &Core) -> HashMap<Id, Id> {
    c.audition.iter().filter(|(cp, t)| c.project.comp(**cp).is_some_and(|x| x.take(**t).is_some())).map(|(a, b)| (*a, *b)).collect()
}

fn fx_send(f: &Fx, p: &crate::model::Project) -> (Option<ParamBlock>, f32) {
    (fx_block(f, p), f.mix.clamp(0.0, 1.0))
}

/// The parameter block an effect's `set_params` takes: none for a hosted plugin, an Expanse's
/// Classic block or none for a suite effect (their values go through `Cmd::FxData`).
fn fx_block(f: &Fx, p: &crate::model::Project) -> Option<ParamBlock> {
    if f.kind == FxKind::Plugin {
        None
    } else if f.kind.is_suite() {
        crate::dsp::suite::studio::classic_block_in(f, p)
    } else {
        Some(param_block_for(f, p))
    }
}

pub(crate) fn c_watch(w: &[Id]) -> Vec<Id> {
    w.to_vec()
}

/// Brings the audio thread's synth instances in line with the project's synth channels:
/// new channels get an instance (built here, off the audio thread), changed ones their new
/// patch, removed ones are dropped.
/// The mixer's fast path: every insert's, track's and channel's level and pan, and the
/// effect parameters that changed since they were last sent.
/// Sends each suite effect's value set that changed since the audio thread last got it.
fn send_suite(c: &mut Core) {
    let changed: Vec<(Id, FxKind, Vec<f32>)> = c
        .project
        .inserts
        .iter()
        .flat_map(|m| m.all_fx())
        .filter(|f| f.kind.is_suite())
        .map(|f| (f.id, f.kind, crate::dsp::suite::studio::values(f, Some(&c.project))))
        .filter(|(id, _, v)| c.sent_suite.get(id) != Some(v))
        .collect();
    let sr = c.wires.as_ref().map_or(0.0, |w| w.sr);
    for (id, kind, v) in changed {
        if let Some(data) = crate::dsp::suite::studio::values_data(kind, &v) {
            // a Carve in Linear phase: a new kernel when its curve moved, designed here and
            // sent after the values (the device keeps one for a resolution it is not on yet)
            let stamp = crate::dsp::suite::studio::linear_stamp(kind, &v, sr);
            let was = c.sent_suite.get(&id).and_then(|old| crate::dsp::suite::studio::linear_stamp(kind, old, sr));
            send(c, Cmd::FxData { fx: id, data });
            if stamp.is_some() && stamp != was {
                if let Some(k) = crate::dsp::suite::studio::linear_kernel(kind, &v, sr) {
                    send(c, Cmd::FxData { fx: id, data: k });
                }
            }
            // an Expanse in Convolve: a new impulse-response kernel when its shape moved (with
            // a fresh state only for another response)
            let old = c.sent_suite.get(&id);
            let ir = crate::dsp::suite::studio::ir_stamp(kind, &v, &c.project, sr);
            if ir.is_some() && ir != old.and_then(|o| crate::dsp::suite::studio::ir_stamp(kind, o, &c.project, sr)) {
                if let Some(k) = crate::dsp::suite::studio::ir_data(kind, &v, old.map(|o| &o[..]), &c.project, sr) {
                    send(c, Cmd::FxData { fx: id, data: k });
                }
            }
            c.sent_suite.insert(id, v);
        }
    }
    // the song key for the devices that take it by method: a running one hears a key change
    let songs: Vec<(Id, crate::dsp::suite::kit::SongData)> = c
        .project
        .inserts
        .iter()
        .flat_map(|m| m.all_fx())
        .filter_map(|f| crate::dsp::suite::studio::song_data(f.kind, &c.project).map(|s| (f.id, s)))
        .filter(|(id, s)| c.sent_song.get(id) != Some(s))
        .collect();
    for (id, s) in songs {
        send(c, Cmd::FxData { fx: id, data: Box::new(s) });
        c.sent_song.insert(id, s);
    }
    // Forge's Morph B side, stored or cleared
    let morphs: Vec<(Id, Option<Vec<f32>>)> = c
        .project
        .inserts
        .iter()
        .flat_map(|m| m.all_fx())
        .filter_map(|f| crate::dsp::suite::studio::morph_values(f, &c.project).map(|b| (f.id, b)))
        .filter(|(id, b)| c.sent_morph.get(id) != Some(b))
        .collect();
    for (id, b) in morphs {
        send(c, Cmd::FxData { fx: id, data: crate::dsp::suite::studio::morph_data(b.as_deref()) });
        c.sent_morph.insert(id, b);
    }
}

fn send_mix(c: &mut Core) {
    let mut m = mix_state(&c.project);
    m.monitor_track = monitor_of(c);
    m.live = live_lanes(c);
    send(c, Cmd::Mix(Box::new(m)));
    let changed: Vec<(Id, (Option<ParamBlock>, f32))> = c
        .project
        .inserts
        .iter()
        .flat_map(|m| m.all_fx())
        .map(|f| (f.id, fx_send(f, &c.project)))
        .filter(|(id, pb)| c.sent_params.get(id) != Some(pb))
        .collect();
    for (id, (params, mix)) in changed {
        c.sent_params.insert(id, (params, mix));
        send(c, Cmd::Params { fx: id, params, mix });
    }
}

fn sync_synths(c: &mut Core, sr: f32) {
    let want: Vec<(Id, crate::poly::Patch)> = c
        .project
        .channels
        .iter()
        .filter_map(|ch| match &ch.src {
            // Vertex's Full engine plays on the instrument path (`sync_vertex`), and so does a
            // Synth channel with a Keystone (`sync_keystone_synths`)
            _ if crate::dsp::suite::vstudio::full(ch).is_some()
                || crate::dsp::suite::pstudio::full(ch).is_some()
                || crate::dsp::suite::gstudio::full(ch).is_some()
                || crate::dsp::suite::kstudio::synth_patch(ch, &c.project).is_some() =>
            {
                None
            }
            ChannelSrc::Synth { synth } => Some((ch.id, crate::poly::params::resolve(synth))),
            ChannelSrc::Hybrid { hybrid } => Some((ch.id, crate::poly::params::resolve_hybrid(hybrid))),
            _ => None,
        })
        .collect();
    let gone: Vec<Id> = c.synths.keys().filter(|id| !want.iter().any(|(w, _)| w == *id)).copied().collect();
    for id in gone {
        c.synths.remove(&id);
        send(c, Cmd::SynthRemove(id));
    }
    for (id, patch) in want {
        match c.synths.get(&id) {
            None => {
                c.synths.insert(id, patch);
                send(c, Cmd::SynthAdd(Box::new(crate::poly::SynthInst::new(id, patch, sr))));
            }
            Some(old) if *old != patch => {
                c.synths.insert(id, patch);
                send(c, Cmd::SynthPatch { chan: id, patch: Box::new(patch) });
            }
            _ => {}
        }
    }
}

/// Brings the audio thread's Resonator routes and live parameters in line with the project.
/// `timeline`: a timeline goes out with this sync. Whatever the full command queue turned away
/// is retried (`Core::res_retry`, see `Engine::housekeeping`). Returns whether new routes are
/// still held back: the timeline that uses them must wait for them.
fn sync_resonators(c: &mut Core, sr: f32, max_block: usize, timeline: bool) -> bool {
    let mut failed = false;
    let routes = resonator_routes(&c.project);
    if routes != c.resonator_routes {
        let fx = make_resonator_fx(&routes, &c.resonator_routes, sr, max_block);
        if let Some(w) = c.wires.as_mut() {
            // the routes and the timeline whose notes use them go together: with a timeline to
            // send, the routes go only when both fit (else both wait for the next sync)
            let room = if timeline { 2 } else { 1 };
            if w.cmds.slots() >= room && w.cmds.push(Cmd::ResFx(fx)).is_ok() {
                c.resonator_routes = routes;
            } else {
                log::warn!("audio command queue full; Resonator routes will retry on the next sync");
                failed = true;
            }
        }
    }
    let routes_held = failed;

    c.resonators.retain(|id, _| c.project.channel(*id).is_some_and(|ch| matches!(ch.src, ChannelSrc::Resonator { .. })));
    for i in 0..c.project.channels.len() {
        let ch = &c.project.channels[i];
        let ChannelSrc::Resonator { resonator } = &ch.src else { continue };
        let (chan, params) = (ch.id, resonator.to_params());
        match c.resonators.get(&chan) {
            // a new channel gets its parameters with the timeline (`ChanRt::res`)
            None => {
                c.resonators.insert(chan, params);
            }
            Some(old) if *old != params => {
                // the cache moves only once the audio thread has the values: a full queue leaves
                // it behind, and the next sync sends them again
                let sent = c.wires.as_mut().is_some_and(|w| w.cmds.push(Cmd::ResParams { chan, params }).is_ok());
                if sent {
                    c.resonators.insert(chan, params);
                } else {
                    log::warn!("audio command queue full; Resonator parameters will retry on the next sync");
                    failed = true;
                }
            }
            Some(_) => {}
        }
    }
    c.res_retry = failed;
    routes_held
}

/// All destinations a Resonator can reach. Song notes of an unrouted channel follow their clip's
/// track. Its pattern playback and live auditions go straight to an insert (see `Rt`) through
/// one shared audition route ([`crate::resonator::AUDITION`]).
pub(super) fn resonator_routes(p: &Project) -> Vec<crate::resonator::FxRoute> {
    use crate::{resonator::FxRoute, synth::Dest};
    use std::collections::BTreeSet;

    let ins_by_id: HashMap<_, _> = p.inserts.iter().enumerate().map(|(i, m)| (m.id, i)).collect();
    let resonators: HashMap<_, _> = p
        .channels
        .iter()
        .filter(|ch| matches!(ch.src, ChannelSrc::Resonator { .. }))
        .map(|ch| (ch.id, ch.insert.and_then(|id| ins_by_id.get(&id).copied())))
        .collect();
    if resonators.is_empty() {
        return Vec::new();
    }

    let mut routes = BTreeSet::new();
    for (&chan, &insert) in &resonators {
        match insert {
            Some(i) => routes.insert(FxRoute { chan, dest: Dest::Insert(i), bus_id: p.inserts[i].id }),
            // live and pattern-mode notes of an unrouted channel can go to any insert (the
            // master, the armed track's, the home of the pattern being edited): one effect
            // follows them, so the memory stays one reverb per channel whatever the project holds
            None => routes.insert(FxRoute::audition(chan)),
        };
    }

    let mut tracks_by_pattern: HashMap<Id, BTreeSet<usize>> = HashMap::new();
    for c in p.clips.iter().filter(|c| c.kind == ClipKind::Pat && (c.track as usize) < p.tracks.len()) {
        tracks_by_pattern.entry(c.source).or_default().insert(c.track as usize);
    }
    for pat in &p.patterns {
        let Some(tracks) = tracks_by_pattern.get(&pat.id) else { continue };
        let chans: BTreeSet<_> = pat.notes.iter().map(|n| n.ch).filter(|ch| resonators.get(ch) == Some(&None)).collect();
        for chan in chans {
            for &i in tracks {
                routes.insert(FxRoute { chan, dest: Dest::Track(i), bus_id: p.tracks[i].id });
            }
        }
    }
    routes.into_iter().collect()
}

pub(super) fn make_resonator_fx(
    routes: &[crate::resonator::FxRoute],
    old: &[crate::resonator::FxRoute],
    sr: f32,
    block: usize,
) -> Vec<crate::resonator::FxSlot> {
    // a route the audio thread already runs keeps its effect (and tail) there, matched by bus
    // id: an edit that only moved its track or insert to another index allocates nothing
    routes
        .iter()
        .map(|&route| crate::resonator::FxSlot {
            route,
            effect: (!old.iter().any(|o| o.same_bus(&route))).then(|| Box::new(crate::resonator::ChannelFx::new(sr, block))),
            out: route.dest,
        })
        .collect()
}

/// Brings the audio thread's Vertex instances in line with the channels that play Vertex's Full
/// engine: a new one is made here, off the audio thread, with its values (and Layer B); a changed
/// value set goes over as data (`Cmd::PlugData`, swapped in without allocating), a changed Layer
/// B as a whole engine built and prepared here; a channel that left the
/// Full engine (or froze) loses its instance, unless a hosted plugin took its place in the same
/// sync. Runs after `sync_plugs`, so a plugin that leaves a channel is removed before Vertex
/// arrives there.
fn sync_vertex(c: &mut Core, sr: f32, max_block: usize) {
    use crate::dsp::suite::vstudio;
    type Want = (Id, (vstudio::Sent, Option<Id>, vstudio::FilesKey));
    let want: Vec<Want> = c
        .project
        .channels
        .iter()
        .filter(|ch| !ch.frozen)
        .filter_map(|ch| vstudio::full(ch).map(|v| (ch.id, (vstudio::sent(v, &c.project), v.input, vstudio::files_key(v)))))
        .collect();
    let files = |c: &Core, id: Id| -> Vec<crate::processor::FxData> {
        match c.project.channel(id).and_then(vstudio::full) {
            Some(v) => vstudio::files_data(v, &|s| c.sources.get(s).cloned()),
            None => vec![],
        }
    };
    let gone: Vec<Id> = c.vertex.keys().filter(|id| !want.iter().any(|(w, _)| w == *id)).copied().collect();
    for id in gone {
        c.vertex.remove(&id);
        c.vertex_live.remove(&id);
        if !c.plugs.contains_key(&id) {
            send(c, Cmd::PlugRemove(id));
            c.keystone.remove(&id); // its Keystone slot goes with it
        }
    }
    for (id, (v, input, fk)) in want {
        match c.vertex.get(&id).cloned() {
            None => {
                let live = Arc::new(crate::dsp::suite::vertex::LiveWave::default());
                c.vertex_live.insert(id, live.clone());
                let mut inst = vstudio::create_live(id, &v.0, v.1.as_deref(), sr, max_block, Some(live));
                for d in vstudio::suite_slots(&v.0, &c.project, sr).into_iter().chain(files(c, id)) {
                    let _ = inst.swap_data(d);
                }
                let mut pi = crate::plug::PlugInst::new(id, inst, max_block);
                pi.input = input;
                send(c, Cmd::PlugAdd(Box::new(pi)));
                c.vertex.insert(id, (v, input, fk));
            }
            Some((old, old_in, old_fk)) if old != v || old_in != input || old_fk != fk => {
                let (values, layer, moved, refile) = (old.0 != v.0, old.1 != v.1, old_in != input, old_fk != fk);
                if refile {
                    for d in files(c, id) {
                        send(c, Cmd::PlugData { chan: id, data: d });
                    }
                }
                // a Suite slot that picks another engine gets it built here
                let slots: Vec<(usize, usize)> = (0..crate::dsp::suite::vertex::suite_slot::N_SUITE)
                    .filter(|k| vstudio::suite_engine(&old.0, *k) != vstudio::suite_engine(&v.0, *k))
                    .map(|k| (k, vstudio::suite_engine(&v.0, k)))
                    .collect();
                for (k, e) in slots {
                    let d = vstudio::suite_slot_data(k, e, &c.project, sr);
                    send(c, Cmd::PlugData { chan: id, data: d });
                }
                if moved {
                    send(c, Cmd::PlugInput { chan: id, insert: input });
                }
                if values {
                    send(c, Cmd::PlugData { chan: id, data: vstudio::values_data(&v.0) });
                }
                if layer {
                    send(c, Cmd::PlugData { chan: id, data: vstudio::layer_data(v.1.as_deref(), sr, max_block) });
                }
                c.vertex.insert(id, (v, input, fk));
            }
            _ => {}
        }
    }
}

/// Brings the audio thread's Pulse instances in line with the channels that play Pulse: a new one
/// is made here, off the audio thread, with its values and grooves; a changed value set or
/// groove goes over as data (`Cmd::PlugData`); a channel that left Pulse (or froze) loses its
/// instance, unless a hosted plugin or Vertex took its place in the same sync.
fn sync_pulse(c: &mut Core, sr: f32, max_block: usize) {
    use crate::dsp::suite::pstudio;
    // a lane's recording counts as sent once it is loaded (one not yet in the store is sent later)
    let samples = |c: &Core, v: &crate::model::PulseState| -> Vec<(u32, Id)> {
        pstudio::samples_key(v).into_iter().filter(|(_, s)| c.sources.get(*s).is_some()).collect()
    };
    type Want = (Id, Vec<f32>, pstudio::BankKey, Vec<(u32, Id)>, Option<Vec<f32>>);
    let want: Vec<Want> = c
        .project
        .channels
        .iter()
        .filter(|ch| !ch.frozen)
        .filter_map(|ch| {
            pstudio::full(ch)
                .map(|v| (ch.id, pstudio::values(v, Some(&c.project)), pstudio::bank_key(v), samples(c, v), v.user_groove.clone()))
        })
        .collect();
    let lane_data = |c: &Core, s: Id| c.sources.get(s).cloned().map(pstudio::lane_data);
    let gone: Vec<Id> = c.pulse.keys().filter(|id| !want.iter().any(|(w, ..)| w == *id)).copied().collect();
    for id in gone {
        c.pulse.remove(&id);
        if !c.plugs.contains_key(&id) && !c.vertex.contains_key(&id) {
            send(c, Cmd::PlugRemove(id));
            c.keystone.remove(&id); // its Keystone slot goes with it
        }
    }
    for (id, v, k, s, ug) in want {
        let bank = |c: &Core| c.project.channel(id).and_then(pstudio::full).map(pstudio::bank).unwrap_or_default();
        match c.pulse.get(&id) {
            None => {
                let loaded = s.iter().filter_map(|(l, src)| lane_data(c, *src).map(|d| (*l as usize, d))).collect();
                let mut inst = pstudio::create(&v, bank(c), loaded, sr, max_block);
                if let Some(p) = c.project.channel(id).and_then(pstudio::full) {
                    let _ = inst.swap_data(pstudio::user_groove(p));
                }
                send(c, Cmd::PlugAdd(Box::new(crate::plug::PlugInst::new(id, inst, max_block))));
                c.pulse.insert(id, (v, k, s, ug));
            }
            Some((old_v, old_k, old_s, old_ug)) => {
                let (new_v, new_k, new_s, new_ug) = (*old_v != v, *old_k != k, *old_s != s, *old_ug != ug);
                // each lane whose recording changed or went
                let lanes: Vec<(u32, Option<Id>)> = if new_s {
                    let mut l: Vec<(u32, Option<Id>)> = s.iter().filter(|x| !old_s.contains(x)).map(|(l, src)| (*l, Some(*src))).collect();
                    l.extend(old_s.iter().filter(|(ol, _)| !s.iter().any(|(nl, _)| nl == ol)).map(|(ol, _)| (*ol, None)));
                    l
                } else {
                    vec![]
                };
                if new_k {
                    send(c, Cmd::PlugData { chan: id, data: Box::new(bank(c)) });
                }
                if new_ug {
                    let d = c.project.channel(id).and_then(pstudio::full).map(pstudio::user_groove);
                    if let Some(d) = d {
                        send(c, Cmd::PlugData { chan: id, data: d });
                    }
                }
                if new_v {
                    send(c, Cmd::PlugData { chan: id, data: pstudio::values_data(&v) });
                }
                for (l, src) in lanes {
                    let d = src.and_then(|x| lane_data(c, x));
                    send(c, Cmd::PlugData { chan: id, data: pstudio::lane_sample(l as usize, d) });
                }
                if new_v || new_k || new_s || new_ug {
                    c.pulse.insert(id, (v, k, s, ug));
                }
            }
        }
    }
}

/// Brings the audio thread's Grove instances in line with the channels that play Grove: a new one
/// is made here, off the audio thread, with its values; a changed value set goes over as data
/// (`Cmd::PlugData`); a channel that left Grove (or froze) loses its instance, unless a hosted
/// plugin, Vertex or Pulse took its place in the same sync.
fn sync_grove(c: &mut Core, sr: f32, max_block: usize) {
    use crate::dsp::suite::gstudio;
    let want: Vec<(Id, Vec<f32>, Option<Id>)> = c
        .project
        .channels
        .iter()
        .filter(|ch| !ch.frozen)
        .filter_map(|ch| gstudio::full(ch).map(|v| (ch.id, gstudio::values(v, Some(&c.project)), v.input)))
        .collect();
    let gone: Vec<Id> = c.grove.keys().filter(|id| !want.iter().any(|(w, _, _)| w == *id)).copied().collect();
    for id in gone {
        c.grove.remove(&id);
        if !c.plugs.contains_key(&id) && !c.vertex.contains_key(&id) && !c.pulse.contains_key(&id) {
            send(c, Cmd::PlugRemove(id));
            c.keystone.remove(&id); // its Keystone slot goes with it
        }
    }
    let bpm = c.project.bpm;
    for (id, v, input) in want {
        match c.grove.get(&id) {
            None => {
                let inst = gstudio::create(&v, bpm, sr, max_block);
                let mut pi = crate::plug::PlugInst::new(id, inst, max_block);
                pi.input = input;
                send(c, Cmd::PlugAdd(Box::new(pi)));
                c.grove.insert(id, (v, input));
            }
            Some((old, old_in)) if *old != v || *old_in != input => {
                let (values_changed, input_changed) = (*old != v, *old_in != input);
                if values_changed {
                    send(c, Cmd::PlugData { chan: id, data: gstudio::values_data(&v) });
                }
                if input_changed {
                    send(c, Cmd::PlugInput { chan: id, insert: input });
                }
                c.grove.insert(id, (v, input));
            }
            _ => {}
        }
    }
}

/// Synth channels with a Keystone play their built-in synth as an instrument instance
/// (`kstudio::SynthInstrument`), so Keystone can sit in front of it: a new one is made here with
/// the channel's patch, a patch edit goes over as data, a channel that lost its Keystone (or
/// went to Vertex's Full engine or Pulse) loses it, unless another instance took its place.
fn sync_keystone_synths(c: &mut Core, sr: f32, max_block: usize) {
    use crate::dsp::suite::kstudio;
    let want: Vec<(Id, crate::poly::Patch)> =
        c.project.channels.iter().filter_map(|ch| kstudio::synth_patch(ch, &c.project).map(|p| (ch.id, p))).collect();
    let gone: Vec<Id> = c.ks_synths.keys().filter(|id| !want.iter().any(|(w, _)| w == *id)).copied().collect();
    for id in gone {
        c.ks_synths.remove(&id);
        if !c.plugs.contains_key(&id)
            && !c.vertex.contains_key(&id)
            && !c.pulse.contains_key(&id)
            && !c.grove.contains_key(&id)
            && !c.chop.contains_key(&id)
        {
            send(c, Cmd::PlugRemove(id));
            c.keystone.remove(&id);
        }
    }
    for (id, patch) in want {
        match c.ks_synths.get(&id) {
            None => {
                let inst = Box::new(kstudio::SynthInstrument::new(crate::poly::SynthInst::new(id, patch, sr)));
                send(c, Cmd::PlugAdd(Box::new(crate::plug::PlugInst::new(id, inst, max_block))));
                c.ks_synths.insert(id, patch);
            }
            Some(old) if *old != patch => {
                send(c, Cmd::PlugData { chan: id, data: Box::new(patch) });
                c.ks_synths.insert(id, patch);
            }
            _ => {}
        }
    }
}

/// Puts Keystone in front of the instrument instance of every channel that has one
/// (`kstudio`), and keeps its values and the song key current: a new slot is built here, off
/// the audio thread; changes go over as data (`Cmd::PlugData` with a `kstudio::SlotData`). A
/// slot stays with its channel when its instrument is replaced (`PlugBank::add`) and goes with
/// it when the channel loses its instance; a channel that is hosted again gets a new one. Runs
/// after every instrument sync.
fn sync_keystone(c: &mut Core) {
    use crate::dsp::suite::kstudio::{self, SlotData};
    let key = kstudio::song_key(&c.project);
    let hosted = |c: &Core, id: &Id| {
        c.plugs.contains_key(id)
            || c.vertex.contains_key(id)
            || c.pulse.contains_key(id)
            || c.grove.contains_key(id)
            || c.chop.contains_key(id)
            || c.ks_synths.contains_key(id)
    };
    let want: Vec<(Id, Vec<f32>)> =
        c.project.stin.keystone.iter().filter(|(id, _)| hosted(c, id)).map(|(id, s)| (*id, kstudio::values(s))).collect();
    let gone: Vec<Id> = c.keystone.keys().filter(|id| !want.iter().any(|(w, _)| w == *id)).copied().collect();
    for id in gone {
        c.keystone.remove(&id);
        if hosted(c, &id) {
            send(c, Cmd::PlugData { chan: id, data: Box::new(SlotData::Detach) });
        }
    }
    for (id, v) in want {
        match c.keystone.get(&id) {
            None => {
                let Some(s) = c.project.stin.keystone.get(&id) else { continue };
                let slot = kstudio::slot(s, &c.project, &c.link_bus);
                send(c, Cmd::PlugData { chan: id, data: Box::new(SlotData::Attach(slot)) });
                c.keystone.insert(id, (v, key));
            }
            Some((old_v, old_k)) => {
                let (new_v, new_k) = (*old_v != v, *old_k != key);
                if new_v {
                    send(c, Cmd::PlugData { chan: id, data: kstudio::values_data(&v) });
                }
                if new_k {
                    send(c, Cmd::PlugData { chan: id, data: Box::new(SlotData::Key(key)) });
                }
                if new_v || new_k {
                    c.keystone.insert(id, (v, key));
                }
            }
        }
    }
}

/// Brings the audio thread's Chop instances in line with the sampler channels that play one
/// (`cstudio::full`): a new one is made here, off the audio thread, with its values and its
/// data (recording and analysis, worked out here); a changed value set goes over as data, and
/// so does new data when what it depends on changed (`cstudio::DataKey`); a channel that left
/// Chop's instance (or froze) loses it, unless a hosted plugin took its place in the same sync.
fn sync_chop(c: &mut Core, sr: f32, max_block: usize) {
    use crate::dsp::suite::cstudio;
    let bpm = c.project.bpm;
    refresh_map_sources(c);
    hold_map_sources(c);
    let want: Vec<(Id, Vec<f32>, cstudio::DataKey)> = c
        .project
        .channels
        .iter()
        .filter(|ch| !ch.frozen)
        .filter_map(|ch| {
            let v = cstudio::values(cstudio::full(ch)?, Some(&c.project));
            let plan = cstudio::plan(&c.project, ch, c.chop_live.get(&ch.id).unwrap_or(&[0; 2]), false);
            let held = c.chop_srcs.get(&ch.id).map_or(0, |(_, ids)| ids.iter().filter(|id| c.sources.is_held(**id)).count());
            let k = cstudio::data_key(ch, &v, bpm)?.held(&plan, held);
            Some((ch.id, v, k))
        })
        .collect();
    let gone: Vec<Id> = c.chop.keys().filter(|id| !want.iter().any(|(w, _, _)| w == *id)).copied().collect();
    c.chop_stats.retain(|id, _| want.iter().any(|(w, _, _)| w == id));
    c.chop_live
        .retain(|id, _| c.project.channel(*id).and_then(cstudio::chop_state).and_then(|v| v.multi.as_deref()).is_some_and(|m| m.purge));
    for id in gone {
        c.chop.remove(&id);
        if !c.plugs.contains_key(&id) && !c.vertex.contains_key(&id) && !c.pulse.contains_key(&id) && !c.grove.contains_key(&id) {
            send(c, Cmd::PlugRemove(id));
            c.keystone.remove(&id); // its Keystone slot goes with it
        }
    }
    for (id, v, k) in want {
        let data = |c: &mut Core| {
            let ch = c.project.channel(id)?;
            let src = ch.sample_source()?;
            let audio = c.sources.get(src)?.clone();
            let peak = c.project.sources.iter().find(|s| s.id == src).map(|s| s.peak_db);
            let plan = cstudio::plan(&c.project, ch, c.chop_live.get(&id).unwrap_or(&[0; 2]), false);
            let d = cstudio::build_data_held(ch, audio, &v, bpm, peak, &plan, &|id| c.sources.recording(id))?;
            // the map's memory and streaming figures, for Chop's Multi page
            // (every part's map)
            let stats: Vec<(usize, Arc<crate::dsp::suite::chop::stream::Stats>)> = d
                .hosted
                .iter()
                .flat_map(|h| h.chans.iter().enumerate())
                .filter_map(|(i, ch)| ch.keys.as_ref().and_then(|b| b.stream_stats()).map(|st| (i, st.clone())))
                .collect();
            if stats.is_empty() {
                c.chop_stats.remove(&id);
            } else {
                c.chop_stats.insert(id, stats);
            }
            Some(d)
        };
        match c.chop.get(&id).map(|(old_v, old_k)| (*old_v != v, *old_k != k, old_k.same_data(&k))) {
            None => {
                // no instance until the recording is loaded (a later sync makes it)
                let Some(d) = data(c) else { continue };
                let inst = cstudio::create(&v, d, sr, max_block);
                send(c, Cmd::PlugAdd(Box::new(crate::plug::PlugInst::new(id, inst, max_block))));
                c.chop.insert(id, (v, k));
            }
            Some((new_v, mut new_k, same_data)) => {
                let mut k = k;
                if new_k && same_data {
                    // Multi's part settings alone: they go over by themselves, the maps play on
                    send(c, Cmd::PlugData { chan: id, data: k.parts_data() });
                } else if new_k {
                    match data(c) {
                        Some(d) => send(c, Cmd::PlugData { chan: id, data: Box::new(d) }),
                        // a recording of a zone map is still loading: a later sync sends it
                        None => {
                            if let Some((_, old_k)) = c.chop.get(&id) {
                                k = old_k.clone();
                            }
                            new_k = false;
                        }
                    }
                }
                if new_v {
                    send(c, Cmd::PlugData { chan: id, data: cstudio::values_data(&v) });
                }
                if new_v || new_k {
                    c.chop.insert(id, (v, k));
                }
            }
        }
    }
}

/// The sources each Chop channel's zone map plays (`Core::chop_srcs`), parsed again only when
/// its map text changed: a sync runs at every edit, a knob drag's too, and a big map's parse
/// is milliseconds.
fn refresh_map_sources(c: &mut Core) {
    use crate::dsp::suite::cstudio;
    let Core { project, chop_srcs, .. } = c;
    chop_srcs.retain(|id, _| project.channel(*id).and_then(cstudio::chop_state).and_then(|v| v.multi.as_deref()).is_some());
    for ch in &project.channels {
        let Some(m) = cstudio::chop_state(ch).and_then(|v| v.multi.as_deref()) else { continue };
        // every part's map
        let text: String = crate::dsp::suite::chop::parts::maps(m).collect::<Vec<_>>().join("\u{0}");
        if chop_srcs.get(&ch.id).is_some_and(|(t, _)| *t == text) {
            continue;
        }
        chop_srcs.insert(ch.id, (text, cstudio::multi_sources(ch)));
    }
}

/// Chop zone maps' recordings leave memory for their stream files (written in the background,
/// held by `SourceStore::poll_hold`): every source a map names that is decoded, has a file and
/// is not also a sampler channel's own recording (which the channel plays decoded anyway).
fn hold_map_sources(c: &mut Core) {
    let own: HashSet<Id> = c.project.channels.iter().filter_map(Channel::sample_source).collect();
    let todo: Vec<(u64, Arc<Audio>, String)> = c
        .chop_srcs
        .values()
        .flat_map(|(_, ids)| ids.iter().copied())
        .filter(|id| !own.contains(id) && !c.sources.is_held(*id))
        .filter_map(|id| {
            let s = c.project.sources.iter().find(|s| s.id == id)?;
            if s.path.starts_with(crate::factory::SCHEME) {
                return None;
            }
            Some((id, c.sources.get(id)?.clone(), s.path.clone()))
        })
        .collect();
    c.sources.queue_hold(todo);
}

/// Brings the audio thread's plugin instruments in line with the project's plugin channels:
/// a new channel (or one whose plugin changed) gets an instance made here, off the audio
/// thread, from its saved state; a removed one is released. A plugin that does not load
/// leaves its channel silent with an `fx_errors` entry under the channel id; the channel and
/// its saved state stay in the project.
fn sync_plugs(c: &mut Core, sr: f32, max_block: usize, factory: &dyn PluginFactory) {
    let gone: Vec<Id> = c
        .plugs
        .iter()
        // a frozen channel's instrument is unloaded: no CPU, no memory until it is unfrozen
        .filter(|(id, had)| !c.project.channel(**id).filter(|ch| !ch.frozen).and_then(Channel::plugin).is_some_and(|p| p.same_class(had)))
        .map(|(id, _)| *id)
        .collect();
    for id in gone {
        c.plugs.remove(&id);
        c.fx_errors.remove(&id);
        c.plugin_lat.remove(&id);
        factory.release(id);
        send(c, Cmd::PlugRemove(id));
        c.keystone.remove(&id); // its Keystone slot goes with it
    }
    let want: Vec<(Id, PluginRef)> = c
        .project
        .channels
        .iter()
        .filter(|ch| !ch.frozen)
        .filter_map(|ch| ch.plugin().filter(|_| !c.plugs.contains_key(&ch.id)).map(|p| (ch.id, p.clone())))
        .collect();
    for (id, plugin) in want {
        c.plugin_gen += 1; // a latency report under way belongs to the instance before this one
        match factory.create_instrument(id, &plugin, sr, max_block, true) {
            Ok(inst) => {
                c.fx_errors.remove(&id);
                c.plugin_lat.insert(id, inst.latency_samples());
                send(c, Cmd::PlugAdd(Box::new(crate::plug::PlugInst::new(id, inst, max_block))));
            }
            Err(e) => {
                log::warn!("plugin instrument '{}' did not load: {e}", plugin.name);
                c.plugin_lat.remove(&id);
                c.fx_errors.insert(id, e);
            }
        }
        c.plugs.insert(id, plugin);
    }
}

fn audible_tracks(p: &Project) -> Vec<(f32, bool)> {
    let any_solo = p.tracks.iter().any(|t| t.solo);
    p.tracks.iter().map(|t| (fader_gain(t.vol), p.track_audible_with(t, any_solo))).collect()
}

fn audible_inserts(p: &Project) -> Vec<(Id, f32, f32, f32, bool, crate::model::StripEq)> {
    // solo follows the routing: a soloed bus keeps what feeds it, a soloed source its way out
    let heard = crate::routing::audible(p);
    p.inserts
        .iter()
        .zip(heard)
        .map(|(m, heard)| {
            (m.id, fader_gain(m.vol), m.pan.clamp(-1.0, 1.0), if m.width.is_finite() { m.width.clamp(0.0, 2.0) } else { 1.0 }, heard, m.eq)
        })
        .collect()
}

/// Frames between the timeline and the speakers inside the mixer: the slowest path through the
/// inserts to the master (plugin delay compensation lines every path up with it, see
/// `crate::routing::latency`) plus the master chain.
/// Built-in effects only: hosted plugins count as 0 here (see [`Engine::playback_latency`]).
pub fn playback_latency(p: &Project, sr: f32) -> usize {
    playback_latency_with(p, sr, &HashMap::new())
}

/// The plugin instruments that sound late, and what that means for the inserts they play into.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LateInstruments {
    /// (channel, the latency it reports in samples), only those above 0.
    pub chans: Vec<(Id, usize)>,
    /// Per insert, the slowest of them that can play into it (empty when there is none).
    pub src: Vec<usize>,
}

/// Where the late instruments (`hosted`, by channel id) play: the channel's own insert (or its
/// rack's), else the tracks its patterns are on, in the playlist and in Session slots, and the
/// master (a pattern looped on its own plays there).
pub(crate) fn late_instruments(p: &Project, hosted: &HashMap<Id, usize>) -> LateInstruments {
    let late = |c: &Channel| (!c.frozen && c.plugin().is_some()).then(|| hosted.get(&c.id).copied().unwrap_or(0)).filter(|&l| l > 0);
    let chans: Vec<(Id, usize)> = p.channels.iter().filter_map(|c| Some((c.id, late(c)?))).collect();
    if chans.is_empty() {
        return LateInstruments::default();
    }
    let idx = |id: Id| p.inserts.iter().position(|m| m.id == id);
    let mut src = vec![0usize; p.inserts.len()];
    let mut feed = |k: Option<usize>, l: usize| {
        if let Some(s) = k.and_then(|k| src.get_mut(k)) {
            *s = (*s).max(l);
        }
    };
    for ((c, l), owner) in p.channels.iter().map(|c| (c, late(c))).zip(rack_owners(p)) {
        let Some(l) = l else { continue };
        let rack = owner.map(|i| &p.channels[i]);
        if let Some(k) = c.insert.or(rack.and_then(|r| r.insert)).and_then(idx) {
            feed(Some(k), l);
            continue;
        }
        feed(Some(0), l);
        let plays = |id: Id| id == c.id || rack.is_some_and(|r| r.id == id);
        let pats: HashSet<Id> = p.patterns.iter().filter(|pt| pt.notes.iter().any(|n| plays(n.ch))).map(|pt| pt.id).collect();
        for x in p.clips.iter().chain(p.stin.session.slots.iter().map(|s| &s.clip)) {
            if x.kind == ClipKind::Pat && pats.contains(&x.source) {
                feed(p.tracks.get(x.track as usize).and_then(|t| idx(t.insert)), l);
            }
        }
    }
    LateInstruments { chans, src }
}

/// [`playback_latency`] with the latency each hosted plugin reports (`hosted`, by effect or
/// channel id).
pub(crate) fn playback_latency_with(p: &Project, sr: f32, hosted: &HashMap<Id, usize>) -> usize {
    let lat: Vec<usize> = p.inserts.iter().map(|m| m.fx.iter().map(|f| fx_latency(f, sr, hosted, p.bpm)).sum()).collect();
    let routes = crate::routing::latency(p, &crate::routing::order(p), &lat, &late_instruments(p, hosted).src);
    lat.first().copied().unwrap_or(0) + routes.at_master
}

/// Frames between the timeline and insert `id`'s own output (after its fader, before the delay
/// that lines it up with the others): where a resample of it has to be cut. The master, or an
/// insert that is not there: the whole playback latency.
/// `monitored`: the insert is the one the live input is heard through, compensated before its
/// chain (`InsertRt::low_lat`): as late as everything else at the master's input.
pub(crate) fn output_latency(p: &Project, sr: f32, hosted: &HashMap<Id, usize>, id: Id, monitored: bool) -> usize {
    let lat: Vec<usize> = p.inserts.iter().map(|m| m.fx.iter().map(|f| fx_latency(f, sr, hosted, p.bpm)).sum()).collect();
    match p.inserts.iter().position(|m| m.id == id) {
        Some(k) if k > 0 => {
            let routes = crate::routing::latency(p, &crate::routing::order(p), &lat, &late_instruments(p, hosted).src);
            if monitored {
                routes.at_master
            } else {
                routes.input[k] + lat[k]
            }
        }
        _ => playback_latency_with(p, sr, hosted),
    }
}

/// The delay one effect adds: `catalog::latency` for built-in effects, the reported value
/// for hosted plugins (0 when bypassed or not loaded).
fn fx_latency(f: &crate::model::Fx, sr: f32, hosted: &HashMap<Id, usize>, bpm: f64) -> usize {
    match f.kind {
        FxKind::Plugin if f.bypass => 0,
        FxKind::Plugin => hosted.get(&f.id).copied().unwrap_or(0),
        FxKind::Rack => crate::rack::latency(f, |x| fx_latency(x, sr, hosted, bpm)),
        _ => crate::catalog::latency_at(f, sr, bpm),
    }
}

fn monitor_track(p: &Project) -> Option<usize> {
    p.tracks.iter().position(|t| t.arm)
}

/// What stays audible of clip `x` while beats `a`..`b` of `track` are recorded again: all of it on
/// another track, else the parts before and after the spot.
fn around_spot(x: Clip, track: u32, a: f64, b: f64) -> Vec<Clip> {
    let end = x.start + x.len;
    if x.track != track || !matches!(x.kind, ClipKind::Audio | ClipKind::Comp) || x.start >= b || end <= a {
        return vec![x];
    }
    let mut out = vec![];
    if x.start < a {
        out.push(Clip { len: a - x.start, fade_out: 0.0, ..x.clone() });
    }
    if end > b {
        out.push(Clip { start: b, len: end - b, offset: x.offset + b - x.start, fade_in: 0.0, ..x });
    }
    out
}

/// Every track that takes live input, the monitored one first, the other armed ones after it.
pub(crate) fn live_lanes(c: &Core) -> Lanes {
    let first = monitor_of(c);
    lanes_from(&c.project, first)
}

fn lanes_from(p: &Project, first: Option<usize>) -> Lanes {
    let mut l = Lanes::default();
    let armed = p.tracks.iter().enumerate().filter(|(i, t)| t.arm && Some(*i) != first).map(|(i, _)| i);
    for i in first.into_iter().chain(armed) {
        if let Some(t) = p.tracks.get(i) {
            l.add(i, t.in_src());
        }
    }
    l
}

/// The track the live input is monitored through: the armed one, else the one being recorded
/// on. `None`: the input is heard dry on the master.
pub(crate) fn monitor_of(c: &Core) -> Option<usize> {
    monitor_track(&c.project).or_else(|| c.take.as_ref().map(|t| t.track))
}

pub(crate) fn mix_state(p: &Project) -> MixState {
    let sends = p
        .inserts
        .iter()
        .flat_map(|m| {
            m.sends.iter().map(move |s| (m.id, s.to, if s.gain.is_finite() { s.gain.clamp(0.0, crate::routing::SEND_MAX) } else { 1.0 }))
        })
        .collect();
    MixState {
        inserts: audible_inserts(p),
        sends,
        tracks: audible_tracks(p),
        monitor_track: monitor_track(p),
        live: Lanes::default(),
        chans: audible_channels(p),
    }
}

/// (gain, pan, audible) of every channel, in project order. Solo works like the mixer's:
/// with any channel soloed, only soloed channels play.
/// For each channel, the index of the rack channel that plays it.
fn rack_owners(p: &Project) -> Vec<Option<usize>> {
    let mut out = vec![None; p.channels.len()];
    for (k, r) in p.channels.iter().enumerate().filter_map(|(k, c)| Some((k, crate::rack::state(c)?))) {
        for x in &r.chains {
            if let Some(i) = p.channels.iter().position(|c| c.id == x.chan) {
                out[i] = Some(k);
            }
        }
    }
    out
}

fn audible_channels(p: &Project) -> Vec<(f32, f32, bool)> {
    let any_solo = p.channels.iter().any(|c| c.solo);
    let racks = rack_owners(p);
    p.channels
        .iter()
        .zip(&racks)
        .map(|(c, owner)| {
            // a rack's mute and solo hold for its chains (its level and pan: `Rt::rack_levels`)
            let o = owner.map(|i| &p.channels[i]);
            let on = !c.mute && !o.is_some_and(|o| o.mute) && (!any_solo || c.solo || o.is_some_and(|o| o.solo));
            (c.gain(), c.pan.clamp(-1.0, 1.0), on)
        })
        .collect()
}

/// The earliest clip of each pattern decides where its live auditions go.
fn first_pattern_tracks(p: &Project) -> HashMap<Id, (f64, u32)> {
    let mut first = HashMap::new();
    for c in p.clips.iter().filter(|c| c.kind == ClipKind::Pat) {
        let e = first.entry(c.source).or_insert((c.start, c.track));
        if c.start < e.0 {
            *e = (c.start, c.track);
        }
    }
    first
}

/// The channel table and the patterns for the audio thread. Swing and feel are applied here (when
/// the timeline is built, i.e. at schedule time, never written into the notes); notes of
/// unknown channels and notes past the pattern end are left out.
fn build_patterns(
    p: &Project,
    audio: &HashMap<Id, Arc<Audio>>,
    keys: &HashMap<String, Arc<crate::keys::KeysBank>>,
    stretched: &SmpStretches,
) -> (Vec<ChanRt>, Vec<PatRt>) {
    let ins_idx = |id: Id| p.inserts.iter().position(|m| m.id == id);
    let track_ins = |track: u32| p.tracks.get(track as usize).and_then(|t| ins_idx(t.insert));
    let first = first_pattern_tracks(p);
    let pat_home = |pid: Id| first.get(&pid).and_then(|&(_, t)| track_ins(t));
    let gains = audible_channels(p);
    let chans: Vec<ChanRt> = p
        .channels
        .iter()
        .zip(gains)
        .zip(rack_owners(p))
        .map(|((c, (gain, pan, on)), owner)| {
            // a chain without an insert of its own plays where its rack does
            let rack_ch = owner.map(|i| &p.channels[i]);
            let insert = c.insert.or(rack_ch.and_then(|o| o.insert)).and_then(ins_idx);
            let plays = |id: Id| id == c.id || rack_ch.is_some_and(|o| o.id == id);
            let heard = p.patterns.iter().filter(|pt| pt.notes.iter().any(|n| plays(n.ch))).find_map(|pt| pat_home(pt.id));
            // a sampler fitted to the tempo at its own pitch plays its stretched part once it is rendered
            let stretch = stretched.get(&c.id).filter(|_| matches!(&c.src, ChannelSrc::Sample { slices, .. } if slices.is_empty()));
            let (kind, sample) = match c.src {
                // a Chop instance (`sync_chop`)
                ChannelSrc::Sample { .. } if crate::dsp::suite::cstudio::full(c).is_some() => (crate::synth::VoiceKind::Plugin, None),
                ChannelSrc::Sample { source, .. } => {
                    (crate::synth::VoiceKind::Sample, stretch.map(|s| s.0.clone()).or_else(|| audio.get(&source).cloned()))
                }
                // a Synth channel with a Keystone plays its synth as an instrument instance
                ChannelSrc::Synth { .. } if crate::dsp::suite::kstudio::synth_patch(c, p).is_some() => {
                    (crate::synth::VoiceKind::Plugin, None)
                }
                // Vertex's Full engine is an instrument instance (`sync_vertex`)
                ChannelSrc::Synth { .. } | ChannelSrc::Hybrid { .. }
                    if crate::dsp::suite::vstudio::full(c).is_some()
                        || crate::dsp::suite::pstudio::full(c).is_some()
                        || crate::dsp::suite::gstudio::full(c).is_some() =>
                {
                    (crate::synth::VoiceKind::Plugin, None)
                }
                ChannelSrc::Synth { .. } => (crate::synth::VoiceKind::Synth, None),
                ChannelSrc::Keys { .. } => (crate::synth::VoiceKind::Keys, None),
                ChannelSrc::MusicBox { .. } => (crate::synth::VoiceKind::MusicBox, None),
                ChannelSrc::Resonator { .. } => (crate::synth::VoiceKind::Resonator, None),
                // a Hybrid is a synth instance that also reads its instrument's recordings
                ChannelSrc::Hybrid { .. } => (crate::synth::VoiceKind::Synth, None),
                ChannelSrc::Plugin { .. } => (crate::synth::VoiceKind::Plugin, None),
                // a rack makes no sound itself: its notes play its chains (`fan_out`)
                ChannelSrc::Rack { .. } => (crate::synth::VoiceKind::Sample, None),
            };
            let ks = match &c.src {
                ChannelSrc::Keys { keys: k } => Some(k),
                _ => None,
            };
            // a negative release = each region's own
            let (keys_release, keys_dynamics) =
                ks.map(|k| (k.release.map_or(-1.0, |ms| ms / 1000.0), k.dynamics / 100.0)).unwrap_or((-1.0, 1.0));
            let kd = crate::model::KeysState::default();
            let kk = ks.unwrap_or(&kd);
            let keys_knobs = crate::rt::KeysKnobs::from_state(kk);
            let mb = match &c.src {
                ChannelSrc::MusicBox { music_box } => crate::musicbox::Params {
                    ring: (music_box.ring - crate::musicbox::RING.0) / (crate::musicbox::RING.1 - crate::musicbox::RING.0),
                    brightness: (music_box.brightness - crate::musicbox::BRIGHTNESS.0)
                        / (crate::musicbox::BRIGHTNESS.1 - crate::musicbox::BRIGHTNESS.0),
                    body: (music_box.body - crate::musicbox::BODY.0) / (crate::musicbox::BODY.1 - crate::musicbox::BODY.0),
                    mechanical: (music_box.mechanical - crate::musicbox::MECHANICAL.0)
                        / (crate::musicbox::MECHANICAL.1 - crate::musicbox::MECHANICAL.0),
                    spread: (music_box.spread - crate::musicbox::SPREAD.0) / (crate::musicbox::SPREAD.1 - crate::musicbox::SPREAD.0),
                    release: music_box.release / 1000.0,
                },
                _ => crate::musicbox::Params::default(),
            };
            let res = match &c.src {
                ChannelSrc::Resonator { resonator } => resonator.to_params(),
                _ => crate::resonator::Params::default(),
            };
            let (smp, slices) = match &c.src {
                ChannelSrc::Sample { source, sampler, slices, .. } => (
                    {
                        let smp = SmpRt::new(sampler, p.sources.iter().find(|s| s.id == *source).map(|s| s.peak_db));
                        match stretch {
                            Some(&(_, ratio)) => smp.stretched(ratio),
                            None => smp,
                        }
                    },
                    if slices.is_empty() { None } else { Some(Arc::<[f32]>::from(slices.as_slice())) },
                ),
                _ => (SmpRt::default(), None),
            };
            ChanRt {
                id: c.id,
                kind,
                sample,
                smp,
                slices,
                keys: match &c.src {
                    ChannelSrc::Hybrid { hybrid } => keys.get(&hybrid.layer_source()).cloned(),
                    _ => ks.and_then(|k| keys.get(&k.instrument).cloned()),
                },
                keys_sw: ks.and_then(|k| k.articulation),
                keys_auto: ks
                    .filter(|k| k.articulation.is_none())
                    .and_then(|k| crate::keys::instrument(&k.instrument))
                    .and_then(|i| i.auto),
                keys_release,
                keys_dynamics,
                keys_knobs,
                keys_strings: ks.and_then(|k| crate::keys::instrument(&k.instrument)).map_or(&[], |i| i.strings),
                mb_ring: mb.ring,
                mb_brightness: mb.brightness,
                mb_body: mb.body,
                mb_mechanical: mb.mechanical,
                mb_spread: mb.spread,
                mb_release: mb.release,
                res,
                root: c.root,
                gain,
                pan,
                gain0: gain,
                pan0: pan,
                on,
                insert,
                heard,
                midi_out: c.midi_out.as_ref().map(|o| o.chan),
                home: insert.or(heard).unwrap_or(0),
                func: crate::chanfunc::resolved(p, c),
                frozen: c.frozen,
                owner,
                own: (gain, pan),
                rack: crate::rack::state(c)
                    .into_iter()
                    .flat_map(|r| r.chains.iter().map(move |x| (r.mode, x)))
                    .filter_map(|(mode, x)| {
                        let ch = p.channel(x.chan)?;
                        Some(crate::rt::RackChainRt { chain: x.clone(), mode, root: ch.root })
                    })
                    .collect(),
                outs: crate::dsp::suite::cstudio::part_outs(c, p),
            }
        })
        .collect();
    // what the channels' functions need, once for every pattern (see `chanfunc`)
    let funcs: Vec<_> = p.channels.iter().map(|c| crate::chanfunc::resolved(p, c)).collect();
    let glides: Vec<bool> = chans.iter().map(|c| crate::chanfunc::can_glide(c.kind)).collect();
    let ids: Vec<Id> = p.channels.iter().map(|c| c.id).collect();
    let pats = p
        .patterns
        .iter()
        .map(|pt| {
            let end = (pt.len * 4.0) as f32;
            let mut notes: Vec<NoteRt> = pt
                .notes
                .iter()
                // a muted note stays in the pattern but never sounds
                .filter(|n| n.step < end - 1e-4 && !n.muted)
                .filter_map(|n| {
                    let ci = p.channels.iter().position(|c| c.id == n.ch)?;
                    Some(NoteRt {
                        beat: n.step as f64 / 4.0,
                        len: n.len as f64 / 4.0,
                        sampler_trigger: if chans[ci].kind == crate::synth::VoiceKind::Sample { n.trig } else { None },
                        chan: ci,
                        key: n.p.unwrap_or(p.channels[ci].root),
                        vel: n.v.clamp(0.0, 1.0),
                        pan: n.pan.clamp(-1.0, 1.0),
                        fine: if n.fine.is_finite() { n.fine.clamp(-1200.0, 1200.0) } else { 0.0 },
                        slide: n.slide,
                        origin: 0.0,
                        glide: 0.0,
                        mch: n.mch & 15,
                    })
                })
                .collect();
            // Per-channel loops (FL Studio 20.1's channel looping): a looped channel's cell
            // repeats to fill the pattern, phase-anchored to the pattern start. The loops
            // were validated when the pattern was written (bounded note count), and swing is
            // applied to the absolute step below, so repeats rotate through the swing like
            // any other note on the grid.
            // `loops_16ths` leaves out a zero loop (ops validation refuses one, a hand-edited file
            // does not), which would divide by zero below and repeat to nowhere; a loop counts the
            // channel's own lane steps, so a triplet lane's loop is a fraction of 16ths
            for (ch, loop_steps) in pt.loops_16ths() {
                let Some(ci) = p.channels.iter().position(|c| c.id == ch) else { continue };
                // the cell is the steps below the loop. Anything the pattern still carries
                // from the loop step on (the UI and the CLI trim it, but a script or a
                // recording can write it) does not play: keeping it would double-trigger
                // with the repeat that lands on the same step. The repeats themselves stay
                // inside the pattern: the cycle re-anchors at every pattern pass, like the
                // ghosts the rack draws.
                notes.retain(|n| !(n.chan == ci && n.beat * 4.0 >= loop_steps - 1e-4));
                let cell: Vec<NoteRt> = notes.iter().filter(|n| n.chan == ci).cloned().collect();
                let reps = ((f64::from(end) / loop_steps).ceil() as u32).saturating_sub(1);
                for k in 1..=reps {
                    let shift = f64::from(k) * loop_steps / 4.0;
                    for nt in &cell {
                        let beat = nt.beat + shift;
                        if beat * 4.0 < f64::from(end) - 1e-4 {
                            notes.push(NoteRt { beat, ..nt.clone() });
                        }
                    }
                }
            }
            // The pattern's feel from each note's absolute step (base notes and loop repeats
            // alike): quantize, then the groove, or without one the pattern's swing plus the
            // channel's own (see `feel`).
            let placer = crate::feel::Placer::new(p, pt);
            // what the feel pushed to the pattern's end or past it: (channel, where it plays, where it is written)
            let mut late: Vec<(usize, f64, f64)> = Vec::new();
            for n in &mut notes {
                let c = &p.channels[n.chan];
                let at = crate::feel::Placed { step: n.beat * 4.0, len: n.len * 4.0, vel: n.vel };
                let to = placer.place(c.id, n.key, c.func.swing, at);
                let mut beat = to.step / 4.0;
                // on the pattern's end up to rounding is on it: a hair before, the clip's end
                // (exclusive) would swallow the note
                if (beat - pt.len).abs() < 1e-5 {
                    beat = pt.len;
                }
                if beat >= pt.len {
                    late.push((n.chan, beat, n.beat));
                }
                (n.beat, n.len, n.vel) = (beat, to.len / 4.0, to.vel);
            }
            // the channels' key ranges, arpeggios, echoes and mono (see `chanfunc`)
            let mut notes = crate::chanfunc::apply(notes, &funcs, &glides, &ids, pt.len);
            // a late note belongs to the pass (and the clip) it is written in, as an echo to its source's
            for n in notes.iter_mut().filter(|n| n.origin >= pt.len) {
                if let Some(l) = late.iter().find(|l| l.0 == n.chan && l.1 == n.origin) {
                    n.origin = l.2;
                }
            }
            let mut notes = fan_out(p, notes, &funcs);
            let tail = notes.iter().map(|n| n.beat - n.origin).fold(0.0, f64::max);
            // in time order: the audio thread resolves the slides of one block in this order, and
            // a later slide must build on an earlier one (stable, so notes at one time keep theirs)
            notes.sort_by(|a, b| a.beat.total_cmp(&b.beat));
            // controller lanes of the channels that play (a frozen channel plays none); the slot is
            // given across every pattern below (`build_timeline`)
            let ccs = pt
                .cc
                .iter()
                .filter(|l| crate::model::cc_lane_ok(l.cc) && !l.points.is_empty())
                .filter_map(|l| {
                    let ci = p.channels.iter().position(|c| c.id == l.ch)?;
                    (!chans[ci].frozen).then(|| crate::rt::CcLaneRt { chan: ci, cc: l.cc, slot: usize::MAX, points: l.points.clone() })
                })
                .collect();
            PatRt { id: pt.id, len: pt.len, bar: pt.bar_beats(), notes, tail, home: pat_home(pt.id), ccs }
        })
        .collect();
    (chans, pats)
}

/// Plays a rack channel's notes (after its own functions) on its chains, each through the chain
/// channel's own Scale and Chord. `funcs`: as `chanfunc::apply` takes them.
fn fan_out(p: &Project, notes: Vec<NoteRt>, funcs: &[crate::model::ChanFunc]) -> Vec<NoteRt> {
    if !p.channels.iter().any(|c| crate::rack::state(c).is_some()) {
        return notes;
    }
    let mut out = Vec::with_capacity(notes.len());
    let mut fanned = Vec::new();
    for n in notes {
        let Some(r) = crate::rack::state(&p.channels[n.chan]) else {
            out.push(n);
            continue;
        };
        for x in &r.chains {
            let Some(ci) = p.channels.iter().position(|c| c.id == x.chan) else { continue };
            if let Some(key) = x.plays(r.mode, n.key, n.vel, p.channels[ci].root) {
                fanned.push(NoteRt { chan: ci, key, ..n.clone() });
            }
        }
    }
    out.append(&mut crate::chanfunc::voiced(fanned, funcs));
    out
}

/// Builds the mixer graph. Effects in `live` are left as `proc: None` so the audio
/// thread keeps the running instance; everything else is created and prepared here.
///
/// `hosted`: the latency of every hosted plugin by effect id. Read for the instances in
/// `live` (they keep running, and so keep the latency they had), written for the ones
/// created here (what the new processor reports), pruned of effects that are gone. Plugin
/// delay compensation uses it the way it uses `catalog::latency` for built-in effects. Plugin
/// instruments are in it too, by channel id, put there by whoever made them.
///
/// `side`: the hosted plugin effects whose instance has a sidechain input
/// ([`Processor::has_sidechain_input`]), kept the same way as `hosted`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_graph(
    p: &Project,
    live: &HashMap<Id, FxKind>,
    sr: f32,
    max_block: usize,
    factory: &dyn PluginFactory,
    live_instances: bool,
    errs: &mut HashMap<Id, String>,
    hosted: &mut HashMap<Id, usize>,
    side: &mut HashSet<Id>,
) -> Graph {
    let ins_state = audible_inserts(p);
    // processors first: a hosted plugin's latency is only known once it exists
    let procs: Vec<Vec<Option<Box<dyn Processor>>>> = p
        .inserts
        .iter()
        .map(|m| {
            m.all_fx()
                .map(|f| {
                    // live by id *and* kind: the audio thread carries the running processor
                    // over only for the same kind (see `Rt::apply`), so a kind change must
                    // build fresh here, or the slot would sit without a processor.
                    // A rack has no processor of its own (`RackRt` runs its chains)
                    if live.get(&f.id) == Some(&f.kind) || f.kind == FxKind::Rack {
                        None
                    } else if f.kind == FxKind::Plugin {
                        match factory.create(f.id, f.plugin.as_ref().unwrap(), sr, max_block, live_instances) {
                            Ok(p) => {
                                errs.remove(&f.id);
                                hosted.insert(f.id, p.latency_samples());
                                if p.has_sidechain_input() {
                                    side.insert(f.id);
                                } else {
                                    side.remove(&f.id);
                                }
                                Some(p)
                            }
                            Err(e) => {
                                errs.insert(f.id, e);
                                hosted.remove(&f.id);
                                side.remove(&f.id);
                                None
                            }
                        }
                    } else if f.kind.is_suite() {
                        // the values before `prepare`, so the device starts in its mode (an
                        // upgraded Reverb plays its Classic voice from the first sample)
                        crate::dsp::suite::studio::create_in(f, p, sr, max_block, !live_instances)
                    } else {
                        let mut pr = crate::dsp::create(f.kind).unwrap();
                        pr.prepare(sr, max_block);
                        pr.set_params(&param_block_for(f, p));
                        if let Some(m) = &f.maps {
                            let _ = pr.swap_data(Box::new(m.clone()));
                        }
                        Some(pr)
                    }
                })
                .collect()
        })
        .collect();
    hosted.retain(|id, _| {
        p.find_fx(*id).is_some_and(|(_, f)| f.kind == FxKind::Plugin) || p.channel(*id).is_some_and(|c| !c.frozen && c.plugin().is_some())
    });
    side.retain(|id| hosted.contains_key(id));
    let lat: Vec<usize> = p.inserts.iter().map(|m| m.fx.iter().map(|f| fx_latency(f, sr, hosted, p.bpm)).sum()).collect();
    let order = crate::routing::order(p);
    let late = late_instruments(p, hosted);
    let routes = crate::routing::latency(p, &order, &lat, &late.src);
    let fed: Vec<bool> = (0..p.inserts.len()).map(|k| order.sends.iter().any(|v| v.iter().any(|s| s.0 == k))).collect();
    let key_of = |t: usize, f: &crate::model::Fx| {
        let k = f.key.and_then(|id| p.inserts.iter().position(|x| x.id == id))?;
        order.keys.contains(&(k, t)).then_some(k)
    };
    let inserts = p
        .inserts
        .iter()
        .zip(ins_state)
        .zip(procs)
        .map(|((m, (id, gain, pan, width, on, eq)), procs)| {
            let k = p.inserts.iter().position(|x| x.id == id).unwrap_or(0);
            let fx = m
                .all_fx()
                .zip(procs)
                .map(|(f, proc)| {
                    let params = fx_block(f, p);
                    let rack = f.rack.as_ref().zip(params).map(|(r, pb)| {
                        let lat: Vec<usize> =
                            r.chains.iter().map(|c| c.fx.iter().map(|x| fx_latency(x, sr, hosted, p.bpm)).sum()).collect();
                        Box::new(crate::rt::RackRt::new(r, &pb, &lat, max_block))
                    });
                    FxSlot::new(f.id, f.kind, f.bypass, f.mix.clamp(0.0, 1.0), proc, params, fx_latency(f, sr, hosted, p.bpm))
                        .with_key(key_of(k, f))
                        .with_rack(rack)
                })
                .collect();
            let sends = order.sends[k].iter().zip(&routes.sends[k]).map(|(&(t, g), &d)| SendRt::new(t, p.inserts[t].id, g, d)).collect();
            InsertRt::new(id, gain, pan, width, on, fx, max_block)
                .with_eq(eq)
                .with_own_delay(routes.own[k])
                .with_delay(routes.master[k])
                .with_routing(order.level[k], k == 0 || m.master, sends, fed[k], routes.input[k], max_block)
        })
        .collect();
    let track_state = audible_tracks(p);
    let tracks = p
        .tracks
        .iter()
        .zip(track_state)
        .map(|(t, (gain, on))| TrackRt { insert: p.inserts.iter().position(|m| m.id == t.insert).unwrap_or(0), gain, on })
        .collect();
    let sources: Vec<usize> = order.keys.iter().map(|e| e.0).collect();
    Graph::new(inserts, tracks, monitor_track(p), max_block)
        .with_latency(routes.at_master, lat.first().copied().unwrap_or(0))
        .with_late(&late.chans, max_block)
        .with_keys(&sources, max_block)
}

/// `takes`: loaded audio by source id of every comp take and sampler channel.
/// What an audio clip plays and the rate it reads it at (`SourceStore::clip_play`).
type ClipAudioFn<'a> = dyn FnMut(&Clip) -> Option<(Arc<Audio>, f64)> + 'a;

/// Shortest fade at an exposed edge of an audio clip (Nota writes 4 ms at a split; FL Studio
/// declicks every audio clip edge): long enough that a cut through a waveform does not click,
/// short enough that a drum hit cut at its start keeps its attack.
pub const DECLICK_S: f32 = 0.004;

/// Gives every exposed edge of an audio clip at least a [`DECLICK_S`] fade, in the timeline
/// only (the project's fades are not changed). An edge is exposed when it cuts into the audio —
/// the clip starts more than 1 ms into the file or ends more than 1 ms before its end — and no clip carries
/// the audio on from there: the next clip on the track starting exactly at that edge, playing
/// the same source from the same origin at the same rate. So a split clip whose halves stay
/// side by side plays exactly as before the split, and a half moved away fades in and out.
fn declick_exposed_edges(p: &Project, clips: &mut [ClipRt], audition: &HashMap<Id, Id>) {
    let tempo = p.tempo_map();
    let joined = audio_joins(p, audition);
    for c in clips.iter_mut() {
        let a = match &c.src {
            ClipSrc::Audio(a) => a,
            ClipSrc::Comp(cp) => {
                let [s] = cp.segs.as_slice() else { continue };
                if !s.plays_original(c.offset, c.offset + c.end - c.start) {
                    continue;
                }
                &s.audio
            }
            _ => continue,
        };
        let (join_in, join_out) = joined.get(&c.id).copied().unwrap_or_default();
        let (expose_in, expose_out) = exposed_ends(&tempo, c.start, c.end, c.start - c.offset, c.rate, a);
        if expose_in && !join_in {
            c.fade_in = c.fade_in.max(DECLICK_S);
        }
        if expose_out && !join_out {
            c.fade_out = c.fade_out.max(DECLICK_S);
        }
    }
}

/// Whether a clip from beat `start` to `end` (source origin at beat `origin`, reading `rate`
/// source seconds per clip second of `a`) starts / ends inside its audio: more than 1 ms in
/// (a flattened comp keeps two guard frames past its clip; a trim that fine leaves nothing
/// audible to cut).
pub(crate) fn exposed_ends(tempo: &super::tempo::TempoMap, start: f64, end: f64, origin: f64, rate: f64, a: &Audio) -> (bool, bool) {
    let sr = f64::from(a.sr);
    let frame_at = |x: f64| tempo.seconds_between(origin, x) * rate * sr;
    let margin = 0.001 * sr;
    (frame_at(start) > margin, frame_at(end) < a.frames as f64 - margin)
}

/// Audio clip id → (another clip carries the audio into its start, another carries it on from
/// its end): the next clip on the track starts exactly at that edge, playing the same source
/// from the same origin, the same way (stretch, resample, pitch, reverse, warp, level and pan,
/// no pitch edits). Found by edge, so a clip overlapping the pair does not hide the join.
pub(crate) fn audio_joins(p: &Project, audition: &HashMap<Id, Id>) -> HashMap<Id, (bool, bool)> {
    const EPS: f64 = 1e-6;
    let continues = |a: &Clip, b: &Clip| {
        ((b.start - b.offset) - (a.start - a.offset)).abs() < EPS
            && a.stretch == b.stretch
            && a.resample == b.resample
            && a.stretch_mode == b.stretch_mode
            && a.stretch_amount == b.stretch_amount
            && a.pitch == b.pitch
            && a.rev == b.rev
            && a.norm == b.norm
            && a.polarity == b.polarity
            && a.swap_stereo == b.swap_stereo
            && a.gain == b.gain
            && a.pan == b.pan
            && a.warp == b.warp
            && a.tune.is_none()
            && b.tune.is_none()
    };
    // the playing audio clips of each (track, source), by start
    let mut groups: HashMap<(u32, Id, Id), Vec<&Clip>> = HashMap::new();
    for c in p.clips.iter().filter(|c| !c.muted) {
        let source = match c.kind {
            ClipKind::Audio => c.source,
            ClipKind::Comp => {
                let Some(cp) = p.comp(c.source) else { continue };
                if audition.contains_key(&cp.id) {
                    continue;
                }
                let [r] = cp.regions.as_slice() else { continue };
                let Some(t) = cp.take(r.take) else { continue };
                if r.from > c.offset
                    || r.to + EPS < c.offset + c.len
                    || r.xfade.unwrap_or(cp.xfade) != 0.0
                    || t.start != 0.0
                    || t.offset != 0.0
                    || t.len + EPS < c.offset + c.len
                {
                    continue;
                }
                t.source
            }
            _ => continue,
        };
        let Some(track) = p.tracks.get(c.track as usize) else { continue };
        groups.entry((c.track, source, c.insert.unwrap_or(track.insert))).or_default().push(c);
    }
    let mut out: HashMap<Id, (bool, bool)> = HashMap::new();
    for g in groups.values_mut() {
        g.sort_by(|a, b| a.start.total_cmp(&b.start));
        for a in g.iter() {
            let end = a.start + a.len;
            // the clips starting at `a`'s end (a binary search to the first at or after it)
            let first = g.partition_point(|b| b.start < end - EPS);
            for b in g[first..].iter().take_while(|b| b.start < end + EPS) {
                if b.id != a.id && continues(a, b) {
                    out.entry(a.id).or_default().1 = true;
                    out.entry(b.id).or_default().0 = true;
                }
            }
        }
    }
    out
}

/// Marks the audio clips of `tl` whose audio differs from what the previous live timeline
/// played (`sent`: clip id → audio, rate and the source it was made from, updated here): the
/// audio thread crossfades from the old to the new (`ClipRt::swap`), so a finished stretch or
/// warp render replaces the audio without a click. A changed polarity or stereo swap is such a
/// difference too: flipped at a block edge it would step by up to twice the signal. A clip whose source changed (Apply Vocal
/// Rider keeps the id but plays a new source) is not crossfaded: the old audio is other
/// material, and read at the clip's new mapping it would play the wrong moment of it.
pub(crate) fn mark_swaps(tl: &mut Timeline, p: &Project, sent: &mut HashMap<Id, SentClipAudio>) {
    let source_of: HashMap<Id, Id> = p.clips.iter().map(|c| (c.id, c.source)).collect();
    let mut now = HashMap::with_capacity(sent.len());
    for c in tl.clips.iter_mut() {
        let ClipSrc::Audio(a) = &c.src else { continue };
        let Some(&source) = source_of.get(&c.id) else { continue };
        if let Some((old, rate, was, invert, flip)) = sent.get(&c.id) {
            if *was == source && (!Arc::ptr_eq(old, a) || *rate != c.rate || *invert != c.invert || *flip != c.flip) {
                c.swap = Some(crate::rt::ClipSwap { audio: old.clone(), rate: *rate, invert: *invert, flip: *flip, done: 0 });
            }
        }
        now.insert(c.id, (a.clone(), c.rate, source, c.invert, c.flip));
    }
    *sent = now;
}

/// What the live timeline played for an audio clip: its audio, read rate and source id.
pub(crate) type SentClipAudio = (Arc<Audio>, f64, Id, bool, bool);

/// Whether `t` names something of the project the audio thread can move. Clips and the
/// selected channel are resolved elsewhere and read as missing here.
pub(crate) fn target_exists(p: &Project, t: &AutoTarget) -> bool {
    crate::rack::mappable(t) && resolve_target(p, t).is_some()
}

/// Every rack's macros with the parameters they control, as `TargetRt::Macro` indexes them.
fn build_macros(p: &Project) -> Vec<crate::rt::MacroRt> {
    crate::rack::all_macros(p)
        .map(|(_, _, m)| crate::rt::MacroRt {
            maps: m
                .maps
                .iter()
                .filter(|x| crate::rack::mappable(&x.target))
                .filter_map(|x| {
                    Some(crate::rt::MacroMapRt { target: resolve_target(p, &x.target)?, min: x.min, max: x.max, curve: x.curve })
                })
                .collect(),
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_timeline(
    p: &Project,
    cc_maps: &[MidiMap],
    selected: Option<Id>,
    audio: &mut ClipAudioFn<'_>,
    takes: &HashMap<Id, Arc<Audio>>,
    audition: &HashMap<Id, Id>,
    keys: &HashMap<String, Arc<crate::keys::KeysBank>>,
    overrides: &HashSet<Id>,
    stretched: &SmpStretches,
) -> Timeline {
    // comps are resolved once each, shared by every clip that plays them; their xfade
    // seconds convert to comp beats through the map (anchored at the comp's own beat 0)
    let comps: HashMap<Id, Arc<crate::comp::CompRt>> =
        p.comps.iter().map(|cp| (cp.id, Arc::new(crate::comp::build(cp, &p.tempo_map(), audition.get(&cp.id).copied(), takes)))).collect();
    let (chans, mut pats) = build_patterns(p, takes, keys, stretched);
    // one slot per (channel, CC) any pattern's lane plays: what was sent last is kept per slot
    let mut cc_slots: Vec<(Id, u8, usize)> = pats.iter().flat_map(|pt| pt.ccs.iter().map(|l| (chans[l.chan].id, l.cc, l.chan))).collect();
    cc_slots.sort_unstable();
    cc_slots.dedup();
    cc_slots.truncate(crate::rt::CC_SLOTS_MAX);
    for l in pats.iter_mut().flat_map(|pt| pt.ccs.iter_mut()) {
        let key = (chans[l.chan].id, l.cc);
        l.slot = cc_slots.binary_search_by(|&(i, c, _)| (i, c).cmp(&key)).unwrap_or(usize::MAX);
    }
    for pt in pats.iter_mut() {
        pt.ccs.retain(|l| l.slot != usize::MAX);
    }
    // automation envelopes whose target still exists and that no manual tweak overrode
    // (clips referencing a skipped one drop out below: their `auto_idx` entry is missing)
    let mut autos = vec![];
    let mut auto_idx = HashMap::new();
    for a in &p.automations {
        if overrides.contains(&a.id) {
            continue;
        }
        if let Some(target) = resolve_target(p, &a.target) {
            auto_idx.insert(a.id, autos.len());
            autos.push(AutoRt { target, env: a.clone() });
        }
    }
    // one way from a project clip to the audio thread's: playlist clips and Session slots
    let mut clip_rt = |c: &Clip| -> Option<ClipRt> {
        let mut rate = 1.0;
        let src = match c.kind {
            ClipKind::Pat => ClipSrc::Pat(p.patterns.iter().position(|x| x.id == c.source)?),
            ClipKind::Auto => ClipSrc::Auto(*auto_idx.get(&c.source)?),
            ClipKind::Audio => {
                let (a, r) = audio(c)?;
                rate = r;
                ClipSrc::Audio(a)
            }
            ClipKind::Comp => ClipSrc::Comp(comps.get(&c.source)?.clone()),
        };
        Some(ClipRt {
            id: c.id,
            track: c.track as usize,
            start: c.start,
            end: c.start + c.len,
            offset: c.offset,
            rate,
            gain: c.gain,
            pan: c.pan,
            fade_in: c.fade_in,
            fade_out: c.fade_out,
            insert: if matches!(c.kind, ClipKind::Audio | ClipKind::Comp) {
                c.insert.and_then(|id| p.inserts.iter().position(|m| m.id == id))
            } else {
                None
            },
            src,
            gain0: c.gain,
            pan0: c.pan,
            invert: c.kind == ClipKind::Audio && c.polarity,
            flip: c.kind == ClipKind::Audio && c.swap_stereo,
            swap: None,
        })
    };
    let mut clips = vec![];
    for c in p.clips.iter().filter(|c| !c.muted) {
        if c.track as usize >= p.tracks.len() {
            continue;
        }
        if let Some(rt) = clip_rt(c) {
            clips.push(rt);
        }
    }
    let (slots, slot_ids, scene_order) = build_slots(p, &mut clip_rt);
    clips.sort_by(|a, b| a.start.total_cmp(&b.start));
    declick_exposed_edges(p, &mut clips, audition);
    // clip targets point at the sorted list (a muted clip is not in it: its automation rests)
    for a in autos.iter_mut() {
        if let TargetRt::ClipGain(k) | TargetRt::ClipPan(k) = &mut a.target {
            let id = *k as Id;
            *k = clips.iter().position(|c| c.id == id && matches!(c.src, ClipSrc::Audio(_))).unwrap_or(usize::MAX);
        }
    }
    // the clips of each automated target, by start (automations of the same target share one)
    let mut drives: Vec<Drive> = vec![];
    for (ci, c) in clips.iter().enumerate() {
        let ClipSrc::Auto(ai) = c.src else { continue };
        let target = autos[ai].target;
        match drives.iter_mut().find(|d| d.target == target) {
            Some(d) => d.clips.push(ci),
            None => drives.push(Drive { target, clips: vec![ci] }),
        }
    }
    // Keep an unresolved binding in the timeline so its pickup survives a target
    // disappearing temporarily (e.g. deleting a clip and undoing the deletion).
    let ccs = cc_maps
        .iter()
        .filter(|m| m.enabled && m.cc < 128)
        .map(|m| {
            let clip_index = |id| clips.iter().position(|c| c.id == id && matches!(c.src, ClipSrc::Audio(_)));
            // a global map's selected-channel target resolves against the selection of the
            // moment; the caller decided which maps are active (project over global)
            let target = match &m.target {
                AutoTarget::ClipGain { id } => clip_index(*id).map(TargetRt::ClipGain),
                AutoTarget::ClipPan { id } => clip_index(*id).map(TargetRt::ClipPan),
                t => super::midi_cc::resolve_scope_target(p, t, selected).and_then(|t| resolve_target(p, &t)),
            };
            let drive = target.and_then(|t| drives.iter().position(|d| d.target == t));
            let tag = if matches!(m.target, AutoTarget::SelChanVol | AutoTarget::SelChanPan) { selected.unwrap_or(u64::MAX) } else { m.id };
            CcMapRt { binding: m.clone(), target, drive, tag }
        })
        .collect();
    Timeline {
        unfed: unfed_inserts(p),
        bpm: p.bpm,
        tempo: super::tempo::TempoMap::compile(&p.tempo_points, p.bpm),
        sig: p.sig_map(),
        clips,
        pats,
        chans,
        autos,
        drives,
        macros: build_macros(p),
        ccs,
        cc_slots,
        loop_range: p.loop_range.map(|l| (l.a, l.b)),
        song_end: p.song_end(),
        slots,
        slot_ids,
        scene_order,
        quantize: p.stin.session.quantize,
    }
}

/// The Session slots for the audio thread, by (track, scene order), with their id index and
/// the scene order. A slot plays when it is unmuted, a pattern or audio clip with a non-empty
/// region, on an existing track below [`crate::model::SESSION_TRACKS_MAX`], in an existing
/// scene, and its source resolves. An audio slot fades in where its region starts inside its
/// audio (as a playlist clip's exposed edge) and always fades out over [`DECLICK_S`] at its
/// end: a stop or a replacement cuts it anywhere.
#[allow(clippy::type_complexity)]
fn build_slots(p: &Project, clip_rt: &mut dyn FnMut(&Clip) -> Option<ClipRt>) -> (Vec<SlotRt>, Vec<(Id, u32)>, Vec<Id>) {
    let g = &p.stin.session;
    if g.slots.is_empty() {
        return (vec![], vec![], g.scenes.iter().map(|s| s.id).collect());
    }
    let tempo = p.tempo_map();
    let order: HashMap<Id, usize> = g.scenes.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
    let tracks = p.tracks.len().min(crate::model::SESSION_TRACKS_MAX);
    let mut slots: Vec<(usize, SlotRt)> = vec![];
    for s in &g.slots {
        let c = &s.clip;
        let Some(&row) = order.get(&s.scene) else { continue };
        if c.muted
            || !matches!(c.kind, ClipKind::Pat | ClipKind::Audio)
            || c.track as usize >= tracks
            || !(c.len > 0.0 && c.len.is_finite())
        {
            continue;
        }
        let Some(mut rt) = clip_rt(c) else { continue };
        rt.start = 0.0;
        rt.end = c.len;
        if let ClipSrc::Audio(a) = &rt.src {
            let (expose_in, _) = exposed_ends(&tempo, 0.0, c.len, -c.offset, rt.rate, a);
            if expose_in {
                rt.fade_in = rt.fade_in.max(DECLICK_S);
            }
            rt.fade_out = rt.fade_out.max(DECLICK_S);
        }
        slots.push((row, SlotRt { id: c.id, scene: s.scene, track: c.track as usize, clip: rt, loop_len: c.len.max(1.0 / 64.0) }));
    }
    slots.sort_by_key(|(row, s)| (s.track, *row));
    let slots: Vec<SlotRt> = slots.into_iter().map(|(_, s)| s).collect();
    let mut ids: Vec<(Id, u32)> = slots.iter().enumerate().map(|(i, s)| (s.id, i as u32)).collect();
    ids.sort_unstable();
    (slots, ids, g.scenes.iter().map(|s| s.id).collect())
}

/// By insert index: whether nothing in the project can put sound into the insert — every
/// clip that plays through it is muted and every channel that could play into it is frozen
/// (*Consolidate track*). Conservative: any doubt (a send into it, an armed track, a channel
/// whose live notes could go anywhere) counts as fed. Such an insert parks even effects of
/// unknown tail once it has gone quiet (see `rt::UNFED_HOLD_S`), so a frozen track's hosted
/// effects stop costing CPU.
pub(crate) fn unfed_inserts(p: &Project) -> Vec<bool> {
    // only a freeze makes an insert unfed on purpose: without frozen channels nothing is parked,
    // and the common edit pays nothing for this pass
    if !p.channels.iter().any(|c| c.frozen) {
        return vec![false; p.inserts.len()];
    }
    let idx = |id: Id| p.inserts.iter().position(|m| m.id == id);
    // pattern id -> the channels its notes play (one pass over the notes, not one per clip)
    let mut chans_of: HashMap<Id, Vec<Id>> = HashMap::new();
    for pt in &p.patterns {
        let mut v: Vec<Id> = pt.notes.iter().map(|n| n.ch).collect();
        v.sort_unstable();
        v.dedup();
        chans_of.insert(pt.id, v);
    }
    let channel = |id: Id| p.channels.iter().find(|c| c.id == id);
    let mut fed = vec![false; p.inserts.len()];
    let mut feed = |i: Option<usize>| {
        if let Some(i) = i {
            fed[i] = true;
        }
    };
    feed(Some(0));
    for m in &p.inserts {
        for s in &m.sends {
            feed(idx(s.to));
        }
    }
    for t in p.tracks.iter().filter(|t| t.arm) {
        feed(idx(t.insert));
    }
    // a sidechain is an input too: an effect listening to another insert (a hosted plugin may play
    // its side input with nothing on its main one) must not be parked while that key can sound
    for (i, m) in p.inserts.iter().enumerate() {
        if m.all_fx().any(|f| f.key.is_some() && !f.bypass) {
            feed(Some(i));
        }
    }
    let track_ins = |track: u32| p.tracks.get(track as usize).and_then(|t| idx(t.insert));
    // the tracks each channel's pattern clips sit on (any clip, muted or not: live notes go there)
    let mut homes: HashMap<Id, Vec<u32>> = HashMap::new();
    // StinStudio: a Session slot feeds its track like a playlist clip (an insert fed only by a
    // slot must not be parked)
    for x in p.clips.iter().chain(p.stin.session.slots.iter().map(|s| &s.clip)).filter(|x| x.kind != ClipKind::Auto) {
        let Some(chs) = (x.kind == ClipKind::Pat).then(|| chans_of.get(&x.source)).flatten() else {
            if !x.muted {
                feed(idx(p.clip_insert(x)));
            }
            continue;
        };
        for &ch in chs {
            homes.entry(ch).or_default().push(x.track);
            let Some(c) = channel(ch).filter(|c| !c.frozen) else { continue };
            if !x.muted {
                feed(match c.insert.and_then(idx) {
                    Some(i) => Some(i),
                    None => track_ins(x.track),
                });
            }
        }
    }
    // a channel that is not frozen can be played live or auditioned: into its own insert, else
    // the tracks its patterns are on; one in no pattern goes wherever the keyboard points
    for c in p.channels.iter().filter(|c| !c.frozen) {
        // a Chop part's own output feeds its insert
        for id in crate::dsp::suite::cstudio::part_out_ids(c) {
            feed(idx(id));
        }
        if let Some(i) = c.insert.and_then(idx) {
            feed(Some(i));
            continue;
        }
        let Some(tracks) = homes.get(&c.id) else {
            return vec![false; p.inserts.len()];
        };
        for &t in tracks {
            feed(track_ins(t));
        }
    }
    fed.iter().map(|f| !f).collect()
}

/// Turns an automation target into graph indices; `None` if it no longer exists.
pub(super) fn resolve_target(p: &Project, t: &AutoTarget) -> Option<TargetRt> {
    Some(match t {
        AutoTarget::Fx { fx_id, param } => {
            let (_, f) = p.find_fx(*fx_id)?;
            if let Some(rest) = param.strip_prefix("band:") {
                let mut it = rest.split(':');
                let band: usize = it.next()?.parse().ok()?;
                let field = match it.next()? {
                    "f" => 0,
                    "g" => 1,
                    "q" => 2,
                    _ => return None,
                };
                if band >= MAX_BANDS {
                    return None;
                }
                TargetRt::Band { fx: *fx_id, band, field }
            } else if let Some(r) = &f.rack {
                let (idx, min, max) = crate::rack::chain_param(r, param)?;
                TargetRt::Param { fx: *fx_id, idx, min, max, log: false }
            } else {
                // a look-ahead or quality switch moves the effect's latency, which only a rebuilt
                // graph compensates
                if crate::catalog::sets_latency(f.kind, param) {
                    return None;
                }
                // an Expanse's Classic voice: the old effect's block, as that effect had it
                if let Some((_, idx, d)) = crate::dsp::suite::studio::classic_param(f, param) {
                    return Some(TargetRt::Param { fx: *fx_id, idx, min: d.min as f32, max: d.max as f32, log: d.log });
                }
                // a suite row: one value by row index, normalized (`set_plugin_param`)
                if f.kind.is_suite() {
                    let row = crate::dsp::suite::studio::row(f.kind, param)?;
                    return Some(TargetRt::PluginParam { fx: *fx_id, param_id: row as u32 });
                }
                let defs = crate::catalog::params(f.kind);
                let idx = defs.iter().position(|d| d.id == param)?;
                let d = &defs[idx];
                TargetRt::Param { fx: *fx_id, idx, min: d.min as f32, max: d.max as f32, log: d.log }
            }
        }
        AutoTarget::Mix { fx_id } => {
            p.find_fx(*fx_id)?;
            TargetRt::Mix { fx: *fx_id }
        }
        AutoTarget::Macro { owner, index } => {
            TargetRt::Macro(crate::rack::all_macros(p).position(|(id, i, _)| id == *owner && i == *index as usize)?)
        }
        AutoTarget::InsertVol { id } => TargetRt::InsVol(p.inserts.iter().position(|m| m.id == *id)?),
        AutoTarget::InsertPan { id } => TargetRt::InsPan(p.inserts.iter().position(|m| m.id == *id)?),
        AutoTarget::InsertEq { id, param } => {
            TargetRt::InsEq(p.inserts.iter().position(|m| m.id == *id)?, crate::model::StripEq::param_index(param)?)
        }
        AutoTarget::InsertWidth { id } => TargetRt::InsWidth(p.inserts.iter().position(|m| m.id == *id)?),
        AutoTarget::TrackVol { id } => TargetRt::TrackVol(p.tracks.iter().position(|x| x.id == *id)?),
        AutoTarget::ChanVol { id } => TargetRt::ChanVol(p.channels.iter().position(|c| c.id == *id)?),
        AutoTarget::ChanPan { id } => TargetRt::ChanPan(p.channels.iter().position(|c| c.id == *id)?),
        AutoTarget::Synth { chan_id, param } => {
            let c = p.channels.iter().find(|c| c.id == *chan_id)?;
            // a Hybrid's parameters are the synth's; the sample layer's are the Hybrid's alone
            let idx = crate::poly::params::index_of(param)?;
            match c.src {
                ChannelSrc::Synth { .. } if !crate::poly::params::is_layer(idx) => {}
                ChannelSrc::Hybrid { .. } => {}
                _ => return None,
            }
            let d = &crate::poly::params::PARAMS[idx];
            TargetRt::Synth { chan: *chan_id, idx, min: d.min as f32, max: d.max as f32, log: d.log, choice: d.options.is_some() }
        }
        AutoTarget::Keys { chan_id, param } => {
            let i = p.channels.iter().position(|c| c.id == *chan_id && matches!(c.src, ChannelSrc::Keys { .. }))?;
            match param.as_str() {
                "release" => TargetRt::KeysRelease(i),
                "dynamics" => TargetRt::KeysDynamics(i),
                "attack" => TargetRt::KeysKnob(i, crate::rt::KeysKnob::Attack),
                "tone" => TargetRt::KeysKnob(i, crate::rt::KeysKnob::Tone),
                "width" => TargetRt::KeysKnob(i, crate::rt::KeysKnob::Width),
                "tune" => TargetRt::KeysKnob(i, crate::rt::KeysKnob::Tune),
                "noise" => TargetRt::KeysKnob(i, crate::rt::KeysKnob::Noise),
                _ => return None,
            }
        }
        AutoTarget::MusicBox { chan_id, param } => {
            let i = p.channels.iter().position(|c| c.id == *chan_id && matches!(c.src, ChannelSrc::MusicBox { .. }))?;
            match param.as_str() {
                "ring" => TargetRt::MbRing(i),
                "brightness" => TargetRt::MbBrightness(i),
                "body" => TargetRt::MbBody(i),
                "mechanical" => TargetRt::MbMechanical(i),
                "spread" => TargetRt::MbSpread(i),
                "release" => TargetRt::MbRelease(i),
                _ => return None,
            }
        }
        AutoTarget::Resonator { chan_id, param } => {
            let i = p.channels.iter().position(|c| c.id == *chan_id && matches!(c.src, ChannelSrc::Resonator { .. }))?;
            use crate::rt::ResKnob;
            let k = match param.as_str() {
                "exciter" => ResKnob::Exciter,
                "hardness" => ResKnob::Hardness,
                "grit" => ResKnob::Grit,
                "sustain" => ResKnob::Sustain,
                "material" => ResKnob::Material,
                "structure" => ResKnob::Structure,
                "position" => ResKnob::Position,
                "brightness" => ResKnob::Brightness,
                "decay" => ResKnob::Decay,
                "dynamics" => ResKnob::Dynamics,
                "motion" => ResKnob::Motion,
                "motionTarget" => ResKnob::MotionTarget,
                "life" => ResKnob::Life,
                "ensemble" => ResKnob::Ensemble,
                "space" => ResKnob::Space,
                _ => return None,
            };
            TargetRt::ResKnob(i, k)
        }
        AutoTarget::Plugin { fx_id, param_id } => {
            p.find_fx(*fx_id).filter(|(_, f)| f.kind == FxKind::Plugin)?;
            TargetRt::PluginParam { fx: *fx_id, param_id: *param_id }
        }
        AutoTarget::PluginInst { chan_id, param_id } => {
            // a hosted plugin's parameter, or a Vertex row (by index) on its Full engine
            let ch = p.channel(*chan_id)?;
            if ch.plugin().is_none()
                && crate::dsp::suite::cstudio::full(ch).is_none()
                && crate::dsp::suite::pstudio::full(ch).is_none()
                && crate::dsp::suite::gstudio::full(ch).is_none()
            {
                crate::dsp::suite::vstudio::full(ch)?;
            }
            TargetRt::PluginInstParam { chan: *chan_id, param_id: *param_id }
        }
        // the clip id for now: `build_timeline` turns it into the clip's index once sorted
        AutoTarget::ClipGain { id } => TargetRt::ClipGain(p.clips.iter().find(|c| c.id == *id && c.kind == ClipKind::Audio)?.id as usize),
        AutoTarget::ClipPan { id } => TargetRt::ClipPan(p.clips.iter().find(|c| c.id == *id && c.kind == ClipKind::Audio)?.id as usize),
        // the selected-channel targets are global-scope only: the timeline resolves them
        // to a channel's own target first (see `midi_cc::resolve_scope_target`)
        AutoTarget::SelChanVol | AutoTarget::SelChanPan => return None,
    })
}

#[cfg(test)]
mod override_timeline_tests {
    use super::*;

    /// A tweak-overridden automation drops out of the timeline: no envelope, no drives,
    /// and clips that referenced it have nothing to play.
    #[test]
    fn an_overridden_automation_leaves_the_timeline() {
        let mut p = Project::empty();
        let track = p.tracks[0].id;
        let aid: Id = 501;
        p.automations.push(crate::model::Automation {
            id: aid,
            name: "a".into(),
            color: "#eba9cf".into(),
            target: AutoTarget::TrackVol { id: track },
            points: vec![crate::model::AutoPoint::at(0.0, 1.0), crate::model::AutoPoint::at(4.0, 0.0)],
        });
        p.clips.push(crate::model::Clip {
            id: 502,
            track: 0,
            start: 0.0,
            len: 8.0,
            offset: 0.0,
            kind: ClipKind::Auto,
            source: aid,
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
            root: 60,
            warp: Vec::new(),
            polarity: false,
            swap_stereo: false,
            group: None,
        });
        let none: HashSet<Id> = Default::default();
        let tl =
            build_timeline(&p, &p.cc_maps, None, &mut |_| None, &HashMap::new(), &HashMap::new(), &HashMap::new(), &none, &HashMap::new());
        assert_eq!(tl.autos.len(), 1, "without an override the envelope drives");
        assert_eq!(tl.drives.len(), 1);
        let one: HashSet<Id> = [aid].into();
        let tl =
            build_timeline(&p, &p.cc_maps, None, &mut |_| None, &HashMap::new(), &HashMap::new(), &HashMap::new(), &one, &HashMap::new());
        assert!(tl.autos.is_empty() && tl.drives.is_empty() && tl.clips.is_empty(), "the override drops envelope, clip and drive");
    }
}

#[cfg(test)]
mod swap_tests {
    use super::*;

    fn clip(id: Id, source: Id) -> crate::model::Clip {
        serde_json::from_value(serde_json::json!({
            "id": id, "track": 0, "start": 0.0, "len": 4.0, "offset": 0, "kind": "audio", "ref": source,
            "muted": false, "gain": 0
        }))
        .unwrap()
    }

    fn timeline(p: &Project, audio: &Arc<Audio>) -> Timeline {
        let none: HashSet<Id> = Default::default();
        build_timeline(
            p,
            &p.cc_maps,
            None,
            &mut |_| Some((audio.clone(), 1.0)),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            &none,
            &HashMap::new(),
        )
    }

    fn audio(v: f32) -> Arc<Audio> {
        Arc::new(Audio::from_stereo(vec![v; 9600], 48000, 2))
    }

    #[test]
    fn a_clip_crossfades_new_audio_of_its_source_but_not_a_new_source() {
        let mut p = Project::empty();
        p.clips.push(clip(7, 1));
        let mut sent = HashMap::new();
        let (a, b, other) = (audio(0.1), audio(0.2), audio(0.3));
        let mut tl = timeline(&p, &a);
        mark_swaps(&mut tl, &p, &mut sent);
        assert!(tl.clips[0].swap.is_none(), "nothing played before");
        // a finished render of the same source: crossfade from what played
        let mut tl = timeline(&p, &b);
        mark_swaps(&mut tl, &p, &mut sent);
        assert!(tl.clips[0].swap.as_ref().is_some_and(|s| Arc::ptr_eq(&s.audio, &a)));
        // the same clip id now plays another source (Apply Vocal Leveler): no crossfade from
        // the old material read at the new mapping
        p.clips[0].source = 2;
        let mut tl = timeline(&p, &other);
        mark_swaps(&mut tl, &p, &mut sent);
        assert!(tl.clips[0].swap.is_none());
    }

    #[test]
    fn a_changed_polarity_or_stereo_swap_crossfades_from_the_old_setting() {
        let mut p = Project::empty();
        p.clips.push(clip(7, 1));
        let mut sent = HashMap::new();
        let a = audio(0.1);
        mark_swaps(&mut timeline(&p, &a), &p, &mut sent);
        // the same audio, the polarity inverted while it plays: the old setting fades out under the new
        p.clips[0].polarity = true;
        let mut tl = timeline(&p, &a);
        mark_swaps(&mut tl, &p, &mut sent);
        assert!(tl.clips[0].invert);
        let s = tl.clips[0].swap.as_ref().expect("a crossfade from the plain polarity");
        assert!(Arc::ptr_eq(&s.audio, &a) && !s.invert && !s.flip);
        // then the stereo swap: it fades from the inverted, unswapped sound
        p.clips[0].swap_stereo = true;
        let mut tl = timeline(&p, &a);
        mark_swaps(&mut tl, &p, &mut sent);
        let s = tl.clips[0].swap.as_ref().expect("a crossfade from the unswapped sides");
        assert!(s.invert && !s.flip && tl.clips[0].flip);
        // nothing changed: nothing to fade
        let mut tl = timeline(&p, &a);
        mark_swaps(&mut tl, &p, &mut sent);
        assert!(tl.clips[0].swap.is_none());
    }

    #[test]
    fn a_timeline_arriving_mid_crossfade_keeps_the_fade_running() {
        let mut p = Project::empty();
        p.clips.push(clip(7, 1));
        let mut sent = HashMap::new();
        let (a, b, c) = (audio(0.1), audio(0.2), audio(0.3));
        mark_swaps(&mut timeline(&p, &a), &p, &mut sent);
        let mut fading = timeline(&p, &b);
        mark_swaps(&mut fading, &p, &mut sent);
        fading.clips[0].swap.as_mut().unwrap().done = 480;
        // an unrelated edit rebuilds the timeline 10 ms into the fade: same audio, no swap
        let mut next = timeline(&p, &b);
        mark_swaps(&mut next, &p, &mut sent);
        assert!(next.clips[0].swap.is_none());
        crate::rt::carry_swaps(&mut next, &mut fading, 1440);
        let s = next.clips[0].swap.as_ref().expect("the fade carries over");
        assert!(Arc::ptr_eq(&s.audio, &a) && s.done == 480);
        assert!(fading.clips[0].swap.is_none(), "moved, not cloned");
        // a finished fade, or one under other audio, is not carried
        let mut later = timeline(&p, &b);
        next.clips[0].swap.as_mut().unwrap().done = 1440;
        crate::rt::carry_swaps(&mut later, &mut next, 1440);
        assert!(later.clips[0].swap.is_none());
        next.clips[0].swap.as_mut().unwrap().done = 0;
        let mut other = timeline(&p, &c);
        crate::rt::carry_swaps(&mut other, &mut next, 1440);
        assert!(other.clips[0].swap.is_none());
    }
}

#[cfg(test)]
mod resonator_route_tests {
    use super::*;
    use crate::resonator::{FxRoute, AUDITION};
    use crate::synth::Dest;

    fn resonator(id: Id) -> Channel {
        Channel { insert: None, ..Channel::new(id, "R", "#d7b8f0", ChannelSrc::Resonator { resonator: Default::default() }) }
    }

    fn pattern(id: Id, notes: Vec<crate::model::Note>) -> crate::model::Pattern {
        crate::model::Pattern {
            id,
            name: "P".into(),
            color: "#d7b8f0".into(),
            len: 4.0,
            min_len: 4.0,
            bar: 4.0,
            notes,
            swing: 0.0,
            channel_loops: Default::default(),
            channel_loop_modes: Default::default(),
            cc: Vec::new(),
            channel_rates: Default::default(),
            feel: Default::default(),
        }
    }

    fn pat_clip(id: Id, track: u32, source: Id) -> crate::model::Clip {
        serde_json::from_value(serde_json::json!({
            "id": id, "track": track, "start": 0.0, "len": 4.0, "offset": 0, "kind": "pat", "ref": source,
            "muted": false, "gain": 0
        }))
        .unwrap()
    }

    /// Unrouted Resonators get one audition effect each, however many pattern homes the project
    /// has: memory follows the channels, not channels × inserts.
    #[test]
    fn audition_effects_stay_one_per_unrouted_channel() {
        let mut p = Project::routed();
        let tracks = p.tracks.len().min(32);
        for i in 0..16 {
            p.channels.push(resonator(9000 + i));
        }
        let drum = p.channels[0].id;
        for t in 0..tracks {
            p.patterns.push(pattern(500 + t as Id, vec![crate::model::Note::new(drum, 0.0, 1.0, Some(60))]));
            p.clips.push(pat_clip(600 + t as Id, t as u32, 500 + t as Id));
        }
        let routes = resonator_routes(&p);
        assert_eq!(routes.len(), 16, "one audition route per unrouted Resonator");
        assert!(routes.iter().all(|r| r.dest == Dest::Insert(AUDITION)));

        // a pattern with its notes on a playlist track adds that track's route only
        p.patterns.iter_mut().find(|pt| pt.id == 500).unwrap().notes.push(crate::model::Note::new(9000, 0.0, 1.0, Some(60)));
        let routes = resonator_routes(&p);
        assert_eq!(routes.len(), 17);
        assert!(routes.contains(&FxRoute { chan: 9000, dest: Dest::Track(0), bus_id: p.tracks[0].id }));
    }

    /// A bus that only moved to another index keeps its running effect (its Space tail).
    #[test]
    fn a_late_instrument_is_waited_for_where_its_clips_and_session_slots_play() {
        let plugin = serde_json::json!({ "format": "vst3", "path": "/x.vst3", "cid": "1", "name": "X", "vendor": "" });
        let mut p = Project::routed();
        p.channels = vec![Channel::new(500, "X", "#d7b8f0", ChannelSrc::Plugin { plugin: serde_json::from_value(plugin).unwrap() })];
        p.patterns = vec![pattern(600, vec![crate::model::Note::new(500, 0.0, 4.0, None)])];
        p.clips = vec![pat_clip(700, 1, 600)];
        p.stin.session.slots = vec![crate::model::SessionSlot { scene: 800, clip: pat_clip(701, 3, 600) }];
        let k = |track: usize| p.inserts.iter().position(|m| m.id == p.tracks[track].insert).unwrap();
        let hosted = HashMap::from([(500, 90)]);
        let got = late_instruments(&p, &hosted);
        assert_eq!(got.chans, vec![(500, 90)]);
        let fed: Vec<usize> = (0..got.src.len()).filter(|&i| got.src[i] == 90).collect();
        assert_eq!(fed, vec![0, k(1), k(3)]);
        // on top of what the mixer's own effects take
        assert_eq!(playback_latency_with(&p, 48_000.0, &hosted), playback_latency_with(&p, 48_000.0, &HashMap::new()) + 90);
        p.channels[0].frozen = true;
        assert_eq!(late_instruments(&p, &hosted), LateInstruments::default(), "a frozen channel is unloaded");
    }

    #[test]
    fn a_moved_bus_keeps_its_effect() {
        let old = [FxRoute { chan: 1, dest: Dest::Insert(5), bus_id: 77 }, FxRoute { chan: 1, dest: Dest::Track(2), bus_id: 12 }];
        let new = [FxRoute { chan: 1, dest: Dest::Insert(4), bus_id: 77 }, FxRoute { chan: 1, dest: Dest::Track(1), bus_id: 12 }];
        let fx = make_resonator_fx(&new, &old, 48_000.0, 512);
        assert!(fx.iter().all(|s| s.effect.is_none()), "moved buses reuse the running effects");
        // the same index on another bus is a different effect
        let other = [FxRoute { chan: 1, dest: Dest::Insert(5), bus_id: 78 }];
        assert!(make_resonator_fx(&other, &old, 48_000.0, 512)[0].effect.is_some());
    }
}

#[cfg(test)]
mod unfed_tests {
    use super::*;

    #[test]
    fn an_insert_listening_to_a_sidechain_is_fed() {
        let mut p = Project::routed();
        p.clips.clear();
        for m in &mut p.inserts {
            m.sends.clear();
        }
        // every channel frozen (a consolidated song): nothing feeds the last insert
        for c in &mut p.channels {
            c.frozen = true;
        }
        let k = p.inserts.len() - 1;
        assert!(unfed_inserts(&p)[k], "nothing feeds the last insert");
        let key = p.inserts[1].id;
        let mut fx = crate::catalog::new_fx(p.alloc_id(), FxKind::Comp, 120.0);
        fx.key = Some(key);
        p.inserts[k].fx.push(fx.clone());
        assert!(!unfed_inserts(&p)[k], "its sidechain can wake it");
        p.inserts[k].fx[0].bypass = true;
        assert!(unfed_inserts(&p)[k], "a bypassed effect hears no key");
        // without a frozen channel nothing is unfed (no freeze, nothing to park)
        p.channels.iter_mut().for_each(|c| c.frozen = false);
        p.inserts[k].fx.clear();
        assert!(unfed_inserts(&p).iter().all(|u| !u));
    }
}
