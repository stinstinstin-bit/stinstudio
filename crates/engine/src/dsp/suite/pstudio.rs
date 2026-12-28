//! The studio side of Pulse, the suite drum machine: a Synth channel turned into a Pulse channel
//! ([`SynthState::pulse`]), its value set, kit and groove by genre style, presets and face for
//! the catalog, and a groove written out as the channel's notes.
//!
//! # How a Pulse channel plays
//!
//! The channel's instance is a [`Pulse`] hosted like a plugin instrument (the same path as
//! Vertex's Full engine): notes reach each lane's trigger key, and Pulse's own step sequencer
//! plays the groove of the style the kit came from while the song plays (the Sequencer row).
//! Its 1,426 values go over whole through `Instrument::swap_data`, the groove as a
//! [`PatternBank`] the same way (both built off the audio thread); one automated row through
//! `set_plugin_param(row, normalized)` (`AutoTarget::PluginInst`). Each lane's sample layer is
//! Chop's voice core ([`LaneSampler`]).
//!
//! A Synth channel holding a Pulse state plays Pulse, whatever its synth patch or Vertex state
//! (they stay untouched, so taking Pulse off brings them back).

use std::collections::BTreeMap;

use crate::catalog::{ParamDef, Preset};
use crate::model::{Channel, Id, Note, Pattern, Project, PulseState};
use crate::processor::{FxData, Instrument};

use std::sync::Arc;

use crate::sources::Audio;

use super::chop::analysis;
use super::chop::data::ChopData;
use super::chop::lanes::LaneSampler;
use super::kit;
use super::pulse::genres::{self, STYLES};
use super::pulse::params::{self as pp, g, COUNT, GLOBAL};
use super::pulse::pattern::PatternBank;
use super::pulse::{presets as ppre, LaneSample, Pulse};
use super::studio::{PresetTags, SuiteFace};
use super::vstudio::synth_state;

/// The row that picks the mode (Kit, Kick, Perform).
pub fn mode_row() -> &'static str {
    table()[GLOBAL + g::MODE].id
}

pub fn table() -> &'static [ParamDef] {
    pp::params()
}

/// The Pulse state of a channel that plays Pulse.
pub fn full(c: &Channel) -> Option<&PulseState> {
    synth_state(c)?.pulse.as_ref()
}

/// The values `v` stands for, in row order; with `p`, the song's key in the song-key row when the
/// song has one (the kick and the pitched lanes tune to it).
pub fn values(v: &PulseState, p: Option<&Project>) -> Vec<f32> {
    let mut x: Vec<f32> = table().iter().map(|d| kit::sanitize_one(d, v.params.get(d.id).copied().unwrap_or(d.def) as f32)).collect();
    if let Some(k) = p.and_then(|p| p.key) {
        x[GLOBAL + g::SONG_KEY] = f32::from(k.min(11)) + 1.0;
    }
    x
}

/// `v` (from [`values`]) as the box [`Pulse::swap_data`] takes. Off the audio thread.
pub fn values_data(v: &[f32]) -> FxData {
    let mut b = kit::values_box::<COUNT>(table());
    let n = v.len().min(COUNT);
    b[..n].copy_from_slice(&v[..n]);
    b
}

/// What the groove depends on: the style and groove seed, or the preset.
pub type BankKey = (Option<u32>, u32, Option<u32>);

pub fn bank_key(v: &PulseState) -> BankKey {
    (v.style, v.groove_seed, if v.style.is_some() { None } else { v.preset })
}

/// The patterns Pulse's sequencer plays: the style's grooves (A–D: Main, Busy, Sparse, Fill,
/// chained Main, Main, Busy, Fill), a seeded groove of the style as pattern A, the preset's
/// grooves, or none. Off the audio thread.
pub fn bank(v: &PulseState) -> PatternBank {
    match (v.style, v.groove_seed) {
        (Some(s), 0) => genres::groove_bank(s as usize),
        (Some(s), seed) => PatternBank { pats: vec![genres::groove_seeded(s as usize, seed)], ..Default::default() },
        (None, _) => v.preset.and_then(|i| ppre::PRESETS.get(i as usize)).map_or_else(PatternBank::default, |p| ppre::pattern_for(p.name)),
    }
}

/// A ready instance (off the audio thread): values and groove in before `prepare`, Chop's voice
/// core as the lanes' sample layer, with the lanes' recordings (`samples`, from [`lane_data`]).
pub fn create(v: &[f32], bank: PatternBank, samples: Vec<(usize, Box<ChopData>)>, sr: f32, max_block: usize) -> Box<dyn Instrument> {
    let mut x = Pulse::new();
    x.set_values(v);
    x.set_bank(bank);
    let mut hook = LaneSampler::new();
    for (lane, d) in samples {
        hook.set_lane(lane, Some(d));
    }
    x.set_sample_hook(Box::new(hook));
    x.prepare(sr, max_block);
    Box::new(x)
}

/// The channel's User groove as the data [`Pulse::swap_data`] takes (a straight one without).
pub fn user_groove(v: &PulseState) -> FxData {
    let mut u = super::pulse::groove::UserGroove::default();
    if let Some(g) = v.user_groove.as_ref().filter(|g| g.len() == 64) {
        for i in 0..32 {
            u.timing[i] = if g[i].is_finite() { g[i].clamp(-0.5, 0.5) } else { 0.0 };
            u.vel[i] = if g[32 + i].is_finite() { g[32 + i].clamp(0.0, 1.0) } else { 1.0 };
        }
    }
    Box::new(u)
}

/// Extract: the groove of played onsets `(beat, velocity)` as a state's `user_groove`.
pub fn extract_groove(onsets: &[(f64, f32)]) -> Vec<f32> {
    let u = super::pulse::groove::extract(onsets);
    u.timing.iter().chain(u.vel.iter()).copied().collect()
}

/// The lanes' sample sources, lane by lane (what the instance's sample layers should hold).
pub fn samples_key(v: &PulseState) -> Vec<(u32, Id)> {
    v.samples.iter().map(|(l, s)| (*l, *s)).collect()
}

/// A lane's recording as the sample layer plays it: one slice, the whole file. Off the audio
/// thread.
pub fn lane_data(audio: Arc<Audio>) -> Box<ChopData> {
    Box::new(analysis::one_shot(audio))
}

/// `lane`'s sample layer for [`Pulse::swap_data`] (`None` takes it off).
pub fn lane_sample(lane: usize, data: Option<Box<ChopData>>) -> FxData {
    Box::new(LaneSample { lane, data })
}

/// What a saved Pulse state may hold.
pub fn check(v: &PulseState) -> Result<(), String> {
    for (k, x) in &v.params {
        if kit::index_of(table(), k).is_none() {
            return Err(format!("Pulse has no parameter `{k}`"));
        }
        if !x.is_finite() {
            return Err(format!("Pulse parameter `{k}` must be a number"));
        }
    }
    if v.preset.is_some_and(|i| i as usize >= ppre::PRESETS.len()) {
        return Err("Pulse preset index out of range".into());
    }
    if v.style.is_some_and(|i| i as usize >= STYLES.len()) {
        return Err("Pulse style index out of range".into());
    }
    if v.user_groove.as_ref().is_some_and(|g| g.len() != 64 || g.iter().any(|x| !x.is_finite())) {
        return Err("Pulse's User groove is 64 finite numbers".into());
    }
    if let Some(l) = v.samples.keys().find(|l| **l as usize >= pp::N_LANES) {
        return Err(format!("Pulse has no lane {}", l + 1));
    }
    Ok(())
}

/// A full value set as a saved state: only the rows away from their defaults.
fn sparse(values: &[f32]) -> BTreeMap<String, f64> {
    table().iter().zip(values).filter(|(d, x)| f64::from(**x) != d.def).map(|(d, x)| (d.id.to_owned(), f64::from(*x))).collect()
}

/// Loads factory preset `index` (its kit and its grooves). `false` when there is none.
pub fn load_preset(v: &mut PulseState, index: usize) -> bool {
    let Some(p) = ppre::PRESETS.get(index) else { return false };
    let Ok(x) = ppre::values(p) else { return false };
    *v = PulseState { params: sparse(&x), preset: Some(index as u32), ..PulseState::default() };
    true
}

/// Loads genre style `style`: its kit (curated with `kit_seed` 0, generated otherwise, tuned to
/// `key`) and its grooves. `false` for an unknown style.
pub fn load_style(v: &mut PulseState, style: usize, kit_seed: u32, key: Option<u8>) -> bool {
    if style >= STYLES.len() {
        return false;
    }
    let x = genres::kit_values(style, kit_seed, key.map(|k| usize::from(k.min(11))));
    *v = PulseState { params: sparse(&x), preset: None, style: Some(style as u32), kit_seed, groove_seed: 0, ..PulseState::default() };
    true
}

/// A Pulse state on its first-open kit (Up the Warehouse with its grooves).
pub fn first_open() -> PulseState {
    let mut v = PulseState::default();
    let i = ppre::PRESETS.iter().position(|p| p.name == "Up the Warehouse").unwrap_or(0);
    load_preset(&mut v, i);
    v
}

/// Groove `var` (0–3: Main, Busy, Sparse, Fill; a seeded groove when the state has one) of the
/// channel's style as notes of channel `ch` for `bars` bars, with the style's groove and swing;
/// `None` when the state has no style (a preset's groove plays from its style).
pub fn groove_notes(v: &PulseState, ch: Id, var: usize, bars: u32) -> Option<Vec<Note>> {
    let style = v.style.map(|s| s as usize).or_else(|| v.preset.and_then(|i| ppre::base_style(ppre::PRESETS.get(i as usize)?.name)))?;
    let st = genres::style(style);
    let tpl = super::pulse::groove::template_index(st.groove).unwrap_or(0);
    let p = if v.style.is_some() && v.groove_seed != 0 {
        genres::groove_seeded(style, v.groove_seed)
    } else {
        genres::groove_pattern(style, var.min(3))
    };
    let notes = genres::pattern_notes(&p, bars.clamp(1, 16), tpl, st.swing / 100.0);
    Some(
        notes
            .iter()
            .map(|n| Note { v: n.vel, ..Note::new(ch, (n.beat * 4.0) as f32, ((n.len * 4.0) as f32).max(0.25), Some(n.key)) })
            .collect(),
    )
}

/// The channel's groove as a new pattern `id` named after the style and variant.
pub fn groove_pattern(v: &PulseState, ch: Id, id: Id, var: usize, bars: u32) -> Option<Pattern> {
    let notes = groove_notes(v, ch, var, bars)?;
    let style = v.style.map(|s| s as usize).or_else(|| v.preset.and_then(|i| ppre::base_style(ppre::PRESETS.get(i as usize)?.name)))?;
    let bars = bars.clamp(1, 16);
    let name = format!("{} {}", genres::style(style).name, genres::VARIANTS[var.min(3)]);
    Some(Pattern {
        id,
        name,
        color: "#e0a3da".into(),
        len: f64::from(bars) * 4.0,
        min_len: f64::from(bars) * 4.0,
        bar: 4.0,
        notes,
        swing: 0.0,
        channel_loops: BTreeMap::new(),
        channel_rates: BTreeMap::new(),
        channel_loop_modes: BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    })
}

/// A Perform take (hits by lane, song beat and velocity) as a new pattern `id`: each hit is a
/// note on its lane's trigger key, from the bar the first hit fell in, the pattern whole bars
/// long. `None` without hits.
pub fn take_pattern(v: &PulseState, ch: Id, id: Id, hits: &[super::pulse::RecHit]) -> Option<Pattern> {
    let first = hits.iter().map(|h| h.beat).fold(f64::INFINITY, f64::min);
    if !first.is_finite() {
        return None;
    }
    let x = values(v, None);
    let start = (first / 4.0).floor() * 4.0;
    let notes: Vec<Note> = hits
        .iter()
        .filter_map(|h| {
            let li = h.lane as usize;
            (li < pp::N_LANES).then(|| {
                let key = x[pp::lane(li, pp::l::KEY)].round().clamp(0.0, 127.0) as u8;
                let at = ((h.beat - start) * 4.0).max(0.0) as f32;
                Note { v: h.vel.clamp(0.0, 1.0), ..Note::new(ch, at, 0.25, Some(key)) }
            })
        })
        .collect();
    let end = hits.iter().map(|h| h.beat).fold(first, f64::max);
    let bars = (((end - start) / 4.0).floor() + 1.0).clamp(1.0, 64.0);
    Some(Pattern {
        id,
        name: "Pulse take".into(),
        color: "#e0a3da".into(),
        len: bars * 4.0,
        min_len: bars * 4.0,
        bar: 4.0,
        notes,
        swing: 0.0,
        channel_loops: BTreeMap::new(),
        channel_rates: BTreeMap::new(),
        channel_loop_modes: BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    })
}

pub fn presets() -> Vec<Preset> {
    ppre::PRESETS
        .iter()
        .map(|p| Preset { name: p.name, params: p.values.iter().map(|(k, v)| (*k, f64::from(*v))).collect(), bands: None })
        .collect()
}

pub fn face() -> SuiteFace {
    let t = table();
    let ids = |rows: &[usize; 8]| rows.map(|r| t[r].id);
    SuiteFace {
        mode: Some(mode_row()),
        faces: pp::FACES.iter().map(ids).collect(),
        tips: pp::TOOLTIPS.iter().filter_map(|&(id, s)| t.iter().find(|d| d.id == id).map(|d| (d.id, s))).collect(),
        presets: ppre::PRESETS.iter().map(|p| PresetTags { tags: p.tags, start_here: p.start_here }).collect(),
        sub: None,
        hidden: Vec::new(),
    }
}

/// One genre style for the browser.
#[derive(Clone, Debug, serde::Serialize)]
pub struct StyleInfo {
    pub name: &'static str,
    pub group: &'static str,
    pub bpm: f32,
}

/// Pulse in the catalog: its table, presets, face, the genre styles by group and the groove
/// variants.
#[derive(serde::Serialize)]
pub struct PulseCatalog {
    pub params: &'static [ParamDef],
    pub presets: Vec<Preset>,
    pub face: SuiteFace,
    pub styles: Vec<StyleInfo>,
    pub groups: &'static [&'static str],
    pub variants: &'static [&'static str],
}

pub fn catalog() -> PulseCatalog {
    PulseCatalog {
        params: table(),
        presets: presets(),
        face: face(),
        styles: STYLES.iter().map(|s| StyleInfo { name: s.name, group: s.group, bpm: s.bpm }).collect(),
        groups: &genres::GROUPS,
        variants: &genres::VARIANTS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_load_kits_and_grooves_and_round_trip() {
        for s in [genres::style_index("UKG 2-step").unwrap(), genres::style_index("Afro house").unwrap(), 0, STYLES.len() - 1] {
            let mut v = PulseState::default();
            assert!(load_style(&mut v, s, 0, None));
            check(&v).unwrap();
            assert_eq!(values(&v, None), genres::kit_values(s, 0, None), "{}", STYLES[s].name);
            assert!(!bank(&v).pats.is_empty(), "{} has grooves", STYLES[s].name);
            let notes = groove_notes(&v, 7, 0, 2).unwrap();
            assert!(notes.len() >= 8, "{}: {} notes", STYLES[s].name, notes.len());
            assert!(notes.iter().all(|n| n.ch == 7 && n.step >= 0.0 && n.step < 32.0 && n.p.is_some()));
            // a generated kit is another kit, the same for the same seed
            let mut w = PulseState::default();
            load_style(&mut w, s, 42, None);
            assert_ne!(w.params, v.params);
            let mut w2 = PulseState::default();
            load_style(&mut w2, s, 42, None);
            assert_eq!(w.params, w2.params);
        }
        let v = first_open();
        assert!(v.preset.is_some() && !bank(&v).pats.is_empty());
        assert!(groove_notes(&v, 1, 0, 1).is_some(), "a preset's groove comes from its style");
        for i in 0..ppre::PRESETS.len() {
            let mut v = PulseState::default();
            assert!(load_preset(&mut v, i));
            check(&v).unwrap();
        }
        let f = face();
        assert_eq!(f.faces.len(), pp::MODES.len());
        assert_eq!(catalog().styles.len(), 75);
    }
}
