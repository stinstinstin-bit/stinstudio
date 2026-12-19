//! Save Style from a song: which roles its channels and inserts play (guessed, shown and
//! editable), and the Style those roles and the chosen layers make. Saving changes nothing in the
//! song.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use super::{
    factory, file_hash, guess_licence, map_sound, sound_ref, Feel, Groove, InsertSound, Instrument, Licence, LinkedTarget, MacroTarget,
    MixTargets, Part, PartMacro, PartTarget, Role, SongSettings, Sound, SoundFinder, Spot, Style, StyleMacro, Theory,
};
use crate::dsp::suite::{pstudio, vstudio};
use crate::model::{Channel, ChannelSrc, FxKind, Id, Insert, Project};

/// One row of the Save and Restyle dialogs: a channel (or a bus or the master insert), the role
/// it plays and whether it is in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleRow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chan: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insert: Option<Id>,
    pub role: Role,
    #[serde(default)]
    pub name: String,
    #[serde(default = "yes")]
    pub include: bool,
}

fn yes() -> bool {
    true
}

/// Which layers a saved Style holds (everything by default).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Layers {
    pub parts: bool,
    pub groove: bool,
    pub theory: bool,
    pub song: bool,
    pub mix: bool,
    pub macros: bool,
}

impl Default for Layers {
    fn default() -> Self {
        Layers { parts: true, groove: true, theory: true, song: true, mix: true, macros: true }
    }
}

/// What Save Style takes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SaveOptions {
    pub name: String,
    /// The rows to save (from [`guess_roles`], edited); `None`: every guessed row.
    pub roles: Option<Vec<RoleRow>>,
    pub layers: Layers,
    /// Sources the user marked as their own recordings (they may travel inside an export).
    pub own: Vec<Id>,
    pub notes: String,
    pub tags: Vec<String>,
}

/// The role a channel most likely plays: its Keystone part, then its name, then its instrument.
pub fn guess_role(p: &Project, c: &Channel) -> Role {
    if let Some(k) = p.stin.keystone.get(&c.id) {
        return match k.part {
            0 => Role::Bass,
            1 => Role::Chords,
            _ => Role::Lead,
        };
    }
    let n = c.name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if has(&["kick", "bd "]) || n == "bd" {
        return Role::Kick;
    }
    if has(&["bass", "sub", "808", "reese", "wob"]) {
        return Role::Bass;
    }
    if has(&["vox", "vocal", "voice", "acap", "chop", "adlib"]) {
        return Role::Vocal;
    }
    if has(&["chord", "pad", "keys", "piano", "organ", "stab", "rhodes", "string"]) {
        return Role::Chords;
    }
    if has(&["lead", "pluck", "arp", "hook", "melody", "bell"]) {
        return Role::Lead;
    }
    if has(&["fx", "riser", "sweep", "impact", "noise", "uplift", "downlift", "crash"]) {
        return Role::Fx;
    }
    if has(&["clap", "snare", "hat", "perc", "shaker", "ride", "tom", "rim", "drum", "loop", "top", "kit", "beat"]) {
        return Role::Drums;
    }
    match &c.src {
        ChannelSrc::Sample { .. } => Role::Drums,
        ChannelSrc::Synth { synth } if synth.pulse.is_some() => Role::Drums,
        ChannelSrc::Keys { .. } | ChannelSrc::MusicBox { .. } | ChannelSrc::Hybrid { .. } => Role::Chords,
        _ => Role::Lead,
    }
}

/// Every channel with its guessed role, then the buses (inserts no channel plays into that hold
/// effects or take sends), then the master. All ticked.
pub fn guess_roles(p: &Project) -> Vec<RoleRow> {
    let mut rows: Vec<RoleRow> = p
        .channels
        .iter()
        .map(|c| RoleRow { chan: Some(c.id), insert: None, role: guess_role(p, c), name: c.name.clone(), include: true })
        .collect();
    let played: Vec<Id> = p.channels.iter().filter_map(|c| c.insert).collect();
    let sent_to: Vec<Id> = p.inserts.iter().flat_map(|m| m.sends.iter().map(|s| s.to)).collect();
    for m in p.inserts.iter().skip(1) {
        if played.contains(&m.id) {
            continue;
        }
        if !m.fx.is_empty() && sent_to.contains(&m.id) {
            rows.push(RoleRow { chan: None, insert: Some(m.id), role: Role::Bus, name: m.name.clone(), include: true });
        }
    }
    if let Some(m) = p.inserts.first() {
        rows.push(RoleRow { chan: None, insert: Some(m.id), role: Role::Master, name: "Master".into(), include: true });
    }
    rows
}

/// A part key for `role` not yet among `taken` ("bass", then "bass 2" …).
pub fn part_key(role: Role, taken: &[String]) -> String {
    let base = role.id().to_string();
    if !taken.contains(&base) {
        return base;
    }
    (2..).map(|n| format!("{base} {n}")).find(|k| !taken.contains(k)).unwrap_or(base)
}

/// The samples parts play, numbered as the Style lists them.
pub struct SoundTable<'a> {
    pub list: Vec<Sound>,
    by_source: HashMap<Id, usize>,
    own: &'a [Id],
    finder: &'a dyn SoundFinder,
}

impl<'a> SoundTable<'a> {
    pub fn new(own: &'a [Id], finder: &'a dyn SoundFinder) -> Self {
        SoundTable { list: Vec::new(), by_source: HashMap::new(), own, finder }
    }

    /// The index of project source `id` (added on first use). `None` for a source the project
    /// does not have.
    pub fn index(&mut self, p: &Project, id: Id) -> Option<usize> {
        if let Some(&i) = self.by_source.get(&id) {
            return Some(i);
        }
        let s = p.sources.iter().find(|s| s.id == id)?;
        let licence = if self.own.contains(&id) { Licence::Own } else { guess_licence(&s.path) };
        let resolved =
            if s.path.starts_with(crate::factory::SCHEME) { crate::factory::resolve(&s.path) } else { Some(s.path.clone().into()) };
        let fingerprint = resolved.and_then(|r| self.finder.fingerprint(&r));
        self.list.push(Sound {
            name: s.name.clone(),
            hash: file_hash(&s.path),
            licence,
            path: Some(s.path.clone()),
            fingerprint,
            file: None,
        });
        self.by_source.insert(id, self.list.len() - 1);
        Some(self.list.len() - 1)
    }
}

/// An insert's sound as a Style keeps it (effect ids 0, no sidechain key: a part is for any song).
pub fn insert_sound(m: &Insert) -> InsertSound {
    InsertSound {
        fx: m.fx.iter().map(|f| crate::model::Fx { id: 0, key: None, ..f.clone() }).collect(),
        vol: m.vol,
        pan: m.pan,
        width: m.width,
        eq: m.eq,
        fx_only: false,
    }
}

/// The 8 macros a part's instrument shows on its face: Vertex's eight big controls named as its
/// preset names them, Pulse's eight face rows. Others have none until racks exist.
pub fn face_macros(inst: &Instrument) -> Vec<PartMacro> {
    let ChannelSrc::Synth { synth } = &inst.src else { return Vec::new() };
    let rows: Vec<(String, &crate::catalog::ParamDef)> = if synth.pulse.is_some() {
        pstudio::table().iter().take(8).map(|d| (d.label.to_string(), d)).collect()
    } else if let Some(v) = synth.vertex.as_ref().filter(|v| vstudio::is_full(v)) {
        let names = v.preset.and_then(|i| crate::dsp::suite::vertex::presets::list().nth(i as usize)).map(|p| p.macros).unwrap_or([
            "Position",
            "Warp",
            "Cutoff",
            "Resonance",
            "Motion",
            "Spread",
            "Dirt",
            "Space",
        ]);
        vstudio::table().iter().take(8).zip(names).map(|(d, n)| (n.to_string(), d)).collect()
    } else {
        return Vec::new();
    };
    rows.into_iter()
        .map(|(name, d)| PartMacro { name, targets: vec![PartTarget { spot: Spot::Inst { row: d.id.into() }, min: d.min, max: d.max }] })
        .collect()
}

/// Channel `c` as a part (its instrument, Keystone and, when it plays into an insert of its own,
/// that insert's sound).
pub fn channel_part(p: &Project, c: &Channel, role: Role, key: String, sounds: &mut SoundTable) -> Part {
    let src = match sound_ref(&c.src) {
        Some(sid) => match sounds.index(p, sid) {
            Some(i) => map_sound(&c.src, |_| i as Id),
            None => c.src.clone(),
        },
        None => c.src.clone(),
    };
    let inst = Instrument { src, vol: c.vol, pan: c.pan, root: c.root, func: c.func };
    let insert = c.insert.filter(|&i| i != 0).and_then(|i| p.insert(i)).map(insert_sound);
    Part {
        key,
        role,
        name: c.name.clone(),
        macros: face_macros(&inst),
        keystone: p.stin.keystone.get(&c.id).cloned(),
        insert,
        instrument: Some(inst),
    }
}

/// Insert `m` (a bus or the master) as a part.
pub fn insert_part(m: &Insert, role: Role, key: String) -> Part {
    Part { key, role, name: m.name.clone(), instrument: None, keystone: None, insert: Some(insert_sound(m)), macros: Vec::new() }
}

/// The groove the parts hold: each Pulse part's Swing row, each other instrument part's swing,
/// and the template of the first Pulse kit.
pub fn groove_of(parts: &[Part]) -> Groove {
    let mut g = Groove::default();
    for part in parts {
        let Some(inst) = &part.instrument else { continue };
        match &inst.src {
            ChannelSrc::Synth { synth } if synth.pulse.is_some() => {
                let v = synth.pulse.as_ref().unwrap();
                g.pulse.insert(part.key.clone(), v.params.get("swing").copied().unwrap_or(0.0));
                if g.template.is_none() {
                    g.template = pulse_name(v);
                }
            }
            _ => {
                g.swing.insert(part.key.clone(), inst.func.swing);
            }
        }
    }
    g
}

/// The name of the Pulse kit a state came from: its genre style or its preset.
pub fn pulse_name(v: &crate::model::PulseState) -> Option<String> {
    use crate::dsp::suite::pulse::{genres, presets};
    v.style
        .and_then(|i| genres::STYLES.get(i as usize).map(|s| s.name.to_string()))
        .or_else(|| v.preset.and_then(|i| presets::PRESETS.get(i as usize).map(|p| p.name.to_string())))
}

/// The song settings of `p`: its tempo with a working range around it, its feel (a shuffle when
/// the parts swing on average more than a light touch) and the Blueprint and contrast its last
/// Style linked, if any.
pub fn song_of(p: &Project, groove: &Groove) -> SongSettings {
    let swings: Vec<f64> = groove.swing.values().map(|v| f64::from(*v) * 100.0).chain(groove.pulse.values().copied()).collect();
    let mean = if swings.is_empty() { 0.0 } else { swings.iter().sum::<f64>() / swings.len() as f64 };
    let bpm = p.bpm;
    SongSettings {
        bpm,
        bpm_lo: (bpm - 4.0).max(20.0).round(),
        bpm_hi: (bpm + 4.0).min(300.0).round(),
        feel: if mean > 15.0 { Feel::Shuffle } else { Feel::Straight },
        blueprint: None,
        contrast: 0.5,
        moves: BTreeMap::new(),
    }
}

/// The mix targets of `p`: the master's Lens rows, if it has a Lens.
pub fn mix_of(p: &Project) -> Option<MixTargets> {
    p.inserts.first()?.fx.iter().find(|f| f.kind == FxKind::Lens).map(MixTargets::of_lens)
}

/// The song's Style macros as a Style holds them: each target moved back from the song's ids to
/// the part that holds it. Targets on channels or effects no saved part holds are left out.
fn link_macros(p: &Project, rows: &[(RoleRow, String)]) -> Vec<StyleMacro> {
    let Some(link) = &p.stin.style else { return Vec::new() };
    let part_of_chan = |chan: Id| rows.iter().find(|(r, _)| r.chan == Some(chan)).map(|(_, k)| k.clone());
    let insert_of = |r: &RoleRow| r.insert.or_else(|| r.chan.and_then(|c| p.channel(c)).and_then(|c| c.insert));
    let part_of_insert = |ins: Id| rows.iter().find(|(r, _)| insert_of(r) == Some(ins)).map(|(_, k)| k.clone());
    let fx_place = |fx: Id| -> Option<(String, usize)> {
        let m = p.inserts.iter().find(|m| m.fx.iter().any(|f| f.id == fx))?;
        Some((part_of_insert(m.id)?, m.fx.iter().position(|f| f.id == fx)?))
    };
    link.macros
        .iter()
        .map(|m| StyleMacro {
            name: m.name.clone(),
            value: m.value,
            targets: m
                .targets
                .iter()
                .filter_map(|t| {
                    let (min, max) = t.range();
                    let (part, spot) = match t {
                        LinkedTarget::Inst { chan, row, .. } => (part_of_chan(*chan)?, Spot::Inst { row: row.clone() }),
                        LinkedTarget::Keystone { chan, row, .. } => (part_of_chan(*chan)?, Spot::Keystone { row: row.clone() }),
                        LinkedTarget::ChanVol { chan, .. } => (part_of_chan(*chan)?, Spot::ChanVol),
                        LinkedTarget::ChanPan { chan, .. } => (part_of_chan(*chan)?, Spot::ChanPan),
                        LinkedTarget::ChanSwing { chan, .. } => (part_of_chan(*chan)?, Spot::ChanSwing),
                        LinkedTarget::Fx { fx, row, .. } => {
                            let (k, index) = fx_place(*fx)?;
                            (k, Spot::Fx { index, row: row.clone() })
                        }
                        LinkedTarget::FxMix { fx, .. } => {
                            let (k, index) = fx_place(*fx)?;
                            (k, Spot::FxMix { index })
                        }
                        LinkedTarget::InsertVol { insert, .. } => (part_of_insert(*insert)?, Spot::InsertVol),
                        LinkedTarget::InsertPan { insert, .. } => (part_of_insert(*insert)?, Spot::InsertPan),
                        LinkedTarget::InsertWidth { insert, .. } => (part_of_insert(*insert)?, Spot::InsertWidth),
                    };
                    Some(MacroTarget { part, spot, min, max })
                })
                .collect(),
        })
        .filter(|m| !m.targets.is_empty())
        .take(super::MAX_MACROS)
        .collect()
}

/// Save Style: the chosen rows of `p` as parts, with the chosen layers. Nothing in `p` changes.
pub fn capture(p: &Project, o: &SaveOptions, finder: &dyn SoundFinder) -> Result<Style, String> {
    let name = super::check_name(&o.name)?;
    let rows: Vec<RoleRow> = o.roles.clone().unwrap_or_else(|| guess_roles(p)).into_iter().filter(|r| r.include).collect();
    let mut style = Style::new(&name);
    style.notes = o.notes.clone();
    style.tags = o.tags.clone();
    let mut sounds = SoundTable::new(&o.own, finder);
    let mut keyed: Vec<(RoleRow, String)> = Vec::new();
    if o.layers.parts {
        let mut taken: Vec<String> = Vec::new();
        for r in rows {
            let key = part_key(r.role, &taken);
            let part = match (r.chan, r.insert) {
                (Some(ch), _) => {
                    let c = p.channel(ch).ok_or(format!("no channel {ch}"))?;
                    if !r.role.plays() {
                        return Err(format!("{} is a channel: give it a role that plays (not {})", c.name, r.role.id()));
                    }
                    channel_part(p, c, r.role, key.clone(), &mut sounds)
                }
                (None, Some(ins)) => {
                    let m = p.insert(ins).ok_or(format!("no insert {ins}"))?;
                    let role = if ins == 0 { Role::Master } else { r.role };
                    insert_part(m, role, key.clone())
                }
                (None, None) => return Err("a row names neither a channel nor an insert".into()),
            };
            taken.push(key.clone());
            keyed.push((r, key));
            style.parts.push(part);
        }
        if style.parts.len() > super::MAX_PARTS {
            return Err(format!("a Style holds at most {} parts: untick some", super::MAX_PARTS));
        }
    }
    style.sounds = sounds.list;
    let groove = groove_of(&style.parts);
    if o.layers.groove && (!groove.swing.is_empty() || !groove.pulse.is_empty()) {
        style.groove = Some(groove.clone());
    }
    if o.layers.theory {
        style.theory = Some(Theory { key: p.key, scale: p.scale });
    }
    if o.layers.song {
        style.song = Some(song_of(p, &groove));
    }
    if o.layers.mix {
        style.mix = mix_of(p);
    }
    if o.layers.macros && o.layers.parts {
        let from_song = link_macros(p, &keyed);
        style.macros = if from_song.is_empty() { factory::auto_macros(&style) } else { from_song };
    }
    style.check()?;
    Ok(style)
}
