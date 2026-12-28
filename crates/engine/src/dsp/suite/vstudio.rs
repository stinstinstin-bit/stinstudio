//! The studio side of Vertex, the suite synth: a Synth or Hybrid channel with Vertex on it
//! ([`SynthState::vertex`]), its value set, presets and face for the catalog, and the upgrade
//! of older channels to its Classic engine.
//!
//! # How a Vertex channel plays
//!
//! - **Full engine**: the channel's instance is a [`Vertex`] hosted like a plugin instrument
//!   (`crate::plug`, notes and live keys as `InstMsg`s, per-note fine pitch included). Its table
//!   is longer than [`crate::processor::MAX_PARAMS`]: the project keeps the values by row id,
//!   the engine builds the whole set off the audio thread ([`values`], [`values_data`]) and
//!   hands it over with `Cmd::PlugData` through [`crate::processor::Instrument::swap_data`] (a
//!   move, no allocation). One row's automation or a learned controller goes through
//!   `set_plugin_param(row, normalized)` (`AutoTarget::PluginInst` with the row index).
//! - **Classic engine**: the channel plays its built-in synth patch ([`SynthState::params`],
//!   and a Hybrid's sample layer) on the built-in synth's own path, exactly as before: per-note
//!   pan, slides, glide and routing, which an instrument's note messages cannot carry, stay
//!   bit-identical. Vertex's own [`super::vertex::classic`] wrapper is the same engine for a
//!   Vertex used outside a channel.
//!
//! Switching the engine is a structural change (the channel table and the instance are
//! rebuilt): notes sounding at the switch stop, as when a channel's instrument is replaced.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::catalog::{ParamDef, Preset};
use crate::model::{Channel, ChannelSrc, Id, Project, SynthState, VertexState};
use crate::processor::{FxData, Instrument};

use super::kit;
use super::studio::{PresetTags, SuiteFace};
use super::vertex::{params as vp, presets as vpre, Vertex};

/// The row that picks the engine (0 Full, 1 Classic).
pub const ENGINE: &str = "engine";
const ENGINE_CLASSIC: f64 = 1.0;

/// The parameter table.
pub fn table() -> &'static [ParamDef] {
    vp::params()
}

/// The synth state of a Synth or Hybrid channel (where Vertex can be).
pub fn synth_state(c: &Channel) -> Option<&SynthState> {
    match &c.src {
        ChannelSrc::Synth { synth } => Some(synth),
        ChannelSrc::Hybrid { hybrid } => Some(&hybrid.synth),
        _ => None,
    }
}

pub fn synth_state_mut(c: &mut Channel) -> Option<&mut SynthState> {
    match &mut c.src {
        ChannelSrc::Synth { synth } => Some(synth),
        ChannelSrc::Hybrid { hybrid } => Some(&mut hybrid.synth),
        _ => None,
    }
}

/// Whether `v` plays Vertex's Full engine (not Classic).
pub fn is_full(v: &VertexState) -> bool {
    v.params.get(ENGINE).copied().unwrap_or(0.0) < 0.5
}

/// The Vertex state of a channel that plays Vertex's Full engine; `None` for every other
/// channel (Classic plays on the built-in synth's path).
pub fn full(c: &Channel) -> Option<&VertexState> {
    // a Pulse or a Grove on the channel plays instead (`pstudio`, `gstudio`)
    let s = synth_state(c).filter(|s| s.pulse.is_none() && s.grove.is_none())?;
    s.vertex.as_ref().filter(|v| is_full(v))
}

/// The values `v` stands for, in row order: its saved values by row id, defaults for the rest,
/// each made safe for its row.
pub fn values(v: &VertexState) -> Vec<f32> {
    row_values(&v.params)
}

fn row_values(params: &BTreeMap<String, f64>) -> Vec<f32> {
    table().iter().map(|d| kit::sanitize_one(d, params.get(d.id).copied().unwrap_or(d.def) as f32)).collect()
}

/// [`values`] with what the song decides: with a song key, the key rows (`key_root`, and
/// `key_scale` when the song's scale is known) take it (the Acid module, Chord and the note
/// modules play in the song's key).
pub fn values_in(v: &VertexState, p: &Project) -> Vec<f32> {
    let mut x = values(v);
    song_key_into(&mut x, p);
    x
}

/// Writes the song key into a value set's key rows (see [`values_in`]).
fn song_key_into(x: &mut [f32], p: &Project) {
    use super::vertex::params::{v2, VOICE2};
    if let Some(k) = p.key {
        x[VOICE2 + v2::KEY_ROOT] = f32::from(k % 12);
        if let Some(s) = vertex_scale(p.scale) {
            x[VOICE2 + v2::KEY_SCALE] = s as f32;
        }
    }
}

/// A project scale id ([`crate::pitch::scale_mask`]) as Vertex's `key_scale` choice; `None` for
/// an unknown scale (the row keeps its own). Phrygian dominant has no exact match: Phrygian.
fn vertex_scale(scale: u32) -> Option<usize> {
    Some(match scale {
        1 => 1,
        2 => 2,
        3 => 10,
        4 => 9,
        5 => 7,
        6 => 11,
        7 => 3,
        8 | 9 => 4,
        10 => 5,
        11 => 6,
        _ => return None,
    })
}

/// Layer B's values (Layers and Morph), with the song key as Layer A has it; `None` for a
/// single-layer patch.
pub fn layer_values_in(v: &VertexState, p: Option<&Project>) -> Option<Vec<f32>> {
    let mut x = row_values(v.layer_b.as_ref()?);
    if let Some(p) = p {
        song_key_into(&mut x, p);
    }
    Some(x)
}

/// What a running Full-engine instance was last given: its values and Layer B's.
pub type Sent = (Vec<f32>, Option<Vec<f32>>);

/// What channel state `v` hands its instance in project `p` (see [`Sent`]).
pub fn sent(v: &VertexState, p: &Project) -> Sent {
    (values_in(v, p), layer_values_in(v, Some(p)))
}

/// A prepared Layer B engine for a running Full-engine instance (off the audio thread: builds
/// and prepares a whole Vertex); `LayerEngine(None)` takes Layer B away.
pub fn layer_data(layer: Option<&[f32]>, sr: f32, max_block: usize) -> FxData {
    Box::new(super::vertex::LayerEngine(layer.map(|v| {
        let mut b = Box::new(Vertex::new());
        b.set_values(v);
        b.prepare(sr, max_block);
        b
    })))
}

/// `v` (from [`values`]) as the box [`Vertex::swap_data`] takes. Off the audio thread.
pub fn values_data(v: &[f32]) -> FxData {
    let mut b = kit::values_box::<{ vp::COUNT }>(table());
    let n = v.len().min(vp::COUNT);
    b[..n].copy_from_slice(&v[..n]);
    b
}

/// A ready Full-engine instance for channel `chan` (off the audio thread): the values in
/// before `prepare`, so it starts on its patch.
pub fn create(chan: Id, v: &[f32], sr: f32, max_block: usize) -> Box<dyn Instrument> {
    create_layered(chan, v, None, sr, max_block)
}

/// [`create`] with Layer B's values (Layers and Morph), built and prepared with it.
pub fn create_layered(chan: Id, v: &[f32], layer: Option<&[f32]>, sr: f32, max_block: usize) -> Box<dyn Instrument> {
    create_live(chan, v, layer, sr, max_block, None)
}

/// [`create_layered`], telling the screen through `live` where its waves are while it plays.
pub fn create_live(
    chan: Id,
    v: &[f32],
    layer: Option<&[f32]>,
    sr: f32,
    max_block: usize,
    live: Option<std::sync::Arc<super::vertex::LiveWave>>,
) -> Box<dyn Instrument> {
    let mut x = Vertex::new();
    if let Some(l) = live {
        x.set_live(l);
    }
    x.set_values(v);
    x.set_layer_b(layer);
    x.set_channel(chan);
    // Acid pattern 1-16 and Acid chain play the factory bank's lines
    let _ = x.swap_data(Box::new(super::vertex::acid::factory_bank()));
    x.prepare(sr, max_block);
    Box::new(x)
}

/// The engine Suite slot `k` (0–2) of values `v` hosts (an index into `SUITE_ENGINES`).
pub fn suite_engine(v: &[f32], k: usize) -> usize {
    v.get(vp::M3 + vp::m3::SUITE_ENGINE + k).map_or(0, |x| kit::choice(*x, vp::SUITE_ENGINES.len()))
}

/// Suite slot `k`'s engine `engine` built and prepared (off the audio thread) at its default
/// sound in song `p`, as the data [`Vertex::swap_data`] takes; engine 0 empties the slot.
pub fn suite_slot_data(k: usize, engine: usize, p: &Project, sr: f32) -> FxData {
    use crate::model::FxKind;
    let kind = match engine {
        1 => Some(FxKind::Forge),
        2 => Some(FxKind::Expanse),
        3 => Some(FxKind::Contour),
        4 => Some(FxKind::Gyre),
        _ => None,
    };
    let engine = kind.and_then(|kind| super::studio::create(&crate::catalog::new_fx(0, kind, p.bpm), p, sr, super::vertex::TICK));
    Box::new(super::vertex::suite_slot::SuiteSlotData { slot: k, engine })
}

/// Every Suite slot of `v` that hosts an engine, as data for a new instance.
pub fn suite_slots(v: &[f32], p: &Project, sr: f32) -> Vec<FxData> {
    (0..super::vertex::suite_slot::N_SUITE)
        .filter(|k| suite_engine(v, *k) > 0)
        .map(|k| suite_slot_data(k, suite_engine(v, k), p, sr))
        .collect()
}

/// What the channel's loaded files are, for telling a running instance when they change.
pub type FilesKey = (Option<Id>, Vec<(u32, Id)>, Option<Vec<f32>>);

pub fn files_key(v: &VertexState) -> FilesKey {
    (v.sample, v.tables.iter().map(|(k, s)| (*k, *s)).collect(), v.tuning.clone())
}

/// The channel's loaded files as the data its instance takes (off the audio thread): the Loaded
/// sample, User 1–8 wavetables (a slot without a file plays a sine) and the Loaded table
/// tuning, each only when the state has one. `audio(id)` reads a project recording.
pub fn files_data(v: &VertexState, audio: &dyn Fn(Id) -> Option<Arc<crate::sources::Audio>>) -> Vec<FxData> {
    use super::vertex::{modes::VertexSamples, table_edit, tuning::TuningTable};
    let mut out: Vec<FxData> = vec![];
    if let Some(a) = v.sample.and_then(audio) {
        out.push(Box::new(VertexSamples { sample: Some(Arc::new(crate::keys::KeysBank::single(&a, false))), multi: None }));
    }
    if !v.tables.is_empty() {
        let n = v.tables.keys().map(|k| *k as usize + 1).max().unwrap_or(0).min(8);
        let tables = (0..n)
            .map(|i| match v.tables.get(&(i as u32)).copied().and_then(audio) {
                Some(a) => {
                    let m = super::chop::analysis::mono(&a);
                    table_edit::from_draw(&table_edit::import(&m, a.sr as f32, table_edit::Import::Pitch))
                }
                None => table_edit::from_harmonics(&[vec![1.0]]),
            })
            .collect();
        out.push(Box::new(table_edit::UserTables::new(tables)));
    }
    if let Some(c) = v.tuning.as_ref().filter(|c| c.len() == 128) {
        let mut t = TuningTable::default();
        for (d, s) in t.cents.iter_mut().zip(c) {
            *d = if s.is_finite() { s.clamp(-4800.0, 4800.0) } else { 0.0 };
        }
        out.push(Box::new(t));
    }
    out
}

/// A tuning file's cents off equal temperament for keys 0–127: Scala `.scl` (on the standard
/// key mapping: middle C the root, A4 = 440 Hz) or `.tun`.
pub fn tuning_cents(name: &str, text: &str) -> Result<Vec<f32>, String> {
    use super::vertex::tuning;
    let t = if name.to_ascii_lowercase().ends_with(".tun") {
        tuning::parse_tun(text)?
    } else {
        tuning::TuningTable::from_scala(&tuning::parse_scl(text)?, &tuning::KeyMap::default())
    };
    Ok(t.cents.to_vec())
}

/// What a saved Vertex state may hold: known row ids, finite values.
pub fn check(v: &VertexState) -> Result<(), String> {
    for (k, x) in v.params.iter().chain(v.layer_b.iter().flatten()) {
        if vp::index_of(k).is_none() {
            return Err(format!("Vertex has no parameter `{k}`"));
        }
        if !x.is_finite() {
            return Err(format!("Vertex parameter `{k}` must be a number"));
        }
    }
    if v.preset.is_some_and(|i| i as usize >= vpre::list().count()) {
        return Err("Vertex preset index out of range".into());
    }
    Ok(())
}

/// The full value set `values` (row order) as a saved state: only the rows away from their
/// defaults, like a preset.
fn sparse(values: &[f32]) -> BTreeMap<String, f64> {
    table().iter().zip(values).filter(|(d, x)| f64::from(**x) != d.def).map(|(d, x)| (d.id.to_owned(), f64::from(*x))).collect()
}

/// Loads factory preset `index` into `v` (its engine Full; a layered preset's Layer B too).
/// `false` when there is none.
pub fn load_preset(v: &mut VertexState, index: usize) -> bool {
    let Some(p) = vpre::list().nth(index) else { return false };
    let mut x = vec![0.0f32; vp::COUNT];
    if kit::preset_values(table(), &p.preset, &mut x).is_err() {
        return false;
    }
    v.params = sparse(&x);
    v.layer_b = vpre::layer_b(p.preset.name).map(|b| sparse(&b));
    v.preset = Some(index as u32);
    true
}

/// Each layered factory preset's Layer B (by preset index), as a saved state holds it: only the
/// rows away from their defaults.
pub fn preset_layers() -> BTreeMap<usize, BTreeMap<String, f64>> {
    vpre::list().enumerate().filter_map(|(i, p)| vpre::layer_b(p.preset.name).map(|b| (i, sparse(&b)))).collect()
}

/// The presets as the catalog lists them: each one's overrides on top of the defaults.
pub fn presets() -> Vec<Preset> {
    vpre::all().map(|p| Preset { name: p.name, params: p.values.iter().map(|(k, v)| (*k, f64::from(*v))).collect(), bands: None }).collect()
}

/// A run of rows "All controls" shows under one heading (`from..to` in table order).
#[derive(Clone, Debug, serde::Serialize)]
pub struct RowGroup {
    pub group: &'static str,
    pub from: usize,
    pub to: usize,
}

/// What the studio's suite face needs for Vertex (the catalog's `vertex.face`): the shared
/// face (the Engine switch as its mode row; Full's eight big controls; Classic shows the
/// built-in synth's editor instead), each preset's names for the eight controls, and the
/// table's groups.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VertexFace {
    #[serde(flatten)]
    pub face: SuiteFace,
    pub macros: Vec<[&'static str; 8]>,
    pub groups: Vec<RowGroup>,
}

/// Plain-words tooltips of the eight big controls (vertex.md, "Main face").
const TIPS: [&str; 8] = [
    "Picks which part of the sound plays",
    "Bends the wave from smooth to aggressive",
    "Darker to brighter",
    "A whistle at the cutoff",
    "Makes it move: wobble, talk, sweep",
    "Thicker and wider",
    "Grit and loudness",
    "Puts it in a room",
];

pub fn face() -> VertexFace {
    let t = table();
    let big: [&'static str; 8] = std::array::from_fn(|i| t[vp::FACE + i].id);
    let presets = vpre::all().map(|p| PresetTags { tags: p.tags, start_here: p.start_here }).collect();
    let groups = [
        ("face", vp::FACE, vp::GLOBAL),
        ("global", vp::GLOBAL, vp::ENVS),
        ("env", vp::ENVS, vp::LFOS),
        ("lfo", vp::LFOS, vp::OSCS),
        ("osc", vp::OSCS, vp::SUB),
        ("sub", vp::SUB, vp::NOISE),
        ("noise", vp::NOISE, vp::FILTERS),
        ("filter", vp::FILTERS, vp::BUS),
        ("bus", vp::BUS, vp::ARP),
        ("arp", vp::ARP, vp::MATRIX),
        ("matrix", vp::MATRIX, vp::VOICE2),
        ("voice2", vp::VOICE2, vp::ACIDSEQ),
        ("acid", vp::ACIDSEQ, vp::NSTEPS),
        ("steps", vp::NSTEPS, vp::LANES),
        ("lanes", vp::LANES, vp::CHORD),
        ("chord", vp::CHORD, vp::GESTURE),
        ("gesture", vp::GESTURE, vp::BUSES),
        ("buses", vp::BUSES, vp::FILT2),
        ("filter2", vp::FILT2, vp::OSC2),
        ("osc2", vp::OSC2, vp::CLIPS),
        ("clips", vp::CLIPS, vp::M3),
        ("m3", vp::M3, vp::COUNT),
    ]
    .into_iter()
    .map(|(group, from, to)| RowGroup { group, from, to })
    .collect();
    VertexFace {
        face: SuiteFace {
            mode: Some(ENGINE),
            faces: vec![big, big],
            tips: big.iter().zip(TIPS).map(|(id, s)| (*id, s)).collect(),
            presets,
            sub: None,
            hidden: Vec::new(),
        },
        macros: vpre::list().map(|p| p.macros).collect(),
        groups,
    }
}

/// Vertex in the catalog: its table, presets (with the layered ones' Layer B) and face.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VertexCatalog {
    pub params: &'static [ParamDef],
    pub presets: Vec<Preset>,
    pub face: VertexFace,
    pub layer_b: BTreeMap<usize, BTreeMap<String, f64>>,
}

pub fn catalog() -> VertexCatalog {
    VertexCatalog { params: table(), presets: presets(), face: face(), layer_b: preset_layers() }
}

// ------------------------------------------------------------------ upgrade of older channels

/// Puts Vertex on a Synth or Hybrid channel's state, on its Classic engine: it plays the patch
/// it has, sample for sample, and the patch stays for "Restore original sound". `false` when
/// Vertex is already on.
pub fn upgrade(s: &mut SynthState) -> bool {
    if s.vertex.is_some() {
        return false;
    }
    s.vertex = Some(VertexState {
        params: BTreeMap::from([(ENGINE.to_owned(), ENGINE_CLASSIC)]),
        preset: None,
        layer_b: None,
        multi: None,
        input: None,
        ..Default::default()
    });
    true
}

/// "Restore original sound": Vertex off, the built-in synth (or Hybrid) playing the patch the
/// channel holds. `false` when Vertex was not on.
pub fn restore(s: &mut SynthState) -> bool {
    s.vertex.take().is_some()
}

/// Opens every Synth and Hybrid channel of `p` in Vertex's Classic engine ([`upgrade`]).
/// Returns how many were upgraded.
pub fn upgrade_project(p: &mut Project) -> usize {
    p.channels.iter_mut().filter_map(synth_state_mut).map(upgrade).filter(|&u| u).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_loads_and_round_trips_through_the_saved_state() {
        let t = table();
        assert!(t.len() > crate::processor::MAX_PARAMS);
        let n = vpre::list().count();
        assert_eq!(n, presets().len());
        assert!(n >= 215, "{n}");
        for (i, p) in vpre::list().enumerate() {
            let mut v = VertexState::default();
            assert!(load_preset(&mut v, i), "{}", p.preset.name);
            assert!(is_full(&v));
            check(&v).unwrap();
            let mut want = vec![0.0; t.len()];
            kit::preset_values(t, &p.preset, &mut want).unwrap();
            assert_eq!(values(&v), want, "{}", p.preset.name);
            // a layered preset brings its Layer B
            assert_eq!(layer_values_in(&v, None), vpre::layer_b(p.preset.name), "{}", p.preset.name);
        }
        assert!(!load_preset(&mut VertexState::default(), n));
        assert!(!preset_layers().is_empty());
    }

    #[test]
    fn the_song_key_goes_into_the_key_rows() {
        use super::super::vertex::params::{v2, VOICE2};
        let mut p = crate::demo::empty_project();
        let v = VertexState::default();
        let own = values(&v);
        p.key = None;
        assert_eq!(values_in(&v, &p), own, "no song key: the rows keep their own");
        p.key = Some(9);
        p.scale = 0;
        let x = values_in(&v, &p);
        assert_eq!((x[VOICE2 + v2::KEY_ROOT], x[VOICE2 + v2::KEY_SCALE]), (9.0, own[VOICE2 + v2::KEY_SCALE]));
        p.scale = 1;
        assert_eq!(values_in(&v, &p)[VOICE2 + v2::KEY_SCALE], 1.0, "major");
        p.scale = 4;
        assert_eq!(values_in(&v, &p)[VOICE2 + v2::KEY_SCALE], 9.0, "minor pentatonic");
    }

    #[test]
    fn upgrade_is_classic_once_and_restore_takes_it_off() {
        let mut s = SynthState::default();
        s.params.insert("cutoff".into(), 0.4);
        let before = s.clone();
        assert!(upgrade(&mut s));
        assert!(!upgrade(&mut s), "once");
        assert!(!is_full(s.vertex.as_ref().unwrap()));
        assert_eq!(s.params, before.params, "the patch is kept");
        assert!(restore(&mut s));
        assert_eq!(s, before);
        assert!(!restore(&mut s));
    }

    #[test]
    fn the_face_lists_every_row_once_in_its_groups() {
        let f = face();
        assert_eq!(f.macros.len(), vpre::list().count());
        assert_eq!(f.face.presets.len(), vpre::list().count());
        let mut at = 0;
        for g in &f.groups {
            assert_eq!(g.from, at, "{}", g.group);
            assert!(g.to > g.from, "{}", g.group);
            at = g.to;
        }
        assert_eq!(at, table().len());
        let mut bad = VertexState::default();
        bad.params.insert("nope".into(), 1.0);
        assert!(check(&bad).is_err());
    }
}
