//! The studio side of the suite effects (Forge, Expanse, Lens, Contour, Grip, Carve, Crest, Gyre,
//! Lyric): their tables by effect kind,
//! the value set a project's [`Fx`] stands for, presets for the catalog, latency, and the
//! upgrade of older effects to their Classic voices.
//!
//! A suite table is longer than [`crate::processor::MAX_PARAMS`], so its values do not ride in
//! a `ParamBlock`. The project keeps them by row id in [`Fx::params`] like any built-in effect;
//! the engine builds the whole set off the audio thread ([`values`]), boxes it ([`values_data`])
//! and hands it over through [`crate::processor::Processor::swap_data`] (the same delivery as
//! Warp's maps). One row's automation goes through `set_plugin_param(row, normalized)`.

use std::collections::BTreeMap;

use crate::catalog::{self, ParamDef, Preset};
use crate::model::{Fx, FxKind, Project};
use crate::processor::{FxData, ParamBlock};

use super::kit::{self, SuitePreset};
use super::{carve, contour, crest, expanse, forge, grip, grove, gyre, lens, lyric};

/// The parameter table of a suite effect; `None` for every other kind.
pub fn table(kind: FxKind) -> Option<&'static [ParamDef]> {
    match kind {
        FxKind::Forge => Some(forge::params::table()),
        FxKind::Expanse => Some(expanse::params::PARAMS),
        FxKind::Lens => Some(&lens::params::TABLE),
        FxKind::Contour => Some(&contour::params::PARAMS),
        FxKind::Grip => Some(grip::params::table()),
        FxKind::Carve => Some(carve::params::PARAMS),
        FxKind::Crest => Some(crest::params::table()),
        FxKind::Gyre => Some(gyre::params::PARAMS),
        FxKind::Lyric => Some(lyric::params::table()),
        FxKind::Grove => Some(grove::params::table()),
        _ => None,
    }
}

/// The factory presets of a suite effect, in browser order.
pub fn suite_presets(kind: FxKind) -> &'static [SuitePreset] {
    match kind {
        FxKind::Forge => forge::presets::PRESETS,
        FxKind::Expanse => expanse::presets::PRESETS,
        FxKind::Lens => lens::params::PRESETS,
        FxKind::Contour => contour::presets::PRESETS,
        FxKind::Grip => grip::presets::PRESETS,
        FxKind::Carve => carve::presets::PRESETS,
        FxKind::Crest => crest::presets::PRESETS,
        FxKind::Gyre => gyre::presets::PRESETS,
        FxKind::Lyric => lyric::presets::PRESETS,
        FxKind::Grove => grove_insert_presets(),
        _ => &[],
    }
}

/// Grove's presets for an insert: its Audio in ones (an insert runs Audio in only).
fn grove_insert_presets() -> &'static [SuitePreset] {
    static P: std::sync::OnceLock<Vec<SuitePreset>> = std::sync::OnceLock::new();
    P.get_or_init(|| {
        let audio_in = grove::params::MODE_AUDIO_IN as f32;
        grove::presets::PRESETS.iter().filter(|p| p.values.iter().any(|&(k, v)| k == "mode" && v == audio_in)).copied().collect()
    })
}

/// What the studio's suite face needs beyond the table and the presets (the catalog's `suite`).
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuiteFace {
    /// The row that switches modes (its options name them); `None` for a device with one face.
    pub mode: Option<&'static str>,
    /// Each mode's eight big controls (row ids), in mode order; one entry without modes.
    pub faces: Vec<[&'static str; 8]>,
    /// Plain-words tooltips of face controls, by row id.
    pub tips: BTreeMap<&'static str, &'static str>,
    /// Per preset, in catalog order: its browser tags and whether it is in "Start here".
    pub presets: Vec<PresetTags>,
    /// A mode whose face depends on another row (Grip's Legacy: the old effect it runs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub: Option<SubFaces>,
    /// Rows the panel leaves out: the engine fills them (the song's key, scale, drop, chord)
    /// or they only play elsewhere (Grove's voice rows on an insert, which runs Audio in only).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<&'static str>,
}

/// The faces of mode `at`, picked by row `row`'s value (one list of row ids per option).
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubFaces {
    pub at: usize,
    pub row: &'static str,
    pub faces: Vec<Vec<&'static str>>,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetTags {
    pub tags: &'static [&'static str],
    pub start_here: bool,
}

/// The face of a suite effect; `None` for every other kind.
pub fn face(kind: FxKind) -> Option<SuiteFace> {
    let t = table(kind)?;
    let ids = |rows: &[usize; 8]| rows.map(|r| t[r].id);
    let (mode, faces, tips): (Option<&'static str>, Vec<[&'static str; 8]>, BTreeMap<&'static str, &'static str>) = match kind {
        FxKind::Forge => {
            (Some("mode"), forge::params::FACE.iter().map(ids).collect(), forge::params::TIPS.iter().map(|&(r, s)| (t[r].id, s)).collect())
        }
        FxKind::Expanse => (
            Some("mode"),
            expanse::params::FACES.iter().map(ids).collect(),
            (0..t.len()).filter_map(|r| expanse::params::tooltip(r).map(|s| (t[r].id, s))).collect(),
        ),
        FxKind::Lens => (None, vec![ids(&[0, 1, 2, 3, 4, 5, 6, 7])], BTreeMap::new()),
        FxKind::Contour => (
            Some("mode"),
            contour::params::FACES.iter().map(ids).collect(),
            contour::params::TIPS.iter().map(|&(r, s)| (t[r].id, s)).collect(),
        ),
        FxKind::Grip => {
            (Some("mode"), grip::params::FACE.iter().map(ids).collect(), grip::params::TIPS.iter().map(|&(r, s)| (t[r].id, s)).collect())
        }
        // the eight big controls follow the selected band (band 1's rows), in every mode
        FxKind::Carve => (Some("mode"), vec![ids(&[0, 1, 2, 3, 4, 5, 6, 7]); carve::params::MODE_LEGACY], carve_tips(t)),
        FxKind::Crest => (Some("mode"), crest::params::FACE.iter().map(ids).collect(), crest_tips(t)),
        FxKind::Gyre => (
            Some("mode"),
            gyre::params::FACES.iter().map(ids).collect(),
            (0..t.len()).filter_map(|r| gyre::params::tooltip(r).map(|s| (t[r].id, s))).collect(),
        ),
        // Legacy's face is its sub-face (which old effect and its rows), as Grip's
        FxKind::Lyric => (
            Some("mode"),
            lyric::params::FACES[..lyric::params::MODE_LEGACY].iter().map(ids).collect(),
            lyric::params::TIPS.iter().map(|&(r, s)| (t[r].id, s)).collect(),
        ),
        // the Terrarium's eight macros, read as Audio in's (an insert has no other mode)
        FxKind::Grove => (
            None,
            vec![ids(&[0, 1, 2, 3, 4, 5, 6, 7])],
            (0..8).map(|r| (t[r].id, grove::params::tooltip(r))).filter(|(_, s)| !s.is_empty()).collect(),
        ),
        _ => return None,
    };
    let sub = match kind {
        // Grip's Legacy face: the flavour and the old effect's own rows (up to seven)
        FxKind::Grip => Some(SubFaces {
            at: grip::params::MODE_LEGACY,
            row: t[grip::params::LEG].id,
            faces: (0..4)
                .map(|f| {
                    let (at, n) = grip::params::legacy_rows(f);
                    std::iter::once(t[grip::params::LEG].id).chain((at..at + n.min(7)).map(|r| t[r].id)).collect()
                })
                .collect(),
        }),
        // Carve's Legacy runs the old EQ (its bands): the face is the mode switch
        FxKind::Carve => {
            Some(SubFaces { at: carve::params::MODE_LEGACY, row: "mode", faces: vec![vec!["mode"]; carve::params::MODES.len()] })
        }
        // Crest's Legacy runs the old Limiter or Master: the mode and which old device
        FxKind::Crest => Some(SubFaces { at: crest::LEGACY, row: "legacy", faces: vec![vec!["mode", "legacy"]; 2] }),
        // Lyric's Legacy face: which old effect and its own rows (up to seven)
        FxKind::Lyric => Some(SubFaces {
            at: lyric::params::MODE_LEGACY,
            row: t[lyric::params::idx::LEGACY].id,
            faces: (0..lyric::params::LEGACY_NAMES.len())
                .map(|f| {
                    let (at, n) = lyric::params::legacy_rows(f);
                    std::iter::once(t[lyric::params::idx::LEGACY].id).chain((at..at + n.min(7)).map(|r| t[r].id)).collect()
                })
                .collect(),
        }),
        _ => None,
    };
    let presets = suite_presets(kind).iter().map(|p| PresetTags { tags: p.tags, start_here: p.start_here }).collect();
    Some(SuiteFace { mode, faces, tips, presets, sub, hidden: hidden_rows(kind) })
}

/// The rows an insert's panel leaves out (see [`SuiteFace::hidden`]).
pub fn hidden_rows(kind: FxKind) -> Vec<&'static str> {
    let Some(t) = table(kind) else { return Vec::new() };
    let ids: &[&str] = match kind {
        FxKind::Expanse => &["song_key", "song_scale", "song_drop"],
        FxKind::Gyre => &["song_key"],
        // Edit's work happens in the clip pitch editor its panel opens (no second editor)
        FxKind::Lyric => &[
            "song_key",
            "song_scale",
            "song_chord",
            "edit.tool",
            "edit.tidy",
            "edit.drift",
            "edit.wobble",
            "edit.even",
            "edit.snap",
            "edit.ref",
            "edit.ab",
        ],
        FxKind::Lens => &["limited"],
        FxKind::Grove => &["mode", "song_key", "song_scale"],
        _ => &[],
    };
    t.iter().map(|d| d.id).filter(|id| ids.contains(id) || (kind == FxKind::Grove && grove::params::voice_only(id))).collect()
}

/// Carve's face tooltips (plain words), by row id.
fn carve_tips(t: &'static [ParamDef]) -> BTreeMap<&'static str, &'static str> {
    use carve::params::idx;
    [
        (idx::B1_FREQ, "where the band sits"),
        (idx::B1_GAIN, "cut or boost"),
        (idx::B1_Q, "narrow to wide"),
        (idx::B1_MOVE, "fixed, moves with the level, or carves only what pokes out"),
        (idx::B1_PLACE, "both sides, one side, the middle or the edges"),
        (idx::CHARACTER, "clean, or a touch of analog colour"),
    ]
    .iter()
    .map(|&(r, s)| (t[r].id, s))
    .collect()
}

/// Crest's face tooltips (plain words), by row id.
fn crest_tips(t: &'static [ParamDef]) -> BTreeMap<&'static str, &'static str> {
    use crest::params::idx;
    [
        (idx::GAIN, "how much louder"),
        (idx::CEIL, "the highest peak allowed"),
        (idx::STYLE, "how it holds peaks: Thump keeps the kick"),
        (idx::TARGET, "the loudness you aim for"),
        (idx::C_DRIVE, "push into the clipper"),
        (idx::C_SOFT, "hard edge to round"),
        (idx::M_LOUD, "louder or quieter master"),
        (idx::M_GLUE, "holds the mix together"),
        (idx::M_PUNCH, "more or less hit on the drums"),
        (idx::M_LOW, "tighter or fuller low end"),
    ]
    .iter()
    .map(|&(r, s)| (t[r].id, s))
    .collect()
}

/// The presets as the catalog lists them: each one's overrides on top of the defaults.
pub fn presets(kind: FxKind) -> Vec<Preset> {
    suite_presets(kind)
        .iter()
        .map(|p| Preset { name: p.name, params: p.values.iter().map(|(k, v)| (*k, f64::from(*v))).collect(), bands: None })
        .collect()
}

/// The row index of `id` in `kind`'s table.
pub fn row(kind: FxKind, id: &str) -> Option<usize> {
    table(kind).and_then(|t| kit::index_of(t, id))
}

/// The values `fx` stands for, in row order: its saved values (by row id), defaults for rows it
/// lacks, each made safe for its row; with `p`, the song rows filled from the project (Expanse's
/// drop, key and scale; Lens's master-limiter flag). Empty for a kind that is not a suite one.
pub fn values(fx: &Fx, p: Option<&Project>) -> Vec<f32> {
    let Some(t) = table(fx.kind) else { return Vec::new() };
    let mut v: Vec<f32> = t.iter().map(|d| kit::sanitize_one(d, fx.params.get(d.id).copied().unwrap_or(d.def) as f32)).collect();
    if fx.kind == FxKind::Grove {
        // an insert runs Audio in only
        v[grove::params::r(grove::params::R::Mode)] = grove::params::MODE_AUDIO_IN as f32;
    }
    if let Some(p) = p {
        match fx.kind {
            FxKind::Expanse => {
                use expanse::params::idx;
                v[idx::SONG_KEY] = song_key(p);
                v[idx::SONG_SCALE] = if is_minor(p.scale) { 1.0 } else { 0.0 };
                v[idx::SONG_DROP] = song_drop(p) as f32;
            }
            FxKind::Gyre => v[gyre::params::idx::SONG_KEY] = song_key(p),
            // as `catalog::param_block_in` gives the old Vocoder (Legacy plays it from these rows)
            FxKind::Lyric => {
                use lyric::params::idx;
                v[idx::SONG_KEY] = song_key(p);
                v[idx::SONG_SCALE] = p.scale.min(crate::pitch::LAST_SCALE) as f32 + 1.0;
            }
            FxKind::Grove => {
                use grove::params::{r, R};
                v[r(R::SongKey)] = song_key(p);
                v[r(R::SongScale)] = p.scale.min(crate::pitch::LAST_SCALE) as f32;
            }
            FxKind::Lens => {
                let limited = p
                    .inserts
                    .first()
                    .is_some_and(|m| m.fx.iter().any(|f| !f.bypass && matches!(f.kind, FxKind::Limit | FxKind::Master | FxKind::Crest)));
                v[t.len() - 1] = if limited { 1.0 } else { 0.0 };
            }
            _ => {}
        }
    }
    v
}

/// Forge's Morph B side as a value set (`Some(None)`: a Forge with nothing stored; `None`:
/// not a Forge). The stored rows over the defaults, filled from the song like the A side.
pub fn morph_values(fx: &Fx, p: &Project) -> Option<Option<Vec<f32>>> {
    if fx.kind != FxKind::Forge {
        return None;
    }
    Some(fx.morph.as_ref().map(|m| {
        let b = Fx { params: m.clone(), morph: None, original: None, ..fx.clone() };
        values(&b, Some(p))
    }))
}

/// What hands Forge its Morph B side (`swap_data`): the snapshot, or the clear.
pub fn morph_data(b: Option<&[f32]>) -> FxData {
    match b {
        Some(v) => {
            let mut arr = Box::new([0.0f32; forge::params::N]);
            let n = v.len().min(forge::params::N);
            arr[..n].copy_from_slice(&v[..n]);
            Box::new(forge::MorphB(arr))
        }
        None => Box::new(forge::MorphClear),
    }
}

/// The song key for a device that takes it by method (Forge, Contour, Carve), sent again when
/// the song's key or scale changes; `None` for the others.
pub fn song_data(kind: FxKind, p: &Project) -> Option<kit::SongData> {
    matches!(kind, FxKind::Forge | FxKind::Contour | FxKind::Carve).then_some(kit::SongData { key: p.key, scale: p.scale })
}

/// The song key's row value: 0 = none, 1..12 = C..B.
fn song_key(p: &Project) -> f32 {
    p.key.map_or(0.0, |k| f32::from(k.min(11)) + 1.0)
}

/// Whether a project scale id ([`crate::pitch::scale_mask`]) has a minor third.
fn is_minor(scale: u32) -> bool {
    let m = crate::pitch::scale_mask(scale);
    m & 0b1000 != 0 && m & 0b1_0000 == 0
}

/// The drop's beat + 1 (0 = none): the earliest Drop marker, else the loop end (Build's rule).
fn song_drop(p: &Project) -> f64 {
    let first = p
        .markers
        .iter()
        .filter(|m| catalog::is_drop_marker(&m.name) && m.at.is_finite() && m.at >= 0.0)
        .map(|m| m.at)
        .fold(f64::INFINITY, f64::min);
    if first.is_finite() {
        first + 1.0
    } else {
        p.loop_range.as_ref().map_or(0.0, |r| r.b.max(0.0) + 1.0)
    }
}

fn boxed<const N: usize>(v: &[f32], defs: &[ParamDef]) -> FxData {
    let mut b = kit::values_box::<N>(defs);
    let n = v.len().min(N);
    b[..n].copy_from_slice(&v[..n]);
    b
}

/// `v` (from [`values`]) as the box the effect's `swap_data` takes. Off the audio thread.
pub fn values_data(kind: FxKind, v: &[f32]) -> Option<FxData> {
    let t = table(kind)?;
    Some(match kind {
        FxKind::Forge => boxed::<{ forge::params::N }>(v, t),
        FxKind::Expanse => boxed::<{ expanse::params::SLOTS }>(v, t),
        FxKind::Contour => boxed::<{ contour::params::N }>(v, t),
        FxKind::Grip => boxed::<{ grip::params::N }>(v, t),
        FxKind::Carve => boxed::<{ carve::params::SLOTS }>(v, t),
        FxKind::Crest => boxed::<{ crest::params::N }>(v, t),
        FxKind::Gyre => boxed::<{ gyre::params::SLOTS }>(v, t),
        FxKind::Lyric => boxed::<{ lyric::params::N }>(v, t),
        FxKind::Grove => boxed::<{ grove::params::COUNT }>(v, t),
        _ => boxed::<{ lens::params::N }>(v, t),
    })
}

/// A ready device for `fx` in project `p` (off the audio thread): the values in before
/// `prepare`, so it starts in its mode (an upgraded Reverb plays its Classic voice from the
/// first sample), the song tempo and key it reads, then its Classic block. `None` for a kind
/// that is not a suite one.
pub fn create(fx: &Fx, p: &Project, sr: f32, max_block: usize) -> Option<Box<dyn crate::processor::Processor>> {
    create_in(fx, p, sr, max_block, false)
}

/// [`create`] for a live graph (`offline` false) or an offline render (`offline`: Crest leaves
/// its platform preview out). A Carve in Linear phase gets its kernel here, before it plays.
pub fn create_in(fx: &Fx, p: &Project, sr: f32, max_block: usize, offline: bool) -> Option<Box<dyn crate::processor::Processor>> {
    let mut pr: Box<dyn crate::processor::Processor> = match fx.kind {
        FxKind::Forge => {
            let mut f = forge::Forge::default();
            f.set_song_key(p.key);
            // Render quality (`os.render`) applies only to an offline render
            f.set_offline(offline);
            Box::new(f)
        }
        FxKind::Expanse => {
            let mut e = expanse::Expanse::default();
            e.set_tempo(p.bpm);
            Box::new(e)
        }
        FxKind::Lens => Box::new(lens::Lens::default()),
        FxKind::Contour => {
            let mut c = contour::Contour::new();
            c.set_scale(p.key.map(|k| (k, crate::pitch::scale_mask(p.scale))));
            Box::new(c)
        }
        FxKind::Grip => Box::new(grip::Grip::new()),
        FxKind::Carve => {
            let mut c = carve::Carve::new();
            c.set_root_ratio(carve::root_ratio_for(p.key));
            Box::new(c)
        }
        FxKind::Crest => {
            let mut c = crest::Crest::new();
            c.set_offline(offline);
            Box::new(c)
        }
        FxKind::Gyre => Box::new(gyre::Gyre::new()),
        FxKind::Lyric => Box::new(lyric::Lyric::new()),
        FxKind::Grove => {
            let mut g = grove::Grove::new();
            g.set_tempo(p.bpm);
            Box::new(g)
        }
        _ => return None,
    };
    let v = values(fx, Some(p));
    if let Some(data) = values_data(fx.kind, &v) {
        let _ = pr.swap_data(data);
    }
    pr.prepare(sr, max_block);
    if let Some(pb) = classic_block_in(fx, p) {
        pr.set_params(&pb);
    }
    if let Some(k) = linear_kernel(fx.kind, &v, sr) {
        let _ = pr.swap_data(k);
    }
    // an Expanse in Convolve: its impulse response, with the state to run it
    if let Some(k) = ir_data(fx.kind, &v, None, p, sr) {
        let _ = pr.swap_data(k);
    }
    // a Contour on its Classic Warp voice: Warp's maps, as the engine hands them to a Warp
    if let Some(m) = fx.maps.as_ref().filter(|_| fx.kind == FxKind::Contour) {
        let _ = pr.swap_data(Box::new(m.clone()));
    }
    // a Forge with Morph's B side stored
    if let Some(Some(b)) = morph_values(fx, p) {
        let _ = pr.swap_data(morph_data(Some(&b)));
    }
    Some(pr)
}

/// A Carve's linear-phase kernel for values `v` (from [`values`]) at `sr`, designed here (off
/// the audio thread); `None` when it is not in Linear phase or is another kind.
pub fn linear_kernel(kind: FxKind, v: &[f32], sr: f32) -> Option<FxData> {
    (kind == FxKind::Carve).then(|| carve::linear_request_for(v, sr)).flatten().map(|r| carve::linear::design(&r) as FxData)
}

/// The path of the project source an Expanse's `conv.file` names.
fn ir_file(v: &[f32], p: &Project) -> Option<std::path::PathBuf> {
    let id = *v.get(expanse::params::idx::CONV_FILE)?;
    (id >= 1.0).then(|| p.sources.iter().find(|s| s.id == id as u64).map(|s| std::path::PathBuf::from(&s.path))).flatten()
}

/// What an Expanse's values `v` at `sr` need for Convolve (`None` in another mode, or another
/// kind).
fn ir_request(kind: FxKind, v: &[f32], p: &Project, sr: f32) -> Option<expanse::convolve::IrRequest> {
    (kind == FxKind::Expanse).then(|| expanse::convolve::request(v, sr, ir_file(v, p).as_deref())).flatten()
}

/// The stamp of the impulse response an Expanse's values `v` play in Convolve at `sr` (a new
/// kernel is due when it changes); `None` otherwise.
pub fn ir_stamp(kind: FxKind, v: &[f32], p: &Project, sr: f32) -> Option<u64> {
    ir_request(kind, v, p, sr).map(|r| r.stamp())
}

/// An Expanse's Convolve kernel for values `v` at `sr`, built here (off the audio thread); with
/// the state to run it unless `was` (the values the device had) played the same impulse response,
/// whose state it keeps. `None` when not in Convolve, another kind, or the file cannot be read.
pub fn ir_data(kind: FxKind, v: &[f32], was: Option<&[f32]>, p: &Project, sr: f32) -> Option<FxData> {
    let req = ir_request(kind, v, p, sr)?;
    let same = was.and_then(|w| ir_request(kind, w, p, sr)).is_some_and(|w| w.key() == req.key());
    match expanse::convolve::build(&req, !same) {
        Ok(pack) => Some(pack as FxData),
        Err(e) => {
            log::warn!("Expanse Convolve: {e}");
            None
        }
    }
}

/// The kernel stamp of a Carve's values `v` at `sr` in Linear phase (a new kernel is due when it
/// changes); `None` otherwise.
pub fn linear_stamp(kind: FxKind, v: &[f32], sr: f32) -> Option<u64> {
    (kind == FxKind::Carve).then(|| carve::linear_request_for(v, sr).map(|r| (r.res, r.stamp))).flatten().map(|(res, s)| s ^ res as u64)
}

/// Whether a Carve has a dynamic band on that listens to its key (it gives way to that insert).
pub fn carve_ducks_to_key(fx: &Fx) -> bool {
    use carve::params::{row as band_row, BANDS, F_MOVE, F_ON, F_SOURCE, MOVE_DYNAMIC, SRC_KEY};
    if fx.kind != FxKind::Carve {
        return false;
    }
    let v = values(fx, None);
    (0..BANDS).any(|b| {
        v[band_row(b, F_ON)] >= 0.5
            && v[band_row(b, F_MOVE)].round() as usize == MOVE_DYNAMIC
            && v[band_row(b, F_SOURCE)].round() as usize == SRC_KEY
    })
}

/// The old effect a Lyric plays in Legacy (Tune, Voice, Vocal Leveler, Denoiser or Vocoder);
/// `None` in its own modes or for another kind.
pub fn lyric_legacy_kind(fx: &Fx) -> Option<FxKind> {
    use lyric::params::{idx, legacy_kind, LEGACY_NAMES, MODES, MODE_LEGACY};
    if fx.kind != FxKind::Lyric {
        return None;
    }
    let v = values(fx, None);
    (kit::choice(v[idx::MODE], MODES.len()) == MODE_LEGACY).then(|| legacy_kind(kit::choice(v[idx::LEGACY], LEGACY_NAMES.len())))
}

/// Whether the master's last effect is a Crest that dithers: export then skips its own dither.
pub fn master_dithers(p: &Project) -> bool {
    p.inserts
        .first()
        .and_then(|m| m.fx.iter().rev().find(|f| !f.bypass))
        .is_some_and(|f| f.kind == FxKind::Crest && crest::dithers(&values(f, None)))
}

/// Prefix of the rows an Expanse or a Contour keeps for its Classic voices: the old Reverb's
/// parameters as `c.rev.<id>`, the old Delay's as `c.dly.<id>`, the old Pump's, Warp's,
/// Half-Speed's and Filter's as `c.pump.`, `c.warp.`, `c.half.`, `c.flt.` (in [`Fx::params`],
/// beside the table's rows).
pub fn classic_prefix(kind: FxKind) -> Option<&'static str> {
    match kind {
        FxKind::Reverb => Some("c.rev."),
        FxKind::Delay => Some("c.dly."),
        FxKind::Pump => Some("c.pump."),
        FxKind::Warp => Some("c.warp."),
        FxKind::Half => Some("c.half."),
        FxKind::Filter => Some("c.flt."),
        FxKind::Eq => Some("c.eq."),
        FxKind::Limit => Some("c.lim."),
        FxKind::Master => Some("c.mst."),
        FxKind::Chorus => Some("c.cho."),
        FxKind::Phaser => Some("c.pha."),
        FxKind::Stereo => Some("c.st."),
        FxKind::Bloom => Some("c.blm."),
        _ => None,
    }
}

/// The old effects whose blocks a suite device's Classic voices play.
fn classic_kinds(kind: FxKind) -> &'static [FxKind] {
    match kind {
        FxKind::Expanse => &[FxKind::Reverb, FxKind::Delay],
        FxKind::Contour => &[FxKind::Pump, FxKind::Warp, FxKind::Half, FxKind::Filter],
        FxKind::Carve => &[FxKind::Eq],
        FxKind::Crest => &[FxKind::Limit, FxKind::Master],
        FxKind::Gyre => &[FxKind::Chorus, FxKind::Phaser, FxKind::Stereo],
        FxKind::Grove => &[FxKind::Bloom],
        _ => &[],
    }
}

/// The old effect whose block a Classic voice plays now: an Expanse's Reverb in Room, Delay in
/// Echo; a Contour's Pump, Warp, Half-Speed or Filter when its mode's voice row picks one.
pub fn classic_kind(fx: &Fx) -> Option<FxKind> {
    match fx.kind {
        FxKind::Expanse => {
            let mode = fx.params.get("mode").copied().unwrap_or(0.0).round() as usize;
            match mode {
                expanse::params::MODE_ROOM => Some(FxKind::Reverb),
                expanse::params::MODE_ECHO => Some(FxKind::Delay),
                _ => None,
            }
        }
        FxKind::Contour => {
            let v = values(fx, None);
            let mut b = Box::new([0.0f32; contour::params::N]);
            b.copy_from_slice(&v);
            match contour::Engine::of(&b) {
                contour::Engine::Classic(contour::compat::Voice::Pump) => Some(FxKind::Pump),
                contour::Engine::Classic(contour::compat::Voice::Warp) => Some(FxKind::Warp),
                contour::Engine::Classic(contour::compat::Voice::Half) => Some(FxKind::Half),
                contour::Engine::Classic(contour::compat::Voice::Filter) => Some(FxKind::Filter),
                _ => None,
            }
        }
        FxKind::Carve => {
            let v = values(fx, None);
            (kit::choice(v[carve::params::idx::MODE], carve::params::MODES.len()) == carve::params::MODE_LEGACY).then_some(FxKind::Eq)
        }
        FxKind::Crest => {
            let v = values(fx, None);
            (v[crest::params::idx::MODE].round() as usize == crest::LEGACY).then(|| {
                if v[crest::params::idx::LEGACY].round() as usize == crest::legacy::ENGINE_MASTER {
                    FxKind::Master
                } else {
                    FxKind::Limit
                }
            })
        }
        // Gyre's Classic voice in Chorus, Phase and Width: the old Chorus, Phaser and Stereo
        FxKind::Gyre => {
            use gyre::params::{idx, MODES, MODE_CHORUS, MODE_PHASE, MODE_WIDTH};
            let v = values(fx, None);
            if kit::choice(v[idx::VOICE], 2) != 1 {
                return None;
            }
            match kit::choice(v[idx::MODE], MODES.len()) {
                MODE_CHORUS => Some(FxKind::Chorus),
                MODE_PHASE => Some(FxKind::Phaser),
                MODE_WIDTH => Some(FxKind::Stereo),
                _ => None,
            }
        }
        // Grove's Audio in on its Classic engine: the old Bloom
        FxKind::Grove => {
            let v = values(fx, None);
            (kit::choice(v[grove::params::r(grove::params::R::AiEngine)], 2) == 1).then_some(FxKind::Bloom)
        }
        _ => None,
    }
}

/// The parameter block for `set_params`: an Expanse in Room or Echo, a Contour on a compat
/// voice, a Carve or a Crest in Legacy hands its Classic voice the old effect's block (its `c.*`
/// values, defaults where it has none; a Carve's old EQ bands from [`Fx::bands`]). `None` for
/// everything else (Forge's Classic voices read their `sat.*`, `mb.*`, `pat.*` rows, Grip's
/// Legacy its `comp.*`, `fet.*`, `gate.*`, `deess.*` rows).
pub fn classic_block(fx: &Fx) -> Option<ParamBlock> {
    let k = classic_kind(fx)?;
    classic_prefix(k)?;
    Some(catalog::param_block(&classic_fx(fx, k)))
}

/// [`classic_block`] as the engine sends it in project `p`: a Grove playing the old Bloom gets
/// the song's key and scale in the slots after Bloom's rows, as `catalog::param_block_in` gave
/// the Bloom.
pub fn classic_block_in(fx: &Fx, p: &Project) -> Option<ParamBlock> {
    match classic_kind(fx) {
        Some(FxKind::Bloom) => Some(catalog::param_block_in(&classic_fx(fx, FxKind::Bloom), p.key, p.scale)),
        _ => classic_block(fx),
    }
}

/// An automation id of a Classic voice (`c.rev.size`, `c.pump.curve`): the old effect, the row
/// of its block and the row's definition.
pub fn classic_param(fx: &Fx, id: &str) -> Option<(FxKind, usize, &'static ParamDef)> {
    for &k in classic_kinds(fx.kind) {
        if let Some(rest) = id.strip_prefix(classic_prefix(k)?) {
            let defs = catalog::params(k);
            let i = defs.iter().position(|d| d.id == rest)?;
            return Some((k, i, &defs[i]));
        }
    }
    None
}

/// Samples of delay the effect adds at `sr` and `bpm` (plugin delay compensation).
pub fn latency(fx: &Fx, sr: f32, bpm: f64) -> usize {
    let Some(t) = table(fx.kind) else { return 0 };
    let v = values(fx, None);
    match fx.kind {
        FxKind::Forge => forge_latency(t, &v, sr),
        FxKind::Expanse => {
            use expanse::params::{idx, MODES, MODE_REVERSE};
            if kit::choice(v[idx::MODE], MODES.len()) != MODE_REVERSE || kit::choice(v[idx::REV_STYLE], 2) != 0 {
                return 0;
            }
            let mut b = Box::new([0.0f32; expanse::params::SLOTS]);
            b[..v.len()].copy_from_slice(&v);
            expanse::reverse::Reverse::swell_len(&b, bpm, sr).max(expanse::reverse::block_for(sr) + 1)
        }
        FxKind::Contour => match classic_kind(fx) {
            Some(k) => {
                let old = classic_fx(fx, k);
                crate::catalog::latency(&old, sr)
            }
            None => contour::LAT,
        },
        FxKind::Grip => {
            let mut b = Box::new([0.0f32; grip::params::N]);
            b.copy_from_slice(&v);
            grip::latency_of(&b, sr)
        }
        FxKind::Carve | FxKind::Crest => match classic_kind(fx) {
            Some(k) => crate::catalog::latency(&classic_fx(fx, k), sr),
            None if fx.kind == FxKind::Carve => carve::latency_for_values(&v, sr),
            None => crest::latency_for_values(&v, sr).unwrap_or(0),
        },
        // the Classic voices add none; Flange's Through-zero delays the dry to its zero point
        FxKind::Gyre => {
            use gyre::params::{idx, FLANGE_STYLES, MODES, MODE_FLANGE};
            if classic_kind(fx).is_some() || kit::choice(v[idx::MODE], MODES.len()) != MODE_FLANGE {
                return 0;
            }
            let style = gyre::flange::FlangeStyle::from_index(kit::choice(v[idx::FL_STYLE], FLANGE_STYLES.len()));
            gyre::flange::FlangeCore::latency(style, sr)
        }
        FxKind::Lyric => {
            let mut b = Box::new([0.0f32; lyric::params::N]);
            b.copy_from_slice(&v);
            lyric::latency_of(&b, sr)
        }
        // the Classic Bloom adds none; Haze (Forge's Wear inside) delays the sound while it is in
        FxKind::Grove => {
            let h = v[grove::params::r(grove::params::R::Haze)];
            if classic_kind(fx).is_some() || h <= 0.0 {
                return 0;
            }
            let ft = forge::params::table();
            let mut b = vec![0.0f32; forge::params::N];
            kit::defaults_into(ft, &mut b);
            grove::macros::haze_values(h / 100.0, &mut b);
            forge_latency(ft, &b, sr)
        }
        _ => 0,
    }
}

/// A Forge's delay (samples) with values `v` (its table `t`) at `sr`.
fn forge_latency(t: &[ParamDef], v: &[f32], sr: f32) -> usize {
    let mut b = Box::new([0.0f32; forge::params::N]);
    b.copy_from_slice(&v[..forge::params::N]);
    let k = forge::kind_of(&b);
    match k {
        forge::K_SAT => {
            let hq = kit::index_of(t, "sat.hq").map_or(0.0, |i| v[i]);
            crate::dsp::saturator::latency_samples(hq >= 0.5)
        }
        forge::K_OTT => 0,
        forge::K_PAT => crate::dsp::patina::latency_samples(),
        _ => forge::mode_latency(k, &b, sr, forge::factor_of(&b, false)).round() as usize,
    }
}

/// The old effect a Classic voice of `fx` plays, as an effect of kind `k` with its `c.*` values
/// (a Carve's old EQ with its bands).
pub fn classic_fx(fx: &Fx, k: FxKind) -> Fx {
    let prefix = classic_prefix(k).unwrap_or_default();
    let mut old = crate::catalog::new_fx(fx.id, k, 120.0);
    old.params = catalog::params(k)
        .iter()
        .map(|d| (d.id.to_owned(), fx.params.get(&format!("{prefix}{}", d.id)).copied().unwrap_or(d.def)))
        .collect();
    if k == FxKind::Eq {
        old.bands = fx.bands.clone();
    }
    old.listen = fx.listen.clone().filter(|_| k == FxKind::Master);
    old
}

/// Rows whose change moves the effect's latency: automation leaves them alone (a moved latency
/// needs a rebuilt graph to be compensated). Also an Expanse's Convolve kernel rows: a new kernel
/// is built off the audio thread when the values change, which automation does not do.
pub fn sets_latency(kind: FxKind, id: &str) -> bool {
    match kind {
        FxKind::Forge => matches!(id, "mode" | "os" | "drive.voice" | "sq.voice" | "wear.voice" | "sq.look" | "sat.hq"),
        FxKind::Expanse => matches!(
            id,
            "mode"
                | "rev.style"
                | "rev.length"
                | "conv.ir"
                | "conv.size"
                | "conv.decay"
                | "conv.start"
                | "conv.end"
                | "conv.reverse"
                | "conv.true"
                | "conv.file"
        ),
        FxKind::Contour => matches!(id, "mode" | "pump.voice" | "time.voice" | "filter.voice"),
        FxKind::Grip => {
            use grip::params::*;
            let t = grip::params::table();
            [MODE, MODEL, CHAR, OS, ECO, LOOK, DS_LOOK, DS_BAND, LEG, L_GATE + crate::dsp::gate::idx::LOOK, L_DEESS + 4]
                .iter()
                .any(|&r| t[r].id == id)
        }
        // phase, resolution, quality and colour; a band's move or switch (spectral bands delay)
        FxKind::Carve => {
            matches!(id, "mode" | "phase" | "lin_res" | "quality" | "character")
                || id
                    .strip_prefix('b')
                    .and_then(|r| r.strip_suffix("_move").or_else(|| r.strip_suffix("_on")))
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
        }
        FxKind::Crest => matches!(id, "mode" | "look" | "lqual" | "c.qual" | "m.clip_q" | "legacy" | "c.lim.look"),
        FxKind::Gyre => matches!(id, "mode" | "voice" | "flange.style"),
        FxKind::Grove => matches!(id, "ai_engine" | "haze"),
        FxKind::Lyric => kit::index_of(lyric::params::table(), id).is_some_and(lyric::params::sets_latency),
        _ => false,
    }
}

/// Loads factory preset `index` of a suite effect into `fx` (Expanse keeps its mix when Mix lock
/// is on). `false` when there is no such preset.
pub fn load_preset(fx: &mut Fx, index: usize) -> bool {
    let (Some(t), Some(pr)) = (table(fx.kind), suite_presets(fx.kind).get(index)) else { return false };
    let lock = fx.kind == FxKind::Expanse && fx.params.get("mix_lock").copied().unwrap_or(0.0) >= 0.5;
    let mix = fx.params.get("mix").copied();
    // an Expanse keeps the user's impulse response file (a preset picks "Your file" or not)
    let ir_file = fx.params.get("conv.file").copied().filter(|_| fx.kind == FxKind::Expanse);
    let mut v = vec![0.0f32; t.len()];
    if kit::preset_values(t, pr, &mut v).is_err() {
        return false;
    }
    fx.params = t.iter().zip(&v).map(|(d, x)| (d.id.to_owned(), f64::from(*x))).collect();
    if let Some(f) = ir_file {
        fx.params.insert("conv.file".into(), f);
    }
    if lock {
        if let Some(m) = mix {
            fx.params.insert("mix".into(), m);
        }
        fx.params.insert("mix_lock".into(), 1.0);
    }
    fx.preset = Some(index as u32);
    true
}

// ------------------------------------------------------------------ upgrade of older effects

/// The suite effect an older effect opens in, if any: Reverb and Delay in Expanse, Saturator,
/// Multiband and Patina in Forge (wave 1); Pump, Warp, Half-Speed and Filter in Contour,
/// Compressor, FET, Gate and De-esser in Grip (wave 2); EQ in Carve, Limiter and Master in Crest
/// (wave 3); Chorus, Phaser and Stereo in Gyre, Tune, Voice, Vocal Leveler, Denoiser and Vocoder in
/// Lyric (wave 4).
pub fn upgrade_kind(kind: FxKind) -> Option<FxKind> {
    match kind {
        FxKind::Chorus | FxKind::Phaser | FxKind::Stereo => Some(FxKind::Gyre),
        FxKind::Bloom => Some(FxKind::Grove),
        FxKind::Tune | FxKind::Voice | FxKind::Rider | FxKind::Denoise | FxKind::Vocoder => Some(FxKind::Lyric),
        FxKind::Eq => Some(FxKind::Carve),
        FxKind::Limit | FxKind::Master => Some(FxKind::Crest),
        FxKind::Chords => Some(FxKind::Keystone),
        FxKind::Reverb | FxKind::Delay => Some(FxKind::Expanse),
        FxKind::Sat | FxKind::Multiband | FxKind::Patina => Some(FxKind::Forge),
        FxKind::Pump | FxKind::Warp | FxKind::Half | FxKind::Filter => Some(FxKind::Contour),
        FxKind::Comp | FxKind::Fet | FxKind::Gate | FxKind::Deess => Some(FxKind::Grip),
        _ => None,
    }
}

/// The project suite mark ([`crate::model::StinProject::suite`]) from which on an older effect
/// of `kind` counts as chosen on purpose: wave 1's effects from the first mark, wave 2's from
/// the third, wave 3's from the fourth, wave 4's from the current one.
pub fn upgraded_since(kind: FxKind) -> u32 {
    match upgrade_kind(kind) {
        Some(FxKind::Gyre | FxKind::Lyric | FxKind::Grove) => crate::model::SUITE_UPGRADE,
        Some(FxKind::Carve | FxKind::Crest | FxKind::Keystone) => crate::model::SUITE_UPGRADE_WAVE3,
        Some(FxKind::Contour | FxKind::Grip) => crate::model::SUITE_UPGRADE_WAVE2,
        _ => crate::model::SUITE_UPGRADE_FX,
    }
}

/// Grip's Legacy flavour for an old dynamics effect.
fn legacy_flavour(kind: FxKind) -> Option<usize> {
    (0..4).find(|&f| grip::params::legacy_kind(f) == kind)
}

/// `old` as the suite effect it opens in, on its Classic voice, sounding the same: the same id,
/// bypass, mix, sidechain key and automation (by id), the old effect kept in
/// [`Fx::original`] for "Restore original sound". `None` when `old` has no suite home.
pub fn upgrade(old: &Fx) -> Option<Fx> {
    let kind = upgrade_kind(old.kind)?;
    // the Chords insert opens as Keystone's Read mode: the same rows, audio untouched
    if kind == FxKind::Keystone {
        let mut original = old.clone();
        original.original = None;
        return Some(Fx { kind, preset: None, original: Some(Box::new(original)), ..old.clone() });
    }
    let t = table(kind)?;
    let mut params: BTreeMap<String, f64> = t.iter().map(|d| (d.id.to_owned(), d.def)).collect();
    let mut set = |id: &str, v: f64| {
        params.insert(id.to_owned(), v);
    };
    match old.kind {
        FxKind::Reverb | FxKind::Delay => {
            if old.kind == FxKind::Reverb {
                set("mode", expanse::params::MODE_ROOM as f64);
                set("room.algo", expanse::params::ROOM_CLASSIC as f64);
            } else {
                set("mode", expanse::params::MODE_ECHO as f64);
                set("echo.voice", expanse::params::VOICE_CLASSIC as f64);
            }
            let prefix = classic_prefix(old.kind).unwrap_or_default();
            for (d, x) in catalog::params(old.kind).iter().zip(catalog::param_block(old).values) {
                set(&format!("{prefix}{}", d.id), f64::from(x));
            }
        }
        FxKind::Pump | FxKind::Warp | FxKind::Half | FxKind::Filter => {
            use contour::params::*;
            let (mode, voice_row, voice) = match old.kind {
                FxKind::Pump => (MODE_PUMP, "pump.voice", 1.0),
                FxKind::Warp => (MODE_TIME, "time.voice", 1.0),
                FxKind::Half => (MODE_TIME, "time.voice", 2.0),
                _ => (MODE_FILTER, "filter.voice", 1.0),
            };
            set("mode", mode as f64);
            set(voice_row, voice);
            let prefix = classic_prefix(old.kind).unwrap_or_default();
            for (d, x) in catalog::params(old.kind).iter().zip(catalog::param_block(old).values) {
                set(&format!("{prefix}{}", d.id), f64::from(x));
            }
        }
        FxKind::Eq | FxKind::Limit | FxKind::Master => {
            if old.kind == FxKind::Eq {
                set("mode", carve::params::MODE_LEGACY as f64);
            } else {
                set("mode", crest::LEGACY as f64);
                let which = if old.kind == FxKind::Master { crest::legacy::ENGINE_MASTER } else { crest::legacy::ENGINE_LIMITER };
                set("legacy", which as f64);
            }
            let prefix = classic_prefix(old.kind).unwrap_or_default();
            for (d, x) in catalog::params(old.kind).iter().zip(catalog::param_block(old).values) {
                set(&format!("{prefix}{}", d.id), f64::from(x));
            }
        }
        FxKind::Chorus | FxKind::Phaser | FxKind::Stereo => {
            use gyre::params::{MODE_CHORUS, MODE_PHASE, MODE_WIDTH};
            let mode = match old.kind {
                FxKind::Chorus => MODE_CHORUS,
                FxKind::Phaser => MODE_PHASE,
                _ => MODE_WIDTH,
            };
            set("mode", mode as f64);
            set("voice", 1.0);
            let prefix = classic_prefix(old.kind).unwrap_or_default();
            for (d, x) in catalog::params(old.kind).iter().zip(catalog::param_block(old).values) {
                set(&format!("{prefix}{}", d.id), f64::from(x));
            }
        }
        FxKind::Bloom => {
            set("mode", grove::params::MODE_AUDIO_IN as f64);
            set("ai_engine", 1.0);
            let prefix = classic_prefix(old.kind).unwrap_or_default();
            for (d, x) in catalog::params(old.kind).iter().zip(catalog::param_block(old).values) {
                set(&format!("{prefix}{}", d.id), f64::from(x));
            }
        }
        FxKind::Tune | FxKind::Voice | FxKind::Rider | FxKind::Denoise | FxKind::Vocoder => {
            let f = (0..lyric::params::LEGACY_NAMES.len()).find(|&f| lyric::params::legacy_kind(f) == old.kind).unwrap_or(0);
            set("mode", lyric::params::MODE_LEGACY as f64);
            set(t[lyric::params::idx::LEGACY].id, f as f64);
            // the old block, row for row, on the flavour's rows (the old ids after `l<kind>.`)
            let (at, n) = lyric::params::legacy_rows(f);
            for (r, x) in (at..at + n).zip(catalog::param_block(old).values) {
                set(t[r].id, f64::from(x));
            }
        }
        FxKind::Comp | FxKind::Fet | FxKind::Gate | FxKind::Deess => {
            let f = legacy_flavour(old.kind).unwrap_or(0);
            set("mode", grip::params::MODE_LEGACY as f64);
            set(t[grip::params::LEG].id, f as f64);
            // the old block, row for row, on the flavour's rows (same ids after the prefix)
            let (at, n) = grip::params::legacy_rows(f);
            for (r, x) in (at..at + n).zip(catalog::param_block(old).values) {
                set(t[r].id, f64::from(x));
            }
        }
        _ => {
            let (mode, voice, prefix) = match old.kind {
                FxKind::Sat => (forge::params::MODE_DRIVE, "drive.voice", "sat"),
                FxKind::Multiband => (forge::params::MODE_SQUASH, "sq.voice", "mb"),
                _ => (forge::params::MODE_WEAR, "wear.voice", "pat"),
            };
            set("mode", mode as f64);
            set(voice, 1.0);
            // the old effect's own block, row for row (its defaults where it had no value)
            for (d, x) in catalog::params(old.kind).iter().zip(catalog::param_block(old).values) {
                set(&format!("{prefix}.{}", d.id), f64::from(x));
            }
        }
    }
    let mut original = old.clone();
    original.original = None;
    Some(Fx {
        id: old.id,
        kind,
        bypass: old.bypass,
        mix: old.mix,
        preset: None,
        params,
        // Carve's Legacy plays the old EQ's bands
        bands: old.bands.clone().filter(|_| old.kind == FxKind::Eq),
        plugin: None,
        // Contour's Classic Warp voice keeps Warp's maps
        maps: old.maps.clone().filter(|_| old.kind == FxKind::Warp),
        key: old.key.filter(|_| kind.takes_key()),
        // Crest's Legacy Master keeps what the Master's last listen decided
        listen: old.listen.clone().filter(|_| old.kind == FxKind::Master),
        original: Some(Box::new(original)),
        morph: None,
        curve: None,
        rack: None,
    })
}

/// The effect `fx` was upgraded from, as it was (same id), for "Restore original sound".
pub fn restore(fx: &Fx) -> Option<Fx> {
    let mut o = (*fx.original.clone()?).clone();
    o.id = fx.id;
    o.bypass = fx.bypass;
    o.mix = fx.mix;
    o.key = fx.key.filter(|_| o.kind.takes_key());
    Some(o)
}

/// Where an upgraded effect's old parameter ids live in its suite device: Forge's `sat.`,
/// `mb.`, `pat.` rows, Expanse's `c.rev.` / `c.dly.` Classic block.
pub fn original_prefix(kind: FxKind) -> Option<&'static str> {
    match kind {
        FxKind::Sat => Some("sat."),
        FxKind::Multiband => Some("mb."),
        FxKind::Patina => Some("pat."),
        FxKind::Comp => Some("comp."),
        FxKind::Fet => Some("fet."),
        FxKind::Gate => Some("gate."),
        FxKind::Deess => Some("deess."),
        FxKind::Tune => Some("ltune."),
        FxKind::Voice => Some("lvoice."),
        FxKind::Rider => Some("lrider."),
        FxKind::Denoise => Some("ldenoise."),
        FxKind::Vocoder => Some("lvocoder."),
        k => classic_prefix(k),
    }
}

/// The automation of effect `fx_id`, being restored to `kind`, back on the old ids (lanes on
/// rows the old effect lacks stay as they are and play nothing).
pub fn restore_automation(p: &mut Project, fx_id: crate::model::Id, kind: FxKind) {
    let Some(prefix) = original_prefix(kind) else { return };
    for a in &mut p.automations {
        if let crate::model::AutoTarget::Fx { fx_id: id, param } = &mut a.target {
            if *id == fx_id {
                if let Some(rest) = param.strip_prefix(prefix) {
                    *param = rest.to_owned();
                }
            }
        }
    }
}

/// Upgrades every older insert of `p` that a project marked `from` (its suite mark) had not
/// chosen on purpose ([`upgraded_since`]) in place (see [`upgrade`]); automation of their
/// parameters follows to the matching rows. Returns how many effects were upgraded.
pub fn upgrade_project(p: &mut Project, from: u32) -> usize {
    let mut renamed: Vec<(crate::model::Id, &'static str)> = Vec::new();
    let mut n = 0;
    for m in &mut p.inserts {
        for f in &mut m.fx {
            if f.original.is_some() || upgraded_since(f.kind) <= from {
                continue;
            }
            if let Some(new) = upgrade(f) {
                renamed.push((f.id, original_prefix(f.kind).unwrap_or_default()));
                *f = new;
                n += 1;
            }
        }
    }
    for a in &mut p.automations {
        if let crate::model::AutoTarget::Fx { fx_id, param } = &mut a.target {
            if let Some((_, prefix)) = renamed.iter().find(|(id, _)| id == fx_id) {
                // the old ids live on under their prefix: Forge's Classic rows, Expanse's
                // Classic block (an old EQ's band lanes stay: Carve's Legacy plays its bands)
                if !param.starts_with("band:") {
                    *param = format!("{prefix}{param}");
                }
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{load_preset as cat_load, new_fx, param_block};
    use crate::dsp::suite::testkit::{beat_loop, render_fx};
    use crate::processor::Processor;

    const SR: f32 = 48_000.0;
    const KINDS: [FxKind; 10] = [
        FxKind::Forge,
        FxKind::Expanse,
        FxKind::Lens,
        FxKind::Contour,
        FxKind::Grip,
        FxKind::Carve,
        FxKind::Crest,
        FxKind::Gyre,
        FxKind::Lyric,
        FxKind::Grove,
    ];

    /// A processor the way the engine builds one for `fx` (`graph::build_graph`).
    fn built(fx: &Fx) -> Box<dyn Processor> {
        let mut p = crate::dsp::create(fx.kind).unwrap();
        if fx.kind.is_suite() {
            let _ = p.swap_data(values_data(fx.kind, &values(fx, None)).unwrap());
            p.prepare(SR, 256);
            if let Some(pb) = classic_block(fx) {
                p.set_params(&pb);
            }
        } else {
            p.prepare(SR, 256);
            p.set_params(&param_block(fx));
        }
        if let Some(m) = &fx.maps {
            let _ = p.swap_data(Box::new(m.clone()));
        }
        p
    }

    #[test]
    fn every_suite_kind_has_a_table_presets_and_a_box_its_device_takes() {
        for k in KINDS {
            let t = table(k).unwrap();
            assert!(t.len() > crate::processor::MAX_PARAMS || matches!(k, FxKind::Lens | FxKind::Crest), "{k:?}");
            kit::check_table(t).unwrap();
            assert_eq!(crate::catalog::params(k).len(), t.len());
            let list = crate::catalog::presets(k);
            assert_eq!(list.len(), suite_presets(k).len());
            assert!(!list.is_empty(), "{k:?} has presets");
            let fx = new_fx(1, k, 120.0);
            let mut p = crate::dsp::create(k).unwrap();
            // the box is taken (nothing handed back but the old set, never the new one)
            let back = p.swap_data(values_data(k, &values(&fx, None)).unwrap());
            assert!(back.is_some_and(|b| !b.is::<String>()));
            for (i, _) in list.iter().enumerate() {
                let mut f = new_fx(1, k, 120.0);
                assert!(cat_load(&mut f, i, 120.0), "{k:?} preset {i}");
                let mut want = vec![0.0; t.len()];
                kit::preset_values(t, &suite_presets(k)[i], &mut want).unwrap();
                assert_eq!(values(&f, None), want, "{k:?} preset {i}");
            }
        }
    }

    #[test]
    fn values_come_by_row_id_and_are_made_safe() {
        let mut fx = new_fx(1, FxKind::Forge, 120.0);
        fx.params.clear();
        fx.params.insert("mix".into(), 1e9);
        fx.params.insert("mode".into(), 2.4);
        let v = values(&fx, None);
        let t = table(FxKind::Forge).unwrap();
        assert_eq!(v[row(FxKind::Forge, "mix").unwrap()], 100.0);
        assert_eq!(v[row(FxKind::Forge, "mode").unwrap()], 2.0);
        assert_eq!(v[row(FxKind::Forge, "os").unwrap()], t[row(FxKind::Forge, "os").unwrap()].def as f32);
    }

    #[test]
    fn expanse_reads_the_song_key_scale_and_drop() {
        use expanse::params::idx;
        let mut p = crate::demo::empty_project();
        let fx = new_fx(1, FxKind::Expanse, 120.0);
        let v = values(&fx, Some(&p));
        assert_eq!((v[idx::SONG_KEY], v[idx::SONG_DROP]), (0.0, 0.0));
        p.key = Some(9);
        p.scale = 2;
        p.loop_range = Some(crate::model::LoopRange { a: 0.0, b: 32.0 });
        let v = values(&fx, Some(&p));
        assert_eq!((v[idx::SONG_KEY], v[idx::SONG_SCALE], v[idx::SONG_DROP]), (10.0, 1.0, 33.0));
        p.markers.push(crate::model::Marker { id: 3, at: 64.0, name: "Drop".into(), color: None });
        assert_eq!(values(&fx, Some(&p))[idx::SONG_DROP], 65.0);
    }

    #[test]
    fn reported_latency_is_what_the_device_delays() {
        for k in KINDS {
            for i in 0..suite_presets(k).len() {
                let mut fx = new_fx(1, k, 120.0);
                cat_load(&mut fx, i, 120.0);
                let p = built(&fx);
                assert_eq!(crate::catalog::latency(&fx, SR), p.latency_samples(), "{k:?} preset {}", suite_presets(k)[i].name);
            }
        }
        // Reverse Live delays the dry by the swell
        let mut fx = new_fx(1, FxKind::Expanse, 120.0);
        fx.params.insert("mode".into(), 3.0);
        let p = built(&fx);
        assert!(p.latency_samples() > 0);
        assert_eq!(crate::catalog::latency(&fx, SR), p.latency_samples());
        assert!(crate::catalog::latency_at(&fx, SR, 60.0) > crate::catalog::latency_at(&fx, SR, 120.0), "counted in beats");
    }

    /// Every preset of an old effect, upgraded, plays sample for sample what the old one played
    /// (at a mix level, about −12 dBFS: Classic OTT adds up to +17 dB, and the suite's Guard
    /// holds samples past +12 dBFS, which the old effect never did).
    fn same_sound(kind: FxKind) {
        let x: Vec<f32> = beat_loop(SR, 24_000).iter().map(|s| s * 0.25).collect();
        let r: Vec<f32> = x.iter().map(|s| -0.5 * s).collect();
        let n = crate::catalog::presets(kind).len().max(1);
        for i in 0..n {
            let mut old = new_fx(7, kind, 120.0);
            cat_load(&mut old, i, 120.0);
            let new = upgrade(&old).unwrap();
            assert_eq!(new.original.as_deref().map(|o| o.kind), Some(kind));
            assert_eq!(restore(&new).as_ref(), Some(&old));
            let (mut a, mut b) = (built(&old), built(&new));
            assert_eq!(crate::catalog::latency(&old, SR), crate::catalog::latency(&new, SR), "{kind:?} preset {i}");
            let ra = render_fx(a.as_mut(), &x, &r, 256, SR);
            let rb = render_fx(b.as_mut(), &x, &r, 256, SR);
            assert!(ra == rb, "{kind:?} preset {i} sounds different upgraded");
        }
    }

    #[test]
    fn upgraded_reverbs_sound_the_same() {
        same_sound(FxKind::Reverb);
    }

    #[test]
    fn upgraded_delays_sound_the_same() {
        same_sound(FxKind::Delay);
    }

    #[test]
    fn upgraded_saturators_sound_the_same() {
        same_sound(FxKind::Sat);
    }

    #[test]
    fn upgraded_multibands_sound_the_same() {
        same_sound(FxKind::Multiband);
    }

    #[test]
    fn upgraded_patinas_sound_the_same() {
        same_sound(FxKind::Patina);
    }

    #[test]
    fn upgraded_pumps_warps_half_speeds_and_filters_sound_the_same() {
        for k in [FxKind::Pump, FxKind::Warp, FxKind::Half, FxKind::Filter] {
            same_sound(k);
        }
    }

    #[test]
    fn upgraded_compressors_fets_gates_and_de_essers_sound_the_same() {
        for k in [FxKind::Comp, FxKind::Fet, FxKind::Gate, FxKind::Deess] {
            same_sound(k);
        }
    }

    #[test]
    fn upgraded_eqs_limiters_and_masters_sound_the_same() {
        for k in [FxKind::Eq, FxKind::Limit, FxKind::Master] {
            same_sound(k);
        }
    }

    #[test]
    fn upgraded_choruses_phasers_and_stereos_sound_the_same() {
        for k in [FxKind::Chorus, FxKind::Phaser, FxKind::Stereo] {
            same_sound(k);
        }
    }

    #[test]
    fn upgraded_blooms_sound_the_same() {
        same_sound(FxKind::Bloom);
    }

    #[test]
    fn upgraded_tunes_voices_leveler_denoisers_and_vocoders_sound_the_same() {
        for k in [FxKind::Tune, FxKind::Voice, FxKind::Rider, FxKind::Denoise, FxKind::Vocoder] {
            same_sound(k);
        }
    }

    #[test]
    fn a_project_marked_by_wave_three_upgrades_only_wave_four_effects() {
        let mut p = crate::demo::empty_project();
        p.channels.clear();
        p.inserts[0].fx = vec![new_fx(50, FxKind::Eq, 120.0), new_fx(51, FxKind::Chorus, 120.0), new_fx(52, FxKind::Vocoder, 120.0)];
        p.stin.suite = crate::model::SUITE_UPGRADE_WAVE3;
        assert_eq!(p.upgrade_suite(), 2);
        let kinds: Vec<FxKind> = p.inserts[0].fx.iter().map(|f| f.kind).collect();
        assert_eq!(kinds, [FxKind::Eq, FxKind::Gyre, FxKind::Lyric]);
        assert_eq!(classic_kind(&p.inserts[0].fx[1]), Some(FxKind::Chorus));
        assert_eq!(p.stin.suite, crate::model::SUITE_UPGRADE);
    }

    #[test]
    fn lyric_reads_the_song_key_and_scale_and_has_a_legacy_face_per_old_effect() {
        use lyric::params::idx;
        let mut p = crate::demo::empty_project();
        let fx = new_fx(1, FxKind::Lyric, 120.0);
        p.key = Some(9);
        p.scale = 1;
        let v = values(&fx, Some(&p));
        assert_eq!((v[idx::SONG_KEY], v[idx::SONG_SCALE]), (10.0, 2.0));
        assert_eq!(values(&new_fx(1, FxKind::Gyre, 120.0), Some(&p))[gyre::params::idx::SONG_KEY], 10.0);
        let sub = face(FxKind::Lyric).unwrap().sub.unwrap();
        assert_eq!((sub.at, sub.row, sub.faces.len()), (lyric::params::MODE_LEGACY, "legacy", 5));
        assert_eq!(sub.faces[2][1], "lrider.amount");
        assert!(sub.faces.iter().all(|r| r.len() <= 8 && r[0] == "legacy"));
    }

    #[test]
    fn a_project_marked_by_wave_two_upgrades_only_wave_three_effects() {
        let mut p = crate::demo::empty_project();
        p.channels.clear();
        p.inserts[0].fx = vec![new_fx(50, FxKind::Comp, 120.0), new_fx(51, FxKind::Eq, 120.0), new_fx(52, FxKind::Master, 120.0)];
        p.stin.suite = crate::model::SUITE_UPGRADE_WAVE2;
        assert_eq!(p.upgrade_suite(), 2);
        let kinds: Vec<FxKind> = p.inserts[0].fx.iter().map(|f| f.kind).collect();
        assert_eq!(kinds, [FxKind::Comp, FxKind::Carve, FxKind::Crest]);
        assert_eq!(p.stin.suite, crate::model::SUITE_UPGRADE);
        assert!(p.inserts[0].fx[1].bands.is_some(), "Carve's Legacy keeps the EQ's bands");
        assert_eq!(classic_kind(&p.inserts[0].fx[2]), Some(FxKind::Master));
        assert_eq!(p.stin.suite, crate::model::SUITE_UPGRADE);
    }

    #[test]
    fn a_project_marked_by_wave_one_upgrades_only_wave_two_effects() {
        for mark in [crate::model::SUITE_UPGRADE_FX, crate::model::SUITE_UPGRADE_VERTEX] {
            let mut p = crate::demo::empty_project();
            p.channels.clear(); // effects only here (sampler channels open in Chop: cstudio)
            p.inserts[0].fx = vec![new_fx(50, FxKind::Reverb, 120.0), new_fx(51, FxKind::Comp, 120.0), new_fx(52, FxKind::Warp, 120.0)];
            p.stin.suite = mark;
            assert_eq!(p.upgrade_suite(), 2);
            let kinds: Vec<FxKind> = p.inserts[0].fx.iter().map(|f| f.kind).collect();
            assert_eq!(kinds, [FxKind::Reverb, FxKind::Grip, FxKind::Contour]);
            assert!(p.inserts[0].fx[2].maps.is_some(), "Classic Warp keeps Warp's maps");
            assert_eq!(p.stin.suite, crate::model::SUITE_UPGRADE);
        }
    }

    #[test]
    fn grip_legacy_has_a_face_per_flavour() {
        let f = face(FxKind::Grip).unwrap();
        let sub = f.sub.unwrap();
        assert_eq!((sub.at, sub.row, sub.faces.len()), (grip::params::MODE_LEGACY, "legacy", 4));
        assert_eq!(sub.faces[0][1], "comp.thr");
        assert!(sub.faces.iter().all(|r| r.len() <= 8 && r[0] == "legacy"));
    }

    #[test]
    fn a_project_upgrades_once_and_its_automation_follows() {
        let mut p = crate::demo::empty_project();
        p.channels.clear(); // effects only here (sampler channels open in Chop: cstudio)
        p.inserts[0].fx.push(new_fx(50, FxKind::Reverb, 120.0));
        p.inserts[0].fx.push(new_fx(51, FxKind::Sat, 120.0));
        p.inserts[0].fx.push(new_fx(52, FxKind::Eq, 120.0));
        p.inserts[0].fx.retain(|f| f.kind != FxKind::Limit);
        let lane = |fx_id, param: &str| crate::model::AutoTarget::Fx { fx_id, param: param.into() };
        let auto = |id, target| crate::model::Automation { id, name: String::new(), color: String::new(), target, points: Vec::new() };
        p.automations.push(auto(60, lane(51, "drive")));
        p.automations.push(auto(61, lane(50, "size")));
        assert_eq!(p.upgrade_suite(), 3);
        let kinds: Vec<FxKind> = p.inserts[0].fx.iter().map(|f| f.kind).collect();
        assert!(kinds.ends_with(&[FxKind::Expanse, FxKind::Forge, FxKind::Carve]), "{kinds:?}");
        assert_eq!(p.automations[0].target, lane(51, "sat.drive"));
        assert_eq!(p.automations[1].target, lane(50, "c.rev.size"));
        // both still name a value the device has
        let f = |id| p.inserts[0].fx.iter().find(|f| f.id == id).unwrap();
        assert!(row(FxKind::Forge, "sat.drive").is_some());
        assert!(classic_param(f(50), "c.rev.size").is_some());
        assert_eq!(p.stin.suite, crate::model::SUITE_UPGRADE);
        assert_eq!(p.upgrade_suite(), 0, "once");
        // a project with nothing to upgrade is left as it was
        let mut q = crate::demo::empty_project();
        q.channels.clear();
        q.inserts[0].fx.retain(|f| upgrade_kind(f.kind).is_none());
        assert_eq!(q.upgrade_suite(), 0);
        assert!(q.stin.is_empty());
    }
}
