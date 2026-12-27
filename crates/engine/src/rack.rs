//! StinStudio racks: channels played as one instrument (or kit), and the eight macro knobs that
//! each move several parameters. See `docs/stinstudio/specs/racks-and-macros.md`.

use crate::model::{AutoTarget, CcCurve, Channel, ChannelSrc, Id, Project};
use serde::{Deserialize, Serialize};

pub const MACROS: usize = 8;
/// At most this many parameters on one macro, and chains in one instrument rack.
pub const MACRO_MAPS_MAX: usize = 16;
pub const RACK_CHAINS_MAX: usize = 16;
pub const MACRO_NAME_MAX: usize = 24;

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

/// The rack channel that plays `chan`.
pub fn owner_of(p: &Project, chan: Id) -> Option<Id> {
    p.channels.iter().find(|c| state(c).is_some_and(|r| r.chains.iter().any(|x| x.chan == chan))).map(|c| c.id)
}

/// The macros of rack `owner`.
pub fn macros(p: &Project, owner: Id) -> Option<&Macros> {
    p.channel(owner).and_then(state).map(|r| &r.macros)
}

pub fn macros_mut(p: &mut Project, owner: Id) -> Option<&mut Macros> {
    match &mut p.channels.iter_mut().find(|c| c.id == owner)?.src {
        ChannelSrc::Rack { rack } => Some(&mut rack.macros),
        _ => None,
    }
}

/// Every rack's macros in the order the audio thread indexes them (`TargetRt::Macro`).
pub fn all_macros(p: &Project) -> impl Iterator<Item = (Id, usize, &Macro)> {
    p.channels
        .iter()
        .filter_map(|c| Some((c.id, state(c)?)))
        .flat_map(|(id, r)| r.macros.0.iter().enumerate().map(move |(i, m)| (id, i, m)))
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
    check_macros(p, id, &r.macros)
}

fn check_macros(p: &Project, id: Id, ms: &Macros) -> Result<(), String> {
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
    if !p.channels.iter().any(|c| state(c).is_some()) {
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
        for m in rack.macros.0.iter_mut() {
            let maps = m.maps.len();
            m.maps.retain(|x| mappable(&x.target) && crate::engine::target_exists(&read, &x.target));
            changed |= maps != m.maps.len();
        }
    }
    changed
}

/// A file is data, not an op: brings the racks to what the ops accept.
pub fn migrate(p: &mut Project) {
    prune(p);
    for c in p.channels.iter_mut() {
        let ChannelSrc::Rack { rack } = &mut c.src else { continue };
        rack.chains.truncate(RACK_CHAINS_MAX);
        let unit = |v: f32, d: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { d };
        for x in &mut rack.chains {
            x.key_hi = x.key_hi.min(127);
            x.key_lo = x.key_lo.min(x.key_hi);
            x.vel_hi = unit(x.vel_hi, 1.0);
            x.vel_lo = unit(x.vel_lo, 0.0).min(x.vel_hi);
        }
        for m in &mut rack.macros.0 {
            m.name = m.name.chars().take(MACRO_NAME_MAX).collect();
            m.value = unit(m.value, 0.0);
            m.maps.truncate(MACRO_MAPS_MAX);
            for x in &mut m.maps {
                (x.min, x.max) = (unit(x.min, 0.0), unit(x.max, 1.0));
            }
        }
    }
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
