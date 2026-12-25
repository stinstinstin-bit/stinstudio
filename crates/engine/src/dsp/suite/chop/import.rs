//! Loading other samplers' instruments into Chop Multi (design `chop.md` §4 "Import SF2, SFZ and
//! other samplers' files", "Map from filenames", "Save a portable instrument"; §5 Import).
//!
//! [`import_instrument`] reads an `.sfz` (through [`crate::sfz::load`]: `#define`, `#include`,
//! `default_path`), an `.sf2`/`.sf3` ([`super::sf2`]) or a Decent Sampler `.dspreset`
//! ([`super::dspreset`]) into an [`Imported`]: flat [`sfz::Region`]s whose `sample` is a key into
//! [`Imported::samples`], each a file on disk or decoded PCM (a SoundFont's), plus the
//! instrument's name and what could not be carried over ([`Imported::warnings`]). A folder of
//! recordings maps by file name ([`super::folder`]).
//!
//! The caller (the engine, off the audio thread) turns each sample into a project source and
//! writes the zone map with [`write_map`], naming the sources `src<id>`: every opcode the Multi
//! voice (`keys.rs`) plays is written, defaults left out, so the map plays exactly what the
//! imported regions describe. [`write_map`] also writes the portable `.sfz` of an export, naming
//! files instead of sources; re-importing that file gives the same regions.

use std::fmt::Write as _;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::multi::{MAX_SAMPLES, MAX_ZONES};
use crate::sfz::{self, LoopMode, Region, Target, Trigger};
use crate::sources::Audio;

/// The recording a zone plays, before it is a project source.
#[derive(Clone, Debug, PartialEq)]
pub enum SampleData {
    /// A file on disk, played as it is.
    File(PathBuf),
    /// A file whose loop gets a crossfade baked into a copy (Decent Sampler's `loopCrossfade`):
    /// loop `start..=end` (frames), the crossfade's length in frames, equal power or equal gain.
    Crossfade { path: PathBuf, start: u64, end: u64, frames: u64, power: bool },
    /// Decoded PCM (a SoundFont's): `channels` (1 or 2) interleaved, at `sr`; `bits` 16 or 24
    /// for integer data (each value exactly `i / 2^(bits-1)`), 32 for float.
    Pcm { data: Vec<f32>, channels: u16, sr: u32, bits: u16 },
}

/// One recording of an import.
#[derive(Clone)]
pub struct ImportSample {
    /// What the regions' `sample` names.
    pub key: String,
    /// A name for the project source ("Piano C4 v3").
    pub name: String,
    pub data: SampleData,
    /// The file already decoded (a folder import listens to its files), so it is not read twice.
    pub audio: Option<Arc<Audio>>,
}

impl std::fmt::Debug for ImportSample {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportSample").field("key", &self.key).field("name", &self.name).field("data", &self.data).finish()
    }
}

/// An instrument read from another sampler's file.
#[derive(Debug, Default)]
pub struct Imported {
    pub name: String,
    /// "SFZ", "SoundFont", "Decent Sampler" or "Folder".
    pub format: &'static str,
    /// The zones (`sample` = a key of [`Imported::samples`]), keyswitch range and default.
    pub inst: sfz::Instrument,
    pub samples: Vec<ImportSample>,
    /// What could not be carried over, in plain words, one line each.
    pub warnings: Vec<String>,
}

impl Imported {
    /// The import's size checked against Multi's limits.
    pub fn check(&self) -> Result<(), String> {
        if self.inst.regions.is_empty() {
            return Err("the instrument has no playable zones".into());
        }
        if self.inst.regions.len() > MAX_ZONES {
            return Err(format!("the instrument has {} zones (Chop plays at most {MAX_ZONES})", self.inst.regions.len()));
        }
        if self.samples.len() > MAX_SAMPLES {
            return Err(format!("the instrument has {} recordings (Chop plays at most {MAX_SAMPLES})", self.samples.len()));
        }
        for r in &self.inst.regions {
            if !self.samples.iter().any(|s| s.key == r.sample) {
                return Err(format!("zone sample `{}` was not read", r.sample));
            }
        }
        Ok(())
    }
}

/// The kinds of file [`import_instrument`] reads, by extension.
pub const EXTENSIONS: [&str; 4] = ["sfz", "sf2", "sf3", "dspreset"];

/// Reads an instrument file: SFZ, SoundFont 2 (`preset`: which of its presets, by
/// [`super::sf2::Preset::index`]; the first when `None`) or Decent Sampler.
pub fn import_instrument(path: &Path, preset: Option<usize>) -> Result<Imported, String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let imp = match ext.as_str() {
        "sfz" => import_sfz(path)?,
        "sf2" | "sf3" => {
            let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            super::sf2::import(&bytes, preset, &stem(path))?
        }
        "dspreset" => super::dspreset::import(path)?,
        "dslibrary" => return Err("a .dslibrary is a zipped library: unzip it and load the .dspreset inside".into()),
        _ => return Err(format!("{}: not an SFZ, SoundFont or Decent Sampler file", path.display())),
    };
    imp.check()?;
    Ok(imp)
}

/// A file's name without its extension.
pub fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Instrument".into())
}

/// An `.sfz` and the files it names (relative to its folder, `default_path` applied). Zones
/// whose file is missing are left out (and said); a loop without points takes the file's own.
fn import_sfz(path: &Path) -> Result<Imported, String> {
    let mut inst = sfz::load(path)?;
    let root = sfz::sample_root(path);
    let mut warnings = vec![];
    let mut samples: Vec<ImportSample> = vec![];
    let mut missing: Vec<String> = vec![];
    inst.regions.retain(|r| {
        let file = root.join(&r.sample);
        if samples.iter().any(|s| s.key == r.sample) {
            return true;
        }
        if !file.is_file() {
            if !missing.contains(&r.sample) {
                missing.push(r.sample.clone());
            }
            return false;
        }
        samples.push(ImportSample { key: r.sample.clone(), name: stem(&file), data: SampleData::File(file), audio: None });
        true
    });
    if !missing.is_empty() {
        let first = missing.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        warnings.push(format!(
            "{} recording(s) not found, their zones left out: {first}{}",
            missing.len(),
            if missing.len() > 3 { ", …" } else { "" }
        ));
    }
    if inst.regions.is_empty() {
        return Err(match missing.first() {
            Some(m) => format!("none of the instrument's recordings were found (first: {m})"),
            None => "the instrument has no playable regions".into(),
        });
    }
    // a loop asked for without points plays the file's own loop (as SFZ players do)
    for r in inst.regions.iter_mut() {
        if matches!(r.loop_mode, LoopMode::Continuous | LoopMode::Sustain) && r.loop_end.is_none() {
            match wav_meta(&root.join(&r.sample)).and_then(|m| m.loop_points) {
                Some((s, e)) => {
                    r.loop_start = s;
                    r.loop_end = Some(e);
                }
                None => r.loop_mode = LoopMode::NoLoop,
            }
        }
    }
    for (op, n) in &inst.ignored {
        warnings.push(format!("`{op}` not played ({n}×)"));
    }
    inst.ignored.clear();
    Ok(Imported { name: stem(path), format: "SFZ", inst, samples, warnings })
}

/// A WAV file's `smpl` chunk: its unity note and its first loop (frames, end inclusive).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WavMeta {
    pub root: Option<u8>,
    pub loop_points: Option<(u64, u64)>,
}

/// Reads the `smpl` chunk of a RIFF/WAVE file (chunk headers only, no audio); `None` for
/// anything else or a file without one.
pub fn wav_meta(path: &Path) -> Option<WavMeta> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = [0u8; 12];
    f.read_exact(&mut h).ok()?;
    if &h[0..4] != b"RIFF" || &h[8..12] != b"WAVE" {
        return None;
    }
    let len = f.metadata().ok()?.len();
    let mut at = 12u64;
    for _ in 0..4096 {
        if at + 8 > len {
            return None;
        }
        f.seek(SeekFrom::Start(at)).ok()?;
        let mut c = [0u8; 8];
        f.read_exact(&mut c).ok()?;
        let size = u32::from_le_bytes([c[4], c[5], c[6], c[7]]) as u64;
        if &c[0..4] == b"smpl" {
            if !(36..=1 << 20).contains(&size) {
                return None;
            }
            let mut b = vec![0u8; size as usize];
            f.read_exact(&mut b).ok()?;
            return Some(parse_smpl(&b));
        }
        at += 8 + size + (size & 1);
    }
    None
}

fn parse_smpl(b: &[u8]) -> WavMeta {
    let u = |i: usize| b.get(i..i + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]));
    let root = u(12).filter(|&n| n <= 127).map(|n| n as u8);
    let loops = u(28).unwrap_or(0);
    let loop_points = if loops > 0 {
        match (u(36 + 8), u(36 + 12)) {
            (Some(s), Some(e)) if e > s => Some((u64::from(s), u64::from(e))),
            _ => None,
        }
    } else {
        None
    };
    WavMeta { root, loop_points }
}

/// Refuses a recording that cannot play: non-finite samples or peaks over +24 dBFS (as
/// [`super::multi::build`] does), named so the message says which.
pub fn guard(name: &str, a: &Audio) -> Result<(), String> {
    if a.content().iter().any(|x| !x.is_finite() || x.abs() > 15.85) {
        return Err(format!("{name}: non-finite samples or peaks over +24 dBFS"));
    }
    if a.frames == 0 {
        return Err(format!("{name}: the recording is empty"));
    }
    Ok(())
}

/// A copy of `a` with a crossfade of `frames` baked in before the loop's end (inclusive
/// `end`), so the wrap to `start` is seamless in any player; `power` for equal power
/// (unrelated material), else equal gain. The fade is shortened to fit before `start`.
pub fn bake_crossfade(a: &Audio, start: u64, end: u64, frames: u64, power: bool) -> Audio {
    let mut d = a.content().to_vec();
    let n = a.frames as u64;
    let (ls, le) = (start.min(n), (end + 1).min(n));
    let x = frames.min(ls).min(le.saturating_sub(ls)) as usize;
    if x >= 2 {
        let (ls, le) = (ls as usize, le as usize);
        let src: Vec<f32> = d[2 * (ls - x)..2 * ls].to_vec();
        for j in 0..x {
            let t = (j as f32 + 0.5) / x as f32;
            let (ga, gb) = if power { ((1.0 - t).sqrt(), t.sqrt()) } else { (1.0 - t, t) };
            let f = le - x + j;
            for c in 0..2 {
                d[2 * f + c] = d[2 * f + c] * ga + src[2 * j + c] * gb;
            }
        }
    }
    Audio::from_stereo(d, a.sr, a.channels)
}

/// A float with no more digits than it needs (Rust's shortest round-trip form).
fn num(x: f32) -> String {
    if x == x.trunc() && x.abs() < 1e9 {
        format!("{}", x as i64)
    } else {
        format!("{x}")
    }
}

fn target_name(t: Target) -> &'static str {
    match t {
        Target::Volume => "volume",
        Target::Amplitude => "amplitude",
        Target::Pan => "pan",
        Target::Tune => "tune",
        Target::AmpVeltrack => "amp_veltrack",
        Target::Delay => "ampeg_delay",
        Target::Attack => "ampeg_attack",
        Target::Hold => "ampeg_hold",
        Target::Decay => "ampeg_decay",
        Target::Sustain => "ampeg_sustain",
        Target::Release => "ampeg_release",
        Target::Offset => "offset",
    }
}

/// One region's opcodes (defaults left out), `sample=` last since a sample path may hold
/// spaces and runs to the end of the line.
fn region_ops(r: &Region, sample: &str) -> String {
    let d = Region::default();
    let mut s = String::from("<region>");
    let mut op = |k: &str, v: String| {
        let _ = write!(s, " {k}={v}");
    };
    if r.lokey != d.lokey {
        op("lokey", r.lokey.to_string());
    }
    if r.hikey != d.hikey {
        op("hikey", r.hikey.to_string());
    }
    if r.lovel != d.lovel {
        op("lovel", r.lovel.to_string());
    }
    if r.hivel != d.hivel {
        op("hivel", r.hivel.to_string());
    }
    if r.keycenter != d.keycenter {
        op("pitch_keycenter", num(r.keycenter.round().clamp(0.0, 127.0)));
    }
    if r.keytrack != d.keytrack {
        op("pitch_keytrack", num(r.keytrack));
    }
    if r.tune != 0.0 {
        op("tune", num(r.tune));
    }
    if r.volume != 0.0 {
        op("volume", num(r.volume));
    }
    if r.amplitude != 1.0 {
        op("amplitude", num(r.amplitude * 100.0));
    }
    if r.pan != 0.0 {
        op("pan", num(r.pan * 100.0));
    }
    if r.amp_veltrack != 1.0 {
        op("amp_veltrack", num(r.amp_veltrack * 100.0));
    }
    for &(v, g) in &r.velcurve {
        op(&format!("amp_velcurve_{v}"), num(g));
    }
    let pair = |op: &mut dyn FnMut(&str, String), lo: &str, hi: &str, x: (u8, u8), dx: (u8, u8)| {
        if x != dx {
            op(lo, x.0.to_string());
            op(hi, x.1.to_string());
        }
    };
    pair(&mut op, "xfin_lovel", "xfin_hivel", r.xfin_vel, d.xfin_vel);
    pair(&mut op, "xfout_lovel", "xfout_hivel", r.xfout_vel, d.xfout_vel);
    pair(&mut op, "xfin_lokey", "xfin_hikey", r.xfin_key, d.xfin_key);
    pair(&mut op, "xfout_lokey", "xfout_hikey", r.xfout_key, d.xfout_key);
    if !r.xf_power {
        op("xf_velcurve", "gain".into());
    }
    if r.trigger == Trigger::Release {
        op("trigger", "release".into());
    }
    if r.seq_length > 1 {
        op("seq_length", r.seq_length.to_string());
        op("seq_position", r.seq_position.to_string());
    }
    if r.lorand != 0.0 {
        op("lorand", num(r.lorand));
    }
    if r.hirand != 1.0 {
        op("hirand", num(r.hirand));
    }
    let e = &r.eg;
    for (k, v, dv) in [
        ("ampeg_delay", e.delay, 0.0),
        ("ampeg_attack", e.attack, 0.0),
        ("ampeg_hold", e.hold, 0.0),
        ("ampeg_decay", e.decay, 0.0),
        ("ampeg_release", e.release, 0.0),
    ] {
        if v != dv {
            op(k, num(v));
        }
    }
    if e.sustain != 1.0 {
        op("ampeg_sustain", num(e.sustain * 100.0));
    }
    if r.rt_decay != 0.0 {
        op("rt_decay", num(r.rt_decay));
    }
    if r.offset != 0 {
        op("offset", r.offset.to_string());
    }
    if let Some(end) = r.end {
        op("end", end.to_string());
    }
    match r.loop_mode {
        LoopMode::NoLoop => {}
        LoopMode::OneShot => op("loop_mode", "one_shot".into()),
        LoopMode::Continuous => op("loop_mode", "loop_continuous".into()),
        LoopMode::Sustain => op("loop_mode", "loop_sustain".into()),
    }
    if r.loop_start != 0 {
        op("loop_start", r.loop_start.to_string());
    }
    if let Some(le) = r.loop_end {
        op("loop_end", le.to_string());
    }
    if r.group != 0 {
        op("group", r.group.to_string());
    }
    if r.off_by != 0 {
        op("off_by", r.off_by.to_string());
    }
    if let Some(k) = r.sw_last {
        op("sw_last", k.to_string());
    }
    if let Some(l) = &r.sw_label {
        let l: String = l.split_whitespace().collect::<Vec<_>>().join("_");
        if !l.is_empty() {
            op("sw_label", l);
        }
    }
    for m in &r.note_mods {
        let t = target_name(m.target);
        op(&format!("{t}_oncc{}", m.cc), num(m.amount));
        if m.curve != 0 {
            op(&format!("{t}_curvecc{}", m.cc), m.curve.to_string());
        }
    }
    let _ = write!(s, " sample={sample}");
    s
}

/// The instrument as SFZ text: a comment line (`header`), the keyswitch range and default in
/// `<global>`, then one `<region>` per zone with every opcode the Multi voice plays (defaults
/// left out); `name(sample)` gives what each `sample=` says (a project source's `src<id>`, or
/// an exported file's path), and a zone it names nothing for is left out.
pub fn write_map(inst: &sfz::Instrument, header: &str, name: impl Fn(&str) -> Option<String>) -> String {
    let mut s = String::new();
    for line in header.lines() {
        let _ = writeln!(s, "// {line}");
    }
    let mut global = vec![];
    if let Some((lo, hi)) = inst.sw_range {
        global.push(format!("sw_lokey={lo} sw_hikey={hi}"));
    }
    if let Some(k) = inst.sw_default {
        global.push(format!("sw_default={k}"));
    }
    if !global.is_empty() {
        let _ = writeln!(s, "<global> {}", global.join(" "));
    }
    for r in &inst.regions {
        if let Some(n) = name(&r.sample) {
            let _ = writeln!(s, "{}", region_ops(r, &n));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sfz::{Eg, NoteMod};

    #[test]
    fn written_regions_parse_back_the_same() {
        let a = Region {
            sample: "x".into(),
            lokey: 10,
            hikey: 20,
            lovel: 5,
            hivel: 90,
            keycenter: 15.0,
            keytrack: 50.0,
            tune: -12.5,
            volume: -3.25,
            amplitude: 0.5,
            pan: -0.25,
            amp_veltrack: 0.4,
            velcurve: vec![(1, 0.1), (127, 1.0)],
            xfin_vel: (5, 20),
            xfout_vel: (70, 90),
            xfin_key: (10, 12),
            xfout_key: (18, 20),
            xf_power: false,
            trigger: Trigger::Release,
            seq_length: 3,
            seq_position: 2,
            lorand: 0.25,
            hirand: 0.5,
            eg: Eg { delay: 0.01, attack: 0.02, hold: 0.03, decay: 0.4, sustain: 0.5, release: 1.5 },
            rt_decay: 3.0,
            offset: 100,
            end: Some(4000),
            loop_mode: LoopMode::Sustain,
            loop_start: 200,
            loop_end: Some(3000),
            group: 4,
            off_by: 4,
            sw_last: Some(24),
            sw_label: Some("Soft Pedal".into()),
            note_mods: vec![NoteMod { target: Target::Release, cc: 133, amount: -0.5, curve: 4 }],
        };
        let inst = sfz::Instrument {
            regions: vec![a.clone(), Region { sample: "y".into(), ..Default::default() }],
            sw_range: Some((24, 25)),
            sw_default: Some(24),
            ignored: vec![],
        };
        let text = write_map(&inst, "test", |n| Some(format!("my {n}.wav")));
        let back = sfz::parse(&text, Path::new(".")).unwrap();
        assert!(back.ignored.is_empty(), "{:?}\n{text}", back.ignored);
        assert_eq!((back.sw_range, back.sw_default), (Some((24, 25)), Some(24)));
        let b = &back.regions[0];
        assert_eq!(b.sample, "my x.wav");
        assert_eq!(Region { sample: "x".into(), ..b.clone() }, a, "{text}");
        assert_eq!(back.regions[1], Region { sample: "my y.wav".into(), ..Default::default() });
    }

    #[test]
    fn smpl_chunks_give_root_and_loop() {
        let mut b = vec![0u8; 36 + 24];
        b[12..16].copy_from_slice(&62u32.to_le_bytes());
        b[28..32].copy_from_slice(&1u32.to_le_bytes());
        b[44..48].copy_from_slice(&100u32.to_le_bytes());
        b[48..52].copy_from_slice(&900u32.to_le_bytes());
        assert_eq!(parse_smpl(&b), WavMeta { root: Some(62), loop_points: Some((100, 900)) });
    }
}
