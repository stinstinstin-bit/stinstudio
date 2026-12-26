//! Multi mode: many recordings mapped across keys and velocities, played through the engine's
//! multisample voice (the one StinStudio Instruments' Keys channels play), hosted by Chop's
//! Classic engine. The map is SFZ text (`sfz.rs` parses it, `keys.rs` builds and picks it), so
//! everything SFZ gives a Keys channel works here too: key and velocity zones, crossfades
//! (`xfin_*`/`xfout_*`, equal power or `xf_velcurve=gain`), round robin (`seq_length` /
//! `seq_position`, `lorand`/`hirand`), release samples (`trigger=release`, `rt_decay`),
//! keyswitches, groups and `off_by`, loops, the amplitude envelope and velocity curves, the
//! filter (`fil_type`, `cutoff`, `resonance`, key and velocity tracking, `fileg_*`), the pitch
//! envelope (`pitcheg_*`) and `*_onccN` modulations that follow the CCs the channel sends.
//!
//! A zone's `sample=` names a project source as `src<id>` ([`sample_name`]); the recordings
//! come from the project's sources ([`build`], off the audio thread) and are held as 16-bit
//! PCM. On the audio thread Chop only adds the face: Pitch and Tune (the voice's rate), Snap ↔
//! Swell (attack and release), Velocity, the round-robin order ([`RoundRobin`]: Forward as
//! the map says, Random, Random without repeat) and Velocity Morph, which [`build`] prepares by
//! measuring every zone's opening ([`KeysBank::analyze_morph`]).

use std::path::Path;
use std::sync::Arc;

use super::stream::{self, FrameSource, Stats};
use crate::keys::{KeysBank, Pcm};
use crate::model::StreamMode;
use crate::sfz::{self, LoopMode, Trigger};
use crate::sources::Audio;

/// Most zones a map may hold.
pub const MAX_ZONES: usize = 4096;
/// Most recordings a map may name.
pub const MAX_SAMPLES: usize = 2048;

/// The `sample=` of a zone playing project source `id`.
pub fn sample_name(id: u64) -> String {
    format!("src{id}")
}

/// The project source a zone's `sample=` names.
pub fn source_of(name: &str) -> Option<u64> {
    name.strip_prefix("src")?.parse().ok()
}

/// What Chop's own code needs to know about a map on the audio thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MultiInfo {
    /// The longest round-robin cycle of each key's attack zones (1: none).
    pub rr_len: [u8; 128],
    /// The map's typical release (seconds, the median of its zones'), which Snap ↔ Swell scales.
    pub release: f32,
    pub zones: u32,
    /// The map's Layer-select axis (its CC, and whether Chop's Layer knob drives it).
    pub layer: Option<sfz::LayerAxis>,
}

impl Default for MultiInfo {
    fn default() -> Self {
        MultiInfo { rr_len: [1; 128], release: 0.0, zones: 0, layer: None }
    }
}

/// The map parsed and checked: every zone names a project source, within the limits.
pub fn parse(text: &str) -> Result<sfz::Instrument, String> {
    let inst = sfz::parse_chop(text, Path::new(""))?;
    if inst.regions.is_empty() {
        return Err("the zone map has no zones".into());
    }
    if inst.regions.len() > MAX_ZONES {
        return Err(format!("the zone map has {} zones (most {MAX_ZONES})", inst.regions.len()));
    }
    for r in &inst.regions {
        if source_of(&r.sample).is_none() {
            return Err(format!("zone sample `{}` is not a project source", r.sample));
        }
        if r.lokey > r.hikey || r.lovel > r.hivel {
            return Err("a zone's key or velocity range is reversed".into());
        }
    }
    Ok(inst)
}

/// The project sources the map plays (sorted, each once).
pub fn sources(text: &str) -> Result<Vec<u64>, String> {
    let inst = parse(text)?;
    let mut ids: Vec<u64> = inst.regions.iter().filter_map(|r| source_of(&r.sample)).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.len() > MAX_SAMPLES {
        return Err(format!("the zone map names {} recordings (most {MAX_SAMPLES})", ids.len()));
    }
    Ok(ids)
}

/// Builds the playable map (off the audio thread): `Ok(None)` while a source it names is not
/// loaded yet; an error for a map that cannot play (a refused recording: non-finite or louder
/// than +24 dBFS). Every recording in RAM (Stream Off, no Purge).
pub fn build(text: &str, audio: impl Fn(u64) -> Option<Arc<Audio>>) -> Result<Option<(KeysBank, MultiInfo)>, String> {
    build_with(text, &Plan::default(), |id| audio(id).map(Recording::Audio))
}

/// Where a recording of a map comes from: decoded audio, or its 16-bit frames on disk (a
/// project source held as its stream file, see `sources::SourceStore::hold`).
#[derive(Clone)]
pub enum Recording {
    Audio(Arc<Audio>),
    Frames(Arc<dyn FrameSource>),
}

impl Recording {
    /// (frames, channels as held, rate)
    fn shape(&self) -> (usize, u16, u32) {
        match self {
            Recording::Audio(a) => (a.frames, if a.channels == 1 { 1 } else { 2 }, a.sr),
            Recording::Frames(f) => (f.frames(), f.channels().clamp(1, 2), f.sr()),
        }
    }
}

/// How a map is held: Stream mode, Purge's keys (the keys the song plays: a recording no zone
/// over them reaches is purged), and whether it plays offline (a bounce: no worker, reads never
/// drop out).
#[derive(Clone, Debug)]
pub struct Plan {
    pub stream: StreamMode,
    pub keep: Option<Box<[bool; 128]>>,
    pub offline: bool,
}

impl Default for Plan {
    fn default() -> Self {
        Plan { stream: StreamMode::Off, keep: None, offline: false }
    }
}

/// The frames of `r`'s recording a voice may read before it only reads forward: past each
/// zone's start, [`stream::HEAD_FRAMES`]; a loop, whole.
fn head_of(r: &sfz::Region) -> usize {
    let looped = matches!(r.loop_mode, LoopMode::Continuous | LoopMode::Sustain | LoopMode::Release);
    let mut lp = match r.loop_end {
        Some(le) if looped => le as usize + 1,
        _ => 0,
    };
    // every loop of the list plays back and forth over its frames (ping-pong, crossfades)
    for l in &r.loops {
        lp = lp.max(l.end as usize + 1);
    }
    // a CC that moves `offset` (`offset_onccN`) may start a note further in
    let moved: f32 = r.cc_mods.iter().filter(|m| m.target == sfz::Target::Offset).map(|m| 2.0 * m.amount.abs()).sum();
    (r.offset as usize).saturating_add(moved.ceil() as usize).saturating_add(stream::HEAD_FRAMES).max(lp)
}

/// [`build`] with Stream mode, Purge and recordings that may be on disk. A recording on disk
/// streams when the plan streams and it is longer than its head by at least
/// [`stream::MIN_STREAMED`] frames; one Purge drops holds nothing.
pub fn build_with(text: &str, plan: &Plan, rec: impl Fn(u64) -> Option<Recording>) -> Result<Option<(KeysBank, MultiInfo)>, String> {
    let inst = parse(text)?;
    let ids = sources(text)?;
    let mut recs = Vec::with_capacity(ids.len());
    for &id in &ids {
        let Some(r) = rec(id) else { return Ok(None) };
        if let Recording::Audio(a) = &r {
            if a.content().iter().any(|x| !x.is_finite() || x.abs() > 15.85) {
                return Err(format!("recording {id} has non-finite samples or peaks over +24 dBFS"));
            }
        }
        recs.push(r);
    }
    let index = |n: &str| source_of(n).and_then(|id| ids.binary_search(&id).ok());
    let mut used = vec![plan.keep.is_none(); ids.len()];
    let mut head = vec![0usize; ids.len()];
    for r in &inst.regions {
        let Some(i) = index(&r.sample) else { continue };
        if let Some(k) = &plan.keep {
            used[i] |= (r.lokey..=r.hikey.min(127)).any(|key| k[key as usize]);
        }
        head[i] = head[i].max(head_of(r));
    }
    let bytes = |r: &Recording| {
        let (f, c, _) = r.shape();
        f as u64 * c as u64 * 2
    };
    let full: u64 = recs.iter().map(bytes).sum();
    let kept: u64 = recs.iter().zip(&used).filter(|(_, u)| **u).map(|(r, _)| bytes(r)).sum();
    let streaming = match plan.stream {
        StreamMode::On => true,
        StreamMode::Off => false,
        StreamMode::Auto => kept > stream::AUTO_BYTES,
    };
    let mut pcm = Vec::with_capacity(recs.len());
    let mut files: Vec<Option<Arc<dyn FrameSource>>> = vec![None; recs.len()];
    let mut start = vec![0u64; recs.len()];
    let (mut streamed, mut purged, mut disk) = (0u32, 0u32, 0u64);
    for (i, r) in recs.iter().enumerate() {
        let (frames, ch, sr) = r.shape();
        let p = if !used[i] {
            purged += 1;
            Pcm::purged(frames, sr, ch)
        } else {
            match r {
                Recording::Audio(a) => Pcm::from_audio(a),
                Recording::Frames(f) if streaming && head[i] + 2 + stream::MIN_STREAMED <= frames => {
                    files[i] = Some(f.clone());
                    start[i] = head[i] as u64 + 2;
                    streamed += 1;
                    disk += (frames - head[i]) as u64 * ch as u64 * 2;
                    Pcm::read_prefix(&**f, head[i]).map_err(|e| format!("recording {}: {e}", ids[i]))?
                }
                Recording::Frames(f) => Pcm::read_whole(&**f).map_err(|e| format!("recording {}: {e}", ids[i]))?,
            }
        };
        pcm.push(p);
    }
    let mut info = MultiInfo { zones: inst.regions.len() as u32, layer: inst.layer, ..MultiInfo::default() };
    for r in inst.regions.iter().filter(|r| r.trigger == Trigger::Attack) {
        for k in r.lokey..=r.hikey.min(127) {
            let s = &mut info.rr_len[k as usize];
            *s = (*s).max(r.seq_length.max(1));
        }
    }
    let mut rel: Vec<f32> = inst.regions.iter().filter(|r| r.trigger == Trigger::Attack).map(|r| r.eg.release).collect();
    rel.sort_by(f32::total_cmp);
    info.release = rel.get(rel.len() / 2).copied().unwrap_or(0.0);
    let mut bank = KeysBank::build(inst, pcm, index)?;
    // Velocity Morph measures each zone's opening, which is always resident (a streamed
    // recording keeps its head in RAM: `head_of`); a purged recording measures nothing
    bank.analyze_morph();
    let stats = Arc::new(Stats {
        ram: bank.bytes() as u64,
        disk,
        full,
        samples: ids.len() as u32,
        streamed,
        purged,
        zones: info.zones,
        ..Stats::default()
    });
    let streamer = if streamed > 0 { Some(stream::Streamer::new(files, start, stats.clone(), plan.offline)?) } else { None };
    bank.stream = Some(stream::BankStream { streamer, stats });
    Ok(Some((bank, info)))
}

/// Round-robin orders on Chop's face.
pub const RR_FORWARD: usize = 0;
pub const RR_RANDOM: usize = 1;
pub const RR_NO_REPEAT: usize = 2;

/// Chop's round-robin order for the hosted multisample voice: Forward leaves the voice's own
/// count alone (the map's order, bit for bit); Random and No repeat set it before each note,
/// seeded, so a bounce repeats exactly. Plain data, no allocation.
#[derive(Clone, Copy, Debug)]
pub struct RoundRobin {
    pub mode: usize,
    pub seed: u32,
    pub len: [u8; 128],
    last: [u8; 128],
    hits: u32,
}

impl Default for RoundRobin {
    fn default() -> Self {
        RoundRobin { mode: RR_FORWARD, seed: 1, len: [1; 128], last: [0; 128], hits: 0 }
    }
}

impl RoundRobin {
    fn hash(&self, n: u32) -> u32 {
        let mut x = n.wrapping_mul(0x9E37_79B9) ^ self.seed.wrapping_mul(0x85EB_CA6B);
        x ^= x >> 16;
        x = x.wrapping_mul(0x7feb_352d);
        x ^= x >> 15;
        x = x.wrapping_mul(0x846c_a68b);
        x ^ (x >> 16)
    }

    /// The round robin (0-based) key `key`'s next note plays, or `None` for the map's own order.
    pub fn next(&mut self, key: u8) -> Option<u32> {
        let k = key as usize & 127;
        let len = self.len[k].max(1) as u32;
        if self.mode == RR_FORWARD || len < 2 {
            return None;
        }
        self.hits = self.hits.wrapping_add(1);
        let h = self.hash(self.hits);
        let pick = if self.mode == RR_RANDOM { h % len } else { (self.last[k] as u32 + 1 + h % (len - 1)) % len };
        self.last[k] = pick as u8;
        Some(pick)
    }

    /// Back to the start (a new map, a reset): the same notes give the same order again.
    pub fn reset(&mut self) {
        self.last = [0; 128];
        self.hits = 0;
    }
}
