//! SoundFont 2 (and MuseScore's Ogg-compressed SF3) read into Chop Multi zones (design
//! `chop.md` §5 Import: `chop/sf2.rs`).
//!
//! The RIFF `sfbk` file holds the sample pool (`smpl`, plus `sm24` for 24-bit) and the hydra
//! (`pdta`): presets (`phdr`/`pbag`/`pmod`/`pgen`) whose zones point at instruments
//! (`inst`/`ibag`/`imod`/`igen`) whose zones point at samples (`shdr`). One preset becomes one
//! map, as the SoundFont 2.04 spec plays it:
//!
//! - **Zones:** a preset or instrument's first zone without an instrument / sample generator
//!   is its global zone, the defaults of its other zones. Each preset zone × instrument zone
//!   whose key and velocity ranges meet is a region over the intersection.
//! - **Generators:** an instrument zone's value (or its global zone's, or the spec default);
//!   a preset zone's value (or its global zone's) is added to it, for the generators a preset
//!   may set (not the sample offsets, sample modes, exclusive class or overrides).
//! - **Pitch:** `overridingRootKey`, else the sample's `originalPitch`; `coarseTune` and
//!   `fineTune` plus the sample's `pitchCorrection`; `scaleTuning` as the key tracking;
//!   `keynum` / `velocity` overrides as fixed key and velocity.
//! - **Level:** `initialAttenuation` in centibels, scaled by 0.4 as EMU's hardware and
//!   FluidSynth play it (fonts are voiced for that); velocity by the spec's default
//!   modulator (concave, 96 dB), which is SFZ's own square law; `pan` (±50 % = hard).
//! - **Envelope:** the volume envelope's delay, attack, hold, decay and release in timecents
//!   (`2^(tc/1200)` s, −12000 = none), sustain in centibels of attenuation; key-scaled hold
//!   and decay at the zone's root key.
//! - **Sample:** start, end and loop offsets with their coarse parts (32768 frames),
//!   `sampleModes` (no loop, loop, loop while held then play on), `exclusiveClass` as a
//!   choke group (`group` = `off_by`).
//! - **Stereo:** a left sample and its linked right sample on twin zones play as one stereo
//!   recording (centred); a link without its twin plays mono, panned as written.
//!
//! The filter (cutoff, resonance, with the default velocity-to-cutoff modulator) and the
//! modulation envelope to pitch and to the cutoff play through the Multi voice's SFZ filter
//! and envelopes. Modulators other than the defaults, the LFOs and the effect sends are not
//! played: each is counted in a warning. ROM samples are refused.

use std::collections::HashMap;

use super::import::{ImportSample, Imported, SampleData};
use crate::sfz::{self, Eg, FilType, Filter, LoopMode, ModEg, Region};

/// A preset of the file, as a picker lists it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    /// Its place in the file (what [`import`] takes).
    pub index: usize,
    pub name: String,
    pub bank: u16,
    pub program: u16,
}

const G_START: usize = 0;
const G_END: usize = 1;
const G_LOOP_START: usize = 2;
const G_LOOP_END: usize = 3;
const G_START_COARSE: usize = 4;
const G_FILTER_FC: usize = 8;
const G_FILTER_Q: usize = 9;
const G_MODENV_PITCH: usize = 7;
const G_MODENV_FC: usize = 11;
const G_MOD_DELAY: usize = 25;
const G_MOD_ATTACK: usize = 26;
const G_MOD_HOLD: usize = 27;
const G_MOD_DECAY: usize = 28;
const G_MOD_SUSTAIN: usize = 29;
const G_MOD_RELEASE: usize = 30;
const G_MOD_KEY_HOLD: usize = 31;
const G_MOD_KEY_DECAY: usize = 32;
const G_END_COARSE: usize = 12;
const G_PAN: usize = 17;
const G_DELAY: usize = 33;
const G_ATTACK: usize = 34;
const G_HOLD: usize = 35;
const G_DECAY: usize = 36;
const G_SUSTAIN: usize = 37;
const G_RELEASE: usize = 38;
const G_KEY_HOLD: usize = 39;
const G_KEY_DECAY: usize = 40;
const G_INSTRUMENT: usize = 41;
const G_KEY_RANGE: usize = 43;
const G_VEL_RANGE: usize = 44;
const G_LOOP_START_COARSE: usize = 45;
const G_KEYNUM: usize = 46;
const G_VELOCITY: usize = 47;
const G_ATTENUATION: usize = 48;
const G_LOOP_END_COARSE: usize = 50;
const G_COARSE: usize = 51;
const G_FINE: usize = 52;
const G_SAMPLE: usize = 53;
const G_MODES: usize = 54;
const G_SCALE: usize = 56;
const G_EXCLUSIVE: usize = 57;
const G_ROOT: usize = 58;
const GENS: usize = 61;

/// Generators a preset zone may not set (they only mean something on an instrument zone).
const INSTRUMENT_ONLY: [usize; 14] = [
    G_START,
    G_END,
    G_LOOP_START,
    G_LOOP_END,
    G_START_COARSE,
    G_END_COARSE,
    G_LOOP_START_COARSE,
    G_LOOP_END_COARSE,
    G_KEYNUM,
    G_VELOCITY,
    G_SAMPLE,
    G_MODES,
    G_EXCLUSIVE,
    G_ROOT,
];

/// Generators not played (those that change the sound), with the words a warning names them by.
const NOT_PLAYED: [(usize, &str); 6] = [
    (5, "modulation LFO to pitch"),
    (6, "vibrato"),
    (10, "modulation LFO to filter"),
    (13, "tremolo (modulation LFO to volume)"),
    (15, "chorus send"),
    (16, "reverb send"),
];

fn default_gen(g: usize) -> i32 {
    match g {
        G_FILTER_FC => 13500,
        21 | 23 | 25..=28 | 30 | G_DELAY..=G_DECAY | G_RELEASE => -12000,
        G_KEY_RANGE | G_VEL_RANGE => 127 << 8,
        G_KEYNUM | G_VELOCITY | G_ROOT => -1,
        G_SCALE => 100,
        _ => 0,
    }
}

/// One zone's generators as written (raw 16-bit amounts) and whether it has modulators.
#[derive(Clone, Debug)]
struct Zone {
    gens: [Option<u16>; GENS],
    mods: usize,
}

impl Zone {
    fn get(&self, g: usize) -> Option<i32> {
        self.gens.get(g).copied().flatten().map(|v| match g {
            G_KEY_RANGE | G_VEL_RANGE | G_INSTRUMENT | G_SAMPLE | G_MODES | G_EXCLUSIVE => i32::from(v),
            _ => i32::from(v as i16),
        })
    }
    fn range(&self, g: usize) -> Option<(u8, u8)> {
        self.gens[g].map(|v| ((v & 0xff) as u8, (v >> 8) as u8))
    }
}

struct Sample {
    name: String,
    start: u32,
    end: u32,
    loop_start: u32,
    loop_end: u32,
    sr: u32,
    pitch: u8,
    correction: i8,
    link: u16,
    kind: u16,
}

struct Header {
    name: String,
    bank: u16,
    program: u16,
    zones: Vec<Zone>,
}

/// A parsed SoundFont, borrowing its sample pool from the file's bytes.
pub struct SoundFont<'a> {
    pub name: String,
    presets: Vec<Header>,
    insts: Vec<Header>,
    samples: Vec<Sample>,
    smpl: &'a [u8],
    sm24: Option<&'a [u8]>,
    /// SF3: each sample is an Ogg Vorbis stream in the pool (offsets in bytes).
    compressed: bool,
}

fn u16le(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32le(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

fn text(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

/// RIFF chunks as (id, body).
type Chunks<'a> = Vec<(&'a [u8], &'a [u8])>;

/// The chunks of a RIFF list body, as (id, body).
fn chunks(b: &[u8]) -> Result<Chunks<'_>, String> {
    let mut out = vec![];
    let mut at = 0;
    while at + 8 <= b.len() {
        let id = &b[at..at + 4];
        let len = u32le(b, at + 4) as usize;
        let body = at + 8;
        let end = body.checked_add(len).filter(|&e| e <= b.len()).ok_or("a chunk runs past the end of the file")?;
        out.push((id, &b[body..end]));
        at = end + (len & 1);
    }
    Ok(out)
}

fn list<'a>(top: &[(&'a [u8], &'a [u8])], kind: &[u8]) -> Option<&'a [u8]> {
    top.iter().find(|(id, body)| *id == b"LIST" && body.len() >= 4 && &body[..4] == kind).map(|(_, b)| &b[4..])
}

fn records<'a>(sub: &[(&'a [u8], &'a [u8])], id: &[u8], size: usize) -> Result<Vec<&'a [u8]>, String> {
    let body = sub.iter().find(|(i, _)| *i == id).map(|(_, b)| *b).ok_or_else(|| format!("no `{}` chunk", String::from_utf8_lossy(id)))?;
    if body.len() % size != 0 || body.len() < size {
        return Err(format!("the `{}` chunk is malformed", String::from_utf8_lossy(id)));
    }
    Ok(body.chunks_exact(size).collect())
}

/// Zones of headers whose bag indices are `bags[i]..bags[i+1]`, from the bag, generator and
/// modulator records.
fn zones(first: &[usize], bags: &[&[u8]], gens: &[&[u8]], mods_len: usize) -> Result<Vec<Vec<Zone>>, String> {
    let mut out = vec![];
    for w in first.windows(2) {
        let (a, b) = (w[0], w[1]);
        if a > b || b >= bags.len() {
            return Err("zone indices out of order".into());
        }
        let mut zs = vec![];
        for z in a..b {
            let (g0, g1) = (u16le(bags[z], 0) as usize, u16le(bags[z + 1], 0) as usize);
            let (m0, m1) = (u16le(bags[z], 2) as usize, u16le(bags[z + 1], 2) as usize);
            if g0 > g1 || g1 > gens.len() {
                return Err("generator indices out of order".into());
            }
            let mut zone = Zone { gens: [None; GENS], mods: m1.min(mods_len).saturating_sub(m0) };
            for g in &gens[g0..g1] {
                let oper = u16le(g, 0) as usize;
                if oper < GENS {
                    zone.gens[oper] = Some(u16le(g, 2));
                }
            }
            zs.push(zone);
        }
        out.push(zs);
    }
    Ok(out)
}

impl<'a> SoundFont<'a> {
    /// Parses the file (the hydra; samples are read when a preset is imported).
    pub fn parse(bytes: &'a [u8]) -> Result<Self, String> {
        if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"sfbk" {
            return Err("not a SoundFont (no RIFF sfbk header)".into());
        }
        let size = (u32le(bytes, 4) as usize).saturating_add(8).min(bytes.len());
        let top = chunks(&bytes[12..size])?;
        let info = chunks(list(&top, b"INFO").ok_or("no INFO list")?)?;
        let major = info.iter().find(|(id, b)| *id == b"ifil" && b.len() >= 4).map_or(2, |(_, b)| u16le(b, 0));
        if !(2..=3).contains(&major) {
            return Err(format!("SoundFont version {major} is not supported"));
        }
        let name = info.iter().find(|(id, _)| *id == b"INAM").map(|(_, b)| text(b)).unwrap_or_default();
        let sdta = chunks(list(&top, b"sdta").ok_or("no sample data (sdta)")?)?;
        let smpl = sdta.iter().find(|(id, _)| *id == b"smpl").map(|(_, b)| *b).unwrap_or(&[]);
        let sm24 = sdta.iter().find(|(id, _)| *id == b"sm24").map(|(_, b)| *b);
        let pdta = chunks(list(&top, b"pdta").ok_or("no preset data (pdta)")?)?;
        let phdr = records(&pdta, b"phdr", 38)?;
        let pbag = records(&pdta, b"pbag", 4)?;
        let pmod = records(&pdta, b"pmod", 10)?;
        let pgen = records(&pdta, b"pgen", 4)?;
        let inst = records(&pdta, b"inst", 22)?;
        let ibag = records(&pdta, b"ibag", 4)?;
        let imod = records(&pdta, b"imod", 10)?;
        let igen = records(&pdta, b"igen", 4)?;
        let shdr = records(&pdta, b"shdr", 46)?;
        if phdr.len() < 2 || inst.len() < 2 || shdr.len() < 2 {
            return Err("the SoundFont has no presets, instruments or samples".into());
        }
        let pfirst: Vec<usize> = phdr.iter().map(|r| u16le(r, 24) as usize).collect();
        let ifirst: Vec<usize> = inst.iter().map(|r| u16le(r, 20) as usize).collect();
        let pz = zones(&pfirst, &pbag, &pgen, pmod.len())?;
        let iz = zones(&ifirst, &ibag, &igen, imod.len())?;
        let presets = phdr[..phdr.len() - 1]
            .iter()
            .zip(pz)
            .map(|(r, zones)| Header { name: text(&r[..20]), program: u16le(r, 20), bank: u16le(r, 22), zones })
            .collect();
        let insts =
            inst[..inst.len() - 1].iter().zip(iz).map(|(r, zones)| Header { name: text(&r[..20]), bank: 0, program: 0, zones }).collect();
        let samples = shdr[..shdr.len() - 1]
            .iter()
            .map(|r| Sample {
                name: text(&r[..20]),
                start: u32le(r, 20),
                end: u32le(r, 24),
                loop_start: u32le(r, 28),
                loop_end: u32le(r, 32),
                sr: u32le(r, 36),
                pitch: r[40],
                correction: r[41] as i8,
                link: u16le(r, 42),
                kind: u16le(r, 44),
            })
            .collect();
        let compressed = major == 3;
        let sm24 = sm24.filter(|s| !compressed && s.len() >= smpl.len() / 2);
        Ok(SoundFont { name, presets, insts, samples, smpl, sm24, compressed })
    }

    /// The presets, by bank then program (a picker's order).
    pub fn presets(&self) -> Vec<Preset> {
        let mut v: Vec<Preset> = self
            .presets
            .iter()
            .enumerate()
            .map(|(index, p)| Preset { index, name: p.name.clone(), bank: p.bank, program: p.program })
            .collect();
        v.sort_by_key(|p| (p.bank, p.program, p.index));
        v
    }
}

/// The presets of a SoundFont file's bytes.
pub fn presets(bytes: &[u8]) -> Result<Vec<Preset>, String> {
    Ok(SoundFont::parse(bytes)?.presets())
}

fn seconds(tc: i32) -> f32 {
    if tc <= -12000 {
        0.0
    } else {
        2f32.powf(tc.min(8000) as f32 / 1200.0)
    }
}

fn meet(a: (u8, u8), b: (u8, u8)) -> Option<(u8, u8)> {
    let (lo, hi) = (a.0.max(b.0), a.1.min(b.1).min(127));
    (lo <= hi).then_some((lo, hi))
}

/// A region before stereo twins are merged: the sample it reads and who it came from.
struct Pending {
    r: Region,
    sample: usize,
    /// (preset zone, instrument) the region came from: twins share it.
    from: (usize, usize),
    keep: bool,
}

/// Reads preset `preset` (by [`Preset::index`]; the first by bank and program when `None`)
/// of a SoundFont file's bytes.
pub fn import(bytes: &[u8], preset: Option<usize>, file: &str) -> Result<Imported, String> {
    let sf = SoundFont::parse(bytes)?;
    let list = sf.presets();
    let index = match preset {
        Some(i) if i < sf.presets.len() => i,
        Some(i) => return Err(format!("the SoundFont has no preset {i}")),
        None => list.first().map(|p| p.index).ok_or("the SoundFont has no presets")?,
    };
    let p = &sf.presets[index];
    let mut warnings = vec![];
    let mut not_played: HashMap<&str, usize> = HashMap::new();
    let mut mods = 0usize;
    let pglobal = p.zones.first().filter(|z| z.get(G_INSTRUMENT).is_none());
    mods += pglobal.map_or(0, |z| z.mods);
    let mut pending: Vec<Pending> = vec![];
    let mut decoded: HashMap<usize, (Vec<f32>, u32, u16)> = HashMap::new();
    for (pzi, pz) in p.zones.iter().enumerate() {
        let Some(ii) = pz.get(G_INSTRUMENT) else { continue };
        mods += pz.mods;
        let inst = sf.insts.get(ii as usize).ok_or("a preset names an instrument that is not there")?;
        let pkey = pz.range(G_KEY_RANGE).or(pglobal.and_then(|g| g.range(G_KEY_RANGE))).unwrap_or((0, 127));
        let pvel = pz.range(G_VEL_RANGE).or(pglobal.and_then(|g| g.range(G_VEL_RANGE))).unwrap_or((0, 127));
        let iglobal = inst.zones.first().filter(|z| z.get(G_SAMPLE).is_none());
        mods += iglobal.map_or(0, |z| z.mods);
        for iz in &inst.zones {
            let Some(si) = iz.get(G_SAMPLE) else { continue };
            mods += iz.mods;
            let si = si as usize;
            let s = sf.samples.get(si).ok_or("a zone names a sample that is not there")?;
            if s.kind & 0x8000 != 0 {
                return Err(format!("sample `{}` is in ROM, which a SoundFont file cannot carry", s.name));
            }
            let ikey = iz.range(G_KEY_RANGE).or(iglobal.and_then(|g| g.range(G_KEY_RANGE))).unwrap_or((0, 127));
            let ivel = iz.range(G_VEL_RANGE).or(iglobal.and_then(|g| g.range(G_VEL_RANGE))).unwrap_or((0, 127));
            let (Some(key), Some(vel)) = (meet(pkey, ikey), meet(pvel, ivel)) else { continue };
            let inst_v = |g: usize| iz.get(g).or(iglobal.and_then(|z| z.get(g))).unwrap_or_else(|| default_gen(g));
            let preset_v =
                |g: usize| if INSTRUMENT_ONLY.contains(&g) { 0 } else { pz.get(g).or(pglobal.and_then(|z| z.get(g))).unwrap_or(0) };
            let v = |g: usize| inst_v(g) + preset_v(g);
            for &(g, what) in &NOT_PLAYED {
                if v(g) != default_gen(g) {
                    *not_played.entry(what).or_default() += 1;
                }
            }
            let root = match inst_v(G_ROOT) {
                k @ 0..=127 => k,
                _ if s.pitch <= 127 => i32::from(s.pitch),
                _ => 60,
            };
            let scale = v(G_SCALE) as f32;
            let mut tune = (v(G_COARSE) * 100 + v(G_FINE)) as f32 + f32::from(s.correction);
            let mut keytrack = scale;
            let keynum = inst_v(G_KEYNUM);
            if (0..=127).contains(&keynum) {
                // every key plays as this key
                tune += (keynum - root) as f32 * scale;
                keytrack = 0.0;
            }
            let atten = (v(G_ATTENUATION).clamp(0, 1440) as f32) * 0.4;
            let mut volume = -atten / 10.0;
            let mut amp_veltrack = 1.0;
            let fixed_vel = inst_v(G_VELOCITY);
            if (1..=127).contains(&fixed_vel) {
                amp_veltrack = 0.0;
                volume += 40.0 * (fixed_vel as f32 / 127.0).log10();
            }
            let at_key = root.clamp(i32::from(key.0), i32::from(key.1));
            let hold = v(G_HOLD) + (60 - at_key) * v(G_KEY_HOLD);
            let decay = v(G_DECAY) + (60 - at_key) * v(G_KEY_DECAY);
            let sustain = 10f32.powf(-(v(G_SUSTAIN).clamp(0, 1440) as f32) / 200.0);
            let eg = Eg {
                delay: seconds(v(G_DELAY)),
                attack: seconds(v(G_ATTACK)),
                hold: seconds(hold),
                decay: seconds(decay),
                sustain,
                release: seconds(v(G_RELEASE)),
            };
            // the filter: a two-pole low-pass at the zone's cutoff (absolute cents) and resonance
            // (cB of peak), on when the cutoff is under 13500 cents (about 20 kHz) or the
            // modulation envelope moves it; SF2's default modulator takes up to 2400 cents off
            // the cutoff toward soft notes (the SFZ voice: cutoff at velocity 0, raised by
            // `fil_veltrack` cents at full velocity)
            let fc = v(G_FILTER_FC).clamp(1500, 13500);
            let filter = (fc < 13500 || v(G_MODENV_FC) != 0).then(|| Filter {
                kind: FilType::Lpf2p,
                cutoff: 8.176 * 2f32.powf((fc - 2400) as f32 / 1200.0),
                resonance: (v(G_FILTER_Q).clamp(0, 960) as f32) / 10.0,
                keytrack: 0.0,
                keycenter: 60.0,
                veltrack: 2400.0,
            });
            // the modulation envelope (to pitch and to the cutoff, in cents)
            let menv = |depth: i32| ModEg {
                delay: seconds(v(G_MOD_DELAY)),
                start: 0.0,
                attack: seconds(v(G_MOD_ATTACK)),
                hold: seconds(v(G_MOD_HOLD) + (60 - at_key) * v(G_MOD_KEY_HOLD)),
                decay: seconds(v(G_MOD_DECAY) + (60 - at_key) * v(G_MOD_KEY_DECAY)),
                sustain: 1.0 - (v(G_MOD_SUSTAIN).clamp(0, 1000) as f32) / 1000.0,
                release: seconds(v(G_MOD_RELEASE)),
                depth: depth.clamp(-12_000, 12_000) as f32,
                vel2depth: 0.0,
            };
            let fileg = if filter.is_some() && v(G_MODENV_FC) != 0 { menv(v(G_MODENV_FC)) } else { ModEg::default() };
            let pitcheg = if v(G_MODENV_PITCH) != 0 { menv(v(G_MODENV_PITCH)) } else { ModEg::default() };
            if let std::collections::hash_map::Entry::Vacant(e) = decoded.entry(si) {
                e.insert(one(&sf, si)?);
            }
            let frames = decoded[&si].0.len() as i64;
            let (start_off, end_off) = (
                i64::from(inst_v(G_START)) + 32768 * i64::from(inst_v(G_START_COARSE)),
                i64::from(inst_v(G_END)) + 32768 * i64::from(inst_v(G_END_COARSE)),
            );
            let (ls_off, le_off) = (
                i64::from(inst_v(G_LOOP_START)) + 32768 * i64::from(inst_v(G_LOOP_START_COARSE)),
                i64::from(inst_v(G_LOOP_END)) + 32768 * i64::from(inst_v(G_LOOP_END_COARSE)),
            );
            let last = (frames - 1).max(0);
            let end = (last + end_off).clamp(0, last);
            let offset = start_off.clamp(0, end);
            // SF2 loop ends are exclusive; SF3's loop points are relative to the sample
            let base = if sf.compressed { 0 } else { i64::from(s.start) };
            let ls = (i64::from(s.loop_start) - base + ls_off).clamp(0, end);
            let le = (i64::from(s.loop_end) - base - 1 + le_off).clamp(0, end);
            let loop_mode = match inst_v(G_MODES) & 3 {
                1 if le > ls => LoopMode::Continuous,
                3 if le > ls => LoopMode::Sustain,
                _ => LoopMode::NoLoop,
            };
            let looping = loop_mode != LoopMode::NoLoop;
            let class = i64::from(inst_v(G_EXCLUSIVE));
            let r = Region {
                sample: String::new(),
                lokey: key.0,
                hikey: key.1,
                lovel: vel.0.max(1),
                hivel: vel.1.max(1),
                keycenter: root as f32,
                keytrack,
                tune,
                volume,
                pan: (v(G_PAN).clamp(-500, 500) as f32) / 500.0,
                amp_veltrack,
                eg,
                offset: offset as u64,
                end: (end < last).then_some(end as u64),
                loop_mode,
                loop_start: if looping { ls as u64 } else { 0 },
                loop_end: looping.then_some(le as u64),
                group: class,
                off_by: class,
                filter,
                fileg,
                pitcheg,
                ..Region::default()
            };
            pending.push(Pending { r, sample: si, from: (pzi, ii as usize), keep: true });
        }
    }
    if pending.is_empty() {
        return Err(format!("preset `{}` has no zones that play", p.name));
    }
    // stereo twins: a left (or right) sample whose linked sample plays on a twin zone
    let mut stereo: HashMap<usize, (usize, usize)> = HashMap::new();
    for i in 0..pending.len() {
        if !pending[i].keep {
            continue;
        }
        let s = &sf.samples[pending[i].sample];
        let side = s.kind & 0x7;
        if side != 2 && side != 4 {
            continue;
        }
        let link = s.link as usize;
        let twin = (0..pending.len()).find(|&j| {
            let (a, b) = (&pending[i], &pending[j]);
            j != i
                && b.keep
                && b.sample == link
                && b.from == a.from
                && (a.r.lokey, a.r.hikey, a.r.lovel, a.r.hivel) == (b.r.lokey, b.r.hikey, b.r.lovel, b.r.hivel)
        });
        if let Some(j) = twin {
            let (l, r) = if side == 4 { (pending[i].sample, link) } else { (link, pending[i].sample) };
            pending[i].r.pan = 0.5 * (pending[i].r.pan + pending[j].r.pan);
            pending[j].keep = false;
            stereo.insert(i, (l, r));
        }
    }
    let mut samples: Vec<ImportSample> = vec![];
    let mut regions = vec![];
    for (i, p) in pending.into_iter().enumerate() {
        if !p.keep {
            continue;
        }
        let (key, parts) = match stereo.get(&i) {
            Some(&(l, r)) => (format!("sf2:{l}+{r}"), vec![l, r]),
            None => (format!("sf2:{}", p.sample), vec![p.sample]),
        };
        if !samples.iter().any(|s| s.key == key) {
            for &k in &parts {
                if let std::collections::hash_map::Entry::Vacant(e) = decoded.entry(k) {
                    e.insert(one(&sf, k)?);
                }
            }
            let data = pcm(&parts, &decoded);
            let name = sf.samples[parts[0]].name.clone();
            samples.push(ImportSample { key: key.clone(), name, data, audio: None });
        }
        regions.push(Region { sample: key, ..p.r });
    }
    let mut not_played: Vec<(&str, usize)> = not_played.into_iter().collect();
    not_played.sort();
    for (what, n) in not_played {
        warnings.push(format!("{what} not played ({n} zone{})", if n == 1 { "" } else { "s" }));
    }
    if mods > 0 {
        warnings.push(format!("{mods} custom modulator{} not played", if mods == 1 { "" } else { "s" }));
    }
    let name = if p.name.is_empty() { file.to_string() } else { p.name.clone() };
    Ok(Imported {
        name,
        format: "SoundFont",
        inst: sfz::Instrument { regions, sw_range: None, sw_default: None, ignored: vec![], curves: Default::default(), layer: None },
        samples,
        warnings,
    })
}

/// The PCM of sample `parts[0]` (and `parts[1]` as the right channel of a stereo pair).
fn pcm(parts: &[usize], decoded: &HashMap<usize, (Vec<f32>, u32, u16)>) -> SampleData {
    let (l, sr, bits) = &decoded[&parts[0]];
    let Some((r, _, rbits)) = parts.get(1).map(|k| &decoded[k]) else {
        return SampleData::Pcm { data: l.clone(), channels: 1, sr: *sr, bits: *bits };
    };
    let mut data = Vec::with_capacity(2 * l.len());
    for (k, &x) in l.iter().enumerate() {
        data.push(x);
        data.push(r.get(k).copied().unwrap_or(0.0));
    }
    SampleData::Pcm { data, channels: 2, sr: *sr, bits: (*bits).max(*rbits) }
}

/// One mono sample: its frames, rate and bits.
fn one(sf: &SoundFont, i: usize) -> Result<(Vec<f32>, u32, u16), String> {
    let s = sf.samples.get(i).ok_or("a sample link points nowhere")?;
    if !(400..=384_000).contains(&s.sr) {
        return Err(format!("sample `{}` has a sample rate of {} Hz", s.name, s.sr));
    }
    let (a, b) = (s.start as usize, s.end as usize);
    if sf.compressed {
        let ogg = sf.smpl.get(a..b).filter(|o| !o.is_empty()).ok_or_else(|| format!("sample `{}` lies outside the sample data", s.name))?;
        return decode_ogg(ogg, &s.name).map(|d| (d, s.sr, 32));
    }
    if a >= b || 2 * b > sf.smpl.len() {
        return Err(format!("sample `{}` lies outside the sample data", s.name));
    }
    let lo = sf.sm24;
    let data = (a..b)
        .map(|k| {
            let hi = i16::from_le_bytes([sf.smpl[2 * k], sf.smpl[2 * k + 1]]);
            match lo {
                Some(l) => ((i32::from(hi) << 8) | i32::from(l[k])) as f32 / 8_388_608.0,
                None => f32::from(hi) / 32768.0,
            }
        })
        .collect();
    Ok((data, s.sr, if lo.is_some() { 24 } else { 16 }))
}

/// Decodes one SF3 sample (an Ogg Vorbis stream) to mono.
fn decode_ogg(ogg: &[u8], name: &str) -> Result<Vec<f32>, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!("stin-sf3-{}-{}.ogg", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&path, ogg).map_err(|e| format!("sample `{name}`: {e}"))?;
    let d = wave_audio_file::decode_stereo(&path, |_| None);
    let _ = std::fs::remove_file(&path);
    let d = d.map_err(|e| format!("sample `{name}`: {e}"))?;
    Ok(d.data.as_chunks::<2>().0.iter().map(|f| f[0]).collect())
}

/// Builds SoundFont bytes from parts (tests and tools): a writer of exactly the records the
/// reader reads.
pub mod build {
    /// A zone: generators as (oper, raw amount).
    pub type Gens = Vec<(u16, u16)>;

    pub struct Sample {
        pub name: &'static str,
        pub data: Vec<i16>,
        pub loop_start: u32,
        pub loop_end: u32,
        pub sr: u32,
        pub pitch: u8,
        pub correction: i8,
        pub link: u16,
        pub kind: u16,
    }

    pub struct Inst {
        pub name: &'static str,
        pub zones: Vec<Gens>,
    }

    pub struct Preset {
        pub name: &'static str,
        pub program: u16,
        pub bank: u16,
        pub zones: Vec<Gens>,
    }

    /// A range generator's amount.
    pub fn range(lo: u8, hi: u8) -> u16 {
        u16::from(lo) | (u16::from(hi) << 8)
    }

    fn chunk(id: &[u8], body: &[u8]) -> Vec<u8> {
        let mut v = id.to_vec();
        v.extend_from_slice(&(body.len() as u32).to_le_bytes());
        v.extend_from_slice(body);
        if body.len() % 2 == 1 {
            v.push(0);
        }
        v
    }

    fn list(kind: &[u8], parts: &[Vec<u8>]) -> Vec<u8> {
        let mut body = kind.to_vec();
        for p in parts {
            body.extend_from_slice(p);
        }
        chunk(b"LIST", &body)
    }

    fn name20(s: &str) -> [u8; 20] {
        let mut b = [0u8; 20];
        for (i, c) in s.bytes().take(19).enumerate() {
            b[i] = c;
        }
        b
    }

    /// Bag, generator and (empty) modulator records of headers' zones.
    fn hydra(zones: &[&Vec<Gens>]) -> (Vec<u16>, Vec<u8>, Vec<u8>, Vec<u8>) {
        let (mut first, mut bag, mut gen) = (vec![], vec![], vec![]);
        let mut nz = 0u16;
        let mut ng = 0u16;
        for zs in zones {
            first.push(nz);
            for z in zs.iter() {
                bag.extend_from_slice(&ng.to_le_bytes());
                bag.extend_from_slice(&0u16.to_le_bytes());
                for &(o, a) in z {
                    gen.extend_from_slice(&o.to_le_bytes());
                    gen.extend_from_slice(&a.to_le_bytes());
                    ng += 1;
                }
                nz += 1;
            }
        }
        first.push(nz);
        bag.extend_from_slice(&ng.to_le_bytes());
        bag.extend_from_slice(&0u16.to_le_bytes());
        gen.extend_from_slice(&[0; 4]);
        (first, bag, gen, vec![0; 10])
    }

    pub fn soundfont(name: &str, presets: &[Preset], insts: &[Inst], samples: &[Sample]) -> Vec<u8> {
        write(name, presets, insts, samples, None)
    }

    /// An SF3 (MuseScore's compressed SoundFont): each sample's data is the Ogg Vorbis stream
    /// `ogg[i]` (`Sample::data` unused), its start and end byte offsets in the sample data and
    /// its loop points relative to the sample.
    pub fn soundfont3(name: &str, presets: &[Preset], insts: &[Inst], samples: &[Sample], ogg: &[&[u8]]) -> Vec<u8> {
        write(name, presets, insts, samples, Some(ogg))
    }

    fn write(name: &str, presets: &[Preset], insts: &[Inst], samples: &[Sample], ogg: Option<&[&[u8]]>) -> Vec<u8> {
        let mut smpl: Vec<u8> = vec![];
        let mut shdr = vec![];
        for (i, s) in samples.iter().enumerate() {
            let (start, end, base) = match ogg {
                Some(o) => {
                    let start = smpl.len() as u32;
                    smpl.extend_from_slice(o.get(i).copied().unwrap_or_default());
                    (start, smpl.len() as u32, 0)
                }
                None => {
                    let start = (smpl.len() / 2) as u32;
                    for x in &s.data {
                        smpl.extend_from_slice(&x.to_le_bytes());
                    }
                    let end = (smpl.len() / 2) as u32;
                    smpl.extend(std::iter::repeat_n(0u8, 92));
                    (start, end, start)
                }
            };
            shdr.extend_from_slice(&name20(s.name));
            for v in [start, end, base + s.loop_start, base + s.loop_end, s.sr] {
                shdr.extend_from_slice(&v.to_le_bytes());
            }
            shdr.push(s.pitch);
            shdr.push(s.correction as u8);
            shdr.extend_from_slice(&s.link.to_le_bytes());
            shdr.extend_from_slice(&s.kind.to_le_bytes());
        }
        shdr.extend_from_slice(&name20("EOS"));
        shdr.extend_from_slice(&[0; 26]);
        let (pf, pbag, pgen, pmod) = hydra(&presets.iter().map(|p| &p.zones).collect::<Vec<_>>());
        let mut phdr = vec![];
        for (i, p) in presets.iter().enumerate() {
            phdr.extend_from_slice(&name20(p.name));
            phdr.extend_from_slice(&p.program.to_le_bytes());
            phdr.extend_from_slice(&p.bank.to_le_bytes());
            phdr.extend_from_slice(&pf[i].to_le_bytes());
            phdr.extend_from_slice(&[0; 12]);
        }
        phdr.extend_from_slice(&name20("EOP"));
        phdr.extend_from_slice(&[0; 4]);
        phdr.extend_from_slice(&pf[presets.len()].to_le_bytes());
        phdr.extend_from_slice(&[0; 12]);
        let (inf, ibag, igen, imod) = hydra(&insts.iter().map(|p| &p.zones).collect::<Vec<_>>());
        let mut inst = vec![];
        for (i, p) in insts.iter().enumerate() {
            inst.extend_from_slice(&name20(p.name));
            inst.extend_from_slice(&inf[i].to_le_bytes());
        }
        inst.extend_from_slice(&name20("EOI"));
        inst.extend_from_slice(&inf[insts.len()].to_le_bytes());
        let major = if ogg.is_some() { 3 } else { 2 };
        let info = list(b"INFO", &[chunk(b"ifil", &[major, 0, 1, 0]), chunk(b"INAM", format!("{name}\0").as_bytes())]);
        let sdta = list(b"sdta", &[chunk(b"smpl", &smpl)]);
        let pdta = list(
            b"pdta",
            &[
                chunk(b"phdr", &phdr),
                chunk(b"pbag", &pbag),
                chunk(b"pmod", &pmod),
                chunk(b"pgen", &pgen),
                chunk(b"inst", &inst),
                chunk(b"ibag", &ibag),
                chunk(b"imod", &imod),
                chunk(b"igen", &igen),
                chunk(b"shdr", &shdr),
            ],
        );
        let mut body = b"sfbk".to_vec();
        body.extend(info);
        body.extend(sdta);
        body.extend(pdta);
        chunk(b"RIFF", &body)
    }
}
