//! Static pickup positions for project parameters. Compare the project values, not the
//! runtime values changed by MIDI and automation, so unrelated edits leave the glide alone.

use super::*;

/// The bindings that drive now: the project's maps win per CC; the app-level global maps
/// fill the CCs no enabled project map holds (FL: a project link shadows the global one
/// until it is removed). Global maps keep their raw targets — the selected-channel ones
/// resolve per use through [`resolve_scope_target`], against the selection of the moment.
pub(super) fn active_cc_maps(p: &Project, global: &[MidiMap]) -> Vec<MidiMap> {
    let mut out = p.cc_maps.clone();
    for m in global {
        if m.enabled && !out.iter().any(|x| x.enabled && x.cc == m.cc) {
            out.push(m.clone());
        }
    }
    out
}

/// Resolves a binding's target for the current moment: a global map's selected-channel
/// target becomes the selected channel's own target (dormant — `None` — without a
/// selection or when the channel is gone); everything else is itself. The timeline, the
/// manual values and the landed-value write-back all read through this, so one global
/// binding moves whatever the selection names right now.
pub(super) fn resolve_scope_target(p: &Project, t: &AutoTarget, sel: Option<Id>) -> Option<AutoTarget> {
    match t {
        AutoTarget::SelChanVol => {
            let id = sel?;
            p.channels.iter().any(|c| c.id == id).then_some(AutoTarget::ChanVol { id })
        }
        AutoTarget::SelChanPan => {
            let id = sel?;
            p.channels.iter().any(|c| c.id == id).then_some(AutoTarget::ChanPan { id })
        }
        _ => Some(t.clone()),
    }
}

pub(super) fn sync_manual_values(c: &mut Core) {
    let mut present = [false; 128];
    let mut changes = [None; 128];
    for map in active_cc_maps(&c.project, &c.global_cc_maps).iter().filter(|m| m.enabled && m.cc < 128) {
        let cc = map.cc as usize;
        let Some(resolved) = resolve_scope_target(&c.project, &map.target, c.selected_channel) else { continue };
        let Some(value) = project_value(&c.project, &resolved).filter(|v| v.is_finite()) else { continue };
        present[cc] = true;
        let previous = &mut c.cc_manual_values[cc];
        if let Some((old, before)) = previous.as_mut().filter(|(old, _)| old == map) {
            if *before == value {
                continue;
            }
            *before = value;
            changes[cc] = Some(value);
            c.cc_anchors[cc] = Some(CcAnchor { id: old.id, target: old.target.clone(), min: old.min, max: old.max, value });
        } else {
            *previous = Some((map.clone(), value));
            continue;
        }
    }
    for (cc, present) in present.into_iter().enumerate() {
        if !present {
            c.cc_manual_values[cc] = None;
            // a selected-channel target went dormant (no selection, or the channel is gone):
            // its anchor names the previous channel's position and must not re-engage the
            // link when a new channel is selected. A project binding's anchor stays — its
            // target may be back (a clip re-appearing via undo) and the pickup survives the gap
            if let Some(a) = &c.cc_anchors[cc] {
                if matches!(a.target, AutoTarget::SelChanVol | AutoTarget::SelChanPan) {
                    c.cc_anchors[cc] = None;
                }
            }
        }
        if let Some(value) = changes[cc] {
            send(c, Cmd::CcManual { cc: cc as u8, value });
        }
    }
}

fn project_value(p: &Project, target: &AutoTarget) -> Option<f32> {
    use crate::{keys, musicbox, poly::params, resonator};
    let lin = |x: f32, lo: f32, hi: f32| ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    let log = |x: f32, lo: f32, hi: f32| (x.clamp(lo, hi) / lo).ln() / (hi / lo).ln();
    let range = |x, (lo, hi, _)| lin(x, lo, hi);
    let pan = |x: f32| (x + 1.0) * 0.5;
    let channel = |id| p.channels.iter().find(|c| c.id == id);
    let clip = |id| p.clips.iter().find(|c| c.id == id && c.kind == ClipKind::Audio);
    Some(
        match target {
            // the selected-channel targets are global-scope only: callers resolve them to
            // a channel's own target first, so a raw one has no project value
            AutoTarget::SelChanVol | AutoTarget::SelChanPan => return None,
            AutoTarget::Macro { owner, index } => crate::rack::macros(p, *owner)?.0.get(*index as usize)?.value,
            AutoTarget::InsertVol { id } => p.insert(*id)?.vol,
            AutoTarget::InsertPan { id } => pan(p.insert(*id)?.pan),
            AutoTarget::InsertEq { id, param } => {
                let i = crate::model::StripEq::param_index(param)?;
                crate::model::StripEq::norm(i, p.insert(*id)?.eq.get(i))
            }
            AutoTarget::InsertWidth { id } => (p.insert(*id)?.width * 0.5).clamp(0.0, 1.0),
            AutoTarget::TrackVol { id } => p.tracks.iter().find(|t| t.id == *id)?.vol,
            AutoTarget::ChanVol { id } => channel(*id)?.vol,
            AutoTarget::ChanPan { id } => pan(channel(*id)?.pan),
            AutoTarget::ClipGain { id } => lin(clip(*id)?.gain, CLIP_GAIN_DB.0, CLIP_GAIN_DB.1),
            AutoTarget::ClipPan { id } => pan(clip(*id)?.pan),
            AutoTarget::Mix { fx_id } => p.find_fx(*fx_id)?.1.mix,
            AutoTarget::Fx { fx_id, param } => {
                let f = p.find_fx(*fx_id)?.1;
                // an Expanse's Classic voice reads its old effect's block
                let block = match crate::dsp::suite::studio::classic_param(f, param) {
                    Some(_) => crate::dsp::suite::studio::classic_block(f).unwrap_or_default(),
                    None => crate::catalog::param_block(f),
                };
                match graph::resolve_target(p, target)? {
                    TargetRt::PluginParam { param_id, .. } => {
                        let d = crate::catalog::params(f.kind).get(param_id as usize)?;
                        crate::dsp::suite::kit::to_normalized(d, f.params.get(d.id).copied().unwrap_or(d.def) as f32)
                    }
                    TargetRt::Param { idx, min, max, log: true, .. } => log(block.values[idx], min, max),
                    TargetRt::Param { idx, min, max, .. } => lin(block.values[idx], min, max),
                    TargetRt::Band { band, field, .. } => {
                        let b = f.bands.as_ref()?.get(band)?;
                        match field {
                            0 => log(b.f as f32, 20.0, 20000.0),
                            1 => lin(b.g as f32, -30.0, 30.0),
                            _ => log(b.q as f32, 0.1, 18.0),
                        }
                    }
                    _ => return None,
                }
            }
            AutoTarget::Synth { chan_id, param } => {
                let idx = params::index_of(param)?;
                let patch = match &channel(*chan_id)?.src {
                    ChannelSrc::Synth { synth } if !params::is_layer(idx) => params::resolve(synth),
                    ChannelSrc::Hybrid { hybrid } => params::resolve_hybrid(hybrid),
                    _ => return None,
                };
                let d = &params::PARAMS[idx];
                if d.log {
                    log(patch[idx], d.min as f32, d.max as f32)
                } else {
                    lin(patch[idx], d.min as f32, d.max as f32)
                }
            }
            AutoTarget::Keys { chan_id, param } => {
                let ChannelSrc::Keys { keys: k } = &channel(*chan_id)?.src else { return None };
                match param.as_str() {
                    "release" => log(k.release.unwrap_or(350.0), keys::RELEASE_MS.0, keys::RELEASE_MS.1),
                    "dynamics" => range(k.dynamics, keys::DYNAMICS),
                    "attack" => log(k.attack, 1.0, keys::ATTACK_MS.1),
                    "tone" => range(k.tone, keys::TONE),
                    "width" => range(k.width, keys::WIDTH),
                    "tune" => range(k.tune, keys::TUNE),
                    "noise" => range(k.noise, keys::NOISE),
                    _ => return None,
                }
            }
            AutoTarget::MusicBox { chan_id, param } => {
                let ChannelSrc::MusicBox { music_box: m } = &channel(*chan_id)?.src else { return None };
                match param.as_str() {
                    "release" => log(m.release, musicbox::RELEASE_MS.0, musicbox::RELEASE_MS.1),
                    "ring" => range(m.ring, musicbox::RING),
                    "brightness" => range(m.brightness, musicbox::BRIGHTNESS),
                    "body" => range(m.body, musicbox::BODY),
                    "mechanical" => range(m.mechanical, musicbox::MECHANICAL),
                    "spread" => range(m.spread, musicbox::SPREAD),
                    _ => return None,
                }
            }
            AutoTarget::Resonator { chan_id, param } => {
                let ChannelSrc::Resonator { resonator: r } = &channel(*chan_id)?.src else { return None };
                match param.as_str() {
                    "exciter" => range(r.exciter as f32, resonator::EXCITER),
                    "hardness" => range(r.hardness, resonator::HARDNESS),
                    "grit" => range(r.grit, resonator::GRIT),
                    "sustain" => range(r.sustain, resonator::SUSTAIN),
                    "material" => range(r.material, resonator::MATERIAL),
                    "structure" => range(r.structure, resonator::STRUCTURE),
                    "position" => range(r.position, resonator::POSITION),
                    "brightness" => range(r.brightness, resonator::BRIGHTNESS),
                    "decay" => log(r.decay, resonator::DECAY_S.0, resonator::DECAY_S.1),
                    "dynamics" => range(r.dynamics, resonator::DYNAMICS),
                    "motion" => range(r.motion, resonator::MOTION),
                    "motionTarget" => range(r.motion_target as f32, resonator::MOTION_TARGET),
                    "life" => range(r.life, resonator::LIFE),
                    "ensemble" => range(r.ensemble, resonator::ENSEMBLE),
                    "space" => range(r.space, resonator::SPACE),
                    _ => return None,
                }
            }
            AutoTarget::Plugin { .. } | AutoTarget::PluginInst { .. } => return None,
        }
        .clamp(0.0, 1.0),
    )
}

/// A controller burst being committed to the project: the project before it (`None` while a
/// UI gesture is open — that gesture's step takes the change) and when its last value landed.
pub(crate) struct CcBurst {
    before: Option<Project>,
    last: std::time::Instant,
}

/// A burst whose controller has been still this long is one finished undo step.
const BURST_IDLE: Duration = Duration::from_millis(400);

/// How often (housekeeping ticks of ~16.7 ms) landed controller values are committed: about
/// 15 times a second, so the knob on screen follows without a project state per block.
pub(super) const COMMIT_TICKS: u32 = 4;

impl Engine {
    /// Commits the values the learned bindings landed on the audio thread since the last
    /// look to the project, so the knob on screen, a save and an export follow the
    /// controller. Not a manual edit: the pickup stays engaged. Returns whether the project
    /// changed (listeners are not told here).
    pub(super) fn commit_cc(&self, c: &mut Core) -> bool {
        if c.wires.is_none() || (c.project.cc_maps.is_empty() && c.global_cc_maps.is_empty()) {
            return false;
        }
        let shared = self.shared();
        let epoch = c.cc_resets & 0xff;
        let mut d = Dirty::default();
        let mut any = false;
        for cc in 0..128u8 {
            let w = shared.cc_landed(cc);
            if w == c.cc_seen[cc as usize] {
                continue;
            }
            c.cc_seen[cc as usize] = w;
            if w == u64::MAX {
                continue;
            }
            let (value, ep, id) = crate::rt::unpack_cc(w);
            if ep != epoch || !value.is_finite() {
                continue;
            }
            let active = active_cc_maps(&c.project, &c.global_cc_maps);
            // a selected-channel binding's word names the selection that PRODUCED it, not a
            // map id: a value the audio thread published for the old channel while its last
            // blocks were still in flight must not resolve against the newly selected one
            let Some(map) = active
                .iter()
                .find(|m| {
                    m.enabled && m.cc == cc && {
                        if matches!(m.target, AutoTarget::SelChanVol | AutoTarget::SelChanPan) {
                            c.selected_channel.map(|s| s & 0xff_ffff) == Some(id)
                        } else {
                            m.id & 0xff_ffff == id
                        }
                    }
                })
                .cloned()
            else {
                continue;
            };
            // a global map's selected-channel target writes through to the channel it names
            // right now; with none the binding is dormant and nothing lands
            let Some(resolved) = resolve_scope_target(&c.project, &map.target, c.selected_channel) else { continue };
            let snapshot = (c.cc_burst.is_none() && c.gesture.is_none()).then(|| c.project.clone());
            let Some(dd) = set_project_value(&mut c.project, &resolved, value) else { continue };
            d.merge(dd);
            any = true;
            let now = std::time::Instant::now();
            match c.cc_burst.as_mut() {
                Some(b) => b.last = now,
                None => c.cc_burst = Some(CcBurst { before: snapshot, last: now }),
            }
            // the controller's own edit: what `sync_manual_values` compares against (so the
            // pickup stays engaged), and the anchor a rebuilt stream picks up from
            if let Some(v) = project_value(&c.project, &resolved) {
                c.cc_manual_values[cc as usize] = Some((map.clone(), v));
                if let Some(a) = c.cc_anchors[cc as usize].as_mut().filter(|a| a.id == map.id) {
                    a.value = v;
                }
            }
        }
        if any {
            c.revision += 1;
            self.sync(c, d);
        }
        any
    }

    /// Commits what landed ([`Self::commit_cc`]) and ends a controller burst whose knob has
    /// been still for [`BURST_IDLE`] (every burst with `force`). Tells listeners when
    /// anything changed.
    pub(super) fn cc_feedback(&self, force: bool) {
        let mut c = self.core.lock();
        let mut changed = self.commit_cc(&mut c);
        if force || c.cc_burst.as_ref().is_some_and(|b| b.last.elapsed() >= BURST_IDLE) {
            changed |= close_cc_burst(&mut c);
        }
        if changed {
            self.changed(c);
        }
    }

    /// Commits every value a controller has landed so far and closes its undo step: the
    /// project then holds exactly what plays (a save does this first).
    pub fn flush_midi_cc(&self) {
        self.cc_feedback(true);
    }

    /// A hosted plugin parameter was set by hand (the generic slider): a learned binding on
    /// it lets go, as a manual edit of any other parameter does, and picks up again where
    /// the hand left it.
    pub fn plugin_param_manual(&self, fx_id: Id, param_id: u32, value: f64) {
        if !value.is_finite() {
            return;
        }
        let mut c = self.core.lock();
        // `fx_id` is the hosted instance's id: an effect's, or a plugin instrument's channel's
        let hit = |t: &AutoTarget| match *t {
            AutoTarget::Plugin { fx_id: f, param_id: q } | AutoTarget::PluginInst { chan_id: f, param_id: q } => {
                f == fx_id && q == param_id
            }
            _ => false,
        };
        let Some(m) = c.project.cc_maps.iter().find(|m| m.enabled && hit(&m.target)).cloned() else { return };
        let value = (value as f32).clamp(0.0, 1.0);
        c.cc_anchors[m.cc as usize] = Some(CcAnchor { id: m.id, target: m.target, min: m.min, max: m.max, value });
        send(&mut c, Cmd::CcManual { cc: m.cc, value });
    }
}

/// Ends the controller burst: its changes become one undo step. True when one was pushed.
pub(super) fn close_cc_burst(c: &mut Core) -> bool {
    match c.cc_burst.take() {
        Some(CcBurst { before: Some(before), .. }) if before != c.project => {
            push_undo(c, before, Some("MIDI controller".into()));
            true
        }
        _ => false,
    }
}

/// A target that lost its binding (removed, re-learned elsewhere, undone away) is sent its
/// project value again: the controller wrote it on the audio thread, and from now on
/// nothing does, so the project and what plays must agree. True when the mixer's fast path
/// (`Cmd::Mix` and the changed effect parameters) must run.
pub(super) fn resend_unbound(c: &mut Core) -> bool {
    let now: Vec<AutoTarget> = active_cc_maps(&c.project, &c.global_cc_maps)
        .iter()
        .filter(|m| m.enabled)
        .filter_map(|m| resolve_scope_target(&c.project, &m.target, c.selected_channel))
        .collect();
    let gone: Vec<AutoTarget> = c.cc_bound.iter().filter(|t| !now.contains(t)).cloned().collect();
    c.cc_bound = now;
    let mut params = false;
    // a macro that lost its binding leaves what it controls: those go back too
    let gone = gone.into_iter().flat_map(|t| match t {
        AutoTarget::Macro { owner, index } => {
            let m = crate::rack::macros(&c.project, owner).and_then(|m| m.0.get(index as usize));
            m.map(|m| m.maps.iter().map(|x| x.target.clone()).collect()).unwrap_or_default()
        }
        t => vec![t],
    });
    for t in gone.collect::<Vec<_>>() {
        match t {
            AutoTarget::Fx { fx_id, .. } | AutoTarget::Mix { fx_id } => {
                c.sent_params.remove(&fx_id);
                c.sent_suite.remove(&fx_id);
                params = true;
            }
            AutoTarget::InsertVol { .. }
            | AutoTarget::InsertPan { .. }
            | AutoTarget::InsertWidth { .. }
            | AutoTarget::InsertEq { .. }
            | AutoTarget::TrackVol { .. }
            | AutoTarget::ChanVol { .. }
            | AutoTarget::ChanPan { .. } => params = true,
            AutoTarget::Synth { chan_id, .. } => {
                if let Some(patch) = c.synths.get(&chan_id).copied() {
                    send(c, Cmd::SynthPatch { chan: chan_id, patch: Box::new(patch) });
                }
            }
            // the rest live in the timeline, rebuilt from the project with the bindings; a
            // hosted plugin keeps its parameters itself (editor, slider and saved state agree)
            _ => {}
        }
    }
    params
}

/// Writes a target's normalized value (0..1, the automation domain) into the project, with
/// the laws the audio thread uses (`rt::write_target`). `None` when nothing changed or the
/// target keeps its value outside the project (a hosted plugin's parameter).
pub(crate) fn set_project_value(p: &mut Project, target: &AutoTarget, v: f32) -> Option<Dirty> {
    use crate::{keys, musicbox, resonator};
    fn put<T: PartialEq>(slot: &mut T, x: T, d: Dirty) -> Option<Dirty> {
        if *slot == x {
            return None;
        }
        *slot = x;
        Some(d)
    }
    let v = v.clamp(0.0, 1.0);
    let lin = |lo: f32, hi: f32| lo + (hi - lo) * v;
    let log = |lo: f32, hi: f32| lo * (hi / lo).powf(v);
    let range = |(lo, hi, _): (f32, f32, f32)| lin(lo, hi);
    let pan = v * 2.0 - 1.0;
    let params_d = Dirty { params: true, ..Default::default() };
    let timeline_d = Dirty { timeline: true, ..Default::default() };
    let rt_target = graph::resolve_target(p, target);
    match target {
        // the selected-channel targets are global-scope only: the landed-value write-back
        // resolves them to a channel's own target first (see `resolve_scope_target`)
        AutoTarget::SelChanVol | AutoTarget::SelChanPan => None,
        // a macro keeps its own value and writes every parameter it controls (never another macro)
        AutoTarget::Macro { owner, index } => {
            let m = crate::rack::macros_mut(p, *owner)?.0.get_mut(*index as usize)?;
            let mut d = put(&mut m.value, v, params_d);
            for x in m.maps.clone() {
                if let Some(w) = crate::rack::mappable(&x.target).then(|| set_project_value(p, &x.target, x.at(v))).flatten() {
                    d.get_or_insert_with(Dirty::default).merge(w);
                }
            }
            d
        }
        AutoTarget::InsertVol { id } => put(&mut p.inserts.iter_mut().find(|m| m.id == *id)?.vol, v, params_d),
        AutoTarget::InsertPan { id } => put(&mut p.inserts.iter_mut().find(|m| m.id == *id)?.pan, pan, params_d),
        AutoTarget::InsertWidth { id } => put(&mut p.inserts.iter_mut().find(|m| m.id == *id)?.width, v * 2.0, params_d),
        AutoTarget::InsertEq { id, param } => {
            let i = crate::model::StripEq::param_index(param)?;
            let m = p.inserts.iter_mut().find(|m| m.id == *id)?;
            let x = crate::model::StripEq::denorm(i, v);
            if m.eq.get(i) == x {
                return None;
            }
            m.eq.set(i, x);
            Some(params_d)
        }
        AutoTarget::TrackVol { id } => put(&mut p.tracks.iter_mut().find(|t| t.id == *id)?.vol, v, params_d),
        AutoTarget::ChanVol { id } => put(&mut p.channels.iter_mut().find(|c| c.id == *id)?.vol, v, params_d),
        AutoTarget::ChanPan { id } => put(&mut p.channels.iter_mut().find(|c| c.id == *id)?.pan, pan, params_d),
        AutoTarget::ClipGain { id } => {
            let c = p.clips.iter_mut().find(|c| c.id == *id && c.kind == ClipKind::Audio)?;
            put(&mut c.gain, lin(CLIP_GAIN_DB.0, CLIP_GAIN_DB.1), timeline_d)
        }
        AutoTarget::ClipPan { id } => {
            let c = p.clips.iter_mut().find(|c| c.id == *id && c.kind == ClipKind::Audio)?;
            put(&mut c.pan, pan, timeline_d)
        }
        AutoTarget::Mix { fx_id } => {
            let f = p.fx_mut(*fx_id)?;
            put(&mut f.mix, v, params_d)
        }
        AutoTarget::Fx { fx_id, param } => {
            let f = p.fx_mut(*fx_id)?;
            match rt_target? {
                TargetRt::Param { idx, min, max, .. } if f.rack.is_some() => {
                    f.rack.as_mut().is_some_and(|r| crate::rack::set_chain_param(r, idx, lin(min, max))).then_some(params_d)
                }
                TargetRt::Param { idx, min, max, log: is_log, .. } => {
                    let x = if is_log { log(min, max) } else { lin(min, max) } as f64;
                    // an Expanse's Classic voice keeps the old effect's values under their own ids
                    let id = match crate::dsp::suite::studio::classic_param(f, param) {
                        Some(_) => param.clone(),
                        None => crate::catalog::params(f.kind).get(idx)?.id.to_string(),
                    };
                    if f.params.get(&id) == Some(&x) {
                        return None;
                    }
                    f.params.insert(id, x);
                    Some(params_d)
                }
                TargetRt::PluginParam { param_id, .. } => {
                    let d = crate::catalog::params(f.kind).get(param_id as usize)?;
                    let x = f64::from(crate::dsp::suite::kit::from_normalized(d, v));
                    if f.params.get(d.id) == Some(&x) {
                        return None;
                    }
                    f.params.insert(d.id.to_string(), x);
                    Some(params_d)
                }
                TargetRt::Band { band, field, .. } => {
                    let b = f.bands.as_mut()?.get_mut(band)?;
                    match field {
                        0 => put(&mut b.f, (20.0 * 1000f32.powf(v)) as f64, params_d),
                        1 => put(&mut b.g, (-30.0 + 60.0 * v) as f64, params_d),
                        _ => put(&mut b.q, (0.1 * 180f32.powf(v)) as f64, params_d),
                    }
                }
                _ => None,
            }
        }
        AutoTarget::Synth { chan_id, param } => {
            let TargetRt::Synth { min, max, log: is_log, choice, .. } = rt_target? else { return None };
            let x = if is_log { log(min, max) } else { lin(min, max) };
            let x = if choice { x.round() } else { x } as f64;
            let synth = match &mut p.channels.iter_mut().find(|c| c.id == *chan_id)?.src {
                ChannelSrc::Synth { synth } => synth,
                ChannelSrc::Hybrid { hybrid } => &mut hybrid.synth,
                _ => return None,
            };
            if synth.params.get(param.as_str()) == Some(&x) {
                return None;
            }
            synth.params.insert(param.clone(), x);
            // the synth instance follows the patch on every sync
            Some(params_d)
        }
        AutoTarget::Keys { chan_id, param } => {
            let ChannelSrc::Keys { keys: k } = &mut p.channels.iter_mut().find(|c| c.id == *chan_id)?.src else { return None };
            match param.as_str() {
                "release" => put(&mut k.release, Some(log(keys::RELEASE_MS.0, keys::RELEASE_MS.1)), timeline_d),
                "dynamics" => put(&mut k.dynamics, range(keys::DYNAMICS), timeline_d),
                "attack" => put(&mut k.attack, if v <= 0.0 { 0.0 } else { crate::rt::attack_ms(v) }, timeline_d),
                "tone" => put(&mut k.tone, range(keys::TONE), timeline_d),
                "width" => put(&mut k.width, range(keys::WIDTH), timeline_d),
                "tune" => put(&mut k.tune, range(keys::TUNE), timeline_d),
                "noise" => put(&mut k.noise, range(keys::NOISE), timeline_d),
                _ => None,
            }
        }
        AutoTarget::MusicBox { chan_id, param } => {
            let ChannelSrc::MusicBox { music_box: m } = &mut p.channels.iter_mut().find(|c| c.id == *chan_id)?.src else {
                return None;
            };
            match param.as_str() {
                "release" => put(&mut m.release, log(musicbox::RELEASE_MS.0, musicbox::RELEASE_MS.1), timeline_d),
                "ring" => put(&mut m.ring, range(musicbox::RING), timeline_d),
                "brightness" => put(&mut m.brightness, range(musicbox::BRIGHTNESS), timeline_d),
                "body" => put(&mut m.body, range(musicbox::BODY), timeline_d),
                "mechanical" => put(&mut m.mechanical, range(musicbox::MECHANICAL), timeline_d),
                "spread" => put(&mut m.spread, range(musicbox::SPREAD), timeline_d),
                _ => None,
            }
        }
        AutoTarget::Resonator { chan_id, param } => {
            let ChannelSrc::Resonator { resonator: r } = &mut p.channels.iter_mut().find(|c| c.id == *chan_id)?.src else {
                return None;
            };
            let res = match param.as_str() {
                "exciter" => {
                    let nv = range(resonator::EXCITER).round().clamp(0.0, 3.0) as u8;
                    if r.exciter == nv {
                        None
                    } else {
                        r.exciter = nv;
                        Some(params_d)
                    }
                }
                "hardness" => put(&mut r.hardness, range(resonator::HARDNESS), params_d),
                "grit" => put(&mut r.grit, range(resonator::GRIT), params_d),
                "sustain" => put(&mut r.sustain, range(resonator::SUSTAIN), params_d),
                "material" => put(&mut r.material, range(resonator::MATERIAL), params_d),
                "structure" => put(&mut r.structure, range(resonator::STRUCTURE), params_d),
                "position" => put(&mut r.position, range(resonator::POSITION), params_d),
                "brightness" => put(&mut r.brightness, range(resonator::BRIGHTNESS), params_d),
                "decay" => put(&mut r.decay, log(resonator::DECAY_S.0, resonator::DECAY_S.1), params_d),
                "dynamics" => put(&mut r.dynamics, range(resonator::DYNAMICS), params_d),
                "motion" => put(&mut r.motion, range(resonator::MOTION), params_d),
                "motionTarget" => {
                    let nv = range(resonator::MOTION_TARGET).round().clamp(0.0, 2.0) as u8;
                    if r.motion_target == nv {
                        None
                    } else {
                        r.motion_target = nv;
                        Some(params_d)
                    }
                }
                "life" => put(&mut r.life, range(resonator::LIFE), params_d),
                "ensemble" => put(&mut r.ensemble, range(resonator::ENSEMBLE), params_d),
                "space" => put(&mut r.space, range(resonator::SPACE), params_d),
                _ => None,
            };
            if res.is_some() {
                r.preset = None;
            }
            res
        }
        AutoTarget::Plugin { .. } | AutoTarget::PluginInst { .. } => None,
    }
}
