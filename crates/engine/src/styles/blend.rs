//! Blend two Styles into a new one. Continuous values interpolate by knob travel (the rule of
//! Vertex's patch morph and Grove's Morph: a log knob moves in log steps); choices that cannot be
//! blended (an instrument type, a filter type, a chain of other effects, a groove template, a
//! Blueprint) come from A or B per slot, shown as a row of A/B toggles the user can lock; Roll
//! picks the unlocked choices at random. The two sources are never touched.
//!
//! At amount 0 with every slot on A the result is A (all but its name), at 1 with every slot on
//! B it is B: endpoints are exact, not approximately so.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::apply::{fx_table, inst_table};
use super::{map_sound, sound_ref, Groove, InsertSound, Instrument, MixTargets, Part, SongSettings, Sound, Style};
use crate::catalog::ParamDef;
use crate::dsp::suite::kstudio;
use crate::model::{ChannelSrc, Fx, Id, KeystoneState};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    A,
    B,
}

/// One choice of a blend: what it decides and which side it takes.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Slot {
    pub id: String,
    /// What it decides ("bass: instrument", "groove template").
    pub label: String,
    /// A's and B's choice in words.
    pub a: String,
    pub b: String,
    pub side: Side,
}

/// The side a slot takes by default at amount `t`.
pub fn default_side(t: f32) -> Side {
    if t < 0.5 {
        Side::A
    } else {
        Side::B
    }
}

fn side_of(choices: &BTreeMap<String, Side>, id: &str, t: f32) -> Side {
    choices.get(id).copied().unwrap_or_else(|| default_side(t))
}

fn pick<T: Clone>(s: Side, a: &T, b: &T) -> T {
    match s {
        Side::A => a.clone(),
        Side::B => b.clone(),
    }
}

/// Interpolates one value by knob travel (log rows in log steps).
fn lerp(a: f64, b: f64, t: f64, d: Option<&ParamDef>) -> f64 {
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    if d.is_some_and(|d| d.log) && a > 0.0 && b > 0.0 {
        return (a.ln() + (b.ln() - a.ln()) * t).exp();
    }
    a + (b - a) * t
}

fn lerp32(a: f32, b: f32, t: f32) -> f32 {
    if t <= 0.0 {
        a
    } else if t >= 1.0 {
        b
    } else {
        a + (b - a) * t
    }
}

/// Whether a row is a choice: a pick or toggle of its table, or (no table: the built-in synth)
/// two whole numbers that differ.
fn is_choice(d: Option<&ParamDef>, a: Option<f64>, b: Option<f64>) -> bool {
    match d {
        Some(d) => d.options.is_some(),
        None => matches!((a, b), (Some(x), Some(y)) if x.fract() == 0.0 && y.fract() == 0.0 && x != y),
    }
}

/// Blends two sparse value maps over table `t`: continuous rows interpolate (a row one side
/// lacks reads its default), choices come from `side`. Exact at the ends.
pub fn lerp_map(
    a: &BTreeMap<String, f64>,
    b: &BTreeMap<String, f64>,
    t: f32,
    table: Option<&[ParamDef]>,
    side: Side,
) -> BTreeMap<String, f64> {
    if t <= 0.0 && side == Side::A {
        return a.clone();
    }
    if t >= 1.0 && side == Side::B {
        return b.clone();
    }
    let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    let mut out = BTreeMap::new();
    for k in keys {
        let d = table.and_then(|tb| tb.iter().find(|d| d.id == k.as_str()));
        let (va, vb) = (a.get(k).copied(), b.get(k).copied());
        if is_choice(d, va, vb) {
            if let Some(v) = pick(side, &va, &vb) {
                out.insert(k.clone(), v);
            }
            continue;
        }
        let (fa, fb) = (va.or(d.map(|d| d.def)), vb.or(d.map(|d| d.def)));
        let v = match (fa, fb) {
            (Some(x), Some(y)) => Some(lerp(x, y, f64::from(t), d)),
            _ => pick(side, &va, &vb),
        };
        if let Some(v) = v {
            if !(d.is_some_and(|d| d.def == v) && va.is_none() && vb.is_none()) {
                out.insert(k.clone(), v);
            }
        }
    }
    out
}

fn opt_map(
    a: &Option<BTreeMap<String, f64>>,
    b: &Option<BTreeMap<String, f64>>,
    t: f32,
    table: Option<&[ParamDef]>,
    side: Side,
) -> Option<BTreeMap<String, f64>> {
    match (a, b) {
        (Some(x), Some(y)) => Some(lerp_map(x, y, t, table, side)),
        _ => pick(side, a, b),
    }
}

/// Two instruments of the same kind blended: their value maps interpolate, everything else (the
/// sample, the preset it came from, seeds, key range, arpeggiator…) comes from `side`.
fn blend_inst(a: &Instrument, b: &Instrument, t: f32, side: Side) -> Instrument {
    let mut out = pick(side, a, b);
    out.vol = lerp32(a.vol, b.vol, t);
    out.pan = lerp32(a.pan, b.pan, t);
    out.func.swing = lerp32(a.func.swing, b.func.swing, t);
    let table = inst_table(&a.src);
    match (&a.src, &b.src, &mut out.src) {
        (ChannelSrc::Synth { synth: sa }, ChannelSrc::Synth { synth: sb }, ChannelSrc::Synth { synth: so }) => {
            so.params = lerp_map(&sa.params, &sb.params, t, None, side);
            if let (Some(va), Some(vb), Some(vo)) = (&sa.pulse, &sb.pulse, so.pulse.as_mut()) {
                vo.params = lerp_map(&va.params, &vb.params, t, table, side);
            }
            if let (Some(va), Some(vb), Some(vo)) = (&sa.grove, &sb.grove, so.grove.as_mut()) {
                vo.params = lerp_map(&va.params, &vb.params, t, table, side);
            }
            if let (Some(va), Some(vb), Some(vo)) = (&sa.vertex, &sb.vertex, so.vertex.as_mut()) {
                let vt = Some(crate::dsp::suite::vstudio::table());
                vo.params = lerp_map(&va.params, &vb.params, t, vt, side);
                vo.layer_b = opt_map(&va.layer_b, &vb.layer_b, t, vt, side);
            }
        }
        (
            ChannelSrc::Sample { chop: Some(ca), .. },
            ChannelSrc::Sample { chop: Some(cb), .. },
            ChannelSrc::Sample { chop: Some(co), .. },
        ) => {
            co.params = lerp_map(&ca.params, &cb.params, t, table, side);
        }
        _ => {}
    }
    out
}

/// Two chains of the same effects in the same order blend effect by effect (values and dry/wet
/// interpolate; bypass, preset and bands come from `side`); fader, pan and width interpolate.
fn blend_insert(a: &InsertSound, b: &InsertSound, t: f32, side: Side) -> InsertSound {
    let fx: Vec<Fx> =
        a.fx.iter()
            .zip(&b.fx)
            .map(|(fa, fb)| {
                let mut f = pick(side, fa, fb);
                f.params = lerp_map(&fa.params, &fb.params, t, Some(fx_table(fa.kind)), side);
                f.mix = lerp32(fa.mix, fb.mix, t);
                f
            })
            .collect();
    InsertSound {
        fx,
        vol: lerp32(a.vol, b.vol, t),
        pan: lerp32(a.pan, b.pan, t),
        width: lerp32(a.width, b.width, t),
        eq: pick(side, &a.eq, &b.eq),
        fx_only: pick(side, &a.fx_only, &b.fx_only),
    }
}

fn same_chain(a: &InsertSound, b: &InsertSound) -> bool {
    a.fx.len() == b.fx.len() && a.fx.iter().zip(&b.fx).all(|(x, y)| x.kind == y.kind)
}

fn blend_keystone(a: &KeystoneState, b: &KeystoneState, t: f32, side: Side) -> KeystoneState {
    let mut k = pick(side, a, b);
    k.params = lerp_map(&a.params, &b.params, t, Some(kstudio::table()), side);
    k
}

fn chain_names(s: &InsertSound) -> String {
    s.fx.iter().map(|f| crate::catalog::type_name(f.kind)).collect::<Vec<_>>().join(" → ")
}

fn inst_name(i: &Instrument) -> String {
    i.kind().to_string()
}

/// The parts in result order: the default side's first, then the other side's own.
fn part_keys(a: &Style, b: &Style, t: f32) -> Vec<String> {
    let (first, second) = match default_side(t) {
        Side::A => (a, b),
        Side::B => (b, a),
    };
    let mut keys: Vec<String> = first.parts.iter().map(|p| p.key.clone()).collect();
    keys.extend(second.parts.iter().map(|p| p.key.clone()).filter(|k| first.part(k).is_none()));
    keys
}

/// The choices blending `a` and `b` at amount `t` makes, each on its default side or the side
/// `choices` gives it.
pub fn slots(a: &Style, b: &Style, t: f32, choices: &BTreeMap<String, Side>) -> Vec<Slot> {
    let mut out = Vec::new();
    let mut push = |id: String, label: String, a: String, b: String| {
        let side = side_of(choices, &id, t);
        out.push(Slot { id, label, a, b, side });
    };
    for key in part_keys(a, b, t) {
        match (a.part(&key), b.part(&key)) {
            (Some(pa), Some(pb)) => {
                let (ia, ib) = (pa.instrument.as_ref(), pb.instrument.as_ref());
                if ia.is_some() || ib.is_some() {
                    let name = |i: Option<&Instrument>| i.map_or("none".to_string(), inst_name);
                    push(format!("{key}.instrument"), format!("{key}: instrument"), name(ia), name(ib));
                }
                if pa.insert.is_some() || pb.insert.is_some() {
                    let name = |s: Option<&InsertSound>| s.map_or("none".to_string(), chain_names);
                    push(format!("{key}.chain"), format!("{key}: effects"), name(pa.insert.as_ref()), name(pb.insert.as_ref()));
                }
            }
            (Some(_), None) => push(format!("{key}.part"), format!("{key}: part"), "in".into(), "out".into()),
            (None, Some(_)) => push(format!("{key}.part"), format!("{key}: part"), "out".into(), "in".into()),
            (None, None) => {}
        }
    }
    let tpl = |g: &Option<Groove>| g.as_ref().and_then(|g| g.template.clone()).unwrap_or_else(|| "none".into());
    push("groove".into(), "groove template".into(), tpl(&a.groove), tpl(&b.groove));
    let bp = |s: &Option<SongSettings>| s.as_ref().and_then(|s| s.blueprint.clone()).unwrap_or_else(|| "none".into());
    push("song".into(), "feel and Blueprint".into(), bp(&a.song), bp(&b.song));
    let key = |s: &Style| s.theory.as_ref().map_or("none".into(), |t| scale_name(t.scale).to_string());
    push("theory".into(), "scale".into(), key(a), key(b));
    push("macros".into(), "Style macros".into(), format!("{}", a.macros.len()), format!("{}", b.macros.len()));
    out
}

/// The project scale ids' names (`Project::scale`).
pub fn scale_name(id: u32) -> &'static str {
    const NAMES: [&str; 12] = [
        "Chromatic",
        "Major",
        "Minor",
        "Major pentatonic",
        "Minor pentatonic",
        "Harmonic minor",
        "Blues",
        "Dorian",
        "Phrygian",
        "Phrygian dominant",
        "Lydian",
        "Mixolydian",
    ];
    NAMES.get(id as usize).copied().unwrap_or("Chromatic")
}

/// Roll: the unlocked slots on random sides (seeded, so the same seed rolls the same).
pub fn roll(slots: &[Slot], locked: &BTreeSet<String>, seed: u64) -> BTreeMap<String, Side> {
    let mut x = seed ^ 0x9e37_79b9_7f4a_7c15;
    let mut next = || {
        x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = x;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    };
    slots
        .iter()
        .map(|s| {
            let side = if locked.contains(&s.id) {
                s.side
            } else if next() & 1 == 0 {
                Side::A
            } else {
                Side::B
            };
            (s.id.clone(), side)
        })
        .collect()
}

/// Which side a part's instrument (and so its sound) came from.
type From = Option<(Side, Id)>;

fn blend_part(pa: &Part, pb: &Part, t: f32, choices: &BTreeMap<String, Side>) -> (Part, From) {
    let is = side_of(choices, &format!("{}.instrument", pa.key), t);
    let cs = side_of(choices, &format!("{}.chain", pa.key), t);
    let (instrument, from) = match (&pa.instrument, &pb.instrument) {
        (Some(a), Some(b)) if a.kind() == b.kind() && sound_ref(&a.src).is_none() && sound_ref(&b.src).is_none() => {
            (Some(blend_inst(a, b, t, is)), None)
        }
        (Some(a), Some(b)) if a.kind() == b.kind() => {
            let i = blend_inst(a, b, t, is);
            let from = sound_ref(&i.src).map(|s| (is, s));
            (Some(i), from)
        }
        _ => {
            let i = pick(is, &pa.instrument, &pb.instrument);
            let from = i.as_ref().and_then(|i| sound_ref(&i.src)).map(|s| (is, s));
            (i, from)
        }
    };
    let keystone = match (&pa.keystone, &pb.keystone) {
        (Some(a), Some(b)) => Some(blend_keystone(a, b, t, is)),
        _ => pick(is, &pa.keystone, &pb.keystone),
    };
    let insert = match (&pa.insert, &pb.insert) {
        (Some(a), Some(b)) if same_chain(a, b) => Some(blend_insert(a, b, t, cs)),
        _ => pick(cs, &pa.insert, &pb.insert),
    };
    let base = pick(is, pa, pb);
    (Part { instrument, keystone, insert, ..base }, from)
}

fn blend_groove(a: &Option<Groove>, b: &Option<Groove>, t: f32, side: Side) -> Option<Groove> {
    let (Some(ga), Some(gb)) = (a, b) else { return pick(side, a, b) };
    let mut g = pick(side, ga, gb);
    let swing_a: BTreeMap<String, f64> = ga.swing.iter().map(|(k, v)| (k.clone(), f64::from(*v))).collect();
    let swing_b: BTreeMap<String, f64> = gb.swing.iter().map(|(k, v)| (k.clone(), f64::from(*v))).collect();
    g.swing = lerp_map(&swing_a, &swing_b, t, None, side).into_iter().map(|(k, v)| (k, v as f32)).collect();
    g.pulse = lerp_map(&ga.pulse, &gb.pulse, t, None, side);
    if t <= 0.0 && side == Side::A {
        g.swing = ga.swing.clone();
    } else if t >= 1.0 && side == Side::B {
        g.swing = gb.swing.clone();
    }
    Some(g)
}

fn blend_song(a: &Option<SongSettings>, b: &Option<SongSettings>, t: f32, side: Side) -> Option<SongSettings> {
    let (Some(sa), Some(sb)) = (a, b) else { return pick(side, a, b) };
    let tt = f64::from(t);
    let mut s = pick(side, sa, sb);
    s.bpm = lerp(sa.bpm, sb.bpm, tt, None);
    s.bpm_lo = lerp(sa.bpm_lo, sb.bpm_lo, tt, None);
    s.bpm_hi = lerp(sa.bpm_hi, sb.bpm_hi, tt, None);
    s.contrast = lerp32(sa.contrast, sb.contrast, t);
    Some(s)
}

fn blend_mix(a: &Option<MixTargets>, b: &Option<MixTargets>, t: f32, side: Side) -> Option<MixTargets> {
    let (Some(ma), Some(mb)) = (a, b) else { return pick(side, a, b) };
    let tt = f64::from(t);
    let mut m = pick(side, ma, mb);
    m.lufs = lerp(ma.lufs, mb.lufs, tt, None);
    m.club_lo = lerp(ma.club_lo, mb.club_lo, tt, None);
    m.club_hi = lerp(ma.club_hi, mb.club_hi, tt, None);
    m.peak = lerp(ma.peak, mb.peak, tt, None);
    m.mono_hz = lerp(ma.mono_hz, mb.mono_hz, tt, None);
    m.side_low = lerp(ma.side_low, mb.side_low, tt, None);
    if ma.tonal.len() == mb.tonal.len() {
        m.tonal = ma.tonal.iter().zip(&mb.tonal).map(|(x, y)| lerp32(*x, *y, t)).collect();
    }
    Some(m)
}

/// Blends `a` and `b` at amount `t` (0 = A … 1 = B) with the slot sides in `choices` (any slot
/// not named takes its default side). The result is a new draft Style named after both.
pub fn blend(a: &Style, b: &Style, t: f32, choices: &BTreeMap<String, Side>) -> Style {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    let mut parts: Vec<Part> = Vec::new();
    let mut froms: Vec<From> = Vec::new();
    for key in part_keys(a, b, t) {
        let (part, from) = match (a.part(&key), b.part(&key)) {
            (Some(pa), Some(pb)) => blend_part(pa, pb, t, choices),
            (Some(pa), None) => {
                if side_of(choices, &format!("{key}.part"), t) != Side::A {
                    continue;
                }
                (pa.clone(), pa.instrument.as_ref().and_then(|i| sound_ref(&i.src)).map(|s| (Side::A, s)))
            }
            (None, Some(pb)) => {
                if side_of(choices, &format!("{key}.part"), t) != Side::B {
                    continue;
                }
                (pb.clone(), pb.instrument.as_ref().and_then(|i| sound_ref(&i.src)).map(|s| (Side::B, s)))
            }
            (None, None) => continue,
        };
        parts.push(part);
        froms.push(from);
    }
    // the sounds the result plays: A's (in A's order) then B's not already there (by content)
    let used_a: BTreeSet<Id> = froms.iter().flatten().filter(|(s, _)| *s == Side::A).map(|(_, i)| *i).collect();
    let used_b: BTreeSet<Id> = froms.iter().flatten().filter(|(s, _)| *s == Side::B).map(|(_, i)| *i).collect();
    let mut sounds: Vec<Sound> = Vec::new();
    let mut at_a: BTreeMap<Id, Id> = BTreeMap::new();
    let mut at_b: BTreeMap<Id, Id> = BTreeMap::new();
    for (i, s) in a.sounds.iter().enumerate() {
        if used_a.contains(&(i as Id)) {
            at_a.insert(i as Id, sounds.len() as Id);
            sounds.push(s.clone());
        }
    }
    for (i, s) in b.sounds.iter().enumerate() {
        if used_b.contains(&(i as Id)) {
            let at = sounds.iter().position(|x| x.hash == s.hash).unwrap_or_else(|| {
                sounds.push(s.clone());
                sounds.len() - 1
            });
            at_b.insert(i as Id, at as Id);
        }
    }
    for (p, from) in parts.iter_mut().zip(&froms) {
        if let (Some((side, old)), Some(inst)) = (from, p.instrument.as_mut()) {
            let to = match side {
                Side::A => at_a.get(old),
                Side::B => at_b.get(old),
            };
            if let Some(&to) = to {
                inst.src = map_sound(&inst.src, |_| to);
            }
        }
    }
    let macro_side = side_of(choices, "macros", t);
    let macros: Vec<_> = pick(macro_side, &a.macros, &b.macros)
        .into_iter()
        .filter(|m| m.targets.iter().all(|x| parts.iter().any(|p| p.key == x.part)))
        .collect();
    let name: String = format!("{} + {}", a.name, b.name).chars().take(super::MAX_NAME).collect();
    let name = name.trim().trim_end_matches('.').to_string();
    Style {
        format: super::FORMAT.into(),
        version: super::VERSION,
        name,
        draft: true,
        notes: pick(default_side(t), &a.notes, &b.notes),
        tags: pick(default_side(t), &a.tags, &b.tags),
        parts,
        groove: blend_groove(&a.groove, &b.groove, t, side_of(choices, "groove", t)),
        theory: pick(side_of(choices, "theory", t), &a.theory, &b.theory),
        song: blend_song(&a.song, &b.song, t, side_of(choices, "song", t)),
        mix: blend_mix(&a.mix, &b.mix, t, default_side(t)),
        sounds,
        macros,
    }
}
