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
    let mut inst = sfz::load_chop(path)?;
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
        if matches!(r.loop_mode, LoopMode::Continuous | LoopMode::Sustain | LoopMode::Release) && r.loop_end.is_none() {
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
        Target::Cutoff => "cutoff",
        Target::Resonance => "resonance",
    }
}

/// `r` with what its CC modulations put on it at the CCs' defaults taken off again (the parser
/// applies them when it reads a map: [`sfz::Region::cc_mods`]), so writing the result and the
/// modulations reads back as `r`.
fn base_of(r: &Region) -> Region {
    let mut b = r.clone();
    for m in &r.cc_mods {
        let x = m.amount * m.def;
        match m.target {
            Target::Volume => b.volume -= x,
            Target::Amplitude => b.amplitude = r.amplitude_free,
            Target::Pan => b.pan -= x / 100.0,
            Target::Tune => b.tune -= x,
            Target::AmpVeltrack => b.amp_veltrack -= x / 100.0,
            Target::Delay => b.eg.delay -= x,
            Target::Attack => b.eg.attack -= x,
            Target::Hold => b.eg.hold -= x,
            Target::Decay => b.eg.decay -= x,
            Target::Sustain => b.eg.sustain -= x / 100.0,
            Target::Release => b.eg.release -= x,
            Target::Offset => b.offset = (r.offset as f32 - x).max(0.0).round() as u64,
            Target::Cutoff => {
                if let Some(f) = b.filter.as_mut() {
                    f.cutoff /= (x / 1200.0).exp2();
                }
            }
            Target::Resonance => {
                if let Some(f) = b.filter.as_mut() {
                    f.resonance -= x;
                }
            }
        }
    }
    b
}

fn fil_name(k: sfz::FilType) -> &'static str {
    use sfz::FilType as F;
    match k {
        F::Lpf1p => "lpf_1p",
        F::Hpf1p => "hpf_1p",
        F::Bpf1p => "bpf_1p",
        F::Lpf2p => "lpf_2p",
        F::Hpf2p => "hpf_2p",
        F::Bpf2p => "bpf_2p",
        F::Brf2p => "brf_2p",
    }
}

/// One region's opcodes (defaults left out), `sample=` last since a sample path may hold
/// spaces and runs to the end of the line.
fn region_ops(r: &Region, sample: &str) -> String {
    let d = Region::default();
    let src = r;
    let b = base_of(r);
    let r = &b;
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
        LoopMode::Release => op("loop_mode", "loop_release".into()),
    }
    if r.loop_start != 0 {
        op("loop_start", r.loop_start.to_string());
    }
    if let Some(le) = r.loop_end {
        op("loop_end", le.to_string());
    }
    if r.loop_type != sfz::LoopType::Forward {
        op("loop_type", r.loop_type.name().into());
    }
    if r.loop_count != 0 {
        op("loop_count", r.loop_count.to_string());
    }
    if r.loop_crossfade > 0.0 {
        op("loop_crossfade", num(r.loop_crossfade));
    }
    for (i, l) in r.loops.iter().enumerate().take(sfz::MAX_LOOPS - 1) {
        let n = i + 2;
        let mode = match l.mode {
            LoopMode::Sustain => "loop_sustain",
            LoopMode::Release => "loop_release",
            _ => "loop_continuous",
        };
        op(&format!("loop{n}_mode"), mode.into());
        op(&format!("loop{n}_start"), l.start.to_string());
        op(&format!("loop{n}_end"), l.end.to_string());
        if l.kind != sfz::LoopType::Forward {
            op(&format!("loop{n}_type"), l.kind.name().into());
        }
        if l.count != 0 {
            op(&format!("loop{n}_count"), l.count.to_string());
        }
        if l.crossfade > 0.0 {
            op(&format!("loop{n}_crossfade"), num(l.crossfade));
        }
    }
    // live CC conditions (the Layer-select axis, CC-range groups), MIDI channels, held keyswitch
    for c in &r.cc_conds {
        let seven = |x: f32| ((x * 127.0) - (x * 127.0).round()).abs() < 1e-3;
        if c.lo > 0.0 {
            if seven(c.lo) {
                op(&format!("locc{}", c.cc), num((c.lo * 127.0).round()));
            } else {
                op(&format!("lohdcc{}", c.cc), num(c.lo));
            }
        }
        if c.hi < 1.0 {
            if seven(c.hi) {
                op(&format!("hicc{}", c.cc), num((c.hi * 127.0).round()));
            } else {
                op(&format!("hihdcc{}", c.cc), num(c.hi));
            }
        }
    }
    if r.lochan != 1 {
        op("lochan", r.lochan.to_string());
    }
    if r.hichan != 16 {
        op("hichan", r.hichan.to_string());
    }
    if let Some(k) = r.sw_down {
        op("sw_down", k.to_string());
    }
    // drawn envelopes
    for e in &r.flex {
        let n = e.n;
        for (i, p) in e.points.iter().enumerate() {
            op(&format!("eg{n:02}_time{i}"), num(p.time));
            op(&format!("eg{n:02}_level{i}"), num(p.level));
            if p.shape != 0.0 {
                op(&format!("eg{n:02}_shape{i}"), num(p.shape));
            }
        }
        op(&format!("eg{n:02}_sustain"), e.sustain.to_string());
        if e.amp {
            op(&format!("eg{n:02}_ampeg"), "1".into());
        }
        for (k, v) in [("pan", e.pan), ("pitch", e.pitch), ("cutoff", e.cutoff)] {
            if v != 0.0 {
                op(&format!("eg{n:02}_{k}"), num(v));
            }
        }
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
    if let Some(f) = &r.filter {
        if f.kind != sfz::FilType::Lpf2p {
            op("fil_type", fil_name(f.kind).into());
        }
        op("cutoff", num(f.cutoff));
        if f.resonance != 0.0 {
            op("resonance", num(f.resonance));
        }
        if f.keytrack != 0.0 {
            op("fil_keytrack", num(f.keytrack));
        }
        if f.keycenter != 60.0 {
            op("fil_keycenter", num(f.keycenter.round().clamp(0.0, 127.0)));
        }
        if f.veltrack != 0.0 {
            op("fil_veltrack", num(f.veltrack));
        }
    }
    for (pre, e) in [("fileg", &r.fileg), ("pitcheg", &r.pitcheg)] {
        let de = sfz::ModEg::default();
        for (k, v, dv) in [
            ("delay", e.delay, de.delay),
            ("start", e.start * 100.0, de.start * 100.0),
            ("attack", e.attack, de.attack),
            ("hold", e.hold, de.hold),
            ("decay", e.decay, de.decay),
            ("sustain", e.sustain * 100.0, de.sustain * 100.0),
            ("release", e.release, de.release),
            ("depth", e.depth, de.depth),
            ("vel2depth", e.vel2depth, de.vel2depth),
        ] {
            if v != dv {
                op(&format!("{pre}_{k}"), num(v));
            }
        }
    }
    // CC modulations for the CCs' live values (their defaults' share is off the base above)
    for m in &src.cc_mods {
        let t = target_name(m.target);
        op(&format!("{t}_oncc{}", m.cc), num(m.amount));
        if m.curve != 0 {
            op(&format!("{t}_curvecc{}", m.cc), m.curve.to_string());
        }
        if m.smooth > 0.0 {
            op(&format!("{t}_smoothcc{}", m.cc), num(m.smooth * 1000.0));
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
    // the CCs' values before any moves, where the instrument set them (`set_hdccN`): what its
    // CC modulations were read at, found back through their curves
    let mut ccs: Vec<(u8, f32)> = vec![];
    for m in inst.regions.iter().flat_map(|r| r.cc_mods.iter()) {
        if !ccs.iter().any(|c| c.0 == m.cc) {
            ccs.push((m.cc, inst.curves.invert(m.curve, m.def)));
        }
    }
    // and the CCs live conditions read before they arrive
    for c in inst.regions.iter().flat_map(|r| r.cc_conds.iter()) {
        if !ccs.iter().any(|x| x.0 == c.cc) {
            ccs.push((c.cc, c.def));
        }
    }
    ccs.sort_by_key(|c| c.0);
    let mut set: Vec<String> = ccs
        .iter()
        .filter(|(cc, x)| (x - sfz::Curves::default_cc(*cc as u16)).abs() > 1e-6)
        .map(|(cc, x)| format!("set_hdcc{cc}={}", num(*x)))
        .collect();
    if let Some(l) = inst.layer {
        set.push(format!("chop_layer_cc={} chop_layer_src={}", l.cc, if l.knob { "knob" } else { "cc" }));
    }
    if !set.is_empty() {
        let _ = writeln!(s, "<control> {}", set.join(" "));
    }
    for (idx, t) in inst.curves.custom() {
        let pts: Vec<String> = t.iter().enumerate().map(|(i, v)| format!("v{i:03}={}", num(*v))).collect();
        let _ = writeln!(s, "<curve> curve_index={idx} {}", pts.join(" "));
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
            amplitude_free: 0.5,
            ..Default::default()
        };
        let inst = sfz::Instrument {
            regions: vec![a.clone(), Region { sample: "y".into(), ..Default::default() }],
            sw_range: Some((24, 25)),
            sw_default: Some(24),
            ignored: vec![],
            curves: Default::default(),
            layer: None,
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

    /// Two regions read the same, floats to a hair (a CC default's share is taken off and put back).
    fn same(a: &Region, b: &Region) -> bool {
        let close = |x: f32, y: f32| (x - y).abs() <= 1e-4 * (1.0 + x.abs().max(y.abs()));
        let mut b2 = b.clone();
        let mut ok = close(a.volume, b.volume) && close(a.pan, b.pan) && close(a.tune, b.tune) && close(a.amplitude, b.amplitude);
        ok &= close(a.eg.release, b.eg.release) && close(a.eg.attack, b.eg.attack) && close(a.eg.sustain, b.eg.sustain);
        ok &= a.offset.abs_diff(b.offset) <= 1;
        match (&a.filter, &b.filter) {
            (Some(x), Some(y)) => ok &= close(x.cutoff, y.cutoff) && close(x.resonance, y.resonance),
            (None, None) => {}
            _ => return false,
        }
        b2.volume = a.volume;
        b2.pan = a.pan;
        b2.tune = a.tune;
        b2.amplitude = a.amplitude;
        b2.eg = a.eg;
        b2.offset = a.offset;
        if let (Some(x), Some(y)) = (&a.filter, b2.filter.as_mut()) {
            y.cutoff = x.cutoff;
            y.resonance = x.resonance;
        }
        for (m, n) in b2.cc_mods.iter_mut().zip(&a.cc_mods) {
            ok &= close(m.def, n.def);
            m.def = n.def;
        }
        ok && b2 == *a
    }

    #[test]
    fn the_filter_envelopes_and_live_cc_modulations_write_and_read_back() {
        let text = "<control> set_cc1=64 set_hdcc74=0.25
            <curve> curve_index=9 v000=0 v064=0.8 v127=1
            <region> sample=a.wav lokey=40 hikey=60 fil_type=hpf_2p cutoff=800 resonance=6 fil_keytrack=50 fil_keycenter=48
              fil_veltrack=1200 fileg_attack=0.1 fileg_decay=0.3 fileg_sustain=40 fileg_depth=2400 fileg_vel2depth=-600
              fileg_start=10 fileg_release=0.5 fileg_hold=0.05 fileg_delay=0.01
              pitcheg_attack=0.02 pitcheg_depth=-100 pitcheg_decay=0.2
              cutoff_oncc74=3600 cutoff_curvecc74=4 resonance_oncc71=12 volume_oncc1=-6 volume_curvecc1=9
              volume_smoothcc1=40 pan_oncc10=100 tune_oncc1=50 ampeg_release_oncc72=2 offset_oncc20=500 amplitude_oncc11=100
            <region> sample=b.wav lokey=61 amplitude_oncc1=100 pitcheg_depth=1200 pitcheg_vel2depth=100";
        let a = sfz::parse(text, Path::new(".")).unwrap();
        assert!(a.ignored.is_empty(), "{:?}", a.ignored);
        let out = write_map(&a, "test", |n| Some(format!("my {n}")));
        let b = sfz::parse(&out, Path::new(".")).unwrap();
        assert!(b.ignored.is_empty(), "{:?}\n{out}", b.ignored);
        assert_eq!(a.curves, b.curves, "{out}");
        assert_eq!(a.regions.len(), b.regions.len());
        for (x, y) in a.regions.iter().zip(&b.regions) {
            let y = Region { sample: x.sample.clone(), ..y.clone() };
            assert!(same(x, &y), "{x:#?}\n{y:#?}\n{out}");
        }
        // the mod wheel's layer starts at the wheel's set value, both times, its own level kept
        assert!((a.regions[1].amplitude - 64.0 / 127.0).abs() < 1e-6 && (b.regions[1].amplitude - a.regions[1].amplitude).abs() < 1e-6);
        assert_eq!(b.regions[1].amplitude_free, 1.0);
        // and once more: a written map writes the same text again
        let again = write_map(&b, "test", |n| Some(n.to_string()));
        let c = sfz::parse(&again, Path::new(".")).unwrap();
        for (x, y) in a.regions.iter().zip(&c.regions) {
            let y = Region { sample: x.sample.clone(), ..y.clone() };
            assert!(same(x, &y), "{x:#?}\n{y:#?}");
        }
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
