//! Decent Sampler presets (`.dspreset`, XML) read into Chop Multi zones (design `chop.md` §5
//! Import: `chop/dspreset.rs`).
//!
//! `<DecentSampler>` → `<groups>` → `<group>` → `<sample>`; a sample takes what it does not
//! set from its group, and the group from `<groups>`. Read: `path` (relative to the preset's
//! folder), `rootNote`, `loNote`/`hiNote`, `loVel`/`hiVel`, `start`/`end`, `loopStart`/`loopEnd`
//! (the file's own loop when looping is on without points), `loopEnabled`, `loopCrossfade`
//! (baked into a copy of the recording, equal power or `linear` by `loopCrossfadeMode`),
//! `volume` (linear or `dB`; the three levels multiply), `pan` and `tuning` (semitones; the
//! levels add, with `<groups globalTuning>`), `pitchKeyTrack`, `ampVelTrack`, `trigger`
//! (attack, release, first, legato), round robin (`seqMode` round_robin, random or
//! true_random, `seqLength`, `seqPosition`), the ADSR (`attack`, `decay`, `sustain`,
//! `release`), `tags` / `silencedByTags` as choke groups, and `enabled="false"` groups left out.
//! Everything else (the UI, effects, modulators, MIDI bindings, curves, glide) is ignored and
//! counted in the warnings.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use quick_xml::events::Event;
use quick_xml::Reader;

use super::import::{self, ImportSample, Imported, SampleData};
use crate::sfz::{self, Eg, LoopMode, Region, Trigger};

type Attrs = HashMap<String, String>;

/// Attributes every level may carry that this reader plays.
const KNOWN: [&str; 33] = [
    "path",
    "rootNote",
    "loNote",
    "hiNote",
    "loVel",
    "hiVel",
    "start",
    "end",
    "loopStart",
    "loopEnd",
    "loopEnabled",
    "loopCrossfade",
    "loopCrossfadeMode",
    "volume",
    "pan",
    "tuning",
    "globalTuning",
    "pitchKeyTrack",
    "ampVelTrack",
    "trigger",
    "seqMode",
    "seqLength",
    "seqPosition",
    "attack",
    "decay",
    "sustain",
    "release",
    "tags",
    "silencedByTags",
    "silencingMode",
    "enabled",
    "name",
    "globalVolume",
];

fn attrs(e: &quick_xml::events::BytesStart) -> Attrs {
    e.attributes()
        .flatten()
        .filter_map(|a| {
            let k: &str = a.key.as_ref();
            let k = k.to_string();
            let v = a.normalized_value(quick_xml::XmlVersion::Explicit1_0).ok()?.into_owned();
            Some((k, v))
        })
        .collect()
}

/// A level's `volume`: linear (`0.5`) or in decibels (`-3dB`), as dB.
fn volume_db(v: &str) -> Option<f32> {
    let t = v.trim();
    let lower = t.to_ascii_lowercase();
    if let Some(db) = lower.strip_suffix("db") {
        return db.trim().parse::<f32>().ok().filter(|x| x.is_finite());
    }
    let x: f32 = t.parse().ok()?;
    if !x.is_finite() || x < 0.0 {
        return None;
    }
    Some(if x <= 1e-7 { -144.0 } else { 20.0 * x.log10() })
}

fn truthy(v: &str) -> bool {
    matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on")
}

fn note(v: &str) -> Option<u8> {
    sfz::parse_key(v).or_else(|| v.trim().parse::<f32>().ok().filter(|x| (0.0..=127.0).contains(x)).map(|x| x.round() as u8))
}

/// One `<group>` as read: its attributes and its samples'.
struct Group {
    attrs: Attrs,
    samples: Vec<Attrs>,
}

/// Reads a `.dspreset` file and finds the recordings it names.
pub fn import(path: &Path) -> Result<Imported, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let base = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut imp = parse(&text, &base)?;
    imp.name = import::stem(path);
    Ok(imp)
}

/// Parses preset XML whose sample paths are relative to `base`.
pub fn parse(text: &str, base: &Path) -> Result<Imported, String> {
    let mut r = Reader::from_str(text);
    r.config_mut().trim_text(true);
    r.config_mut().expand_empty_elements = true;
    let mut stack: Vec<String> = vec![];
    let mut global: Attrs = Attrs::new();
    let mut groups: Vec<Group> = vec![];
    let mut ignored: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen_root = false;
    loop {
        let ev = r.read_event().map_err(|e| format!("broken Decent Sampler preset: {e}"))?;
        match ev {
            Event::Start(e) => {
                let qn = e.name();
                let name: &str = qn.as_ref();
                let name = name.to_string();
                let parent = stack.last().map(String::as_str);
                match (parent, name.as_str()) {
                    (None, "DecentSampler") => seen_root = true,
                    (None, other) => return Err(format!("not a Decent Sampler preset (it starts with <{other}>)")),
                    (Some("DecentSampler"), "groups") => global = attrs(&e),
                    (Some("groups"), "group") => groups.push(Group { attrs: attrs(&e), samples: vec![] }),
                    (Some("group"), "sample") => {
                        if let Some(g) = groups.last_mut() {
                            g.samples.push(attrs(&e));
                        }
                    }
                    (Some("DecentSampler"), _) | (Some("groups"), _) | (Some("group"), _) => {
                        *ignored.entry(format!("<{name}>")).or_default() += 1;
                    }
                    _ => {}
                }
                stack.push(name);
            }
            Event::End(_) => {
                stack.pop();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !seen_root {
        return Err("not a Decent Sampler preset (no <DecentSampler> element)".into());
    }
    if !stack.is_empty() {
        return Err("broken Decent Sampler preset: an element is not closed".into());
    }
    // choke groups by tag
    let mut tags: Vec<String> = vec![];
    let mut tag = |t: &str| -> i64 {
        let t = t.trim().to_string();
        let i = tags.iter().position(|x| *x == t).unwrap_or_else(|| {
            tags.push(t);
            tags.len() - 1
        });
        i as i64 + 1
    };
    let mut warnings: Vec<String> = vec![];
    let mut regions = vec![];
    let mut samples: Vec<ImportSample> = vec![];
    let mut missing: Vec<String> = vec![];
    let mut disabled = 0usize;
    let gtune = global.get("globalTuning").or(global.get("tuning")).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
    for a in global.keys().filter(|k| !KNOWN.contains(&k.as_str())) {
        *ignored.entry(a.clone()).or_default() += 1;
    }
    for g in &groups {
        if g.attrs.get("enabled").is_some_and(|v| !truthy(v)) {
            disabled += 1;
            continue;
        }
        for a in g.attrs.keys().filter(|k| !KNOWN.contains(&k.as_str())) {
            *ignored.entry(a.clone()).or_default() += 1;
        }
        let max_pos =
            g.samples.iter().filter_map(|s| s.get("seqPosition").or(g.attrs.get("seqPosition"))?.parse::<u8>().ok()).max().unwrap_or(1);
        for s in &g.samples {
            for a in s.keys().filter(|k| !KNOWN.contains(&k.as_str())) {
                *ignored.entry(a.clone()).or_default() += 1;
            }
            // the sample's own value, else its group's, else the preset's
            let get = |k: &str| s.get(k).or(g.attrs.get(k)).or(global.get(k)).map(String::as_str);
            let f = |k: &str| get(k).and_then(|v| v.trim().parse::<f32>().ok()).filter(|x| x.is_finite());
            let int = |k: &str| {
                get(k).and_then(|v| v.trim().parse::<f64>().ok()).filter(|x| x.is_finite() && *x >= 0.0).map(|x| x.round() as u64)
            };
            let Some(rel) = s.get("path") else {
                warnings.push("a <sample> without a path was left out".into());
                continue;
            };
            let file = base.join(rel.replace('\\', "/"));
            if !file.is_file() {
                if !missing.contains(rel) {
                    missing.push(rel.clone());
                }
                continue;
            }
            let root = get("rootNote").and_then(note).unwrap_or(60);
            let lokey = get("loNote").and_then(note).unwrap_or(0);
            let hikey = get("hiNote").and_then(note).unwrap_or(127);
            let lovel = get("loVel").and_then(note).unwrap_or(1).max(1);
            let hivel = get("hiVel").and_then(note).unwrap_or(127).max(1);
            if lokey > hikey || lovel > hivel {
                warnings.push(format!("{rel}: its key or velocity range is reversed, left out"));
                continue;
            }
            let level = |a: &Attrs| a.get("volume").and_then(|v| volume_db(v)).unwrap_or(0.0);
            let volume = level(s) + level(&g.attrs) + level(&global) + global.get("globalVolume").and_then(|v| volume_db(v)).unwrap_or(0.0);
            let pan_of = |a: &Attrs| a.get("pan").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0);
            let pan = ((pan_of(s) + pan_of(&g.attrs) + pan_of(&global)) / 100.0).clamp(-1.0, 1.0);
            let tune_of = |a: &Attrs| a.get("tuning").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0);
            let tune = 100.0 * (tune_of(s) + tune_of(&g.attrs) + gtune);
            let keytrack = f("pitchKeyTrack").map_or(100.0, |x| 100.0 * x);
            let amp_veltrack = f("ampVelTrack").map_or(1.0, |x| x.clamp(-1.0, 1.0));
            let trigger = match get("trigger").unwrap_or("attack").trim().to_ascii_lowercase().as_str() {
                "release" => Trigger::Release,
                "attack" | "first" | "legato" => Trigger::Attack,
                other => {
                    warnings.push(format!("{rel}: trigger `{other}` played as attack"));
                    Trigger::Attack
                }
            };
            let eg = Eg {
                delay: 0.0,
                attack: f("attack").unwrap_or(0.0).max(0.0),
                hold: 0.0,
                decay: f("decay").unwrap_or(0.0).max(0.0),
                sustain: f("sustain").unwrap_or(1.0).clamp(0.0, 1.0),
                release: f("release").unwrap_or(0.0).max(0.0),
            };
            let mut r = Region {
                lokey,
                hikey,
                lovel,
                hivel,
                keycenter: f32::from(root),
                keytrack,
                tune,
                volume,
                pan,
                amp_veltrack,
                trigger,
                eg,
                offset: int("start").unwrap_or(0),
                end: int("end"),
                ..Region::default()
            };
            // round robin
            let pos = get("seqPosition").and_then(|v| v.trim().parse::<u8>().ok()).unwrap_or(1).max(1);
            let len = get("seqLength").and_then(|v| v.trim().parse::<u8>().ok()).unwrap_or(max_pos).max(pos).max(1);
            match get("seqMode").unwrap_or("always").trim().to_ascii_lowercase().as_str() {
                "round_robin" if len > 1 => {
                    r.seq_length = len;
                    r.seq_position = pos;
                }
                "random" | "true_random" if len > 1 => {
                    r.lorand = f32::from(pos - 1) / f32::from(len);
                    r.hirand = f32::from(pos) / f32::from(len);
                }
                _ => {}
            }
            // choke
            if let Some(t) = get("tags").and_then(|t| t.split(',').map(str::trim).find(|t| !t.is_empty())) {
                r.group = tag(t);
            }
            if let Some(t) = get("silencedByTags").and_then(|t| t.split(',').map(str::trim).find(|t| !t.is_empty())) {
                r.off_by = tag(t);
            }
            // loop
            let mut data = SampleData::File(file.clone());
            let mut key = rel.clone();
            if get("loopEnabled").is_some_and(truthy) {
                let points = match (int("loopStart"), int("loopEnd")) {
                    (Some(a), Some(b)) => Some((a, b)),
                    _ => import::wav_meta(&file)
                        .and_then(|m| m.loop_points)
                        .map(|(a, b)| (int("loopStart").unwrap_or(a), int("loopEnd").unwrap_or(b))),
                };
                match points {
                    Some((a, b)) if b > a => {
                        r.loop_mode = LoopMode::Continuous;
                        r.loop_start = a;
                        r.loop_end = Some(b);
                        let xf = int("loopCrossfade").unwrap_or(0);
                        if xf >= 2 {
                            let power = get("loopCrossfadeMode").is_none_or(|m| !m.trim().eq_ignore_ascii_case("linear"));
                            key = format!("{rel}#xf{a}:{b}:{xf}:{}", u8::from(power));
                            data = SampleData::Crossfade { path: file.clone(), start: a, end: b, frames: xf, power };
                        }
                    }
                    _ => warnings.push(format!("{rel}: looping is on but the loop has no points, plays once")),
                }
            }
            if !samples.iter().any(|x| x.key == key) {
                samples.push(ImportSample { key: key.clone(), name: import::stem(&file), data, audio: None });
            }
            r.sample = key;
            regions.push(r);
        }
    }
    if !missing.is_empty() {
        let first = missing.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        warnings.push(format!(
            "{} recording(s) not found, their zones left out: {first}{}",
            missing.len(),
            if missing.len() > 3 { ", …" } else { "" }
        ));
    }
    if disabled > 0 {
        warnings.push(format!("{disabled} group(s) switched off in the preset left out"));
    }
    for (what, n) in &ignored {
        warnings.push(format!("`{what}` not played ({n}×)"));
    }
    if regions.is_empty() {
        return Err(match missing.first() {
            Some(m) => format!("none of the preset's recordings were found (first: {m})"),
            None => "the preset has no samples that play".into(),
        });
    }
    Ok(Imported {
        name: String::new(),
        format: "Decent Sampler",
        inst: sfz::Instrument { regions, sw_range: None, sw_default: None, ignored: vec![], curves: Default::default(), layer: None },
        samples,
        warnings,
    })
}
