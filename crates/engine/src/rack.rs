//! StinStudio racks: channels played as one instrument (or kit), and the eight macro knobs that
//! each move several parameters. See `docs/stinstudio/specs/racks-and-macros.md`.

use crate::model::{AutoTarget, CcCurve, Channel, ChannelSrc, Fx, FxKind, Id, Note, Project};
use crate::ops::Op;
use serde::{Deserialize, Serialize};

pub const MACROS: usize = 8;
/// At most this many parameters on one macro, and chains in one instrument rack.
pub const MACRO_MAPS_MAX: usize = 16;
pub const RACK_CHAINS_MAX: usize = 16;
pub const MACRO_NAME_MAX: usize = 24;
pub const VARIATIONS_MAX: usize = 32;

/// A named snapshot of the eight macro positions, independent of their mappings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacroVariation {
    pub name: String,
    pub values: [f32; MACROS],
}

fn check_variations(vs: &[MacroVariation]) -> Result<(), String> {
    if vs.len() > VARIATIONS_MAX {
        return Err(format!("a rack holds at most {VARIATIONS_MAX} variations"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for v in vs {
        if v.name.trim().is_empty() || v.name.trim() != v.name || v.name.chars().count() > MACRO_NAME_MAX || !seen.insert(v.name.as_str()) {
            return Err("a variation needs a unique, nonblank name of up to 24 characters".into());
        }
        if v.values.iter().any(|v| !(0.0..=1.0).contains(v)) {
            return Err("variation macro positions must be 0 to 1".into());
        }
    }
    Ok(())
}

fn tidy_variations(vs: &mut Vec<MacroVariation>) {
    vs.truncate(VARIATIONS_MAX);
    let mut seen = std::collections::BTreeSet::new();
    vs.retain_mut(|v| {
        v.name = v.name.trim().chars().take(MACRO_NAME_MAX).collect();
        v.values.iter_mut().for_each(|x| *x = unit(*x, 0.0));
        !v.name.is_empty() && seen.insert(v.name.clone())
    });
}
/// The first pad of a drum rack: C2, the kick of a General MIDI kit.
pub const PAD_FIRST: u8 = 36;

/// Channels played as one: the state of a channel of kind `stinRack`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RackState {
    #[serde(default)]
    pub mode: RackMode,
    /// Each `chan` is a channel of the project that is no rack and is in no other rack.
    #[serde(default)]
    pub chains: Vec<RackChain>,
    #[serde(default, skip_serializing_if = "Macros::is_default")]
    pub macros: Macros,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variations: Vec<MacroVariation>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RackMode {
    /// Every chain whose key and velocity zone holds the note plays it.
    #[default]
    Layers,
    /// Each chain answers one key (its pad) and plays at its own root.
    Drums,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RackChain {
    pub chan: Id,
    /// Layers: the zone the chain answers (inclusive) and its transposition in semitones.
    #[serde(default)]
    pub key_lo: u8,
    #[serde(default = "key_hi")]
    pub key_hi: u8,
    #[serde(default)]
    pub vel_lo: f32,
    #[serde(default = "one")]
    pub vel_hi: f32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub transpose: i8,
    /// Drums: the key that plays this chain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad: Option<u8>,
}

fn key_hi() -> u8 {
    127
}
fn one() -> f32 {
    1.0
}
fn is_zero(v: &i8) -> bool {
    *v == 0
}

impl RackChain {
    pub fn new(chan: Id) -> Self {
        Self { chan, key_lo: 0, key_hi: 127, vel_lo: 0.0, vel_hi: 1.0, transpose: 0, pad: None }
    }

    /// The key this chain plays for a note, or `None` when the note is not its own. `root` is
    /// the chain channel's.
    pub fn plays(&self, mode: RackMode, key: u8, vel: f32, root: u8) -> Option<u8> {
        match mode {
            RackMode::Drums => (self.pad == Some(key)).then_some(root),
            RackMode::Layers => {
                let hit = (self.key_lo..=self.key_hi).contains(&key) && vel >= self.vel_lo && vel <= self.vel_hi;
                let k = i16::from(key) + i16::from(self.transpose);
                (hit && (0..=127).contains(&k)).then_some(k as u8)
            }
        }
    }
}

/// A rack's macro knobs: always eight.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Vec<Macro>")]
pub struct Macros(pub [Macro; MACROS]);

impl From<Vec<Macro>> for Macros {
    fn from(v: Vec<Macro>) -> Self {
        let mut out = Self::default();
        for (slot, m) in out.0.iter_mut().zip(v) {
            *slot = m;
        }
        out
    }
}

impl Macros {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Macro {
    /// Empty reads "Macro n".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// 0..1, the knob.
    #[serde(default)]
    pub value: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub maps: Vec<MacroMap>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacroMap {
    pub target: AutoTarget,
    /// The target's normalized value with the macro at 0 and at 1 (min > max inverts).
    #[serde(default)]
    pub min: f32,
    #[serde(default = "one")]
    pub max: f32,
    #[serde(default)]
    pub curve: CcCurve,
}

impl MacroMap {
    /// The target's normalized value with the macro at `v`.
    pub fn at(&self, v: f32) -> f32 {
        map_at(self.min, self.max, self.curve, v)
    }
}

pub fn map_at(min: f32, max: f32, curve: CcCurve, v: f32) -> f32 {
    (min + (max - min) * curve.apply(v.clamp(0.0, 1.0))).clamp(0.0, 1.0)
}

pub fn state(c: &Channel) -> Option<&RackState> {
    match &c.src {
        ChannelSrc::Rack { rack } => Some(rack),
        _ => None,
    }
}

/// At most this many parallel chains in an effect rack.
pub const FX_CHAINS_MAX: usize = 8;

/// An effect rack: the state of an effect of kind `stinRack`. Each chain hears the rack's input
/// and their outputs are summed; a rack without chains passes the sound.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FxRack {
    #[serde(default)]
    pub chains: Vec<FxChain>,
    #[serde(default, skip_serializing_if = "Macros::is_default")]
    pub macros: Macros,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variations: Vec<MacroVariation>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FxChain {
    pub id: Id,
    /// Empty reads "Chain n".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Fader position, like an insert's.
    #[serde(default = "unity")]
    pub vol: f32,
    /// -1..1
    #[serde(default)]
    pub pan: f32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub muted: bool,
    /// Its effects in order; none is a rack.
    #[serde(default)]
    pub fx: Vec<Fx>,
}

fn unity() -> f32 {
    crate::model::VOL_UNITY
}

/// What a chain's fader, pan and mute are called as parameters of the rack:
/// `chain:<chain id>:v`, `:p`. The index is the one in the rack's `ParamBlock`.
pub fn chain_param(r: &FxRack, param: &str) -> Option<(usize, f32, f32)> {
    let (id, field) = param.strip_prefix("chain:")?.split_once(':')?;
    let id: Id = id.parse().ok()?;
    let k = r.chains.iter().take(FX_CHAINS_MAX).position(|c| c.id == id)?;
    match field {
        "v" => Some((k * 3, 0.0, 1.0)),
        "p" => Some((k * 3 + 1, -1.0, 1.0)),
        _ => None,
    }
}

/// Sets what [`chain_param`] numbered; false when it had that value.
pub fn set_chain_param(r: &mut FxRack, idx: usize, x: f32) -> bool {
    let Some(c) = r.chains.get_mut(idx / 3) else { return false };
    let at = if idx % 3 == 0 { &mut c.vol } else { &mut c.pan };
    std::mem::replace(at, x) != x
}

/// The chains' faders, pans and mutes as the audio thread takes them.
pub fn fill_block(r: &FxRack, pb: &mut crate::processor::ParamBlock) {
    for (k, c) in r.chains.iter().take(FX_CHAINS_MAX).enumerate() {
        pb.values[k * 3..k * 3 + 3].copy_from_slice(&[c.vol, c.pan, f32::from(u8::from(c.muted))]);
    }
}

/// The delay a rack adds, its slowest chain's; `of`: one effect's. 0 when bypassed.
pub fn latency(f: &Fx, of: impl Fn(&Fx) -> usize) -> usize {
    match &f.rack {
        Some(r) if !f.bypass => r.chains.iter().map(|c| c.fx.iter().map(&of).sum()).max().unwrap_or(0),
        _ => 0,
    }
}

/// Finds effect `id` in the insert chains `lists`, looking inside racks.
pub(crate) fn fx_in<'a>(lists: impl Iterator<Item = &'a mut Vec<Fx>>, id: Id) -> Option<&'a mut Fx> {
    list_in(lists, id).and_then(|v| v.iter_mut().find(|f| f.id == id))
}

/// The list that holds effect `id`: an insert's chain, or a chain of a rack in one.
pub(crate) fn list_in<'a>(lists: impl Iterator<Item = &'a mut Vec<Fx>>, id: Id) -> Option<&'a mut Vec<Fx>> {
    for v in lists {
        if v.iter().any(|f| f.id == id) {
            return Some(v);
        }
        for r in v.iter_mut().filter_map(|f| f.rack.as_mut()) {
            if let Some(c) = r.chains.iter_mut().find(|c| c.fx.iter().any(|f| f.id == id)) {
                return Some(&mut c.fx);
            }
        }
    }
    None
}

/// The rack effect that holds effect `id`.
pub fn parent_of(p: &Project, id: Id) -> Option<Id> {
    p.inserts.iter().flat_map(|m| &m.fx).find(|f| f.inner().any(|x| x.id == id)).map(|f| f.id)
}

/// Whether the mixer graph built for `a` still fits `b`: the same chains and effects with the
/// same delays (`latency` of one effect), so only values moved.
pub fn same_graph(a: &Fx, b: &Fx, latency: impl Fn(&Fx) -> usize) -> bool {
    let shape = |f: &Fx| -> Vec<_> {
        let one = |x: &Fx| (x.id, x.kind, x.bypass, x.key, latency(x));
        f.rack.iter().flat_map(|r| &r.chains).map(|c| (c.id, c.fx.iter().map(one).collect::<Vec<_>>())).collect()
    };
    shape(a) == shape(b)
}

/// Whether two racks' macros drive the same parameters.
pub fn same_maps(a: &Fx, b: &Fx) -> bool {
    match (&a.rack, &b.rack) {
        (None, None) => true,
        (Some(x), Some(y)) => x.macros.0.iter().zip(&y.macros.0).all(|(m, n)| m.maps == n.maps),
        _ => false,
    }
}

/// Why effect `fx` cannot be stored as a rack (or as an effect in one), if it cannot.
pub fn check_fx(p: &Project, fx: &Fx) -> Result<(), String> {
    if (fx.kind == FxKind::Rack) != fx.rack.is_some() {
        return Err("only a rack has `rack`, and it needs one".into());
    }
    let Some(r) = &fx.rack else { return Ok(()) };
    if parent_of(p, fx.id).is_some() {
        return Err("a rack cannot hold a rack".into());
    }
    if r.chains.len() > FX_CHAINS_MAX {
        return Err(format!("an effect rack holds at most {FX_CHAINS_MAX} chains"));
    }
    let mut seen = std::collections::BTreeSet::from([fx.id]);
    for (i, c) in r.chains.iter().enumerate() {
        let n = i + 1;
        if !seen.insert(c.id) {
            return Err(format!("chain {n}: its id is taken"));
        }
        if c.name.chars().count() > MACRO_NAME_MAX {
            return Err(format!("chain {n}: a name has at most {MACRO_NAME_MAX} characters"));
        }
        if !(0.0..=1.0).contains(&c.vol) || !(-1.0..=1.0).contains(&c.pan) {
            return Err(format!("chain {n}: its volume is 0 to 1 and its pan -1 to 1"));
        }
        for x in &c.fx {
            if x.kind == FxKind::Rack {
                return Err("a rack cannot hold a rack".into());
            }
            if !seen.insert(x.id) {
                return Err(format!("effect {} is in the rack twice", x.id));
            }
            if let Some((_, old)) = p.find_fx(x.id) {
                if parent_of(p, x.id) != Some(fx.id) {
                    return Err(format!("effect {} is already on an insert: remove it there first", x.id));
                }
                let plugin = |f: &Fx| f.plugin.as_ref().map(|q| (q.format.clone(), q.path.clone(), q.cid.clone()));
                if old.kind != x.kind || plugin(old) != plugin(x) {
                    return Err(format!("effect {} cannot change type; remove and add it", x.id));
                }
            }
        }
    }
    check_variations(&r.variations)?;
    check_macros(p, fx.id, &r.macros, Some(fx))
}

/// `fx` as it is kept outside a project: its own id 0, and nothing that points out of it.
pub fn portable(fx: &Fx) -> Fx {
    let mut f = fx.clone();
    let mut n = 0;
    renumber(&mut f, &mut || {
        n += 1;
        n - 1
    });
    f
}

/// The effect a parameter belongs to.
fn fx_of(t: &mut AutoTarget) -> Option<&mut Id> {
    match t {
        AutoTarget::Fx { fx_id, .. } | AutoTarget::Mix { fx_id } | AutoTarget::Plugin { fx_id, .. } => Some(fx_id),
        _ => None,
    }
}

/// Gives an effect (and what is in it) the ids `alloc` hands out, macros and chain parameters
/// following; a macro map or sidechain that points out of the effect is dropped. For effects
/// that leave their project: chain presets, Styles, copies.
pub fn renumber(fx: &mut Fx, alloc: &mut impl FnMut() -> Id) {
    let mut ids = std::collections::BTreeMap::new();
    let old = std::mem::replace(&mut fx.id, alloc());
    ids.insert(old, fx.id);
    fx.key = None;
    let Some(r) = &mut fx.rack else { return };
    let mut chains = std::collections::BTreeMap::new();
    for c in &mut r.chains {
        let was = std::mem::replace(&mut c.id, alloc());
        chains.insert(was, c.id);
        for x in &mut c.fx {
            let was = std::mem::replace(&mut x.id, alloc());
            ids.insert(was, x.id);
            x.key = None;
        }
    }
    for m in &mut r.macros.0 {
        m.maps.retain_mut(|x| {
            if let AutoTarget::Fx { fx_id, param } = &mut x.target {
                if let (true, Some((id, field))) = (*fx_id == old, param.strip_prefix("chain:").and_then(|s| s.split_once(':'))) {
                    let Some(new) = id.parse().ok().and_then(|id: Id| chains.get(&id)) else { return false };
                    *param = format!("chain:{new}:{field}");
                }
            }
            match fx_of(&mut x.target).map(|id| (ids.get(id).copied(), id)) {
                Some((Some(new), id)) => {
                    *id = new;
                    true
                }
                _ => false,
            }
        });
    }
}

/// A new rack playing `chans` in that order, and the ops that store it: the rack in front of the
/// first of them, the channels right under it. No `chans`: an empty rack at the end. A drum rack's
/// pads go up from [`PAD_FIRST`]. `ops::apply` refuses a channel that cannot be in a rack.
pub fn make_ops(p: &Project, chans: &[Id], mode: RackMode, name: &str, color: &str) -> Result<(Id, Vec<Op>), String> {
    if chans.len() > RACK_CHAINS_MAX {
        return Err(format!("a rack holds at most {RACK_CHAINS_MAX} chains"));
    }
    let list =
        chans.iter().map(|&id| p.channel(id).ok_or(format!("channel {id} does not exist"))).collect::<Result<Vec<&Channel>, String>>()?;
    let pad = |i: usize| (mode == RackMode::Drums).then_some(PAD_FIRST + i as u8);
    let chains = list.iter().enumerate().map(|(i, c)| RackChain { pad: pad(i), ..RackChain::new(c.id) }).collect();
    let rack = RackState { mode, chains, ..Default::default() };
    let color = list.first().map_or(color, |c| &c.color);
    let id = p.next_id;
    let at = p.channels.iter().position(|c| chans.contains(&c.id));
    let mut ops = vec![Op::PutChannel { channel: Channel::new(id, name, color, ChannelSrc::Rack { rack }), index: at }];
    ops.extend(list.iter().zip(at.unwrap_or(0) + 1..).map(|(c, i)| Op::PutChannel { channel: (*c).clone(), index: Some(i) }));
    Ok((id, ops))
}

/// The ops that turn rack `id` back into ordinary channels: its notes become its chains' own, its
/// level, pan, mute, solo and insert theirs, so it sounds the same. Its macros go.
pub fn explode_ops(p: &Project, id: Id) -> Result<Vec<Op>, String> {
    let c = p.channel(id).ok_or(format!("channel {id} does not exist"))?;
    let r = state(c).ok_or(format!("\"{}\" is not a rack", c.name))?;
    let mut ops = vec![];
    for pt in p.patterns.iter().filter(|pt| pt.notes.iter().any(|n| n.ch == id)) {
        let mut pattern = pt.clone();
        pattern.notes = vec![];
        for n in &pt.notes {
            if n.ch != id {
                pattern.notes.push(n.clone());
                continue;
            }
            for x in &r.chains {
                let root = p.channel(x.chan).map_or(60, |ch| ch.root);
                if let Some(k) = x.plays(r.mode, n.p.unwrap_or(c.root), n.v, root) {
                    pattern.notes.push(Note { ch: x.chan, p: Some(k), ..n.clone() });
                }
            }
        }
        ops.push(Op::PutPattern { pattern });
    }
    ops.push(Op::RemoveChannel { id });
    for ch in r.chains.iter().filter_map(|x| p.channel(x.chan)) {
        let mut ch = ch.clone();
        ch.vol = (ch.vol * (c.vol / unity())).clamp(0.0, 1.0);
        ch.pan = (ch.pan + c.pan).clamp(-1.0, 1.0);
        ch.mute |= c.mute;
        ch.solo |= c.solo;
        ch.insert = ch.insert.or(c.insert);
        ops.push(Op::PutChannel { channel: ch, index: None });
    }
    Ok(ops)
}

/// The rack channel that plays `chan`.
pub fn owner_of(p: &Project, chan: Id) -> Option<Id> {
    p.channels.iter().find(|c| state(c).is_some_and(|r| r.chains.iter().any(|x| x.chan == chan))).map(|c| c.id)
}

/// The macros of rack `owner`.
pub fn macros(p: &Project, owner: Id) -> Option<&Macros> {
    match p.channel(owner).and_then(state) {
        Some(r) => Some(&r.macros),
        None => p.find_fx(owner)?.1.rack.as_ref().map(|r| &r.macros),
    }
}

pub fn macros_mut(p: &mut Project, owner: Id) -> Option<&mut Macros> {
    match p.channels.iter().position(|c| c.id == owner) {
        Some(i) => match &mut p.channels[i].src {
            ChannelSrc::Rack { rack } => Some(&mut rack.macros),
            _ => None,
        },
        None => p.fx_mut(owner)?.rack.as_mut().map(|r| &mut r.macros),
    }
}

/// Every rack's macros (channels, then effects) in the order the audio thread indexes them (`TargetRt::Macro`).
pub fn all_macros(p: &Project) -> impl Iterator<Item = (Id, usize, &Macro)> {
    p.channels
        .iter()
        .filter_map(|c| Some((c.id, &state(c)?.macros)))
        .chain(p.inserts.iter().flat_map(|m| &m.fx).filter_map(|f| Some((f.id, &f.rack.as_ref()?.macros))))
        .flat_map(|(id, ms)| ms.0.iter().enumerate().map(move |(i, m)| (id, i, m)))
}

/// The macro that drives `target`: its rack and number.
pub fn driver(p: &Project, target: &AutoTarget) -> Option<(Id, usize)> {
    all_macros(p).find(|(_, _, m)| m.maps.iter().any(|x| x.target == *target)).map(|(id, i, _)| (id, i))
}

/// Why a rack channel's state cannot be stored as `id`, if it cannot.
pub fn check(p: &Project, id: Id, r: &RackState) -> Result<(), String> {
    if r.chains.len() > RACK_CHAINS_MAX {
        return Err(format!("a rack holds at most {RACK_CHAINS_MAX} chains"));
    }
    let mut pads = std::collections::BTreeSet::new();
    for (i, c) in r.chains.iter().enumerate() {
        let Some(ch) = p.channel(c.chan) else { return Err(format!("chain {}: channel {} does not exist", i + 1, c.chan)) };
        if c.chan == id || state(ch).is_some() {
            return Err("a rack cannot hold a rack".into());
        }
        if r.chains[..i].iter().any(|x| x.chan == c.chan) {
            return Err(format!("\"{}\" is in this rack twice", ch.name));
        }
        if owner_of(p, c.chan).is_some_and(|o| o != id) {
            return Err(format!("\"{}\" is already in another rack", ch.name));
        }
        let vel = |v: f32| (0.0..=1.0).contains(&v);
        if c.key_lo > c.key_hi || c.key_hi > 127 || !vel(c.vel_lo) || !vel(c.vel_hi) || c.vel_lo > c.vel_hi {
            return Err(format!("chain {}: its key or velocity zone is empty", i + 1));
        }
        if r.mode == RackMode::Drums {
            if let Some(k) = c.pad {
                if k > 127 || !pads.insert(k) {
                    return Err(format!("two chains cannot share pad {k}"));
                }
            }
        }
    }
    check_variations(&r.variations)?;
    check_macros(p, id, &r.macros, None)
}

/// `rack`: the effect rack being stored, whose own effects may not be in `p` yet.
fn check_macros(p: &Project, id: Id, ms: &Macros, rack: Option<&Fx>) -> Result<(), String> {
    let mut seen: Vec<&AutoTarget> = vec![];
    for (i, m) in ms.0.iter().enumerate() {
        let n = i + 1;
        if m.name.chars().count() > MACRO_NAME_MAX {
            return Err(format!("macro {n}: a name has at most {MACRO_NAME_MAX} characters"));
        }
        if !(0.0..=1.0).contains(&m.value) {
            return Err(format!("macro {n}: its value is 0 to 1"));
        }
        if m.maps.len() > MACRO_MAPS_MAX {
            return Err(format!("macro {n} controls at most {MACRO_MAPS_MAX} parameters"));
        }
        for x in &m.maps {
            if !(0.0..=1.0).contains(&x.min) || !(0.0..=1.0).contains(&x.max) {
                return Err(format!("macro {n}: a range is 0 to 1"));
            }
            if !mappable(&x.target) {
                return Err(format!("macro {n}: this parameter cannot be put on a macro"));
            }
            if let AutoTarget::Fx { fx_id, param } = &x.target {
                let inside = rack.and_then(|r| std::iter::once(r).chain(r.inner()).find(|f| f.id == *fx_id));
                let f = inside.or_else(|| p.find_fx(*fx_id).map(|(_, f)| f));
                if f.is_some_and(|f| crate::catalog::sets_latency(f.kind, param)) {
                    return Err(format!("macro {n}: this setting changes the effect's delay, so no macro can move it"));
                }
            }
            if seen.contains(&&x.target) || driver(p, &x.target).is_some_and(|(o, _)| o != id) {
                return Err("a macro already controls this parameter".into());
            }
            if p.automations.iter().any(|a| a.target == x.target) {
                return Err("this parameter has its own automation: remove it, then map the parameter and automate the macro".into());
            }
            if p.cc_maps.iter().any(|c| c.target == x.target) {
                return Err("this parameter is linked to a controller: remove the link, then link the macro instead".into());
            }
            seen.push(&x.target);
        }
    }
    Ok(())
}

/// Whether a macro may drive `t`: not another macro, a clip or "the selected channel".
pub fn mappable(t: &AutoTarget) -> bool {
    !matches!(
        t,
        AutoTarget::Macro { .. }
            | AutoTarget::ClipGain { .. }
            | AutoTarget::ClipPan { .. }
            | AutoTarget::SelChanVol
            | AutoTarget::SelChanPan
    )
}

/// Drops the chains and macro maps whose channel, effect or parameter is gone; true when any was.
pub fn prune(p: &mut Project) -> bool {
    if all_macros(p).next().is_none() {
        return false;
    }
    let read = p.clone();
    let mut held = std::collections::BTreeSet::new();
    let mut changed = false;
    for c in p.channels.iter_mut() {
        let ChannelSrc::Rack { rack } = &mut c.src else { continue };
        let chains = rack.chains.len();
        rack.chains.retain(|x| read.channel(x.chan).is_some_and(|ch| state(ch).is_none()) && held.insert(x.chan));
        changed |= chains != rack.chains.len();
    }
    each_macros(p, |ms| {
        for m in ms.0.iter_mut() {
            let maps = m.maps.len();
            m.maps.retain(|x| mappable(&x.target) && crate::engine::target_exists(&read, &x.target));
            changed |= maps != m.maps.len();
        }
    });
    changed
}

fn each_macros(p: &mut Project, mut f: impl FnMut(&mut Macros)) {
    for c in p.channels.iter_mut() {
        if let ChannelSrc::Rack { rack } = &mut c.src {
            f(&mut rack.macros);
        }
    }
    for r in p.inserts.iter_mut().flat_map(|m| m.fx.iter_mut()).filter_map(|x| x.rack.as_mut()) {
        f(&mut r.macros);
    }
}

fn unit(v: f32, d: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        d
    }
}

/// Brings effect chain `list` (an insert's) to what the ops accept: racks have their state, hold
/// no racks and at most [`FX_CHAINS_MAX`] chains.
pub fn tidy_fx(list: &mut [Fx]) {
    for f in list.iter_mut() {
        if f.kind != FxKind::Rack {
            f.rack = None;
            continue;
        }
        let r = f.rack.get_or_insert_with(FxRack::default);
        r.chains.truncate(FX_CHAINS_MAX);
        tidy_variations(&mut r.variations);
        for c in &mut r.chains {
            c.name = c.name.chars().take(MACRO_NAME_MAX).collect();
            c.vol = unit(c.vol, unity());
            c.pan = if c.pan.is_finite() { c.pan.clamp(-1.0, 1.0) } else { 0.0 };
            c.fx.retain(|x| x.kind != FxKind::Rack);
            c.fx.iter_mut().for_each(|x| x.rack = None);
        }
    }
}

/// A file is data, not an op: brings the racks to what the ops accept.
pub fn migrate(p: &mut Project) {
    for m in p.inserts.iter_mut() {
        tidy_fx(&mut m.fx);
    }
    prune(p);
    for c in p.channels.iter_mut() {
        let ChannelSrc::Rack { rack } = &mut c.src else { continue };
        rack.chains.truncate(RACK_CHAINS_MAX);
        tidy_variations(&mut rack.variations);
        for x in &mut rack.chains {
            x.key_hi = x.key_hi.min(127);
            x.key_lo = x.key_lo.min(x.key_hi);
            x.vel_hi = unit(x.vel_hi, 1.0);
            x.vel_lo = unit(x.vel_lo, 0.0).min(x.vel_hi);
        }
    }
    each_macros(p, |ms| {
        for m in &mut ms.0 {
            m.name = m.name.chars().take(MACRO_NAME_MAX).collect();
            m.value = unit(m.value, 0.0);
            m.maps.truncate(MACRO_MAPS_MAX);
            for x in &mut m.maps {
                (x.min, x.max) = (unit(x.min, 0.0), unit(x.max, 1.0));
            }
        }
    });
}

/// Whether two states play and control the same things (only values or names differ).
pub fn same_routing(a: &RackState, b: &RackState) -> bool {
    a.mode == b.mode && a.chains == b.chains && a.macros.0.iter().zip(&b.macros.0).all(|(x, y)| x.maps == y.maps)
}

/// Writes what every macro controls, so a stored parameter always agrees with its knob whatever
/// edited it (the macro, a reset, a script). Unchanged values are left alone.
pub fn settle(p: &mut Project) -> crate::ops::Dirty {
    let mut d = crate::ops::Dirty::default();
    let knobs: Vec<(AutoTarget, f32)> = all_macros(p)
        .filter(|(_, _, m)| !m.maps.is_empty())
        .map(|(owner, i, m)| (AutoTarget::Macro { owner, index: i as u8 }, m.value))
        .collect();
    for (t, v) in knobs {
        if let Some(w) = crate::engine::set_project_value(p, &t, v) {
            d.merge(w);
        }
    }
    d
}

/// Refuses an automation or a controller link on a parameter a macro controls.
pub fn check_free(p: &Project, t: &AutoTarget) -> Result<(), String> {
    match driver(p, t) {
        Some((_, i)) => Err(format!("macro {} controls this parameter: automate or link the macro instead", i + 1)),
        None => Ok(()),
    }
}
