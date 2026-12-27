//! Applying a Style: a part onto a channel, a whole Style onto a new song (New song in Style) or
//! over an existing one (Restyle, with an editable role mapping and a Strength from "suggest" to
//! "full"), and the Style macros moving the song afterwards.
//!
//! Everything is worked out on a copy of the project and lands as the ops that turn the song into
//! that copy ([`diff_ops`]), so the engine applies it as one batch, one undo step, and the audio
//! thread sees ordinary channel, effect and insert changes (instruments and chains swap through
//! the engine's own paths, as preset loads do). An effect whose kind stays at its place in a
//! chain keeps its id, so its automation and sidechain stay with it.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use super::capture::{channel_part, insert_part, SoundTable};
use super::{
    blend, map_sound, sound_ref, Groove, InsertSound, LinkedMacro, LinkedTarget, MixTargets, Part, Role, SoundFinder, Spot, Style,
    StyleLink,
};
use crate::catalog::ParamDef;
use crate::dsp::suite::{cstudio, gstudio, kstudio, pstudio, studio, vstudio};
use crate::model::{Channel, ChannelSrc, Clip, ClipKind, Fx, FxKind, Id, Insert, KeystoneState, LoopRange, Project};
use crate::ops::Op;

/// Which channel (or insert) plays a Style part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mapping {
    /// The part's key in the Style.
    pub part: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chan: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insert: Option<Id>,
}

/// How a Style goes onto a song.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ApplyOptions {
    /// 0 "suggest" (mix targets and groove only) … 1 "full" (every part exactly).
    pub strength: f32,
    /// Also the tempo (kept in the Style's range) and the key.
    pub song: bool,
    /// Style parts no channel plays get a new channel.
    pub add_missing: bool,
}

impl Default for ApplyOptions {
    fn default() -> Self {
        ApplyOptions { strength: 1.0, song: false, add_missing: false }
    }
}

/// Where each of a Style's sounds comes from in the song.
#[derive(Clone, Debug, PartialEq)]
pub enum SoundAt {
    /// A source the song has (same file, or the same content).
    Source(Id),
    /// One of StinStudio's bundled sounds, to be added (by its library file name).
    Library(String),
    /// Nowhere: the part keeps the channel's own instrument and the sound is reported.
    Missing,
}

/// Where each sound of `style` is: the song's source with the same path or content first, then a
/// bundled library sound, then the finder's nearest sound when it is already a source of the
/// song. Off the audio thread (it may read files to hash them).
pub fn locate_sounds(p: &Project, style: &Style, finder: &dyn SoundFinder) -> Vec<SoundAt> {
    let mut hashes: Option<HashMap<String, Id>> = None;
    style
        .sounds
        .iter()
        .map(|s| {
            if let Some(src) = s.path.as_ref().and_then(|path| p.sources.iter().find(|x| &x.path == path)) {
                if s.path.as_ref().is_some_and(|x| x.starts_with(crate::factory::SCHEME)) || super::file_hash(&src.path) == s.hash {
                    return SoundAt::Source(src.id);
                }
            }
            let by_hash = hashes.get_or_insert_with(|| p.sources.iter().map(|x| (super::file_hash(&x.path), x.id)).collect());
            if let Some(&id) = by_hash.get(&s.hash) {
                return SoundAt::Source(id);
            }
            if let Some(ff) = s.path.as_deref().and_then(crate::factory::embedded) {
                return SoundAt::Library(ff.file.to_string());
            }
            if let Some(near) = finder.nearest(s) {
                let near = near.to_string_lossy().into_owned();
                if let Some(x) = p.sources.iter().find(|x| x.path == near) {
                    return SoundAt::Source(x.id);
                }
            }
            SoundAt::Missing
        })
        .collect()
}

/// The library files [`locate_sounds`] wants added.
pub fn library_files(at: &[SoundAt]) -> Vec<String> {
    let mut v: Vec<String> = at.iter().filter_map(|a| if let SoundAt::Library(f) = a { Some(f.clone()) } else { None }).collect();
    v.dedup();
    v
}

/// The source each sound index plays, once library sounds are in (`lib`: file name → source).
pub fn sound_ids(at: &[SoundAt], lib: &HashMap<String, Id>) -> Vec<Option<Id>> {
    at.iter()
        .map(|a| match a {
            SoundAt::Source(id) => Some(*id),
            SoundAt::Library(f) => lib.get(f).copied(),
            SoundAt::Missing => None,
        })
        .collect()
}

/// What an apply did besides its ops.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// Part keys applied, with the channel or insert each went to.
    pub applied: Vec<Mapping>,
    /// Sounds that could not be found (their parts kept the channel's own instrument).
    pub missing: Vec<String>,
    /// Style parts no channel plays (not applied).
    pub unmapped: Vec<String>,
}

// ------------------------------------------------------------------ rows

/// The parameter table of an instrument, when it has one (the built-in synth's ids are free).
pub fn inst_table(src: &ChannelSrc) -> Option<&'static [ParamDef]> {
    match src {
        ChannelSrc::Synth { synth } if synth.pulse.is_some() => Some(pstudio::table()),
        ChannelSrc::Synth { synth } if synth.grove.is_some() => Some(gstudio::table()),
        ChannelSrc::Synth { synth } | ChannelSrc::Hybrid { hybrid: crate::model::HybridState { synth, .. } }
            if synth.vertex.as_ref().is_some_and(vstudio::is_full) =>
        {
            Some(vstudio::table())
        }
        ChannelSrc::Sample { chop: Some(_), .. } => Some(cstudio::table()),
        _ => None,
    }
}

/// The value map the instrument plays: Pulse's, Grove's, Vertex's Full engine's, Chop's or the
/// built-in synth's patch.
pub fn inst_params(src: &ChannelSrc) -> Option<&BTreeMap<String, f64>> {
    match src {
        ChannelSrc::Synth { synth } | ChannelSrc::Hybrid { hybrid: crate::model::HybridState { synth, .. } } => {
            if let Some(v) = &synth.pulse {
                Some(&v.params)
            } else if let Some(v) = &synth.grove {
                Some(&v.params)
            } else if let Some(v) = synth.vertex.as_ref().filter(|v| vstudio::is_full(v)) {
                Some(&v.params)
            } else {
                Some(&synth.params)
            }
        }
        ChannelSrc::Sample { chop: Some(c), .. } => Some(&c.params),
        _ => None,
    }
}

pub fn inst_params_mut(src: &mut ChannelSrc) -> Option<&mut BTreeMap<String, f64>> {
    match src {
        ChannelSrc::Synth { synth } | ChannelSrc::Hybrid { hybrid: crate::model::HybridState { synth, .. } } => {
            if synth.pulse.is_some() {
                synth.pulse.as_mut().map(|v| &mut v.params)
            } else if synth.grove.is_some() {
                synth.grove.as_mut().map(|v| &mut v.params)
            } else if synth.vertex.as_ref().is_some_and(vstudio::is_full) {
                synth.vertex.as_mut().map(|v| &mut v.params)
            } else {
                Some(&mut synth.params)
            }
        }
        ChannelSrc::Sample { chop: Some(c), .. } => Some(&mut c.params),
        _ => None,
    }
}

/// An effect's parameter table.
pub fn fx_table(kind: FxKind) -> &'static [ParamDef] {
    studio::table(kind).unwrap_or_else(|| crate::catalog::params(kind))
}

fn def_of<'a>(t: Option<&'a [ParamDef]>, id: &str) -> Option<&'a ParamDef> {
    t?.iter().find(|d| d.id == id)
}

/// Writes `v` into a sparse value map: a row at its default is left out unless it was there.
fn put_row(map: &mut BTreeMap<String, f64>, t: Option<&[ParamDef]>, id: &str, v: f64) {
    let v = match def_of(t, id) {
        Some(d) => {
            let x = v.clamp(d.min.min(d.max), d.max.max(d.min));
            if d.options.is_some() {
                x.round()
            } else {
                x
            }
        }
        None => v,
    };
    let at_default = def_of(t, id).is_some_and(|d| d.def == v);
    if at_default && !map.contains_key(id) {
        return;
    }
    map.insert(id.to_owned(), v);
}

fn row_value(map: &BTreeMap<String, f64>, t: Option<&[ParamDef]>, id: &str) -> Option<f64> {
    map.get(id).copied().or_else(|| def_of(t, id).map(|d| d.def))
}

/// The value a macro spot holds in a part (the row's default where the part does not set it).
pub fn spot_value(part: &Part, spot: &Spot) -> Option<f64> {
    match spot {
        Spot::Inst { row } => {
            let i = part.instrument.as_ref()?;
            row_value(inst_params(&i.src)?, inst_table(&i.src), row)
        }
        Spot::Keystone { row } => row_value(&part.keystone.as_ref()?.params, Some(kstudio::table()), row),
        Spot::Fx { index, row } => {
            let f = part.insert.as_ref()?.fx.get(*index)?;
            row_value(&f.params, Some(fx_table(f.kind)), row)
        }
        Spot::FxMix { index } => part.insert.as_ref()?.fx.get(*index).map(|f| f64::from(f.mix)),
        Spot::ChanVol => part.instrument.as_ref().map(|i| f64::from(i.vol)),
        Spot::ChanPan => part.instrument.as_ref().map(|i| f64::from(i.pan)),
        Spot::ChanSwing => part.instrument.as_ref().map(|i| f64::from(i.func.swing)),
        Spot::InsertVol => part.insert.as_ref().map(|m| f64::from(m.vol)),
        Spot::InsertPan => part.insert.as_ref().map(|m| f64::from(m.pan)),
        Spot::InsertWidth => part.insert.as_ref().map(|m| f64::from(m.width)),
    }
}

/// Where knob value `k` (0..1) puts a target ranging `min..max`.
pub fn macro_point(min: f64, max: f64, k: f32) -> f64 {
    let k = f64::from(k.clamp(0.0, 1.0));
    min + (max - min) * k
}

/// The knob value at which a target ranging `min..max` reads `v` (0.5 when the range is empty).
pub fn macro_knob(min: f64, max: f64, v: f64) -> f32 {
    if (max - min).abs() < 1e-12 {
        0.5
    } else {
        (((v - min) / (max - min)).clamp(0.0, 1.0)) as f32
    }
}

// ------------------------------------------------------------------ the working copy

/// A Style being put onto a copy of the song.
struct Work<'a> {
    w: Project,
    sounds: &'a [Option<Id>],
    report: Report,
    /// Part key → channel and insert it landed on.
    landed: BTreeMap<String, (Option<Id>, Option<Id>)>,
}

impl Work<'_> {
    fn chan_mut(&mut self, id: Id) -> Option<&mut Channel> {
        self.w.channels.iter_mut().find(|c| c.id == id)
    }

    fn insert_mut(&mut self, id: Id) -> Option<&mut Insert> {
        self.w.inserts.iter_mut().find(|m| m.id == id)
    }

    /// A new insert named `name` (heard on the master), its id.
    fn new_insert(&mut self, name: &str, color: &str) -> Id {
        let id = self.w.alloc_id();
        self.w.inserts.push(Insert {
            id,
            name: name.into(),
            color: color.into(),
            vol: crate::model::VOL_UNITY,
            pan: 0.0,
            width: 1.0,
            muted: false,
            solo: false,
            fx: Vec::new(),
            sends: Vec::new(),
            master: true,
            eq: Default::default(),
        });
        id
    }

    /// Puts an insert sound on insert `id`: its fader, pan, width and EQ, and its chain, where an
    /// effect of the same kind at the same place keeps its id and sidechain.
    fn set_insert(&mut self, id: Id, s: &InsertSound) {
        let old: Vec<Fx> = self.w.insert(id).map(|m| m.fx.clone()).unwrap_or_default();
        let mut fx = Vec::with_capacity(s.fx.len());
        for (i, f) in s.fx.iter().enumerate() {
            match old.get(i).filter(|o| o.kind == f.kind) {
                // a rack's effects are their own: it comes in whole, with new ids
                Some(o) if f.rack.is_none() => fx.push(Fx { id: o.id, key: o.key, ..f.clone() }),
                _ => {
                    let mut f = f.clone();
                    crate::rack::renumber(&mut f, &mut || self.w.alloc_id());
                    fx.push(f);
                }
            }
        }
        if let Some(m) = self.insert_mut(id) {
            if !s.fx_only {
                m.vol = s.vol;
                m.pan = s.pan;
                m.width = s.width;
                m.eq = s.eq;
            }
            m.fx = fx;
        }
    }

    /// Part `part` of `style` onto channel `chan`: instrument, Keystone (moved to the song's key
    /// when it keeps a fixed key of its own) and the insert sound on the channel's own insert (a
    /// new one when it plays into none). Its notes and clips stay.
    fn put_part(&mut self, style: &Style, part: &Part, chan: Id) {
        let song_key = self.w.key;
        let mut insert_id = None;
        if let Some(inst) = &part.instrument {
            let src = match sound_ref(&inst.src) {
                Some(i) => match self.sounds.get(i as usize).copied().flatten() {
                    Some(id) => Some(map_sound(&inst.src, |_| id)),
                    None => {
                        let name = style.sounds.get(i as usize).map_or_else(|| format!("sound {i}"), |s| s.name.clone());
                        if !self.report.missing.contains(&name) {
                            self.report.missing.push(name);
                        }
                        None
                    }
                },
                None => Some(inst.src.clone()),
            };
            if let Some(c) = self.chan_mut(chan) {
                if let Some(mut src) = src {
                    keep_sequencer(&c.src, &mut src);
                    c.src = src;
                    c.root = inst.root;
                }
                c.vol = inst.vol;
                c.pan = inst.pan;
                c.func = inst.func;
            }
        }
        match &part.keystone {
            Some(k) => {
                let k = transpose_keystone(k, style.theory.as_ref().and_then(|t| t.key), song_key);
                self.w.stin.keystone.insert(chan, k);
            }
            None if part.instrument.is_some() => {
                self.w.stin.keystone.remove(&chan);
            }
            None => {}
        }
        if let Some(s) = &part.insert {
            let own = self.w.channel(chan).and_then(|c| c.insert).filter(|&i| i != 0 && self.w.insert(i).is_some());
            let id = match own {
                Some(i) => i,
                None => {
                    let (name, color) = self.w.channel(chan).map(|c| (c.name.clone(), c.color.clone())).unwrap_or_default();
                    let i = self.new_insert(&name, &color);
                    if let Some(c) = self.chan_mut(chan) {
                        c.insert = Some(i);
                    }
                    i
                }
            };
            self.set_insert(id, s);
            insert_id = Some(id);
        }
        let insert_id = insert_id.or_else(|| self.w.channel(chan).and_then(|c| c.insert));
        self.landed.insert(part.key.clone(), (Some(chan), insert_id));
        self.report.applied.push(Mapping { part: part.key.clone(), chan: Some(chan), insert: insert_id });
    }

    /// A bus or master part onto insert `id`.
    fn put_insert_part(&mut self, part: &Part, id: Id) {
        if let Some(s) = &part.insert {
            self.set_insert(id, s);
        }
        self.landed.insert(part.key.clone(), (None, Some(id)));
        self.report.applied.push(Mapping { part: part.key.clone(), chan: None, insert: Some(id) });
    }

    /// The groove onto the channels the parts landed on: each Pulse kit's Swing row, each other
    /// channel's swing. A value already in place is left as it is.
    fn put_groove(&mut self, g: &Groove) {
        for (key, v) in &g.swing {
            let Some((Some(ch), _)) = self.landed.get(key).copied() else { continue };
            if let Some(c) = self.chan_mut(ch) {
                if c.func.swing != *v {
                    c.func.swing = v.clamp(0.0, 1.0);
                }
            }
        }
        for (key, v) in &g.pulse {
            let Some((Some(ch), _)) = self.landed.get(key).copied() else { continue };
            let Some(c) = self.chan_mut(ch) else { continue };
            let Some(pulse) = vstudio::synth_state_mut(c).and_then(|s| s.pulse.as_mut()) else { continue };
            if row_value(&pulse.params, Some(pstudio::table()), "swing") != Some(*v) {
                put_row(&mut pulse.params, Some(pstudio::table()), "swing", *v);
            }
        }
    }

    /// The mix targets onto the master's Lens (one is added at the end of the master chain when
    /// it has none: Lens only measures). A row already at its target is left as it is.
    fn put_mix(&mut self, m: &MixTargets) {
        let has = self.w.inserts.first().is_some_and(|x| x.fx.iter().any(|f| f.kind == FxKind::Lens));
        if !has {
            let id = self.w.alloc_id();
            let bpm = self.w.bpm;
            let lens = crate::catalog::new_fx(id, FxKind::Lens, bpm);
            if let Some(master) = self.w.inserts.first_mut() {
                master.fx.push(lens);
            }
        }
        let t = Some(fx_table(FxKind::Lens));
        if let Some(lens) = self.w.inserts.first_mut().and_then(|x| x.fx.iter_mut().find(|f| f.kind == FxKind::Lens)) {
            for (id, v) in m.rows() {
                if row_value(&lens.params, t, id) != Some(v) {
                    put_row(&mut lens.params, t, id, v);
                }
            }
        }
    }

    /// The Style macros, resolved to where the parts landed.
    fn link(&self, style: &Style) -> Option<StyleLink> {
        if style.macros.is_empty() {
            return None;
        }
        let macros: Vec<LinkedMacro> = style
            .macros
            .iter()
            .map(|m| LinkedMacro {
                name: m.name.clone(),
                value: m.value,
                targets: m.targets.iter().filter_map(|t| self.resolve(&t.part, &t.spot, t.min, t.max)).collect(),
            })
            .filter(|m| !m.targets.is_empty())
            .collect();
        (!macros.is_empty()).then(|| StyleLink { name: style.name.clone(), macros })
    }

    fn resolve(&self, part: &str, spot: &Spot, min: f64, max: f64) -> Option<LinkedTarget> {
        let (chan, insert) = self.landed.get(part).copied()?;
        let fx_at = |index: usize| insert.and_then(|i| self.w.insert(i)).and_then(|m| m.fx.get(index)).map(|f| f.id);
        Some(match spot {
            Spot::Inst { row } => LinkedTarget::Inst { chan: chan?, row: row.clone(), min, max },
            Spot::Keystone { row } => LinkedTarget::Keystone { chan: chan?, row: row.clone(), min, max },
            Spot::Fx { index, row } => LinkedTarget::Fx { fx: fx_at(*index)?, row: row.clone(), min, max },
            Spot::FxMix { index } => LinkedTarget::FxMix { fx: fx_at(*index)?, min, max },
            Spot::ChanVol => LinkedTarget::ChanVol { chan: chan?, min, max },
            Spot::ChanPan => LinkedTarget::ChanPan { chan: chan?, min, max },
            Spot::ChanSwing => LinkedTarget::ChanSwing { chan: chan?, min, max },
            Spot::InsertVol => LinkedTarget::InsertVol { insert: insert?, min, max },
            Spot::InsertPan => LinkedTarget::InsertPan { insert: insert?, min, max },
            Spot::InsertWidth => LinkedTarget::InsertWidth { insert: insert?, min, max },
        })
    }
}

/// A Keystone that keeps a fixed key of its own (Follow song key off) moved by the distance from
/// the Style's key to the song's; one that follows the song key is already in scale degrees.
pub fn transpose_keystone(k: &KeystoneState, from: Option<u8>, to: Option<u8>) -> KeystoneState {
    let t = Some(kstudio::table());
    let follows = row_value(&k.params, t, "follow_key").unwrap_or(1.0) >= 0.5;
    let (Some(a), Some(b)) = (from, to) else { return k.clone() };
    if follows || a == b {
        return k.clone();
    }
    let mut k = k.clone();
    let root = row_value(&k.params, t, "key").unwrap_or(9.0).round() as i32;
    let moved = (root + i32::from(b) - i32::from(a)).rem_euclid(12);
    put_row(&mut k.params, t, "key", f64::from(moved));
    k
}

// ------------------------------------------------------------------ ops

/// The ops that turn `p` into `w`, in an order the engine accepts: new inserts, insert changes
/// and their chains, channels, Keystones, tempo and key, tracks, the loop, the Style link.
pub fn diff_ops(p: &Project, w: &Project) -> Vec<Op> {
    let mut ops = Vec::new();
    for m in &w.inserts {
        match p.insert(m.id) {
            None => {
                ops.push(Op::PutInsert { insert: Insert { fx: Vec::new(), ..m.clone() } });
                for f in &m.fx {
                    ops.push(Op::PutFx { insert_id: m.id, fx: f.clone(), index: None });
                }
            }
            Some(o) => {
                if (Insert { fx: Vec::new(), ..o.clone() }) != (Insert { fx: Vec::new(), ..m.clone() }) {
                    ops.push(Op::PutInsert { insert: Insert { fx: Vec::new(), ..m.clone() } });
                }
                if o.fx != m.fx {
                    for f in o.fx.iter().filter(|f| !m.fx.iter().any(|x| x.id == f.id)) {
                        ops.push(Op::RemoveFx { fx_id: f.id });
                    }
                    for (i, f) in m.fx.iter().enumerate() {
                        match o.fx.iter().find(|x| x.id == f.id) {
                            Some(x) if x == f => {}
                            Some(_) => ops.push(Op::PutFx { insert_id: m.id, fx: f.clone(), index: None }),
                            None => ops.push(Op::PutFx { insert_id: m.id, fx: f.clone(), index: Some(i) }),
                        }
                    }
                }
            }
        }
    }
    for c in &w.channels {
        if p.channel(c.id) != Some(c) {
            ops.push(Op::PutChannel { channel: c.clone(), index: None });
        }
    }
    for c in &w.channels {
        let (a, b) = (p.stin.keystone.get(&c.id), w.stin.keystone.get(&c.id));
        if a != b {
            ops.push(Op::PutKeystone { chan_id: c.id, keystone: b.cloned() });
        }
    }
    if p.bpm != w.bpm {
        ops.push(Op::SetBpm { bpm: w.bpm });
    }
    if p.key != w.key || p.scale != w.scale {
        ops.push(Op::SetKey { key: w.key, scale: w.scale });
    }
    for t in &w.tracks {
        if p.tracks.iter().find(|x| x.id == t.id) != Some(t) {
            ops.push(Op::PutTrack { track: t.clone() });
        }
    }
    if p.loop_range != w.loop_range {
        ops.push(Op::SetLoop { range: w.loop_range });
    }
    if p.stin.style != w.stin.style {
        ops.push(Op::SetStyleLink { link: w.stin.style.clone() });
    }
    ops
}

// ------------------------------------------------------------------ apply

/// A Style part onto channel `chan` (drag a part onto a channel, or Apply Style part): the
/// channel's instrument, Keystone, chain and part settings; its notes and clips stay.
pub fn part_onto_channel(p: &Project, style: &Style, key: &str, chan: Id, sounds: &[Option<Id>]) -> Result<(Vec<Op>, Report), String> {
    let part = style.part(key).ok_or(format!("the Style has no part {key}"))?;
    if part.instrument.is_none() && part.insert.is_none() {
        return Err(format!("part {key} holds nothing to put on a channel"));
    }
    p.channel(chan).ok_or(format!("no channel {chan}"))?;
    let mut k = Work { w: p.clone(), sounds, report: Report::default(), landed: BTreeMap::new() };
    k.put_part(style, part, chan);
    Ok((diff_ops(p, &k.w), k.report))
}

/// The role mapping Restyle proposes: each Style part onto the first song channel (or insert) of
/// its role not yet taken; the master part onto the master. Shown and editable before applying.
pub fn propose_mapping(p: &Project, style: &Style) -> Vec<Mapping> {
    let rows = super::capture::guess_roles(p);
    let mut taken: Vec<(Option<Id>, Option<Id>)> = Vec::new();
    style
        .parts
        .iter()
        .map(|part| {
            let hit = rows.iter().find(|r| {
                let same = r.role == part.role || (part.role == Role::Kick && r.role == Role::Drums && r.chan.is_some());
                same && !taken.contains(&(r.chan, r.insert)) && (r.chan.is_some() == part.role.plays())
            });
            match hit {
                Some(r) => {
                    taken.push((r.chan, r.insert));
                    Mapping { part: part.key.clone(), chan: r.chan, insert: r.insert }
                }
                None => Mapping { part: part.key.clone(), chan: None, insert: None },
            }
        })
        .collect()
}

/// The song's current sound on the mapped channels, as a Style with the same part keys (what
/// Restyle blends from at a Strength under full).
pub fn current_as_style(p: &Project, style: &Style, map: &[Mapping]) -> Style {
    let mut cur = Style::new(&style.name);
    let mut table = SoundTable::new(&[], &super::NoFinder);
    for m in map {
        let Some(part) = style.part(&m.part) else { continue };
        let got = match (m.chan.and_then(|c| p.channel(c)), m.insert.and_then(|i| p.insert(i))) {
            (Some(c), _) => Some(channel_part(p, c, part.role, part.key.clone(), &mut table)),
            (None, Some(ins)) => Some(insert_part(ins, part.role, part.key.clone())),
            _ => None,
        };
        if let Some(mut g) = got {
            // what the Style part does not hold stays as the song has it at any strength
            if part.insert.is_none() {
                g.insert = None;
            }
            if part.instrument.is_none() {
                g.instrument = None;
                g.keystone = None;
            }
            cur.parts.push(g);
        }
    }
    cur.sounds = table.list;
    cur
}

/// Restyle: `style` over song `p` with role mapping `map`, at `o.strength` (full puts every mapped
/// part exactly; under full the song's sound moves toward the Style's by the Blend rule; at
/// "suggest" only the groove and the mix targets land). `sounds`: where each sound of the Style
/// to apply is ([`sound_ids`] of [`locate_sounds`] on [`restyle_target`]). The ops are one batch.
pub fn restyle(p: &Project, style: &Style, map: &[Mapping], o: &ApplyOptions, sounds: &[Option<Id>]) -> Result<(Vec<Op>, Report), String> {
    let target = restyle_target(p, style, map, o.strength);
    let w = restyle_project(p, &target, map, o, sounds)?;
    Ok((diff_ops(p, &w.0), w.1))
}

/// What Restyle puts on the song at strength `s`: the Style itself at full; under it, the song's
/// current parts blended toward the Style's, with the Style's groove, mix targets, theory, song
/// settings and macros.
pub fn restyle_target(p: &Project, style: &Style, map: &[Mapping], s: f32) -> Style {
    if s >= 1.0 {
        return style.clone();
    }
    let cur = current_as_style(p, style, map);
    let mut t = blend::blend(&cur, style, s.clamp(0.0, 1.0), &BTreeMap::new());
    // parts the song has no channel for come from the Style alone
    t.parts.retain(|x| map.iter().any(|m| m.part == x.key && (m.chan.is_some() || m.insert.is_some())));
    t.name = style.name.clone();
    t.draft = false;
    t.groove = style.groove.clone();
    t.mix = style.mix.clone();
    t.theory = style.theory.clone();
    t.song = style.song.clone();
    t.macros = style.macros.iter().filter(|m| m.targets.iter().all(|x| t.part(&x.part).is_some())).cloned().collect();
    t
}

/// [`restyle`]'s copy of the song (and its report).
pub fn restyle_project(
    p: &Project,
    style: &Style,
    map: &[Mapping],
    o: &ApplyOptions,
    sounds: &[Option<Id>],
) -> Result<(Project, Report), String> {
    let mut k = Work { w: p.clone(), sounds, report: Report::default(), landed: BTreeMap::new() };
    if o.song {
        put_song(&mut k.w, style, false);
    }
    let mut next_insert = 0usize;
    for part in &style.parts {
        let m = map.iter().find(|m| m.part == part.key);
        match (part.role.plays(), m.and_then(|m| m.chan), m.and_then(|m| m.insert)) {
            (true, Some(ch), _) => {
                if k.w.channel(ch).is_none() {
                    return Err(format!("no channel {ch} for part {}", part.key));
                }
                k.put_part(style, part, ch);
            }
            (false, _, Some(ins)) => {
                if k.w.insert(ins).is_none() {
                    return Err(format!("no insert {ins} for part {}", part.key));
                }
                k.put_insert_part(part, ins);
            }
            (true, None, _) if o.add_missing => {
                let ch = add_channel(&mut k, part, &mut next_insert);
                k.put_part(style, part, ch);
            }
            (false, _, None) if o.add_missing && part.role == Role::Bus => {
                let ins = k.new_insert(&part.name, part.role.color());
                k.put_insert_part(part, ins);
            }
            _ => k.report.unmapped.push(part.key.clone()),
        }
    }
    if let Some(g) = &style.groove {
        k.put_groove(g);
    }
    if let Some(m) = &style.mix {
        k.put_mix(m);
    }
    let link = k.link(style);
    if link.is_some() || o.strength >= 1.0 {
        k.w.stin.style = link;
    }
    Ok((k.w, k.report))
}

/// A new channel for `part`, playing into a fresh insert of its own (one of the empty starting
/// inserts when there is one).
fn add_channel(k: &mut Work, part: &Part, next_insert: &mut usize) -> Id {
    let id = k.w.alloc_id();
    let name = if part.name.trim().is_empty() { part.role.label().to_string() } else { part.name.clone() };
    let played: Vec<Id> = k.w.channels.iter().filter_map(|c| c.insert).collect();
    let free =
        k.w.inserts.iter().skip(1 + *next_insert).find(|m| m.fx.is_empty() && !played.contains(&m.id) && m.sends.is_empty()).map(|m| m.id);
    let ins = match free {
        Some(i) => {
            *next_insert = k.w.inserts.iter().position(|m| m.id == i).unwrap_or(0);
            if let Some(m) = k.insert_mut(i) {
                m.name = name.clone();
            }
            i
        }
        None => k.new_insert(&name, part.role.color()),
    };
    let src = part.instrument.as_ref().map_or(ChannelSrc::Synth { synth: Default::default() }, |i| i.src.clone());
    let mut c = Channel::new(id, &name, part.role.color(), src);
    c.insert = Some(ins);
    // a sampler part whose sound is missing still needs a source: the channel starts on a synth
    if sound_ref(&c.src).is_some() {
        c.src = ChannelSrc::Synth { synth: Default::default() };
    }
    k.w.channels.push(c);
    id
}

/// Pulse's own sequencer switch.
fn seq_id() -> &'static str {
    use crate::dsp::suite::pulse::params::{g, GLOBAL};
    pstudio::table()[GLOBAL + g::SEQ].id
}

/// A drum part going onto a channel leaves the channel's sequencer switch as it was, off where it
/// had no Pulse: the kit plays the channel's notes and brings no beat the patterns do not show.
fn keep_sequencer(old: &ChannelSrc, new: &mut ChannelSrc) {
    let pulse = |s: &ChannelSrc| match s {
        ChannelSrc::Synth { synth } => synth.pulse.as_ref().map(|v| v.params.get(seq_id()).copied()),
        _ => None,
    };
    let was = pulse(old).unwrap_or(Some(0.0));
    if let ChannelSrc::Synth { synth } = new {
        if let Some(v) = synth.pulse.as_mut() {
            match was {
                Some(x) => v.params.insert(seq_id().to_owned(), x),
                None => v.params.remove(seq_id()),
            };
        }
    }
}

/// A plain pattern clip at the start of the song.
fn pattern_clip(id: Id, track: u32, len: f64, pat: Id) -> Clip {
    let start = 0.0;
    Clip {
        id,
        track,
        start,
        len,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: pat,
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
    }
}

/// Writes the beat of every drum kit that would play its own as notes: a pattern of the kit's
/// groove on the kit's track, for as long as the song is laid out. The beat is then on the grid
/// like any other, and the kit's sequencer goes off.
fn beats_as_patterns(p: &mut Project) -> Result<(), String> {
    let bar = p.sig_map().bar_beats_at(0.0);
    let end = p.markers.iter().map(|m| m.at + 8.0 * bar).fold(8.0 * bar, f64::max);
    let kits: Vec<(usize, Id)> = p
        .channels
        .iter()
        .enumerate()
        .filter(|(_, c)| pstudio::full(c).is_some_and(|v| v.params.get(seq_id()).copied().unwrap_or(1.0) >= 0.5))
        .map(|(i, c)| (i, c.id))
        .collect();
    for (track, chan_id) in kits {
        let pattern_id = p.alloc_id();
        if crate::ops::apply(p, &Op::PulseGroove { chan_id, pattern_id, var: 0, bars: 2 }).is_err() {
            continue; // a kit without a groove of its own has no beat to write
        }
        let clip = pattern_clip(p.alloc_id(), track as u32, end, pattern_id);
        crate::ops::apply(p, &Op::PutClips { clips: vec![clip] }).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The song settings: tempo (kept within the Style's range unless `exact`), key and scale.
fn put_song(w: &mut Project, style: &Style, exact: bool) {
    if let Some(s) = &style.song {
        let bpm = if exact { s.bpm } else { w.bpm.clamp(s.bpm_lo.min(s.bpm_hi), s.bpm_hi.max(s.bpm_lo)) };
        if bpm.is_finite() && bpm > 0.0 {
            w.bpm = bpm;
            w.tempo_points.clear();
        }
    }
    if let Some(t) = &style.theory {
        if t.key.is_some() {
            w.key = t.key;
            w.scale = t.scale;
        }
    }
}

/// The song New song in Style starts from: the empty project without its starter kit (its
/// channels and their samples), the inserts plainly named.
pub fn blank_song() -> Project {
    let mut base = Project::empty();
    let kit: Vec<Id> = base.channels.iter().map(|c| c.id).collect();
    let kit_sources: Vec<Id> = base.channels.iter().filter_map(Channel::sample_source).collect();
    base.channels.clear();
    base.sources.retain(|s| !kit_sources.contains(&s.id));
    base.patterns.iter_mut().for_each(|p| p.notes.retain(|n| !kit.contains(&n.ch)));
    for m in base.inserts.iter_mut().skip(1) {
        m.name = format!("Insert {}", m.id);
    }
    base.loop_range = None;
    base
}

/// New song in Style: a fresh song (the empty project without its starter kit) with a channel
/// for every part (each on an insert of its own), the buses and the master chain, the tempo, key,
/// groove, Keystones, the Compass Blueprint laid out as markers, the mix targets on the master's
/// Lens and an 8-bar loop to start on.
pub fn new_song(style: &Style, finder: &dyn SoundFinder) -> Result<(Project, Report), String> {
    let mut base = blank_song();
    // bundled sounds become sources of the new song; others must already be on this computer
    let at = locate_sounds(&base, style, finder);
    let mut lib: HashMap<String, Id> = HashMap::new();
    for f in library_files(&at) {
        if let Some(id) = crate::factory::source(&mut base, &f) {
            lib.insert(f, id);
        }
    }
    let ids = sound_ids(&at, &lib);
    let sounds = ids.as_slice();
    let mut k = Work { w: base.clone(), sounds, report: Report::default(), landed: BTreeMap::new() };
    put_song(&mut k.w, style, true);
    let mut next_insert = 0usize;
    let mut names: Vec<String> = Vec::new();
    let (mut kick, mut drums, mut bass) = (None, None, None);
    for part in &style.parts {
        match part.role {
            Role::Master => k.put_insert_part(part, 0),
            Role::Bus => {
                let ins = k.new_insert(&part.name, part.role.color());
                k.put_insert_part(part, ins);
            }
            _ => {
                let ch = add_channel(&mut k, part, &mut next_insert);
                names.push(k.w.channel(ch).map(|c| c.name.clone()).unwrap_or_default());
                k.put_part(style, part, ch);
                let ins = k.w.channel(ch).and_then(|c| c.insert);
                match part.role {
                    Role::Kick => kick = kick.or(ins),
                    Role::Drums => drums = drums.or(ins),
                    Role::Bass => bass = bass.or(ins),
                    _ => {}
                }
            }
        }
    }
    for (t, n) in k.w.tracks.iter_mut().zip(&names) {
        t.name = n.clone();
    }
    if let Some(g) = &style.groove {
        k.put_groove(g);
    }
    if let Some(m) = &style.mix {
        k.put_mix(m);
    }
    // the kick part, or the drum kit that plays it (the fix listens to the kick's band only)
    duck_bass_under_kick(&mut k.w, kick.or(drums), bass);
    k.w.stin.style = k.link(style);
    let bar = k.w.sig_map().bar_beats_at(0.0);
    k.w.loop_range = Some(LoopRange { a: 0.0, b: 8.0 * bar });
    let mut out = base.clone();
    crate::ops::apply_all(&mut out, &diff_ops(&base, &k.w)).map_err(|e| e.to_string())?;
    if let Some(t) = style.song.as_ref().and_then(|s| s.blueprint.as_deref()).and_then(crate::dsp::suite::compass::blueprint::template) {
        let laid = t.layout(0);
        let ops = crate::dsp::suite::compass::marker_ops(&out, &laid, true);
        crate::ops::apply_all(&mut out, &ops).map_err(|e| e.to_string())?;
    }
    beats_as_patterns(&mut out)?;
    Ok((out, k.report))
}

/// The bass of a new song gives way to its kick: the mix assistant's own fix (`masking::fix_fx`,
/// an EQ whose dynamic band dips the bass's low end each time the kick hits, keyed from it), put
/// before anyone has listened, on the band a kick and a bass share. Nothing when they play
/// through one insert or the bass already ducks for the kick.
fn duck_bass_under_kick(p: &mut Project, kick: Option<Id>, bass: Option<Id>) {
    let (Some(kick), Some(bass)) = (kick, bass) else { return };
    if kick == bass || kick == 0 || bass == 0 {
        return;
    }
    let Some(m) = p.insert(bass) else { return };
    if crate::masking::keyed_from(m, kick) || p.insert(kick).is_some_and(|k| crate::masking::keyed_from(k, bass)) {
        return;
    }
    let c = crate::masking::Collision { masker: bass, protect: kick, lo: 40.0, hi: 100.0, center: 60.0, overlap: 0.6, key_db: -12.0 };
    let id = p.next_id;
    p.next_id += 1;
    let fx = crate::masking::fix_fx(id, &c);
    if let Some(m) = p.inserts.iter_mut().find(|m| m.id == bass) {
        m.fx.push(fx);
    }
}

// ------------------------------------------------------------------ Style macros live

/// Style macro `index` of the song's Style to knob value `value` (0..1): every target it maps
/// moves to its point on its range. The ops are one batch (send them transient while the knob
/// moves, then once more to record the step).
pub fn macro_ops(p: &Project, index: usize, value: f32) -> Result<Vec<Op>, String> {
    let link = p.stin.style.as_ref().ok_or("the song has no Style")?;
    let m = link.macros.get(index).ok_or(format!("the Style has no macro {index}"))?;
    if !value.is_finite() {
        return Err("the macro value must be a number".into());
    }
    let value = value.clamp(0.0, 1.0);
    let mut w = p.clone();
    for t in &m.targets {
        let (min, max) = t.range();
        let v = macro_point(min, max, value);
        set_target(&mut w, t, v);
    }
    if let Some(l) = w.stin.style.as_mut() {
        l.macros[index].value = value;
    }
    Ok(diff_ops(p, &w))
}

/// Writes one macro target's value into the song copy (nothing when its channel, effect or
/// insert is gone).
fn set_target(w: &mut Project, t: &LinkedTarget, v: f64) {
    fn chan(w: &mut Project, id: Id) -> Option<&mut Channel> {
        w.channels.iter_mut().find(|c| c.id == id)
    }
    fn ins(w: &mut Project, id: Id) -> Option<&mut Insert> {
        w.inserts.iter_mut().find(|m| m.id == id)
    }
    match t {
        LinkedTarget::Inst { chan: id, row, .. } => {
            if let Some(c) = chan(w, *id) {
                let table = inst_table(&c.src);
                if let Some(map) = inst_params_mut(&mut c.src) {
                    put_row(map, table, row, v);
                }
            }
        }
        LinkedTarget::Keystone { chan: id, row, .. } => {
            if let Some(k) = w.stin.keystone.get_mut(id) {
                put_row(&mut k.params, Some(kstudio::table()), row, v);
            }
        }
        LinkedTarget::Fx { fx, row, .. } => {
            if let Some(f) = w.fx_mut(*fx) {
                let table = fx_table(f.kind);
                put_row(&mut f.params, Some(table), row, v);
            }
        }
        LinkedTarget::FxMix { fx, .. } => {
            if let Some(f) = w.fx_mut(*fx) {
                f.mix = v.clamp(0.0, 1.0) as f32;
            }
        }
        LinkedTarget::ChanVol { chan: id, .. } => {
            if let Some(c) = chan(w, *id) {
                c.vol = v.clamp(0.0, 1.0) as f32;
            }
        }
        LinkedTarget::ChanPan { chan: id, .. } => {
            if let Some(c) = chan(w, *id) {
                c.pan = v.clamp(-1.0, 1.0) as f32;
            }
        }
        LinkedTarget::ChanSwing { chan: id, .. } => {
            if let Some(c) = chan(w, *id) {
                c.func.swing = v.clamp(0.0, 1.0) as f32;
            }
        }
        LinkedTarget::InsertVol { insert, .. } => {
            if let Some(m) = ins(w, *insert) {
                m.vol = v.clamp(0.0, 1.0) as f32;
            }
        }
        LinkedTarget::InsertPan { insert, .. } => {
            if let Some(m) = ins(w, *insert) {
                m.pan = v.clamp(-1.0, 1.0) as f32;
            }
        }
        LinkedTarget::InsertWidth { insert, .. } => {
            if let Some(m) = ins(w, *insert) {
                m.width = v.clamp(0.0, 2.0) as f32;
            }
        }
    }
}
