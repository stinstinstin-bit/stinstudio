//! Auto-sampling an instrument channel into a Chop Multi (Logic's Auto Sampler, DirectWave's
//! "sample a plugin"): the channel plays each planned note offline through the engine's own
//! render path, the takes are trimmed, looped and levelled
//! (`dsp::suite::chop::autosample`), written as files of the project's media, and come back as
//! a Chop state in Multi mode whose zone map plays them.
//!
//! What is rendered is the instrument itself: the channel alone, at unity and centred, its
//! channel functions (arpeggio, echo, key range) off, straight to a plain master, so mixer
//! effects can be added after the sampler as before. The tempo is the song's base BPM (tempo
//! synced movement in a patch keeps its speed).
//!
//! [`Engine::auto_sample`] only prepares the sound: the new sampler channel itself is added by
//! the edit that follows (the UI's, with its rack group and mixer routing), and the takes join
//! that edit's undo step, as a rendered clip sample does.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;

use serde::Serialize;

use super::project_files::{audio_dir, fresh_path, sanitize};
use super::render::pattern_project;
use super::{Dirty, Engine, EngineError, RenderTail};
use crate::dsp::suite::chop::autosample::{self as asmp, Placed, Spec, Take};
use crate::dsp::suite::chop::params as cp;
use crate::model::*;
use crate::sources::{write_wav, Audio};

/// The rate takes are rendered and stored at.
pub const AUTOSAMPLE_SR: u32 = 48_000;
/// Most beats one render plays (a key's hits are split over several renders past it).
const RENDER_BEATS: f64 = 1900.0;

/// What [`Engine::auto_sample`] made: the takes as new sources of the project, and the Chop
/// state (Multi mode and its zone map) for the sampler channel that plays them.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoSample {
    /// The channel's own recording (the loudest take of the middle key, for Classic).
    pub source_id: Id,
    pub sources: Vec<Id>,
    pub chop: ChopState,
    /// The key the channel's own recording sounds at its pitch.
    pub root: u8,
    /// "<channel> (auto-sampled)".
    pub name: String,
    pub color: String,
    /// The sampled channel's fader and pan, which the new channel takes over.
    pub vol: f32,
    pub pan: f32,
    pub keys: usize,
    pub takes: usize,
    /// How many takes loop in their sustain (the rest play once).
    pub looped: usize,
}

/// The project as the auto-sampler hears it: channel `chan` alone playing `notes` in a pattern
/// of its own, at unity, straight to a plain master, at one tempo.
fn sample_project(mut p: Project, chan: Id, notes: Vec<Note>, beats: f64) -> Project {
    p.channels.retain(|c| c.id == chan);
    for c in p.channels.iter_mut() {
        c.vol = VOL_UNITY;
        c.pan = 0.0;
        c.mute = false;
        c.solo = false;
        c.insert = None;
        c.func = ChanFunc::default();
        c.harmony_of = None;
        c.midi_out = None;
    }
    let id = p.alloc_id();
    let len = (beats / BAR_BEATS).ceil().max(1.0) * BAR_BEATS;
    p.patterns.push(Pattern {
        id,
        name: "Auto-sample".into(),
        color: "#888888".into(),
        len,
        min_len: len,
        bar: BAR_BEATS,
        notes,
        swing: 0.0,
        channel_loops: BTreeMap::new(),
        channel_rates: BTreeMap::new(),
        channel_loop_modes: BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    });
    let mut p = pattern_project(p, id);
    p.tempo_points.clear();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
        m.solo = false;
        if m.id == 0 {
            m.vol = VOL_UNITY;
            m.pan = 0.0;
            m.width = 1.0;
            m.muted = false;
        }
    }
    p
}

fn key_name(k: u8) -> String {
    crate::pitch_api::note_name(f32::from(k))
}

impl Engine {
    /// Auto-samples instrument channel `chan` by `spec` (see the module doc). Takes as long as
    /// the channel's offline renders; `cancel` stops it between renders and blocks (nothing is
    /// added then), `progress(done, total)` counts the sampled keys. The new sources are not an
    /// undo step of their own: the channel added next is, and takes them with it.
    pub fn auto_sample(
        &self,
        chan: Id,
        spec: &Spec,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<AutoSample, EngineError> {
        spec.check().map_err(EngineError::Msg)?;
        let (ch, bpm) = {
            let c = self.core.lock();
            let ch = c.project.channel(chan).cloned().ok_or(EngineError::Msg(format!("no channel {chan}")))?;
            (ch, c.project.bpm)
        };
        if ch.frozen {
            return Err(EngineError::Msg("the channel is frozen: unfreeze it to auto-sample it".into()));
        }
        if ch.midi_out.is_some() {
            return Err(EngineError::Msg("the channel plays out over MIDI: there is no sound here to sample".into()));
        }
        let bpm = if bpm.is_finite() && bpm > 1.0 { bpm } else { 120.0 };
        let sr = AUTOSAMPLE_SR;
        let slot_beats = spec.slot() * bpm / 60.0;
        let per = ((RENDER_BEATS / slot_beats).floor() as usize).max(1);
        let roots = spec.roots();
        let mut keys: Vec<(u8, Vec<Take>)> = Vec::with_capacity(roots.len());
        for (ki, &root) in roots.iter().enumerate() {
            progress(ki, roots.len());
            let mut hits = vec![];
            for group in spec.hits(root).chunks(per) {
                if cancel.load(Relaxed) {
                    return Err(EngineError::Cancelled);
                }
                let notes: Vec<Note> = group
                    .iter()
                    .enumerate()
                    .map(|(i, &(v, _))| {
                        let step = (i as f64 * slot_beats * 4.0) as f32;
                        let len = (f64::from(spec.hold) * bpm / 60.0 * 4.0) as f32;
                        Note { v: f32::from(v) / 127.0, ..Note::new(chan, step, len, Some(root)) }
                    })
                    .collect();
                let beats = group.len() as f64 * slot_beats;
                let scope = |p: Project| sample_project(p, chan, notes.clone(), beats);
                let (out, _) = self.render_scoped(&scope, 0.0, beats, RenderTail::Seconds(0.0), sr, cancel, &mut |_| {}, None)?;
                let slot = (spec.slot() * f64::from(sr)) as usize;
                for (i, &(v, r)) in group.iter().enumerate() {
                    let a = ((i as f64 * slot_beats * 60.0 / bpm) * f64::from(sr)).round() as usize;
                    let a = (2 * a).min(out.len());
                    let b = (a + 2 * slot).min(out.len());
                    hits.push((v, r, out[a..b].to_vec()));
                }
            }
            let takes = asmp::process_key(hits, sr, spec.hold);
            if !takes.is_empty() {
                keys.push((root, takes));
            }
        }
        progress(roots.len(), roots.len());
        if keys.is_empty() {
            return Err(EngineError::Msg("the channel made no sound: check that it plays notes".into()));
        }
        // the velocity law from the probe, against the softest layer of the same key
        let (pk, _) = spec.probe();
        let v0 = spec.velocities()[0];
        let k = keys
            .iter()
            .find(|(r, _)| *r == pk)
            .and_then(|(_, t)| Some((t.iter().find(|x| x.vel == v0 && x.rr == 0)?, t.iter().find(|x| x.rr == u8::MAX)?)))
            .map_or(1.0, |(a, p)| asmp::velocity_law(a, p));
        let norm = asmp::norm_factor(keys.iter().flat_map(|(_, t)| t.iter()).filter(|t| t.rr != u8::MAX));
        // the channel's own recording: the middle key's loudest take
        let (mid_root, _) = keys[keys.len() / 2];
        let top = *spec.velocities().last().unwrap_or(&127);
        let mut c = self.core.lock();
        if c.project.channel(chan).is_none() {
            return Err(EngineError::Msg("the channel was deleted while it was sampled".into()));
        }
        let before = c.project.clone();
        let dir = audio_dir(&c);
        let base = if ch.name.trim().is_empty() { "Auto-sample".to_string() } else { ch.name.trim().to_string() };
        let mut written: Vec<(u8, u64, &Take)> = vec![];
        let mut new_sources = vec![];
        let mut main = None;
        for (root, takes) in &keys {
            for t in takes.iter().filter(|t| t.rr != u8::MAX) {
                let data: Vec<f32> = t.data.iter().map(|x| x * norm).collect();
                let mut name = format!("{base} {} v{}", key_name(*root), t.vel);
                if spec.rr > 1 {
                    name.push_str(&format!(" rr{}", t.rr + 1));
                }
                let path = fresh_path(&dir, &sanitize(&name));
                write_wav(&path, &data, sr).map_err(EngineError::Msg)?;
                let audio = Audio::from_stereo(data, sr, 2);
                let id = c.project.alloc_id();
                c.project.sources.push(Source {
                    id,
                    name,
                    color: ch.color.clone(),
                    path: path.display().to_string(),
                    dur: audio.seconds(),
                    sr,
                    ch: 2,
                    peak_db: crate::dsp::gain_to_db(audio.peak()),
                });
                c.sources.insert(id, Arc::new(audio));
                if *root == mid_root && t.vel == top && t.rr == 0 {
                    main = Some(id);
                }
                new_sources.push(id);
                written.push((*root, id, t));
            }
        }
        let placed: Vec<Placed> = written.iter().map(|&(root, source, take)| Placed { root, source, take }).collect();
        let sfz = asmp::map_text(spec, &placed, k, norm, sr);
        let looped = written.iter().filter(|w| w.2.looped.is_some()).count();
        let chop = ChopState {
            params: BTreeMap::from([(cp::params()[cp::MODE].id.to_owned(), cp::MODE_MULTI as f64)]),
            preset: None,
            layer_b: None,
            multi: Some(Box::new(ChopMulti { sfz, from: Some(ch.name.clone()), unity: true, ..Default::default() })),
            input: None,
            ..Default::default()
        };
        crate::dsp::suite::cstudio::check(&chop).map_err(EngineError::Msg)?;
        // not a step of its own: the channel added next is, and takes the sources with it
        c.redo.clear();
        c.revision += 1;
        let base_project = match c.import_base.take() {
            Some((r, b)) if r + 1 == c.revision => b,
            _ => before,
        };
        c.import_base = Some((c.revision, base_project));
        self.sync(&mut c, Dirty { timeline: true, ..Default::default() });
        self.changed(c);
        Ok(AutoSample {
            source_id: main.unwrap_or(new_sources[0]),
            sources: new_sources,
            chop,
            root: mid_root,
            name: format!("{base} (auto-sampled)"),
            color: ch.color.clone(),
            vol: ch.vol,
            pan: ch.pan,
            keys: keys.len(),
            takes: written.len(),
            looped,
        })
    }
}
