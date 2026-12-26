//! A folder of recordings mapped into a Chop Multi by their names (design `chop.md` §4 "Map
//! from filenames, pitch detection": tokens for note, velocity and round robin, YIN fallback).
//!
//! **Tokens** ([`tokens`]), read from each file's name (and, for velocity and round robin, its
//! folder's):
//! - a note name with its octave (`C3`, `F#2`, `Bb-1`, `c4`), standing on its own or before
//!   other tokens (`C3v64`);
//! - else a MIDI note number standing on its own (`Kick 36`, `piano_060`), used when every
//!   numbered file lies in 21..=108 (so take counters like `Hit 01` are not notes);
//! - velocity: `v64` / `vel64`, a dynamic (`ppp` … `fff`), or `soft` / `medium` / `hard`;
//!   small numbers `v1`…`v16` counting up from 1 are layer numbers, split evenly;
//! - round robin: `rr1`, `rr_2`, `RR03`.
//!
//! **Octaves** differ between makers (C3, C4 or C5 = MIDI 60). The convention is chosen by
//! listening: a few files are pitch-tracked and the reading that lands them on their heard
//! note wins; with nothing heard, C4 = 60, the app's own.
//!
//! **Fallbacks**, said in the warnings: no note in any name → a WAV's own unity note when the
//! files carry different ones → the heard pitch when the set is pitched → one file per key,
//! chromatic from C3 (MIDI 48) in name order. Files sharing a key and velocity are round
//! robins. Pitched sets spread each recording over the keys up to halfway to the next one;
//! unpitched sets (drums) sit one per key and play to their end. WAV loops (`smpl`) loop.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::import::{self, ImportSample, Imported, SampleData, WavMeta};
use crate::sfz::{self, LoopMode, Region};
use crate::sources::Audio;

/// File kinds a folder import maps.
pub const AUDIO: [&str; 7] = ["wav", "wave", "aif", "aiff", "flac", "mp3", "ogg"];

/// The chromatic fallback's first key (C3 in the app's naming, where C4 = 60).
pub const FALLBACK_KEY: u8 = 48;

/// A note as written in a name: pitch class and octave, or a MIDI number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoteTok {
    Name { pc: i32, octave: i32 },
    Midi(u8),
}

/// What a file's name says.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tokens {
    pub note: Option<NoteTok>,
    /// A MIDI number standing on its own (kept even when a note name is there).
    pub number: Option<u8>,
    pub vel: Option<u8>,
    pub rr: Option<u8>,
}

fn dynamic(w: &str) -> Option<u8> {
    Some(match w.to_ascii_lowercase().as_str() {
        "ppp" => 16,
        "pp" => 32,
        "p" => 48,
        "mp" => 64,
        "mf" => 80,
        "f" => 96,
        "ff" => 112,
        "fff" => 127,
        "soft" => 40,
        "med" | "medium" => 80,
        "hard" | "loud" => 120,
        _ => return None,
    })
}

fn pc_of(c: u8) -> Option<i32> {
    Some(match c.to_ascii_lowercase() {
        b'c' => 0,
        b'd' => 2,
        b'e' => 4,
        b'f' => 5,
        b'g' => 7,
        b'a' => 9,
        b'b' => 11,
        _ => return None,
    })
}

/// A note name starting at byte `i` of `b` (`i` at a word start): (pc, octave, length).
fn note_at(b: &[u8], i: usize) -> Option<(i32, i32, usize)> {
    let mut pc = pc_of(b[i])?;
    let mut j = i + 1;
    match b.get(j) {
        Some(b'#') => {
            pc += 1;
            j += 1;
        }
        Some(b'b') if b.get(j + 1).is_some_and(|c| c.is_ascii_digit() || *c == b'-') => {
            pc -= 1;
            j += 1;
        }
        _ => {}
    }
    let neg = b.get(j) == Some(&b'-');
    if neg {
        j += 1;
    }
    let d = *b.get(j)?;
    if !d.is_ascii_digit() {
        return None;
    }
    j += 1;
    // one octave digit: `E808` is no note
    if b.get(j).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let oct = i32::from(d - b'0');
    Some((pc, if neg { -oct } else { oct }, j - i))
}

/// The tokens of a file's name (`stem`, no extension) and its folders (`dirs`, for velocity and
/// round robin only).
pub fn tokens(stem: &str, dirs: &[&str]) -> Tokens {
    let mut t = Tokens::default();
    let b = stem.as_bytes();
    let word_start = |i: usize| i == 0 || !b[i - 1].is_ascii_alphanumeric();
    let mut i = 0;
    while i < b.len() {
        if !word_start(i) || !b[i].is_ascii_alphanumeric() {
            i += 1;
            continue;
        }
        if let Some((pc, octave, n)) = note_at(b, i) {
            t.note = Some(NoteTok::Name { pc, octave });
            i += n;
            // a run like `C3v64` goes on with its next token
            continue;
        }
        let lower = |k: usize| b.get(k).map(u8::to_ascii_lowercase);
        let digits = |k: usize| b[k.min(b.len())..].iter().take_while(|c| c.is_ascii_digit()).count();
        // round robin
        if lower(i) == Some(b'r') && lower(i + 1) == Some(b'r') {
            let k = if matches!(b.get(i + 2), Some(b'_' | b'-')) { i + 3 } else { i + 2 };
            let n = digits(k);
            if n > 0 && b.get(k + n).is_none_or(|c| !c.is_ascii_digit()) {
                t.rr = std::str::from_utf8(&b[k..k + n]).ok().and_then(|s| s.parse().ok());
                i = k + n;
                continue;
            }
        }
        // velocity
        if lower(i) == Some(b'v') {
            let k = if lower(i + 1) == Some(b'e') && lower(i + 2) == Some(b'l') { i + 3 } else { i + 1 };
            let k = if matches!(b.get(k), Some(b'_' | b'-')) && digits(k + 1) > 0 { k + 1 } else { k };
            let n = digits(k);
            if n > 0 {
                if let Some(v) =
                    std::str::from_utf8(&b[k..k + n]).ok().and_then(|s| s.parse::<u32>().ok()).filter(|v| (1..=127).contains(v))
                {
                    t.vel = Some(v as u8);
                }
                i = k + n;
                continue;
            }
        }
        // a word
        let end = (i..b.len()).find(|&k| !b[k].is_ascii_alphanumeric()).unwrap_or(b.len());
        let w = &stem[i..end];
        if w.bytes().all(|c| c.is_ascii_digit()) {
            if let Ok(n) = w.parse::<u32>() {
                if n <= 127 && w.len() <= 3 {
                    t.number = Some(n as u8);
                }
            }
        } else if let Some(v) = dynamic(w) {
            t.vel = Some(v);
        }
        i = end;
    }
    for d in dirs {
        for w in d.split(|c: char| !c.is_ascii_alphanumeric()) {
            if t.vel.is_none() {
                if let Some(v) = dynamic(w) {
                    t.vel = Some(v);
                }
            }
            if t.rr.is_none() {
                if let Some(r) = w.to_ascii_lowercase().strip_prefix("rr").and_then(|r| r.parse::<u8>().ok()) {
                    t.rr = Some(r);
                }
            }
        }
    }
    t
}

/// Name order with numbers compared by value (`Hit 2` before `Hit 10`).
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut x, mut y) = (a.as_bytes(), b.as_bytes());
    loop {
        match (x.first(), y.first()) {
            (None, None) => return a.cmp(b),
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let n = x.iter().take_while(|c| c.is_ascii_digit()).count();
                let m = y.iter().take_while(|c| c.is_ascii_digit()).count();
                let (s, t) = (&x[..n], &y[..m]);
                let s = &s[s.iter().take_while(|c| **c == b'0').count().min(n.saturating_sub(1))..];
                let t = &t[t.iter().take_while(|c| **c == b'0').count().min(m.saturating_sub(1))..];
                let o = s.len().cmp(&t.len()).then(s.cmp(t));
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
                x = &x[n..];
                y = &y[m..];
            }
            (Some(p), Some(q)) => {
                let o = p.to_ascii_lowercase().cmp(&q.to_ascii_lowercase());
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
                x = &x[1..];
                y = &y[1..];
            }
        }
    }
}

/// The audio files under `dir` (and two levels of sub-folders), in name order.
pub fn list(dir: &Path) -> Result<Vec<PathBuf>, String> {
    fn walk(d: &Path, depth: u32, out: &mut Vec<PathBuf>) -> Result<(), String> {
        let rd = std::fs::read_dir(d).map_err(|e| format!("{}: {e}", d.display()))?;
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort_by(|a, b| natural_cmp(&a.to_string_lossy(), &b.to_string_lossy()));
        for p in entries {
            let hidden = p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
            if hidden {
                continue;
            }
            if p.is_dir() {
                if depth < 2 {
                    walk(&p, depth + 1, out)?;
                }
            } else if p.extension().is_some_and(|e| AUDIO.contains(&e.to_string_lossy().to_ascii_lowercase().as_str())) {
                out.push(p);
            }
        }
        Ok(())
    }
    let mut out = vec![];
    walk(dir, 0, &mut out)?;
    Ok(out)
}

/// What listening to a file says: its median pitch (MIDI) when it is clearly pitched.
pub fn heard_pitch(a: &Audio) -> Option<f32> {
    let n = (a.frames).min((a.sr as usize) * 2);
    let mono: Vec<f32> = a.content()[..2 * n].chunks(2).map(|f| 0.5 * (f[0] + f[1])).collect();
    let pa = crate::pitch::analyze(&mono, a.sr as f32);
    let loud = pa.levels.iter().fold(0f32, |m, x| m.max(*x));
    let frames: Vec<usize> = (0..pa.curve.len()).filter(|&i| pa.levels.get(i).is_some_and(|l| *l > loud * 0.1)).collect();
    if frames.is_empty() {
        return None;
    }
    let mut v: Vec<f32> = frames.iter().map(|&i| pa.curve[i]).filter(|x| x.is_finite()).collect();
    if (v.len() as f32) < 0.6 * frames.len() as f32 {
        return None;
    }
    v.sort_by(f32::total_cmp);
    let med = v[v.len() / 2];
    // a steady pitch: most voiced frames within a semitone of the median
    let near = v.iter().filter(|x| (*x - med).abs() < 1.0).count();
    ((near as f32) >= 0.6 * v.len() as f32).then_some(med)
}

/// The zone map of files `files` (with their decoded audio and WAV metadata): see the module doc.
pub fn map(files: &[(PathBuf, Arc<Audio>, Option<WavMeta>)], root: &Path) -> (Vec<Region>, Vec<String>) {
    let mut warnings = vec![];
    let n = files.len();
    let toks: Vec<Tokens> = files
        .iter()
        .map(|(p, _, _)| {
            let stem = import::stem(p);
            let rel = p.parent().and_then(|d| d.strip_prefix(root).ok()).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
            let dirs: Vec<&str> = rel.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
            tokens(&stem, &dirs)
        })
        .collect();
    // listen to a few files, spread over the set
    let probe: Vec<usize> = if n <= 8 { (0..n).collect() } else { (0..8).map(|k| k * (n - 1) / 7).collect() };
    let heard: Vec<(usize, Option<f32>)> = probe.iter().map(|&i| (i, heard_pitch(&files[i].1))).collect();
    let pitched = heard.iter().filter(|h| h.1.is_some()).count() * 2 > heard.len();
    let named = toks.iter().any(|t| matches!(t.note, Some(NoteTok::Name { .. })));
    let numbered = toks.iter().filter_map(|t| t.number).count();
    let numbers_ok = numbered > 0 && toks.iter().filter_map(|t| t.number).all(|k| (21..=108).contains(&k));
    let smpl_roots: Vec<u8> = files.iter().filter_map(|f| f.2.and_then(|m| m.root)).collect();
    let smpl_ok = smpl_roots.len() == n && { smpl_roots.iter().any(|r| *r != smpl_roots[0]) };
    let mut keys: Vec<Option<u8>> = vec![None; n];
    let mut chromatic = false;
    if named {
        // the octave convention the heard pitches agree with (C4 = 60 when none are heard)
        let key_of = |t: &Tokens, shift: i32| match t.note {
            Some(NoteTok::Name { pc, octave }) => u8::try_from((octave + 1) * 12 + pc + shift).ok().filter(|k| *k <= 127),
            _ => None,
        };
        let mut best = (0i32, f32::MAX);
        for shift in [0, 12, -12] {
            let errs: Vec<f32> = heard.iter().filter_map(|&(i, h)| Some((h? - f32::from(key_of(&toks[i], shift)?)).abs())).collect();
            if errs.len() >= 2 || (errs.len() == 1 && n == 1) {
                let e = errs.iter().sum::<f32>() / errs.len() as f32;
                if e < best.1 - 0.5 {
                    best = (shift, e);
                }
            }
        }
        let shift = if best.1 < 2.5 { best.0 } else { 0 };
        if shift != 0 {
            warnings.push(format!("note names read with C{} as middle C (by their pitch)", if shift > 0 { 3 } else { 5 }));
        }
        for (i, t) in toks.iter().enumerate() {
            keys[i] = key_of(t, shift);
        }
    } else if numbers_ok {
        for (i, t) in toks.iter().enumerate() {
            keys[i] = t.number;
        }
    } else if smpl_ok {
        for (i, f) in files.iter().enumerate() {
            keys[i] = f.2.and_then(|m| m.root);
        }
        warnings.push("no notes in the file names: keys from the files' own root notes".into());
    } else if pitched {
        for (i, f) in files.iter().enumerate() {
            keys[i] = heard.iter().find(|h| h.0 == i).map_or_else(|| heard_pitch(&f.1), |h| h.1).map(|p| p.round().clamp(0.0, 127.0) as u8);
        }
        warnings.push("no notes in the file names: keys from each recording's heard pitch".into());
    } else {
        chromatic = true;
    }
    // files no reading placed: the next free keys from C3
    let unplaced = keys.iter().filter(|k| k.is_none()).count();
    if unplaced > 0 {
        let used: std::collections::HashSet<u8> = keys.iter().flatten().copied().collect();
        let mut next = FALLBACK_KEY;
        for k in keys.iter_mut().filter(|k| k.is_none()) {
            while next < 127 && used.contains(&next) {
                next += 1;
            }
            *k = Some(next);
            next = next.saturating_add(1).min(127);
        }
        if chromatic {
            warnings.push(format!("no notes in the file names: one file per key from C3, in name order ({n} files)"));
        } else {
            warnings.push(format!("{unplaced} file(s) carry no note: placed from C3 up"));
        }
    }
    let keys: Vec<u8> = keys.into_iter().map(|k| k.unwrap_or(FALLBACK_KEY)).collect();
    // velocity layers: tokens as velocities, or small counting numbers as layer numbers
    let vels: Vec<Option<u8>> = toks.iter().map(|t| t.vel).collect();
    let any_vel = vels.iter().any(Option::is_some);
    let mut distinct: Vec<u8> = vels.iter().flatten().copied().collect();
    distinct.sort_unstable();
    distinct.dedup();
    let layer_numbers = any_vel
        && distinct.len() >= 2
        && *distinct.last().unwrap_or(&0) <= 16
        && distinct.iter().enumerate().all(|(i, v)| *v as usize == i + 1);
    if any_vel && vels.iter().any(Option::is_none) {
        warnings.push("some files carry no velocity: played as the loudest layer".into());
    }
    let level = |i: usize| -> u32 {
        match vels[i] {
            Some(v) => u32::from(v),
            None if layer_numbers => distinct.len() as u32,
            None => 127,
        }
    };
    let mut roots: Vec<u8> = keys.clone();
    roots.sort_unstable();
    roots.dedup();
    // a pitched set (heard, or looping) spreads over the keys; drums sit one per key
    let spread = !chromatic && (pitched || files.iter().any(|f| f.2.is_some_and(|m| m.loop_points.is_some())));
    let mut regions = vec![];
    let mut rr_shared = 0usize;
    for (ri, &root) in roots.iter().enumerate() {
        let (lokey, hikey) = if spread {
            let lo = if ri == 0 { 0 } else { (u16::from(roots[ri - 1]) + u16::from(root)) / 2 + 1 };
            let hi = if ri + 1 == roots.len() { 127 } else { (u16::from(root) + u16::from(roots[ri + 1])) / 2 };
            (lo as u8, hi as u8)
        } else {
            (root, root)
        };
        let of_key: Vec<usize> = (0..n).filter(|&i| keys[i] == root).collect();
        let mut levels: Vec<u32> = of_key.iter().map(|&i| level(i)).collect();
        levels.sort_unstable();
        levels.dedup();
        let span = |j: usize| -> (u8, u8) {
            if levels.len() < 2 {
                return (1, 127);
            }
            if layer_numbers {
                let m = levels.len() as u32;
                let lo = if j == 0 { 1 } else { 127 * j as u32 / m + 1 };
                let hi = if j + 1 == levels.len() { 127 } else { 127 * (j as u32 + 1) / m };
                return (lo as u8, hi as u8);
            }
            let lo = if j == 0 { 1 } else { (levels[j - 1] + levels[j]) / 2 + 1 };
            let hi = if j + 1 == levels.len() { 127 } else { (levels[j] + levels[j + 1]) / 2 };
            (lo.clamp(1, 127) as u8, hi.clamp(1, 127) as u8)
        };
        for (j, &lv) in levels.iter().enumerate() {
            let (lovel, hivel) = span(j);
            let mut group: Vec<usize> = of_key.iter().copied().filter(|&i| level(i) == lv).collect();
            group.sort_by_key(|&i| toks[i].rr.unwrap_or(u8::MAX));
            if group.len() > 1 && group.iter().any(|&i| toks[i].rr.is_none()) {
                rr_shared += group.len();
            }
            let len = group.len().min(255) as u8;
            for (k, &i) in group.iter().enumerate() {
                let (path, a, meta) = &files[i];
                let mut r = Region {
                    sample: path.display().to_string(),
                    lokey,
                    hikey,
                    lovel,
                    hivel,
                    keycenter: f32::from(root),
                    ..Region::default()
                };
                if len > 1 {
                    r.seq_length = len;
                    r.seq_position = (k + 1).min(255) as u8;
                }
                match meta.and_then(|m| m.loop_points).filter(|&(s, e)| e < a.frames as u64 && s < e) {
                    Some((s, e)) => {
                        r.loop_mode = LoopMode::Continuous;
                        r.loop_start = s;
                        r.loop_end = Some(e);
                        r.eg.release = 0.2;
                    }
                    None if pitched => r.eg.release = 0.2,
                    None => r.loop_mode = LoopMode::OneShot,
                }
                regions.push(r);
            }
        }
    }
    if rr_shared > 0 {
        warnings.push(format!("{rr_shared} files share a key and velocity: played as round robins"));
    }
    (regions, warnings)
}

/// Reads and maps a folder of recordings (decoded here, on a few threads).
pub fn import(dir: &Path) -> Result<Imported, String> {
    let paths = list(dir)?;
    if paths.is_empty() {
        return Err(format!("{}: no WAV, AIFF, FLAC, MP3 or Ogg files in the folder", dir.display()));
    }
    if paths.len() > super::multi::MAX_SAMPLES {
        return Err(format!("the folder holds {} recordings (Chop plays at most {})", paths.len(), super::multi::MAX_SAMPLES));
    }
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 6);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out: Vec<std::sync::Mutex<Option<Result<Audio, String>>>> = paths.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(p) = paths.get(i) else { break };
                let r = Audio::load(p).map_err(|e| format!("{}: {e}", p.display()));
                if let Ok(mut slot) = out[i].lock() {
                    *slot = Some(r);
                }
            });
        }
    });
    let mut files = vec![];
    let mut warnings = vec![];
    for (p, slot) in paths.iter().zip(out) {
        match slot.into_inner().ok().flatten() {
            Some(Ok(a)) => match import::guard(&import::stem(p), &a) {
                Ok(()) => files.push((p.clone(), Arc::new(a), import::wav_meta(p))),
                Err(e) => warnings.push(format!("{e}: left out")),
            },
            Some(Err(e)) => warnings.push(format!("{e}: left out")),
            None => warnings.push(format!("{}: not read, left out", p.display())),
        }
    }
    if files.is_empty() {
        return Err(warnings.first().cloned().unwrap_or_else(|| "no recording in the folder could be read".into()));
    }
    let (regions, mut w) = map(&files, dir);
    warnings.append(&mut w);
    let samples = files
        .into_iter()
        .map(|(p, a, _)| ImportSample { key: p.display().to_string(), name: import::stem(&p), data: SampleData::File(p), audio: Some(a) })
        .collect();
    let name = dir.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Folder".into());
    Ok(Imported {
        name,
        format: "Folder",
        inst: sfz::Instrument { regions, sw_range: None, sw_default: None, ignored: vec![], curves: Default::default(), layer: None },
        samples,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(s: &str) -> Option<(i32, i32)> {
        match tokens(s, &[]).note {
            Some(NoteTok::Name { pc, octave }) => Some((pc, octave)),
            _ => None,
        }
    }

    #[test]
    fn note_names() {
        assert_eq!(name("Piano C3"), Some((0, 3)));
        assert_eq!(name("Pad_F#2_v64"), Some((6, 2)));
        assert_eq!(name("Bass Bb-1"), Some((10, -1)));
        assert_eq!(name("c4"), Some((0, 4)));
        assert_eq!(name("Piano C3v64"), Some((0, 3)));
        assert_eq!(name("Gtr-Ab2-rr1"), Some((8, 2)));
        assert_eq!(name("E808 Long"), None, "an octave is one digit");
        assert_eq!(name("Cello Long"), None);
        assert_eq!(name("TA3 hit"), None, "inside a word");
        assert_eq!(name("Kick 36"), None);
    }

    #[test]
    fn numbers_velocities_round_robins() {
        let t = tokens("Kick 36", &[]);
        assert_eq!((t.number, t.vel, t.rr), (Some(36), None, None));
        let t = tokens("Piano_C3_v64_rr2", &[]);
        assert_eq!((t.vel, t.rr), (Some(64), Some(2)));
        let t = tokens("Piano C3 vel100 RR_3", &[]);
        assert_eq!((t.vel, t.rr), (Some(100), Some(3)));
        assert_eq!(tokens("Str A2 pp", &[]).vel, Some(32));
        assert_eq!(tokens("Str A2 ff", &[]).vel, Some(112));
        assert_eq!(tokens("Str A2 Soft", &[]).vel, Some(40));
        assert_eq!(tokens("Str A2", &["Layers", "mf"]).vel, Some(80));
        assert_eq!(tokens("Str A2", &["rr4"]).rr, Some(4));
        assert_eq!(tokens("piano_060_v3", &[]).number, Some(60));
        assert_eq!(tokens("Loop 1200", &[]).number, None);
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["Hit 10", "Hit 2", "hit 1", "Hit 02b"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["hit 1", "Hit 2", "Hit 02b", "Hit 10"]);
    }
}
