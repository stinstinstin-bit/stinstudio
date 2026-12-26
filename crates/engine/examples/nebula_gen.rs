//! Builds Nebula's map: renders every factory sound through the engine and writes what it
//! measured, the nearest sounds and the 2D positions to `ui/src/data/nebula.json`.
//!   node scripts/nebula-data.mjs [--kits DIR]      (runs this with the UI's Resonator presets)
//!   cargo run --release -p wave-engine --example nebula_gen -- --kits DIR --resonator FILE --out FILE
//!       [--clips DIR] [--seed N] [--partial]
//! `--kits`: the StinStudio Instruments recordings, one folder per kit (as `scripts/keys-kits.mjs`
//! caches them). `--resonator`: `[{name, genre, state}]` with `state` the preset's JSON text.
//! `--clips`: also write level-matched WAV clips of one phrase on twelve anchors, their nearest
//! sound and a sound of the same role at median distance, for blind listening.
//! A sound whose recordings do not load stops the run before anything is written, so a missing
//! kit never replaces the shipping map; `--partial` maps the rest and lists those as omitted.
//! Offline only: the app never builds the map, it reads the file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};
use wave_engine::keys::KeysBank;
use wave_engine::nebula::{self, Features, Sound};
use wave_engine::{Channel, Engine, NoPlugins, Note, Project};

fn arg(a: &[String], name: &str) -> Option<String> {
    a.iter().position(|x| x == name).and_then(|i| a.get(i + 1).cloned())
}

fn note(step: f32, len: f32, key: u8, v: f32) -> Note {
    Note { ch: 1, step, len, p: Some(key), v, trig: Some(false), pan: 0.0, fine: 0.0, slide: false, muted: false, lyric: None, mch: 0 }
}

fn channel(s: &Sound) -> Channel {
    let mut c = Channel::new(1, &s.name, "#888888", s.src.clone());
    c.root = if s.bass { 36 } else { 60 };
    c
}

struct Banks {
    dir: PathBuf,
    loaded: Option<(String, Arc<KeysBank>)>,
}

impl Banks {
    fn get(&mut self, id: Option<&str>) -> Result<Option<(String, Arc<KeysBank>)>, String> {
        let Some(id) = id else { return Ok(None) };
        if let Some((have, bank)) = &self.loaded {
            if have == id {
                return Ok(Some((id.into(), bank.clone())));
            }
        }
        let info = wave_engine::keys::instrument(id).ok_or(format!("unknown instrument {id}"))?;
        self.loaded = None; // one bank in memory at a time
        let bank = Arc::new(KeysBank::load_instrument(info, &self.dir.join(info.kit))?);
        self.loaded = Some((id.into(), bank.clone()));
        Ok(Some((id.into(), bank)))
    }
}

/// The probe: three keys, each held, at one velocity, far enough apart to ring out.
fn probe(e: &Engine, s: &Sound, bank: Option<(String, Arc<KeysBank>)>) -> Result<(Vec<nebula::NoteFeatures>, f64), String> {
    let keys = nebula::probe_keys(s.bass, s.range);
    let gap = nebula::PROBE_GAP_BEATS as f32 * 4.0;
    let hold = (nebula::PROBE_HOLD * nebula::PROBE_BPM / 60.0 * 4.0) as f32;
    let notes: Vec<Note> = keys.iter().enumerate().map(|(i, &k)| note(i as f32 * gap, hold, k, nebula::PROBE_VEL)).collect();
    let beats = nebula::PROBE_GAP_BEATS * 3.0;
    let pcm = e.render_probe(channel(s), notes, beats, 0.5, bank).map_err(|e| e.to_string())?;
    let sr = nebula::SR as usize;
    let lufs = if pcm.iter().any(|x| x.abs() > 1e-6) { wave_engine::autovocal::stereo_lufs(&pcm, nebula::SR) } else { -120.0 };
    let per = ((nebula::PROBE_HOLD + nebula::PROBE_AFTER) * sr as f64) as usize;
    let beat_s = 60.0 / nebula::PROBE_BPM;
    let feats = keys
        .iter()
        .enumerate()
        .map(|(i, &k)| {
            let at = (i as f64 * nebula::PROBE_GAP_BEATS * beat_s * sr as f64) as usize;
            let (mut l, mut r) = (Vec::with_capacity(per), Vec::with_capacity(per));
            for f in at..(at + per).min(pcm.len() / 2) {
                l.push(pcm[2 * f]);
                r.push(pcm[2 * f + 1]);
            }
            nebula::analyse(&l, &r, nebula::SR, k, nebula::PROBE_HOLD)
        })
        .collect();
    Ok((feats, lufs))
}

/// The listening phrase: a two-bar melody in the middle of the keyboard.
fn phrase(e: &Engine, s: &Sound, bank: Option<(String, Arc<KeysBank>)>) -> Result<Vec<f32>, String> {
    let shift: i32 = if s.bass { -24 } else { 0 };
    let line = [
        (0.0, 3.0, 60, 0.8),
        (4.0, 2.0, 63, 0.7),
        (6.0, 2.0, 67, 0.72),
        (8.0, 6.0, 70, 0.78),
        (16.0, 3.0, 68, 0.74),
        (20.0, 4.0, 67, 0.7),
        (24.0, 8.0, 63, 0.76),
    ];
    let notes = line.iter().map(|&(st, len, k, v)| note(st, len, (k + shift).clamp(s.range.0 as i32, s.range.1 as i32) as u8, v)).collect();
    let mut pcm = e.render_probe(channel(s), notes, 8.0, 1.5, bank).map_err(|e| e.to_string())?;
    let peak = pcm.iter().fold(0f32, |m, x| m.max(x.abs()));
    if peak > 0.0 {
        let l = wave_engine::autovocal::stereo_lufs(&pcm, nebula::SR);
        let g = (10f64.powf((-18.0 - l) / 20.0) as f32).min(0.98 / peak);
        pcm.iter_mut().for_each(|x| *x *= g);
    }
    Ok(pcm)
}

fn write_wav(path: &Path, pcm: &[f32]) -> Result<(), String> {
    let spec = hound::WavSpec { channels: 2, sample_rate: nebula::SR, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    for x in pcm {
        w.write_sample((x.clamp(-1.0, 1.0) * 32767.0) as i16).map_err(|e| e.to_string())?;
    }
    w.finalize().map_err(|e| e.to_string())
}

fn r3(x: f32) -> Value {
    json!((x * 1000.0).round() / 1000.0)
}

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let kits = PathBuf::from(arg(&a, "--kits").unwrap_or("target/keys-kits".into()));
    let out = PathBuf::from(arg(&a, "--out").unwrap_or("ui/src/data/nebula.json".into()));
    let seed: u64 = arg(&a, "--seed").and_then(|s| s.parse().ok()).unwrap_or(569);
    let partial = a.iter().any(|x| x == "--partial");
    let mut sounds = nebula::factory_sounds();
    if let Some(f) = arg(&a, "--resonator") {
        let list: Vec<Value> =
            serde_json::from_str(&std::fs::read_to_string(&f).map_err(|e| format!("{f}: {e}"))?).map_err(|e| e.to_string())?;
        for p in list {
            let s = |k: &str| p[k].as_str().unwrap_or_default().to_string();
            sounds.push(nebula::resonator_sound(&s("name"), &s("genre"), &s("state"))?);
        }
    } else {
        eprintln!("no --resonator file: the Resonator presets are left out");
    }
    // grouped by instrument, so each set of recordings is loaded once
    sounds.sort_by(|x, y| x.instrument.cmp(&y.instrument).then(x.id.cmp(&y.id)));
    let mut project = Project::empty();
    project.bpm = nebula::PROBE_BPM;
    let engine = Engine::new(project, Arc::new(NoPlugins));
    let mut banks = Banks { dir: kits, loaded: None };
    let started = std::time::Instant::now();
    let mut rows: Vec<(Sound, Option<Features>, f64, Option<String>)> = vec![];
    for (i, s) in sounds.into_iter().enumerate() {
        let bank = match banks.get(s.instrument) {
            Ok(b) => Ok(b),
            Err(e) if !partial => {
                return Err(format!("{}: the recordings did not load ({e}); nothing was written (--partial maps the rest)", s.id))
            }
            Err(e) => Err(e),
        };
        let got = bank.and_then(|b| probe(&engine, &s, b));
        let (f, lufs, flag) = match got {
            Ok((notes, lufs)) => {
                let f = Features::of(&notes);
                if f.valid() {
                    (Some(f), lufs, None)
                } else if f.peak_db <= -70.0 {
                    (None, lufs, Some("silent".to_string()))
                } else {
                    (None, lufs, Some("invalid".to_string()))
                }
            }
            Err(e) => (None, -120.0, Some(format!("not rendered: {e}"))),
        };
        eprintln!("{:>4} {:<40} {:>7.1} LUFS {}", i + 1, s.id, lufs, flag.as_deref().unwrap_or(""));
        rows.push((s, f, lufs, flag));
    }
    rows.sort_by(|x, y| x.0.id.cmp(&y.0.id));
    let mapped: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].1.is_some()).collect();
    let feats: Vec<Features> = mapped.iter().map(|&i| rows[i].1.clone().unwrap()).collect();
    let z = nebula::standardize(&feats.iter().map(Features::vector).collect::<Vec<_>>());
    let d = nebula::distances(&z);
    let nn = nebula::neighbours(&d, 5);
    let pos = nebula::layout(&d, seed);
    let knn5 = nebula::knn_preserved(&d, &pos, 5);
    let knn10 = nebula::knn_preserved(&d, &pos, 10);
    let traits = nebula::traits(&feats);
    let roles: Vec<&str> =
        mapped.iter().zip(&traits).map(|(&i, t)| rows[i].0.role.unwrap_or_else(|| nebula::role_from_traits(t))).collect();
    let cross = nn
        .iter()
        .enumerate()
        .map(|(k, n)| n.iter().filter(|&&j| rows[mapped[j]].0.source != rows[mapped[k]].0.source).count())
        .sum::<usize>() as f32
        / (5 * nn.len()).max(1) as f32;

    // regions: clusters of the map, named by their most common role and most distinctive trait
    let k = (mapped.len() / 14).clamp(4, 12);
    let lab = nebula::kmeans(&pos, k, seed);
    let mut clusters: Vec<Vec<usize>> = (0..k).map(|c| (0..pos.len()).filter(|&i| lab[i] == c).collect()).collect();
    // a lone outlier is not a region; larger clusters name themselves first
    clusters.retain(|m| m.len() >= 3);
    clusters.sort_by_key(|m| std::cmp::Reverse(m.len()));
    let mut used: Vec<(&str, usize)> = vec![];
    let mut regions = vec![];
    for m in &clusters {
        let mut count: HashMap<&str, usize> = HashMap::new();
        for &i in m {
            *count.entry(roles[i]).or_default() += 1;
        }
        let role = nebula::ROLES.iter().copied().max_by_key(|r| (count.get(r).copied().unwrap_or(0), std::cmp::Reverse(*r))).unwrap();
        let mean = |t: usize| m.iter().map(|&i| traits[i][t]).sum::<f32>() / m.len() as f32;
        // two regions of the same role get different traits, so no two labels read the same
        let tr = (0..nebula::TRAITS.len()).filter(|&t| !used.contains(&(role, t))).max_by(|&x, &y| mean(x).total_cmp(&mean(y))).unwrap();
        used.push((role, tr));
        let cx = m.iter().map(|&i| pos[i][0]).sum::<f32>() / m.len() as f32;
        let cy = m.iter().map(|&i| pos[i][1]).sum::<f32>() / m.len() as f32;
        let r = m.iter().map(|&i| ((pos[i][0] - cx).powi(2) + (pos[i][1] - cy).powi(2)).sqrt()).fold(0f32, f32::max);
        regions.push(json!({ "x": r3(cx), "y": r3(cy), "r": r3(r.max(0.03)), "role": role, "trait": nebula::TRAITS[tr], "n": m.len() }));
    }

    let mut coverage = vec![];
    for src in ["synth", "hybrid", "keys", "resonator", "musicbox"] {
        let of: Vec<_> = rows.iter().filter(|r| r.0.source == src).collect();
        let omitted: Vec<Value> = of.iter().filter(|r| r.1.is_none()).map(|r| json!({ "id": r.0.id, "reason": r.3 })).collect();
        coverage.push(json!({ "source": src, "total": of.len(), "mapped": of.len() - omitted.len(), "omitted": omitted }));
    }
    let defs: Vec<(String, u32)> = rows.iter().map(|r| (r.0.id.clone(), r.0.def)).collect();
    let fingerprint = nebula::fingerprint(defs.iter().map(|(i, d)| (i.as_str(), *d)));
    let index_of: HashMap<usize, usize> = mapped.iter().enumerate().map(|(k, &i)| (i, k)).collect();
    let out_sounds: Vec<Value> = rows
        .iter()
        .enumerate()
        .map(|(i, (s, f, lufs, flag))| {
            let mut v = json!({
                "id": s.id, "src": s.source, "name": s.name, "cat": s.category, "def": format!("{:08x}", s.def),
                "lufs": (lufs * 10.0).round() / 10.0,
            });
            match (index_of.get(&i), f) {
                (Some(&k), Some(f)) => {
                    v["role"] = json!(roles[k]);
                    v["roles"] = json!(nebula::secondary_roles(roles[k], &traits[k]));
                    v["x"] = r3(pos[k][0]);
                    v["y"] = r3(pos[k][1]);
                    v["t"] = json!(traits[k].iter().map(|x| (x * 100.0).round() as u8).collect::<Vec<_>>());
                    v["nn"] = json!(nn[k].iter().map(|&j| json!([rows[mapped[j]].0.id, r3(d[k][j])])).collect::<Vec<_>>());
                    v["f"] = json!({
                        "centroid": f.centroid.round(), "attack": r3(f.attack), "sustain": (f.sustain * 10.0).round() / 10.0,
                        "ring": r3(f.ring), "release": r3(f.release), "motion": r3(f.motion), "width": r3(f.width),
                        "harmonicity": r3(f.harmonicity), "flatness": r3(f.flatness), "low": r3(f.low),
                    });
                }
                _ => {
                    v["role"] = json!(s.role.unwrap_or("keys"));
                    v["flag"] = json!(flag);
                }
            }
            v
        })
        .collect();
    let doc = json!({
        "version": 1,
        "fingerprint": fingerprint,
        "seed": seed,
        "generator": "node scripts/nebula-data.mjs",
        "probe": {
            "bpm": nebula::PROBE_BPM, "hold": nebula::PROBE_HOLD, "after": nebula::PROBE_AFTER, "velocity": nebula::PROBE_VEL,
            "keys": "C3, C4, C5 (basses G1, D2, A2), moved into each instrument's range",
        },
        "features": "24 log-mel bands (held part), spectral centroid, flatness, harmonicity, low-end share, attack, sustain, ring, release, motion, stereo width",
        "eval": { "knn5": r3(knn5), "knn10": r3(knn10), "chance5": r3(5.0 / (mapped.len().max(2) - 1) as f32), "crossEngine5": r3(cross), "mapped": mapped.len() },
        "roles": nebula::ROLES,
        "traits": nebula::TRAITS,
        "coverage": coverage,
        "regions": regions,
        "sounds": out_sounds,
    });
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out, serde_json::to_string(&doc).map_err(|e| e.to_string())? + "\n").map_err(|e| e.to_string())?;
    eprintln!(
        "{} sounds, {} mapped, 5-NN kept on the map {:.0} % (chance {:.0} %), {:.0} % of neighbours from another engine, {:?}",
        rows.len(),
        mapped.len(),
        knn5 * 100.0,
        500.0 / (mapped.len().max(2) - 1) as f32,
        cross * 100.0,
        started.elapsed()
    );

    if let Some(dir) = arg(&a, "--clips") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        // twelve anchors spread over the roles, each with its nearest sound and a foil of its role
        let mut anchors = vec![];
        let mut by_role: Vec<Vec<usize>> = nebula::ROLES.iter().map(|r| (0..mapped.len()).filter(|&k| roles[k] == *r).collect()).collect();
        let mut rng = nebula::Rng::new(seed);
        while anchors.len() < 12 && by_role.iter().any(|v| !v.is_empty()) {
            for v in by_role.iter_mut() {
                if anchors.len() < 12 && !v.is_empty() {
                    anchors.push(v.remove((rng.uniform() * v.len() as f32) as usize % v.len()));
                }
            }
        }
        let mut list = vec![];
        for (n, &k) in anchors.iter().enumerate() {
            let near = nn[k][0];
            // the foil plays the same role (a farthest sound would be a pad against a bass: too easy
            // to tell apart to say anything), at the median distance among them
            let mut same: Vec<usize> = (0..mapped.len()).filter(|&j| j != k && roles[j] == roles[k] && !nn[k].contains(&j)).collect();
            if same.len() < 3 {
                same = (0..mapped.len()).filter(|&j| j != k && !nn[k].contains(&j)).collect();
            }
            same.sort_by(|&x, &y| d[k][x].total_cmp(&d[k][y]));
            let far = same[same.len() / 2];
            // the listener hears A, then X and Y in an order the file does not reveal
            let swap = rng.uniform() < 0.5;
            let mut entry = json!({ "anchor": rows[mapped[k]].0.id, "near": rows[mapped[near]].0.id, "other": rows[mapped[far]].0.id, "role": roles[k], "nearIs": if swap { "Y" } else { "X" } });
            for (tag, j) in [("A", k), (if swap { "Y" } else { "X" }, near), (if swap { "X" } else { "Y" }, far)] {
                let s = &rows[mapped[j]].0;
                let pcm = phrase(&engine, s, banks.get(s.instrument)?)?;
                let file = format!("{:02}-{tag}.wav", n + 1);
                write_wav(&dir.join(&file), &pcm)?;
                entry[tag] = json!(file);
            }
            list.push(entry);
        }
        std::fs::write(dir.join("key.json"), serde_json::to_string_pretty(&list).unwrap()).map_err(|e| e.to_string())?;
        eprintln!("wrote {} blind A/X/Y sets to {}", list.len(), dir.display());
    }
    Ok(())
}
