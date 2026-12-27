//! The studio side of Chop, the suite sampler: a sampler channel with Chop on it
//! ([`ChannelSrc::Sample`]'s `chop`), its value set, presets and face for the catalog, the data
//! (recording and analysis) it plays, and the upgrade of older sampler channels to its Classic
//! mode.
//!
//! # How a Chop channel plays
//!
//! - **Classic at its neutral settings** (every upgraded channel): the channel's own sampler
//!   path, exactly as before, so per-note pan, slides, fine pitch, the tempo-fit stretch, the
//!   channel functions and old slices stay bit-identical. Chop's Classic engine hosts the same
//!   sampler; the built-in path is used while nothing Chop adds is set.
//! - **Slice, Loop, Vocal, or Classic with Chop's face moved**: a [`Chop`] instance hosted like a
//!   plugin instrument (notes and live keys as `InstMsg`s). Its values go over whole through
//!   `Instrument::swap_data` (a move), one automated row through `set_plugin_param(row,
//!   normalized)` (`AutoTarget::PluginInst`). The recording and its analysis ([`ChopData`]:
//!   slices, notes, pitch marks, hits, key, a pre-rendered stretch) are worked out off the audio
//!   thread ([`build_data`]) and handed over the same way; they are worked out again only when
//!   what they depend on changes ([`DataKey`]).

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::catalog::{ParamDef, Preset};
use crate::model::{Channel, ChannelSrc, ChopState, Id, Project};
use crate::processor::{FxData, Instrument};
use crate::sources::Audio;

use super::chop::analysis::{self, SliceBy};
use super::chop::multi;
use super::chop::parts::{self, Parts};
use super::chop::{params as cp, presets as cpre, Chop, ChopData};
use super::kit;
use super::studio::{PresetTags, SuiteFace};

/// The row that picks the mode.
pub const MODE: &str = "mode";
/// Longest zone map a channel may hold (SFZ text).
pub const MAX_MAP_BYTES: usize = 1 << 20;

/// The parameter table.
pub fn table() -> &'static [ParamDef] {
    cp::params()
}

/// The Chop state of a sampler channel, if Chop is on it.
pub fn chop_state(c: &Channel) -> Option<&ChopState> {
    match &c.src {
        ChannelSrc::Sample { chop, .. } => chop.as_ref(),
        _ => None,
    }
}

pub fn chop_state_mut(c: &mut Channel) -> Option<&mut Option<ChopState>> {
    match &mut c.src {
        ChannelSrc::Sample { chop, .. } => Some(chop),
        _ => None,
    }
}

fn value(v: &ChopState, row: usize) -> f32 {
    let d = &table()[row];
    kit::sanitize_one(d, v.params.get(d.id).copied().unwrap_or(d.def) as f32)
}

/// Rows Chop's Classic engine reads on top of the hosted sampler: at their defaults the channel
/// plays exactly as the sampler alone.
const CLASSIC_ROWS: [usize; 10] =
    [cp::START, cp::PITCH, cp::TUNE, cp::SNAP, cp::TRIGGER_ROW, cp::TONE, cp::ERA_ROW, cp::GAIN, cp::PAN, cp::FORMANT];

/// Whether `v` plays a Chop instance (Slice, Loop, Vocal, or Classic with a face row moved);
/// `false`: the channel's own sampler path plays.
pub fn is_full(v: &ChopState) -> bool {
    let mode = kit::choice(value(v, cp::MODE), cp::MODES.len());
    plays_map(v, mode)
        || !matches!(mode, cp::MODE_CLASSIC | cp::MODE_MULTI)
        || CLASSIC_ROWS.iter().any(|&r| f64::from(value(v, r)) != table()[r].def)
}

/// Multi with a zone map (in any part) plays the maps (Multi without one plays the recording as
/// Classic).
fn plays_map(v: &ChopState, mode: usize) -> bool {
    mode == cp::MODE_MULTI && v.multi.as_deref().is_some_and(parts::has_zones)
}

/// Whether the keys of sampler channel `c` pick slices of the recording instead of pitches.
pub fn keys_are_slices(c: &Channel) -> bool {
    let ChannelSrc::Sample { slices, chop, .. } = &c.src else { return false };
    let Some(v) = chop else { return !slices.is_empty() };
    match kit::choice(value(v, cp::MODE), cp::MODES.len()) {
        cp::MODE_SLICE => true,
        mode @ (cp::MODE_CLASSIC | cp::MODE_MULTI) => !slices.is_empty() && !plays_map(v, mode),
        _ => false,
    }
}

/// The project sources channel `c`'s zone maps play, every part's (none without a map).
pub fn multi_sources(c: &Channel) -> Vec<Id> {
    chop_state(c).and_then(|v| v.multi.as_deref()).map(parts::sources).unwrap_or_default()
}

/// A source left the project: a zone map that plays it goes. A single map takes the Multi with
/// it (the channel plays its own recording again); with parts, that part keeps its settings and
/// has no zones. `true` when one went.
pub fn drop_source(c: &mut Channel, id: Id) -> bool {
    if !multi_sources(c).contains(&id) {
        return false;
    }
    let Some(Some(v)) = chop_state_mut(c) else { return false };
    let Some(m) = v.multi.as_deref_mut() else { return false };
    let plays = |t: &str| !t.trim().is_empty() && super::chop::multi::sources(t).is_ok_and(|s| s.contains(&id));
    if m.parts.is_empty() {
        return v.multi.take().is_some();
    }
    if plays(&m.sfz) {
        m.sfz.clear();
    }
    for p in m.parts.iter_mut().filter(|p| plays(&p.sfz)) {
        p.sfz.clear();
    }
    true
}

/// The mixer insert (by index in `p`) each part of channel `c`'s Multi plays into when the part
/// has its own output ([`crate::model::ChopPartSet::out`]), as the host routes Chop's extra
/// outputs (part `i` is extra output `i`); `None` for a part on Main, one whose insert is gone,
/// and every channel that plays no Chop instance with parts.
pub fn part_outs(c: &Channel, p: &Project) -> [Option<u32>; crate::processor::MAX_AUX_OUTS] {
    let mut o = [None; crate::processor::MAX_AUX_OUTS];
    let Some(m) = full(c).and_then(|v| v.multi.as_deref()) else { return o };
    let sets = std::iter::once(&m.part).chain(m.parts.iter().map(|x| &x.set));
    for (slot, s) in o.iter_mut().zip(sets) {
        *slot = s.out.and_then(|id| p.inserts.iter().position(|x| x.id == id)).map(|k| k as u32);
    }
    o
}

/// The mixer inserts (by id) channel `c`'s Multi parts play into on their own outputs.
pub fn part_out_ids(c: &Channel) -> impl Iterator<Item = Id> + '_ {
    chop_state(c)
        .and_then(|v| v.multi.as_deref())
        .into_iter()
        .flat_map(|m| std::iter::once(&m.part).chain(m.parts.iter().map(|x| &x.set)))
        .filter_map(|s| s.out)
}

/// Insert `id` left the mixer: every part of channel `c`'s Multi that played into it plays on
/// Main again. `true` when one did.
pub fn drop_part_outs(c: &mut Channel, id: Id) -> bool {
    let Some(Some(v)) = chop_state_mut(c) else { return false };
    let Some(m) = v.multi.as_deref_mut() else { return false };
    let mut hit = false;
    for s in std::iter::once(&mut m.part).chain(m.parts.iter_mut().map(|x| &mut x.set)) {
        if s.out == Some(id) {
            s.out = None;
            hit = true;
        }
    }
    hit
}

/// The Chop state of a channel that plays a Chop instance; `None` for every other channel.
pub fn full(c: &Channel) -> Option<&ChopState> {
    chop_state(c).filter(|v| is_full(v))
}

/// The values `v` stands for, in row order (saved values by row id, defaults for the rest, each
/// made safe); with `p`, the song's key and scale in the song rows when the song has a key.
pub fn values(v: &ChopState, p: Option<&Project>) -> Vec<f32> {
    let mut x: Vec<f32> = (0..table().len()).map(|r| value(v, r)).collect();
    if let Some(k) = p.and_then(|p| p.key) {
        x[cp::SONG_KEY_ROW] = f32::from(k.min(11));
        if let Some(i) = p.and_then(|p| cp::SCALE_IDS.iter().position(|&s| s == p.scale)) {
            x[cp::SCALE_ROW] = i as f32;
        }
    }
    x
}

/// `v` (from [`values`]) as the box [`Chop::swap_data`] takes. Off the audio thread.
pub fn values_data(v: &[f32]) -> FxData {
    let mut b = kit::values_box::<{ cp::COUNT }>(table());
    let n = v.len().min(cp::COUNT);
    b[..n].copy_from_slice(&v[..n]);
    b
}

/// What a channel's [`ChopData`] depends on: when it changes, the data is worked out again.
#[derive(Clone, Debug, PartialEq)]
pub struct DataKey {
    source: Id,
    /// Mode class (0 hosted sampler, 1 analysed), slice-by, sensitivity, grid, even count, loop
    /// length, stretch, and for a stretch variant the tempo (bits, so equality is exact).
    rows: Vec<u64>,
    sampler: String,
    slices: Vec<u32>,
    root: u8,
    /// Multi's zone maps (every part's), when it plays them.
    maps: Vec<String>,
    /// Whether each part's zones play at their recordings' level ([`crate::model::ChopMulti::part_unity`]):
    /// built into the part's map, so a change rebuilds it.
    unity: Vec<bool>,
    /// Multi's part settings: a change of these alone goes over as [`Parts`], the maps stay.
    parts: Parts,
    /// How the maps are held ([`DataKey::held`]): Stream mode, Purge's keys, recordings on disk.
    held: Vec<u64>,
}

impl DataKey {
    /// The same data apart from Multi's part settings (those alone changed).
    pub fn same_data(&self, o: &DataKey) -> bool {
        self.source == o.source
            && self.rows == o.rows
            && self.sampler == o.sampler
            && self.slices == o.slices
            && self.root == o.root
            && self.maps == o.maps
            && self.unity == o.unity
            && self.held == o.held
    }

    /// The part settings as the box [`Chop::swap_data`] takes. Off the audio thread.
    pub fn parts_data(&self) -> FxData {
        Box::new(self.parts)
    }

    /// The key with how its maps are held: `plan` and how many of their recordings are on disk
    /// (a recording moving to its stream file rebuilds a map that may stream, to stream it from
    /// the file; with Stream Off the map already holds what the file holds).
    pub fn held(mut self, plan: &multi::Plan, on_disk: usize) -> Self {
        if self.maps.iter().all(|m| m.trim().is_empty()) {
            return self;
        }
        let mode = match plan.stream {
            crate::model::StreamMode::Auto => 0,
            crate::model::StreamMode::On => 1,
            crate::model::StreamMode::Off => 2,
        };
        let on_disk = if plan.stream == crate::model::StreamMode::Off { 0 } else { on_disk as u64 };
        self.held = vec![mode, on_disk];
        if let Some(k) = &plan.keep {
            let mut w = [0u64; 2];
            for (i, _) in k.iter().enumerate().filter(|(_, on)| **on) {
                w[i / 64] |= 1 << (i % 64);
            }
            self.held.extend([1, w[0], w[1]]);
            // each part keeps the keys the song's reach through its key range and transpose
            for q in &self.parts.p[..self.parts.n] {
                self.held.extend([q.lokey as u64, q.hikey as u64, q.transpose as i64 as u64]);
            }
        }
        self
    }
}

/// The keys channel `c` plays in `p` (what Purge keeps): every note of its patterns (muted ones
/// too: unmuting one must not wait for a load) with its Scale and Chord, an arpeggio's octaves above
/// them, inside its key range. Every key when a Keystone plays it (Keystone writes its notes as it plays).
pub fn song_keys(p: &Project, c: &Channel) -> Box<[bool; 128]> {
    let mut k = Box::new([false; 128]);
    if p.stin.keystone.contains_key(&c.id) {
        k.fill(true);
        return k;
    }
    let f = &crate::chanfunc::resolved(p, c);
    let octaves = if f.arp.mode != 0 { f.arp.range.clamp(1, 4) } else { 1 };
    for n in p.patterns.iter().flat_map(|pt| pt.notes.iter()).filter(|n| n.ch == c.id) {
        for &(key, _) in crate::chanfunc::voice(f, n.p.unwrap_or(c.root), 1.0).as_slice() {
            for o in 0..octaves {
                let x = key as usize + 12 * o as usize;
                if x <= 127 && (f.key_lo..=f.key_hi).contains(&(x as u8)) {
                    k[x] = true;
                }
            }
        }
    }
    k
}

/// How channel `c`'s zone map is held: its Stream mode, and with Purge on the keys of
/// [`song_keys`] plus `live` (keys played notes asked for since the last purge, bit `k` of word
/// `k / 64`). `offline`: for a bounce.
pub fn plan(p: &Project, c: &Channel, live: &[u64; 2], offline: bool) -> multi::Plan {
    let m = chop_state(c).and_then(|v| v.multi.as_deref());
    let keep = m.filter(|m| m.purge).map(|_| {
        let mut k = song_keys(p, c);
        for (i, on) in k.iter_mut().enumerate() {
            *on |= live[i / 64] >> (i % 64) & 1 == 1;
        }
        k
    });
    multi::Plan { stream: m.map_or(crate::model::StreamMode::Auto, |m| m.stream), keep, offline }
}

fn hosted(mode: usize) -> bool {
    matches!(mode, cp::MODE_CLASSIC | cp::MODE_MULTI)
}

/// Loop's Tonal and Studio stretches play a pre-rendered variant.
fn wants_variant(v: &[f32]) -> bool {
    kit::choice(v[cp::MODE], cp::MODES.len()) == cp::MODE_LOOP
        && matches!(kit::choice(v[cp::STRETCH_ROW], cp::STRETCH.len()), cp::ST_TONAL | cp::ST_STUDIO)
}

/// The key of channel `c`'s data for values `v` at tempo `bpm`; `None` for a channel that is not
/// a sampler.
pub fn data_key(c: &Channel, v: &[f32], bpm: f64) -> Option<DataKey> {
    let ChannelSrc::Sample { source, sampler, slices, chop } = &c.src else { return None };
    let mode = kit::choice(v[cp::MODE], cp::MODES.len());
    let (maps, unity, parts) = match chop.as_ref().filter(|st| plays_map(st, mode)).and_then(|st| st.multi.as_deref()) {
        Some(m) => {
            let maps: Vec<String> = parts::maps(m).map(str::to_owned).collect();
            let unity = (0..maps.len()).map(|i| m.part_unity(i)).collect();
            (maps, unity, Parts::of(m))
        }
        None => (Vec::new(), Vec::new(), Parts::default()),
    };
    let mut rows = vec![u64::from(!hosted(mode))];
    if !hosted(mode) {
        rows.extend([cp::SLICE_BY_ROW, cp::SENS, cp::BEAT_GRID, cp::EVEN_N, cp::LOOP_BEATS].map(|r| u64::from(v[r].to_bits())));
        if wants_variant(v) {
            rows.extend([v[cp::STRETCH_ROW].to_bits().into(), bpm.to_bits()]);
        }
    }
    Some(DataKey {
        source: *source,
        rows,
        sampler: if hosted(mode) { format!("{sampler:?}") } else { String::new() },
        slices: slices.iter().map(|s| s.to_bits()).collect(),
        root: c.root,
        maps,
        unity,
        parts,
        held: Vec::new(),
    })
}

/// Beat grid choices in beats ("1 bar", "1/2", "1/4", "1/8", "1/16", "1/32").
const GRID_BEATS: [f64; 6] = [4.0, 2.0, 1.0, 0.5, 0.25, 0.125];

/// Works out what channel `c` plays with values `v` from its recording `audio` (off the audio
/// thread; slicing and pitch analysis take a moment on a long file): Classic and Multi host the
/// channel's sampler with its settings and old slices; Slice and Vocal slice by the Slice-by row
/// (Manual uses the channel's old slice points); Loop also renders its Tonal / Studio variant at
/// `bpm`. `peak_db`: the file's peak, for the sampler's normalise.
pub fn build_data(c: &Channel, audio: Arc<Audio>, v: &[f32], bpm: f64, peak_db: Option<f32>) -> ChopData {
    build_data_with(c, audio, v, bpm, peak_db, &|_| None).unwrap_or_default()
}

/// [`build_data`] with the project's recordings at hand (`source(id)`), for Multi's zone map:
/// `None` while a recording the map plays is not loaded yet (a later sync builds it). A map that
/// cannot play (a refused recording) plays nothing rather than wrong.
pub fn build_data_with(
    c: &Channel,
    audio: Arc<Audio>,
    v: &[f32],
    bpm: f64,
    peak_db: Option<f32>,
    source: &dyn Fn(Id) -> Option<Arc<Audio>>,
) -> Option<ChopData> {
    build_data_held(c, audio, v, bpm, peak_db, &multi::Plan::default(), &|id| source(id).map(multi::Recording::Audio))
}

/// [`build_data_with`] with a zone map held as `plan` says (Stream mode, Purge), its recordings
/// decoded or on disk (`source(id)`).
pub fn build_data_held(
    c: &Channel,
    audio: Arc<Audio>,
    v: &[f32],
    bpm: f64,
    peak_db: Option<f32>,
    plan: &multi::Plan,
    source: &dyn Fn(Id) -> Option<multi::Recording>,
) -> Option<ChopData> {
    let ChannelSrc::Sample { sampler, slices, chop, .. } = &c.src else { return Some(ChopData::from_audio(audio)) };
    let mode = kit::choice(v[cp::MODE], cp::MODES.len());
    if let Some(m) = chop.as_ref().filter(|st| plays_map(st, mode)).and_then(|st| st.multi.as_deref()) {
        return match parts::build_held(m, plan, source) {
            Ok(Some(built)) => Some(ChopData::from_parts(Some(audio), built, Parts::of(m))),
            Ok(None) => None,
            Err(_) => Some(ChopData::default()),
        };
    }
    Some(build_plain(sampler, slices, c.root, audio, v, bpm, peak_db))
}

fn build_plain(
    sampler: &crate::model::SamplerState,
    slices: &[f32],
    root: u8,
    audio: Arc<Audio>,
    v: &[f32],
    bpm: f64,
    peak_db: Option<f32>,
) -> ChopData {
    let mode = kit::choice(v[cp::MODE], cp::MODES.len());
    if hosted(mode) {
        return ChopData::from_sampler(audio, sampler, slices, root, peak_db);
    }
    let frames = audio.frames;
    let by = match kit::choice(v[cp::SLICE_BY_ROW], cp::SLICE_BY.len()) {
        0 => SliceBy::Transient(v[cp::SENS] / 100.0),
        1 => SliceBy::Beat { grid: GRID_BEATS[kit::choice(v[cp::BEAT_GRID], GRID_BEATS.len())], beats: f64::from(v[cp::LOOP_BEATS]) },
        2 => SliceBy::Even(v[cp::EVEN_N].round().max(1.0) as usize),
        3 => {
            SliceBy::Manual(slices.iter().map(|s| (s.clamp(0.0, 1.0) * frames as f32) as usize).filter(|&f| f > 0 && f < frames).collect())
        }
        4 => SliceBy::Syllable,
        _ => SliceBy::Markers(Vec::new()),
    };
    let mut d = analysis::analyze(audio, &by, f64::from(v[cp::LOOP_BEATS]));
    if d.slices.len() > super::chop::data::MAX_SLICES {
        d.slices.truncate(super::chop::data::MAX_SLICES);
    }
    if wants_variant(v) {
        let studio = kit::choice(v[cp::STRETCH_ROW], cp::STRETCH.len()) == cp::ST_STUDIO;
        if let Ok(var) = analysis::render_variant(&d, d.beats(v[cp::LOOP_BEATS]), bpm, 0.0, studio) {
            d.variant = Some(var);
        }
    }
    if d.check().is_err() {
        // a recording Chop refuses (non-finite or over +24 dBFS) plays nothing rather than wrong
        return ChopData::default();
    }
    d
}

/// A ready instance for channel `chan` (off the audio thread): values and data in before
/// `prepare`.
pub fn create(v: &[f32], data: ChopData, sr: f32, max_block: usize) -> Box<dyn Instrument> {
    let mut x = Chop::new();
    x.set_values(v);
    let _ = x.set_data(data);
    x.prepare(sr, max_block);
    Box::new(x)
}

/// What a saved Chop state may hold: known row ids, finite values.
pub fn check(v: &ChopState) -> Result<(), String> {
    if v.input.is_some() {
        return Err("only Grove's Audio in listens to an insert".into());
    }
    for (k, x) in &v.params {
        if cp::index_of(k).is_none() {
            return Err(format!("Chop has no parameter `{k}`"));
        }
        if !x.is_finite() {
            return Err(format!("Chop parameter `{k}` must be a number"));
        }
    }
    if v.preset.is_some_and(|i| i as usize >= cpre::PRESETS.len()) {
        return Err("Chop preset index out of range".into());
    }
    if let Some(m) = &v.multi {
        if parts::maps(m).map(str::len).sum::<usize>() > MAX_MAP_BYTES {
            return Err("Chop's zone map is too long".into());
        }
        parts::check(m).map_err(|e| format!("Chop's zone map: {e}"))?;
    }
    Ok(())
}

/// Loads factory preset `index` into `v`. `false` when there is none.
pub fn load_preset(v: &mut ChopState, index: usize) -> bool {
    let Some(p) = cpre::PRESETS.get(index) else { return false };
    let mut x = vec![0.0f32; cp::COUNT];
    if kit::preset_values(table(), p, &mut x).is_err() {
        return false;
    }
    v.params = table().iter().zip(&x).filter(|(d, x)| f64::from(**x) != d.def).map(|(d, x)| (d.id.to_owned(), f64::from(*x))).collect();
    v.preset = Some(index as u32);
    true
}

/// The presets as the catalog lists them: each one's overrides on top of the defaults.
pub fn presets() -> Vec<Preset> {
    cpre::PRESETS
        .iter()
        .map(|p| Preset { name: p.name, params: p.values.iter().map(|(k, v)| (*k, f64::from(*v))).collect(), bands: None })
        .collect()
}

/// Each mode's eight big controls (Slice, Multi, Classic, Loop, Vocal), in table rows.
const FACES: [[usize; 8]; 5] = [
    [cp::START, cp::SLICE_BY_ROW, cp::PITCH, cp::FORMANT, cp::PLAY_ROW, cp::ROLL_ROW, cp::SNAP, cp::ERA_ROW],
    [cp::PITCH, cp::LAYER, cp::TONE, cp::GAIN, cp::RR_ROW, cp::MORPH, cp::SNAP, cp::ERA_ROW],
    [cp::START, cp::PITCH, cp::TUNE, cp::SNAP, cp::TRIGGER_ROW, cp::TONE, cp::ERA_ROW, cp::GAIN],
    [cp::STRETCH_ROW, cp::LOOP_START_ROW, cp::LOOP_BEATS, cp::KEY_FOLLOW, cp::SRC_KEY_ROW, cp::PITCH, cp::ERA_ROW, cp::GAIN],
    [cp::SLICE_BY_ROW, cp::KEY_FIT, cp::CHARACTER, cp::SPREAD, cp::PITCH_RANGE, cp::FORMANT_RANGE, cp::THROW, cp::DENSITY],
];

const TIPS: [(usize, &str); 13] = [
    (cp::START, "Where in the recording each hit starts"),
    (cp::SNAP, "Left: tighter, punchier hits. Right: softer, swelling ones"),
    (cp::ERA_ROW, "The sound of an old sampler"),
    (cp::ROLL_ROW, "Hold a key to roll the slice"),
    (cp::KEY_FIT, "Each hit snapped to the song's key"),
    (cp::CHARACTER, "Formant and pitch together: smaller or bigger voice"),
    (cp::THROW, "Sends word ends to an echo"),
    (cp::STRETCH_ROW, "How the loop follows the tempo"),
    (cp::RR_ROW, "Multi: which of a key's recordings plays next"),
    (cp::VEL_AMT, "How much how hard you play counts"),
    (cp::MORPH, "Multi: notes between two recorded loudnesses turn smoothly into the louder one"),
    (cp::LAYER, "Multi: picks which layer of zones plays, when the map's layers follow this knob"),
    (cp::INTERP_ROW, "How smoothly recordings are read when played away from their pitch: Eco is lightest, Best is cleanest"),
];

pub fn face() -> SuiteFace {
    let t = table();
    let ids = |rows: &[usize; 8]| rows.map(|r| t[r].id);
    SuiteFace {
        mode: Some(MODE),
        faces: FACES.iter().map(ids).collect(),
        tips: TIPS.iter().map(|&(r, s)| (t[r].id, s)).collect(),
        presets: cpre::PRESETS.iter().map(|p| PresetTags { tags: p.tags, start_here: p.start_here }).collect(),
        sub: None,
        hidden: Vec::new(),
    }
}

/// A preset that plays a factory instrument: the app loads the instrument (`chop_kit_load`) with
/// the preset's values.
#[derive(serde::Serialize)]
pub struct KitPreset {
    pub preset: usize,
    pub kit: &'static str,
    /// The instrument's name (a loaded map's `from`).
    pub name: &'static str,
}

/// Chop in the catalog: its table, presets and face, and which presets play a factory instrument.
#[derive(serde::Serialize)]
pub struct ChopCatalog {
    pub params: &'static [ParamDef],
    pub presets: Vec<Preset>,
    pub face: SuiteFace,
    pub kits: Vec<KitPreset>,
}

pub fn catalog() -> ChopCatalog {
    let kits = (0..cpre::PRESETS.len())
        .filter_map(|i| {
            let k = super::chop::kits::kit(cpre::kit_of(i)?)?;
            Some(KitPreset { preset: i, kit: k.id, name: k.name })
        })
        .collect();
    ChopCatalog { params: table(), presets: presets(), face: face(), kits }
}

// ------------------------------------------------------------------ upgrade of older channels

/// Puts Chop on a sampler channel in its Classic mode: the channel plays its sampler exactly as
/// before, and "Restore original sound" takes Chop off again. `false` when Chop is already on or
/// the channel is not a sampler.
pub fn upgrade(c: &mut Channel) -> bool {
    match chop_state_mut(c) {
        Some(s @ None) => {
            *s = Some(ChopState {
                params: BTreeMap::from([(MODE.to_owned(), cp::MODE_CLASSIC as f64)]),
                preset: None,
                layer_b: None,
                multi: None,
                input: None,
                ..Default::default()
            });
            true
        }
        _ => false,
    }
}

/// "Restore original sound": Chop off, the sampler alone. `false` when Chop was not on.
pub fn restore(c: &mut Channel) -> bool {
    chop_state_mut(c).is_some_and(|s| s.take().is_some())
}

/// Opens every sampler channel of `p` in Chop's Classic mode ([`upgrade`]); how many.
pub fn upgrade_project(p: &mut Project) -> usize {
    p.channels.iter_mut().map(upgrade).filter(|&u| u).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_loads_round_trips_and_classic_is_the_sampler_path() {
        for (i, p) in cpre::PRESETS.iter().enumerate() {
            let mut v = ChopState::default();
            assert!(load_preset(&mut v, i), "{}", p.name);
            check(&v).unwrap();
            let mut want = vec![0.0; cp::COUNT];
            kit::preset_values(table(), p, &mut want).unwrap();
            assert_eq!(values(&v, None), want, "{}", p.name);
        }
        let mut c = Channel::sampler(5, "S", "#fff", 1);
        assert!(upgrade(&mut c));
        assert!(!upgrade(&mut c), "once");
        assert!(full(&c).is_none(), "an upgraded channel plays its own sampler path");
        let s = chop_state_mut(&mut c).unwrap().as_mut().unwrap();
        s.params.insert("snap".into(), -30.0);
        assert!(full(&c).is_some(), "a moved face row plays the Chop instance");
        assert!(restore(&mut c));
        assert!(chop_state(&c).is_none());
        let f = face();
        assert_eq!(f.faces.len(), cp::MODES.len());
        assert_eq!(f.presets.len(), cpre::PRESETS.len());
    }

    #[test]
    fn data_is_worked_out_again_only_when_what_it_reads_changes() {
        let mut c = Channel::sampler(5, "S", "#fff", 1);
        let mut v = values(&ChopState::default(), None);
        let k = data_key(&c, &v, 120.0).unwrap();
        v[cp::PITCH] = 7.0;
        assert_eq!(data_key(&c, &v, 120.0).unwrap(), k, "a pitch change keeps the slices");
        assert_eq!(data_key(&c, &v, 128.0).unwrap(), k, "Slice ignores the tempo");
        v[cp::SENS] = 80.0;
        assert_ne!(data_key(&c, &v, 120.0).unwrap(), k);
        c.root = 48;
        assert_ne!(data_key(&c, &v, 120.0), Some(k));
    }
}
