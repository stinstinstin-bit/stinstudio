//! The studio side of Grove, the suite's texture instrument, on a Synth channel
//! ([`SynthState::grove`]): its value set, presets and face for the catalog.
//!
//! # How a Grove channel plays
//!
//! The channel's instance is a [`Grove`] hosted like a plugin instrument (the same path as
//! Vertex's Full engine and Pulse): notes play its four layers (Layers) or its morphing set
//! (Morph). Its values go over whole through `Instrument::swap_data` (built off the audio
//! thread); one automated row through `set_plugin_param(row, normalized)`
//! (`AutoTarget::PluginInst`). The song's key and scale fill the `song_key` / `song_scale` rows.
//! Audio in plays another mixer insert's audio: on a channel, the insert named by
//! [`GroveState::input`] (its post-fader output one block late, so no loop forms); on an
//! insert ([`crate::model::FxKind::Grove`]), the track it sits on. Audio in's presets live on
//! the insert, so a channel lists the Layers and Morph ones.
//!
//! A Synth channel holding a Grove state plays Grove, whatever its synth patch or Vertex state
//! (they stay untouched, so taking Grove off brings them back); a Pulse state on the same
//! channel plays instead of both.

use std::collections::BTreeMap;

use crate::catalog::{ParamDef, Preset};
use crate::model::{Channel, GroveState, Project};
use crate::processor::{FxData, Instrument};

use super::grove::params::{self as gp, r, COUNT, R};
use super::grove::{presets as gpre, Grove};
use super::kit::{self, SuitePreset};
use super::studio::{PresetTags, SuiteFace};
use super::vstudio::synth_state;

/// The row that picks the mode (Layers, Morph, Audio in).
pub const MODE: &str = "mode";

pub fn table() -> &'static [ParamDef] {
    gp::table()
}

/// The Grove state of a channel that plays Grove (not when a Pulse plays there).
pub fn full(c: &Channel) -> Option<&GroveState> {
    synth_state(c).filter(|s| s.pulse.is_none())?.grove.as_ref()
}

/// The values `v` stands for, in row order; with `p`, the song's key and scale in the song rows.
pub fn values(v: &GroveState, p: Option<&Project>) -> Vec<f32> {
    let mut x: Vec<f32> = table().iter().map(|d| kit::sanitize_one(d, v.params.get(d.id).copied().unwrap_or(d.def) as f32)).collect();
    if let Some(p) = p {
        x[r(R::SongKey)] = p.key.map_or(0.0, |k| f32::from(k.min(11)) + 1.0);
        x[r(R::SongScale)] = p.scale.min(crate::pitch::LAST_SCALE) as f32;
    }
    x
}

/// `v` (from [`values`]) as the box [`Grove::swap_data`] takes. Off the audio thread.
pub fn values_data(v: &[f32]) -> FxData {
    let mut b = kit::values_box::<COUNT>(table());
    let n = v.len().min(COUNT);
    b[..n].copy_from_slice(&v[..n]);
    b
}

/// A ready instance (off the audio thread): the values in before `prepare`, so it starts on its
/// patch, at the song's tempo.
pub fn create(v: &[f32], bpm: f64, sr: f32, max_block: usize) -> Box<dyn Instrument> {
    let mut x = Grove::new();
    x.set_values(v);
    x.set_tempo(bpm);
    x.prepare(sr, max_block);
    Box::new(x)
}

/// The presets a channel lists: the Layers and Morph ones (Audio in runs on an insert).
fn channel_presets() -> &'static [SuitePreset] {
    static P: std::sync::OnceLock<Vec<SuitePreset>> = std::sync::OnceLock::new();
    P.get_or_init(|| {
        let audio_in = gp::MODE_AUDIO_IN as f32;
        gpre::PRESETS.iter().filter(|p| !p.values.iter().any(|&(k, v)| k == MODE && v == audio_in)).copied().collect()
    })
}

/// What a saved Grove state may hold.
pub fn check(v: &GroveState) -> Result<(), String> {
    for (k, x) in &v.params {
        if kit::index_of(table(), k).is_none() {
            return Err(format!("Grove has no parameter `{k}`"));
        }
        if !x.is_finite() {
            return Err(format!("Grove parameter `{k}` must be a number"));
        }
    }
    if v.preset.is_some_and(|i| i as usize >= channel_presets().len()) {
        return Err("Grove preset index out of range".into());
    }
    if v.layer_b.is_some() {
        return Err("Grove has no Layer B".into());
    }
    Ok(())
}

/// A full value set as a saved state: only the rows away from their defaults.
fn sparse(values: &[f32]) -> BTreeMap<String, f64> {
    table().iter().zip(values).filter(|(d, x)| f64::from(**x) != d.def).map(|(d, x)| (d.id.to_owned(), f64::from(*x))).collect()
}

/// Loads channel preset `index`. `false` when there is none.
pub fn load_preset(v: &mut GroveState, index: usize) -> bool {
    let Some(p) = channel_presets().get(index) else { return false };
    let mut x = vec![0.0f32; COUNT];
    if kit::preset_values(table(), p, &mut x).is_err() {
        return false;
    }
    *v = GroveState { params: sparse(&x), preset: Some(index as u32), layer_b: None, multi: None, input: v.input, ..Default::default() };
    true
}

/// A Grove state on its first-open preset (the first "Start here" one).
pub fn first_open() -> GroveState {
    let mut v = GroveState::default();
    let i = channel_presets().iter().position(|p| p.start_here).unwrap_or(0);
    load_preset(&mut v, i);
    v
}

pub fn presets() -> Vec<Preset> {
    channel_presets()
        .iter()
        .map(|p| Preset { name: p.name, params: p.values.iter().map(|(k, v)| (*k, f64::from(*v))).collect(), bands: None })
        .collect()
}

/// The face: the mode switch and the Terrarium's eight macros (the same in every mode).
pub fn face() -> SuiteFace {
    let t = table();
    let big: [&'static str; 8] = std::array::from_fn(|i| t[i].id);
    SuiteFace {
        mode: Some(MODE),
        faces: vec![big; gp::MODES.len()],
        tips: (0..8).map(|i| (t[i].id, gp::tooltip(i))).filter(|(_, s)| !s.is_empty()).collect(),
        presets: channel_presets().iter().map(|p| PresetTags { tags: p.tags, start_here: p.start_here }).collect(),
        sub: None,
        // the song's key and scale always come from the song (`values`): no row to set by hand
        hidden: vec![table()[r(R::SongKey)].id, table()[r(R::SongScale)].id],
    }
}

/// Grove in the catalog: its table, the channel presets and the face.
#[derive(serde::Serialize)]
pub struct GroveCatalog {
    pub params: &'static [ParamDef],
    pub presets: Vec<Preset>,
    pub face: SuiteFace,
}

pub fn catalog() -> GroveCatalog {
    GroveCatalog { params: table(), presets: presets(), face: face() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_load_and_round_trip_and_the_song_fills_its_rows() {
        let n = channel_presets().len();
        assert!(n >= 10, "{n}");
        assert_eq!(n + 5, gpre::PRESETS.len(), "Audio in's presets live on the insert");
        for i in 0..n {
            let mut v = GroveState::default();
            assert!(load_preset(&mut v, i));
            check(&v).unwrap();
            let mut want = vec![0.0; COUNT];
            kit::preset_values(table(), &channel_presets()[i], &mut want).unwrap();
            assert_eq!(values(&v, None), want, "{}", channel_presets()[i].name);
        }
        assert!(!load_preset(&mut GroveState::default(), n));
        let mut p = crate::demo::empty_project();
        p.key = Some(9);
        p.scale = 2;
        let x = values(&first_open(), Some(&p));
        assert_eq!((x[r(R::SongKey)], x[r(R::SongScale)]), (10.0, 2.0));
        let f = face();
        assert_eq!(f.faces.len(), gp::MODES.len());
        assert_eq!(f.presets.len(), n);
        let mut bad = GroveState::default();
        bad.params.insert("nope".into(), 1.0);
        assert!(check(&bad).is_err());
    }
}
