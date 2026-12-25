//! Loading SFZ, SoundFont and Decent Sampler instruments and folders of recordings into Chop
//! Multi, and saving a Chop Multi as a portable `.sfz` with its recordings (design `chop.md`
//! §4 "Import SF2, SFZ and other samplers' files", "Map from filenames", "Save a portable
//! instrument").
//!
//! [`Engine::chop_import`] reads the file (`dsp::suite::chop::import`, `folder`), decodes every
//! recording off the engine lock and refuses non-finite or over-loud ones, makes them project
//! sources (a file on disk by its path, as an import does, reusing a source the project already
//! has for that path; a SoundFont's PCM and a crossfaded loop written as WAVs next to the
//! project's other takes, as auto-sampling does) and answers the Chop state (Multi mode, the
//! zone map naming the sources `src<id>`) for the channel the UI adds or changes next. As with
//! auto-sampling the new sources are not an undo step of their own: that edit is, and takes
//! them with it.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;

use super::project_files::{audio_dir, fresh_path, sanitize};
use super::{Dirty, Engine, EngineError};
use crate::dsp::suite::chop::import::{self as imp, Imported, SampleData};
use crate::dsp::suite::chop::multi::{self, sample_name};
use crate::dsp::suite::chop::{folder, params as cp, sf2};
use crate::model::*;
use crate::sources::Audio;

/// What [`Engine::chop_import`] made: the recordings as project sources and the Chop state
/// (Multi mode and its zone map) for the sampler channel that plays them.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChopImport {
    /// The channel's own recording (the zone nearest middle C, loudest layer), for Classic.
    pub source_id: Id,
    pub sources: Vec<Id>,
    pub chop: ChopState,
    /// The key the channel's own recording sounds at its pitch.
    pub root: u8,
    /// The instrument's name.
    pub name: String,
    pub color: String,
    /// "SFZ", "SoundFont", "Decent Sampler" or "Folder".
    pub format: String,
    pub zones: usize,
    pub samples: usize,
    /// What could not be carried over, one line each.
    pub warnings: Vec<String>,
}

/// What [`Engine::chop_export_sfz`] wrote.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChopExport {
    pub path: String,
    /// The folder of recordings beside it.
    pub folder: String,
    pub zones: usize,
    pub samples: usize,
}

/// Writes `data` (`channels` interleaved) as a WAV: integer PCM at `bits` 16 or 24 (the values
/// exact multiples of one step), else 32-bit float.
pub fn write_wav_as(path: &Path, data: &[f32], channels: u16, sr: u32, bits: u16) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let (bits, format) = match bits {
        16 | 24 => (bits, hound::SampleFormat::Int),
        _ => (32, hound::SampleFormat::Float),
    };
    let spec = hound::WavSpec { channels, sample_rate: sr, bits_per_sample: bits, sample_format: format };
    let mut w = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    let scale = (1u32 << (bits - 1)) as f32;
    for &x in data {
        match format {
            hound::SampleFormat::Int => {
                let v = (x * scale).round().clamp(-scale, scale - 1.0) as i32;
                w.write_sample(v).map_err(|e| e.to_string())?;
            }
            hound::SampleFormat::Float => w.write_sample(x).map_err(|e| e.to_string())?,
        }
    }
    w.finalize().map_err(|e| e.to_string())
}

/// Interleaved stereo of `channels`-interleaved data.
fn stereo(data: &[f32], channels: u16) -> Vec<f32> {
    if channels == 2 {
        return data.to_vec();
    }
    data.iter().flat_map(|&x| [x, x]).collect()
}

/// One recording decoded (off the lock): a file read, a crossfade baked, PCM wrapped.
fn decode(s: &imp::ImportSample) -> Result<Arc<Audio>, String> {
    if let Some(a) = &s.audio {
        return Ok(a.clone());
    }
    let a = match &s.data {
        SampleData::File(p) => Audio::load(p).map_err(|e| format!("{}: {e}", p.display()))?,
        SampleData::Crossfade { path, start, end, frames, power } => {
            let a = Audio::load(path).map_err(|e| format!("{}: {e}", path.display()))?;
            imp::bake_crossfade(&a, *start, *end, *frames, *power)
        }
        SampleData::Pcm { data, channels, sr, .. } => Audio::from_stereo(stereo(data, *channels), *sr, *channels),
    };
    imp::guard(&s.name, &a)?;
    Ok(Arc::new(a))
}

/// One recording's decode, filled in by whichever thread takes it.
type Slot = std::sync::Mutex<Option<Result<Arc<Audio>, String>>>;

/// Decodes every recording on a few threads, in order.
fn decode_all(samples: &[imp::ImportSample]) -> Result<Vec<Arc<Audio>>, String> {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 6);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out: Vec<Slot> = samples.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(s) = samples.get(i) else { break };
                let r = decode(s);
                if let Ok(mut slot) = out[i].lock() {
                    *slot = Some(r);
                }
            });
        }
    });
    out.into_iter().map(|m| m.into_inner().ok().flatten().unwrap_or_else(|| Err("not decoded".into()))).collect()
}

/// The display name a Chop Multi's `from` keeps for an import: the file's name (`Piano.sfz`) or
/// the folder's with a slash (`Piano Samples/`), which the UI tells from an auto-sampled
/// channel's name.
fn from_label(path: &Path) -> String {
    let n = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if path.is_dir() {
        format!("{n}/")
    } else {
        n
    }
}

impl Engine {
    /// The presets of a SoundFont file (to pick one before [`Engine::chop_import`]).
    pub fn chop_import_presets(path: &Path) -> Result<Vec<sf2::Preset>, EngineError> {
        let bytes = std::fs::read(path).map_err(|e| EngineError::Msg(format!("{}: {e}", path.display())))?;
        sf2::presets(&bytes).map_err(EngineError::Msg)
    }

    /// Loads an instrument file (`.sfz`, `.sf2`/`.sf3` with `preset`, `.dspreset`) or a folder of
    /// recordings (mapped by their names) into a Chop Multi (see the module doc). Slow: call off
    /// the UI thread.
    pub fn chop_import(&self, path: &Path, preset: Option<usize>) -> Result<ChopImport, EngineError> {
        let read = if path.is_dir() { folder::import(path) } else { imp::import_instrument(path, preset) };
        let read = read.map_err(EngineError::Msg)?;
        self.chop_add(read, &from_label(path))
    }

    fn chop_add(&self, read: Imported, from: &str) -> Result<ChopImport, EngineError> {
        read.check().map_err(EngineError::Msg)?;
        // a map too long to keep is refused before anything is written
        let longest = imp::write_map(&read.inst, "", |_| Some(sample_name(u64::from(u32::MAX))));
        if longest.len() + 256 > crate::dsp::suite::cstudio::MAX_MAP_BYTES {
            return Err(EngineError::Msg(format!("the instrument's zone map is too long for Chop ({} zones)", read.inst.regions.len())));
        }
        let audio = decode_all(&read.samples).map_err(EngineError::Msg)?;
        // recordings that are not files of their own are written next to the project's takes
        let dir = audio_dir(&self.core.lock());
        let mut written: HashMap<usize, PathBuf> = HashMap::new();
        for (i, s) in read.samples.iter().enumerate() {
            let stem = sanitize(&format!("{} {}", read.name, s.name));
            match &s.data {
                SampleData::File(_) => {}
                SampleData::Pcm { data, channels, sr, bits } => {
                    let p = fresh_path(&dir, &stem);
                    write_wav_as(&p, data, *channels, *sr, *bits).map_err(EngineError::Msg)?;
                    written.insert(i, p);
                }
                SampleData::Crossfade { .. } => {
                    let a = &audio[i];
                    let p = fresh_path(&dir, &stem);
                    let data: Vec<f32> =
                        if a.channels == 1 { a.content().iter().step_by(2).copied().collect() } else { a.content().to_vec() };
                    write_wav_as(&p, &data, a.channels.clamp(1, 2), a.sr, 32).map_err(EngineError::Msg)?;
                    written.insert(i, p);
                }
            }
        }
        let mut c = self.core.lock();
        let before = c.project.clone();
        let colors = ["#69c3d6", "#47b8a8", "#5fbf8a", "#7c8cf8", "#e0a44a", "#9a8cf0", "#d9678f", "#5aa9e6"];
        let color = colors[c.project.channels.len() % colors.len()].to_string();
        let mut ids: HashMap<&str, Id> = HashMap::new();
        let mut new_sources = vec![];
        for (i, s) in read.samples.iter().enumerate() {
            let stored = match (&s.data, written.get(&i)) {
                (_, Some(p)) => p.display().to_string(),
                (SampleData::File(p), None) => crate::factory::portable(p),
                _ => return Err(EngineError::Msg(format!("{}: not written", s.name))),
            };
            // a file the project already plays is the same source
            let reuse = c.project.sources.iter().find(|x| x.path == stored).map(|x| x.id).filter(|id| c.sources.get(*id).is_some());
            let id = match reuse {
                Some(id) => id,
                None => {
                    let a = audio[i].clone();
                    let id = c.project.alloc_id();
                    c.project.sources.push(Source {
                        id,
                        name: s.name.clone(),
                        color: color.clone(),
                        path: stored,
                        dur: a.seconds(),
                        sr: a.sr,
                        ch: a.channels,
                        peak_db: crate::dsp::gain_to_db(a.peak()),
                    });
                    c.sources.insert(id, a);
                    id
                }
            };
            ids.insert(s.key.as_str(), id);
            new_sources.push(id);
        }
        let header = format!(
            "Chop Multi loaded from {from} ({}): {} zones, {} recordings",
            read.format,
            read.inst.regions.len(),
            read.samples.len()
        );
        let sfz = imp::write_map(&read.inst, &header, |k| ids.get(k).map(|&id| sample_name(id)));
        let chop = ChopState {
            params: BTreeMap::from([(cp::params()[cp::MODE].id.to_owned(), cp::MODE_MULTI as f64)]),
            preset: None,
            layer_b: None,
            multi: Some(ChopMulti { sfz, from: Some(from.to_string()) }),
        };
        if let Err(e) = crate::dsp::suite::cstudio::check(&chop) {
            // nothing of the import stays
            c.project = before;
            for id in &new_sources {
                c.sources.drop_audio(*id);
            }
            return Err(EngineError::Msg(e));
        }
        // the channel's own recording: the attack zone nearest middle C, its loudest layer
        let main = read
            .inst
            .regions
            .iter()
            .filter(|r| r.trigger == crate::sfz::Trigger::Attack)
            .min_by_key(|r| ((r.keycenter - 60.0).abs() * 10.0) as i64 * 1000 - i64::from(r.hivel))
            .or(read.inst.regions.first());
        let (source_id, root) = main.map_or((new_sources[0], 60), |r| {
            (ids.get(r.sample.as_str()).copied().unwrap_or(new_sources[0]), r.keycenter.round().clamp(0.0, 127.0) as u8)
        });
        new_sources.sort_unstable();
        new_sources.dedup();
        // not a step of its own: the channel edit that follows is, and takes the sources with it
        c.redo.clear();
        c.revision += 1;
        let base_project = match c.import_base.take() {
            Some((r, b)) if r + 1 == c.revision => b,
            _ => before,
        };
        c.import_base = Some((c.revision, base_project));
        self.sync(&mut c, Dirty { timeline: true, ..Default::default() });
        self.changed(c);
        Ok(ChopImport {
            source_id,
            sources: new_sources,
            chop,
            root,
            name: read.name,
            color,
            format: read.format.to_string(),
            zones: read.inst.regions.len(),
            samples: read.samples.len(),
            warnings: read.warnings,
        })
    }

    /// Saves channel `chan`'s Chop Multi as `path` (an `.sfz`) and a folder of its recordings
    /// beside it (`<name> Samples`, one WAV per project source at its own rate and channels,
    /// 32-bit float so nothing is lost): loading that file back gives the same zones and sound.
    pub fn chop_export_sfz(&self, chan: Id, path: &Path) -> Result<ChopExport, EngineError> {
        let (text, name, audio) = {
            let c = self.core.lock();
            let ch = c.project.channel(chan).ok_or_else(|| EngineError::Msg(format!("no channel {chan}")))?;
            let ChannelSrc::Sample { chop: Some(state), .. } = &ch.src else {
                return Err(EngineError::Msg("the channel has no Chop".into()));
            };
            let Some(m) = state.multi.as_ref().filter(|m| !m.sfz.trim().is_empty()) else {
                return Err(EngineError::Msg("Chop has no Multi zone map to save".into()));
            };
            let ids = multi::sources(&m.sfz).map_err(EngineError::Msg)?;
            let mut audio = vec![];
            for id in ids {
                let a = c.sources.get(id).cloned().ok_or_else(|| EngineError::Msg(format!("recording {id} is not loaded")))?;
                let n = c.project.sources.iter().find(|s| s.id == id).map_or_else(|| format!("Sample {id}"), |s| s.name.clone());
                audio.push((id, n, a));
            }
            (m.sfz.clone(), ch.name.clone(), audio)
        };
        let inst = multi::parse(&text).map_err(EngineError::Msg)?;
        let path =
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("sfz")) { path.to_path_buf() } else { path.with_extension("sfz") };
        let stem = imp::stem(&path);
        let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let folder_name = format!("{} Samples", sanitize(&stem));
        let folder = parent.join(&folder_name);
        std::fs::create_dir_all(&folder).map_err(|e| EngineError::Msg(format!("{}: {e}", folder.display())))?;
        let mut files: HashMap<String, String> = HashMap::new();
        let mut used: Vec<String> = vec![];
        for (id, n, a) in &audio {
            let mut base = sanitize(n.trim());
            if base.trim().is_empty() {
                base = format!("Sample {id}");
            }
            let mut file = format!("{base}.wav");
            let mut k = 2;
            while used.iter().any(|u| u.eq_ignore_ascii_case(&file)) {
                file = format!("{base} ({k}).wav");
                k += 1;
            }
            used.push(file.clone());
            let ch = if a.channels == 1 { 1 } else { 2 };
            let data: Vec<f32> = if ch == 1 { a.content().iter().step_by(2).copied().collect() } else { a.content().to_vec() };
            write_wav_as(&folder.join(&file), &data, ch, a.sr, 32).map_err(EngineError::Msg)?;
            files.insert(sample_name(*id), format!("{folder_name}/{file}"));
        }
        let header = format!("{name}: saved from StinStudio's Chop ({} zones, {} recordings)", inst.regions.len(), audio.len());
        let out = imp::write_map(&inst, &header, |s| files.get(s).cloned());
        std::fs::write(&path, out).map_err(|e| EngineError::Msg(format!("{}: {e}", path.display())))?;
        Ok(ChopExport {
            path: path.display().to_string(),
            folder: folder.display().to_string(),
            zones: inst.regions.len(),
            samples: audio.len(),
        })
    }
}
