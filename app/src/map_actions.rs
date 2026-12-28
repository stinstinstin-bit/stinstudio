//! "Map it out": after a song is split into stems, the notes of each stem under it (kick, snare and
//! hats; bass; chords and melody; the voice's melody), with the song's tempo, key and sections. One
//! undo step. The note clips are muted (the song sounds as before until one is switched on), and
//! notes the listening was not sure of are muted in the pattern, so they show dimmed.

use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{json, Value};
use wave_engine::drum_notes::{self, Drum};
use wave_engine::model::Marker;
use wave_engine::sources::{mono_of, Audio};
use wave_engine::{Channel, ClipKind, Engine, Note, Op, PlacedStems, StemFile, StemRegion};
use wave_notes::{join_held, one_voice, BasicPitch, Heard, Options};

use crate::actions::R;
use crate::chords_actions::{put_pattern_under_clip, PatternPlan};

/// Under this a note is a guess.
const SURE: f32 = 0.42;
/// The tempo is taken over from a pulse at least this clear.
const PULSE: f32 = 0.3;
const DRUMS: [(&str, &str); 3] = [("Kick", "kick-808-punch.flac"), ("Snare", "snare-trap-clean.flac"), ("Hat", "hat-trap-tight.flac")];

/// One note of a stem, seconds of the stem's file.
struct Found {
    start: f64,
    end: f64,
    /// A key, or which drum.
    key: Result<u8, Drum>,
    level: f32,
    sure: bool,
}

/// What was heard, before anything is placed.
pub struct Map {
    parts: Vec<(usize, Vec<Found>)>,
    music: Option<wave_engine::music::MusicAnalysis>,
    /// Sections as beats after the clip's start at the tempo of `bpm`, and the first bar line.
    sections: Vec<(f64, String)>,
    downbeat: Option<f64>,
    bpm: f64,
}

fn pitched(label: &str, model: &BasicPitch, x: &[f32], sr: f64, go: &dyn Fn(f64) -> bool) -> R<Option<Vec<Found>>> {
    let (o, single) = match label {
        "Bass" => (Options { lowest: 24, highest: 67, ..Default::default() }, true),
        "Vocals" => (Options { lowest: 36, highest: 88, ..Default::default() }, true),
        _ => (Options::default(), false),
    };
    let Some(mut n) = model.notes(x, sr, &o, go)? else { return Ok(None) };
    n = join_held(n, x, sr);
    if single {
        n = one_voice(n, 0.06);
    }
    let found =
        |h: Heard| Found { start: h.start, end: h.end, key: Ok(h.key), level: (0.4 + h.amount * 0.7).min(1.0), sure: h.amount >= SURE };
    Ok(Some(n.into_iter().map(found).collect()))
}

/// Listens to the stems (`labels[i]` of `files[i]`). `None`: stopped.
pub fn listen(e: &Engine, clip: u64, files: &[StemFile], cancel: &AtomicBool, progress: &dyn Fn(&'static str, f64)) -> R<Option<Map>> {
    let model = BasicPitch::load()?;
    let mut parts = vec![];
    for (i, f) in files.iter().enumerate() {
        let go = |d: f64| {
            progress("notes", (i as f64 + d) / files.len() as f64);
            !cancel.load(Ordering::Relaxed)
        };
        if !go(0.0) {
            return Ok(None);
        }
        let (x, sr) = (mono_of(&f.audio), f64::from(f.audio.sr));
        // a stem with nothing in it but the split's leftovers
        if quiet(&f.audio) {
            continue;
        }
        let found = if f.label == "Drums" {
            let one = |h: drum_notes::Hit| Found {
                start: h.at,
                end: h.at + 0.1,
                key: Err(h.drum),
                level: 0.35 + 0.65 * h.level,
                sure: h.sure >= SURE,
            };
            drum_notes::hits(&x, sr as f32).into_iter().map(one).collect()
        } else {
            match pitched(&f.label, &model, &x, sr, &go)? {
                Some(n) => n,
                None => return Ok(None),
            }
        };
        if !found.is_empty() {
            parts.push((i, found));
        }
    }
    let p = e.project();
    let at = p.clips.iter().find(|c| c.id == clip).ok_or("the clip is gone")?.start;
    let music = e.music_analysis(Some(clip), None).ok();
    // sections need a model of their own: without it the rest is mapped all the same
    let (mut sections, mut downbeat) = (vec![], None);
    if crate::structure_actions::ensure_model(e).is_ok() {
        progress("sections", 0.0);
        let go = |_: &'static str, f: f64| {
            progress("sections", f);
            !cancel.load(Ordering::Relaxed)
        };
        if let Ok(s) = e.clip_sections(clip, &go) {
            sections = s.sections.iter().map(|x| (x.start - at, x.label.title().to_string())).collect();
            downbeat = s.downbeats.first().map(|b| b - at);
        }
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
    }
    Ok(Some(Map { parts, music, sections, downbeat, bpm: p.bpm }))
}

fn quiet(a: &Audio) -> bool {
    a.peak() < 0.02
}

/// Places the stems and everything under them as one undo step.
pub fn place(e: &Engine, region: &StemRegion, files: Vec<StemFile>, map: &Map) -> R<(PlacedStems, Value)> {
    e.one_undo("Map it out", || {
        let labels: Vec<(String, String)> = files.iter().map(|f| (f.label.clone(), f.color.clone())).collect();
        let tempo = take_tempo(e, region.clip.id, map)?;
        let placed = e.place_stems(region, files).map_err(|x| x.to_string())?;
        let p = e.project();
        let clip = |id: u64| p.clips.iter().find(|c| c.id == id).cloned().ok_or("the clip is gone");
        let (song, spb) = (clip(region.clip.id)?, 60.0 / p.bpm);
        let mut out = vec![];
        for (i, found) in &map.parts {
            let c = clip(placed.clip_ids[*i])?;
            let beat = |s: f64| c.start + s * c.stretch / spb - c.offset;
            let sig = p.sig_map();
            let start = sig.beat_at_bar((sig.bar_at(c.start) + 1e-6).floor());
            let inside: Vec<(f64, f64, &Found)> = found
                .iter()
                .map(|f| (beat(f.start), beat(f.end).min(c.start + c.len), f))
                .filter(|b| b.0 >= c.start - 1e-3 && b.0 < c.start + c.len - 1e-3)
                .collect();
            if inside.is_empty() {
                continue;
            }
            let (label, color) = &labels[*i];
            let drums = if label == "Drums" { Some(drum_channels(e, color)?) } else { None };
            let name = match label.as_str() {
                "Drums" => "Drum hits",
                "Bass" => "Bass notes",
                "Vocals" => "Vocal melody",
                _ => "Chords and melody",
            };
            let plan = PatternPlan { clip_id: c.id, channel: drums.map(|d| d[0]), name, color, start, end: c.start + c.len, clip_len: None, label: "Map it out" };
            let made = put_pattern_under_clip(e, &plan, None, |ch| {
                inside
                    .iter()
                    .map(|(a, b, f)| Note {
                        ch: match (f.key, drums) {
                            (Err(d), Some(ids)) => ids[d as usize],
                            _ => ch,
                        },
                        step: ((a - start).max(0.0) * 4.0) as f32,
                        len: ((b - a) * 4.0).max(0.25) as f32,
                        p: f.key.ok(),
                        v: f.level.clamp(0.05, 1.0),
                        pan: 0.0,
                        fine: 0.0,
                        trig: Some(f.key.is_err()),
                        slide: false,
                        muted: !f.sure,
                        lyric: None,
                        mch: 0,
                    })
                    .collect()
            })?;
            let id = made["clipId"].as_u64();
            if let Some(mut pc) = e.project().clips.into_iter().find(|x| Some(x.id) == id && x.kind == ClipKind::Pat) {
                pc.muted = true;
                e.apply(&[Op::PutClips { clips: vec![pc] }], false, None).map_err(|x| x.to_string())?;
            }
            let unsure = inside.iter().filter(|x| !x.2.sure).count();
            out.push(json!({ "stem": label.to_lowercase(), "clipId": id, "patternId": made["patternId"], "notes": inside.len(), "unsure": unsure }));
        }
        let key = map.music.as_ref().and_then(|m| m.key.as_ref());
        let mut ops = vec![];
        if let Some(k) = key.filter(|_| p.key.is_none()) {
            ops.push(Op::SetKey { key: Some(k.root), scale: if k.minor { MINOR } else { MAJOR } });
        }
        let mut next = e.project().next_id;
        for (at, name) in &map.sections {
            let at = song.start + at * p.bpm / map.bpm;
            if at < song.start - 0.5 || at >= song.start + song.len {
                continue;
            }
            ops.push(Op::PutMarker { marker: Marker { id: next, at: at.max(0.0), name: name.clone(), color: None } });
            next += 1;
        }
        let sections = ops.iter().filter(|o| matches!(o, Op::PutMarker { .. })).count();
        if !ops.is_empty() {
            e.apply(&ops, false, None).map_err(|x| x.to_string())?;
        }
        let key = key.map(|k| json!({ "root": k.root, "minor": k.minor }));
        Ok((placed, json!({ "parts": out, "bpm": p.bpm, "tempoSet": tempo, "key": key, "sections": sections })))
    })
}

/// Scale ids of the project's key (see `wave_engine::model::Project::scale`).
const MAJOR: u32 = 1;
const MINOR: u32 = 2;

/// A song alone in the project brings its tempo, and its first beat goes on the grid. In a project
/// that has other clips both stay as they are.
fn take_tempo(e: &Engine, clip: u64, map: &Map) -> R<bool> {
    let p = e.project();
    let Some(t) = map.music.as_ref().and_then(|m| m.tempo.as_ref()).filter(|t| t.confidence >= PULSE) else { return Ok(false) };
    if p.clips.len() != 1 || !p.tempo_points.is_empty() || p.clips[0].follow_tempo {
        return Ok(false);
    }
    let bpm = if (t.bpm - t.bpm.round()).abs() < 0.06 { t.bpm.round() } else { t.bpm };
    e.apply(&[Op::SetBpm { bpm }], false, None).map_err(|x| x.to_string())?;
    let p = e.project();
    let Some(mut c) = p.clips.iter().find(|c| c.id == clip).cloned() else { return Ok(false) };
    let sig = p.sig_map();
    let (first, grid) = match map.downbeat {
        Some(d) => (c.start + d * bpm / map.bpm, sig.bar_beats_at(c.start)),
        None => (c.start + t.first_beat * c.stretch * bpm / 60.0 - c.offset, 1.0),
    };
    let late = first.rem_euclid(grid);
    let shift = if late < 0.02 || grid - late < 0.02 { 0.0 } else { grid - late };
    if shift > 0.0 {
        c.start += shift;
        e.apply(&[Op::PutClips { clips: vec![c] }], false, None).map_err(|x| x.to_string())?;
    }
    Ok(true)
}

/// The kick, snare and hats that play the hits: the project's own channels of those names, else new.
fn drum_channels(e: &Engine, color: &str) -> R<[u64; 3]> {
    let mut ids = [0; 3];
    e.apply_with_library_labeled(&DRUMS.map(|d| d.1), None, None, |p, files| {
        let mut ops = vec![];
        for (k, (name, file)) in DRUMS.iter().enumerate() {
            let own =
                p.channels.iter().find(|c| c.name.eq_ignore_ascii_case(name) && matches!(c.src, wave_engine::ChannelSrc::Sample { .. }));
            ids[k] = own.map_or(p.next_id + ops.len() as u64, |c| c.id);
            if own.is_none() {
                ops.push(Op::PutChannel { channel: Channel::sampler(ids[k], name, color, files[*file]), index: None });
            }
        }
        Ok(ops)
    })
    .map_err(|x| x.to_string())?;
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wave_engine::sources::write_wav;

    /// A made song at 120: kicks on the beat, claps on every other one, a bass line and chords.
    fn stem(notes: &[(f64, f64, u8)], secs: f64) -> Vec<f32> {
        let sr = 44100.0;
        let mut y = vec![0f32; (secs * sr) as usize * 2];
        for &(at, len, key) in notes {
            let hz = 440.0 * ((f64::from(key) - 69.0) / 12.0).exp2();
            for i in 0..(len * sr) as usize {
                let t = i as f64 / sr;
                let env = (t / 0.004).min(1.0) * (-t * 1.5).exp() * ((len - t) / 0.02).clamp(0.0, 1.0);
                let v = (1..=6).map(|h| (std::f64::consts::TAU * hz * f64::from(h) * t).sin() / f64::from(h * h)).sum::<f64>() * env * 0.2;
                let k = ((at * sr) as usize + i) * 2;
                if k + 1 < y.len() {
                    y[k] += v as f32;
                    y[k + 1] += v as f32;
                }
            }
        }
        y
    }

    fn drums(secs: f64) -> Vec<f32> {
        let sr = 44100.0;
        let load = |f: &str| Audio::load_path(&wave_engine::factory::lib_path(f), std::path::Path::new(".")).unwrap();
        let (kick, clap) = (load("kick-808-punch.flac"), load("clap-trap-clean.flac"));
        let mut y = vec![0f32; (secs * sr) as usize * 2];
        for b in 0..(secs * 2.0) as usize {
            for a in std::iter::once(&kick).chain((b % 2 == 1).then_some(&clap)) {
                let m = mono_of(a);
                for (i, v) in m.iter().enumerate() {
                    let k = ((b as f64 * 0.5 * sr) as usize + i) * 2;
                    if k + 1 < y.len() {
                        y[k] += v * 0.7;
                        y[k + 1] += v * 0.7;
                    }
                }
            }
        }
        y
    }

    #[test]
    fn a_song_is_mapped_onto_the_grid_and_one_undo_takes_it_back() {
        let dir = std::env::temp_dir().join(format!("stin-map-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bass: Vec<_> = (0..12).map(|i| (i as f64, 0.9, [33u8, 36, 29, 31][i % 4])).collect();
        let chords: Vec<_> = (0..6).flat_map(|i| [[57u8, 60, 64], [53, 57, 60]][i % 2].map(|k| (i as f64 * 2.0, 1.9, k))).collect();
        let parts =
            [("Drums", drums(12.0)), ("Bass", stem(&bass, 12.0)), ("Other", stem(&chords, 12.0)), ("Vocals", vec![0.0; 44100 * 24])];
        let mix: Vec<f32> = (0..parts[0].1.len()).map(|i| parts.iter().map(|p| p.1[i]).sum::<f32>() * 0.6).collect();
        let song = dir.join("song.wav");
        write_wav(&song, &mix, 44100).unwrap();
        let e = Engine::new(wave_engine::Project::empty(), std::sync::Arc::new(wave_engine::NoPlugins));
        let id = {
            e.apply(&[Op::SetBpm { bpm: 140.0 }], false, None).unwrap();
            e.import_audio(std::slice::from_ref(&song), Some((0, 0.0))).unwrap();
            e.project().clips[0].id
        };
        let before = e.project();
        let region = e.stem_region(id, 0.0).unwrap();
        let files: Vec<StemFile> = parts
            .iter()
            .map(|(label, data)| {
                let path = dir.join(format!("{label}.wav"));
                write_wav(&path, data, 44100).unwrap();
                StemFile { label: (*label).into(), color: "#ffffff".into(), audio: Audio::load(&path).unwrap(), path }
            })
            .collect();
        let map = listen(&e, id, &files, &AtomicBool::new(false), &|_, _| {}).unwrap().unwrap();
        let (placed, told) = place(&e, &region, files, &map).unwrap();
        println!("{told}");
        let p = e.project();
        assert_eq!(placed.clip_ids.len(), 4);
        assert!((p.bpm - 120.0).abs() < 0.5, "{}", p.bpm);
        // nothing was heard in the empty voice stem
        assert_eq!(told["parts"].as_array().unwrap().len(), 3);
        let notes = |k: usize| {
            let id = told["parts"][k]["patternId"].as_u64().unwrap();
            p.patterns.iter().find(|x| x.id == id).unwrap().notes.clone()
        };
        let share = |got: &[Note], want: &[(f64, u8)]| {
            want.iter().filter(|w| got.iter().any(|n| n.p == Some(w.1) && (f64::from(n.step) - w.0).abs() < 0.6)).count() as f64
                / want.len() as f64
        };
        let off = placed.clip_ids.first().and_then(|c| p.clips.iter().find(|x| x.id == *c)).unwrap();
        let shift = (off.start.rem_euclid(4.0)) * 4.0;
        let steps = |v: &[(f64, f64, u8)]| v.iter().map(|n| (n.0 * 8.0 + shift, n.2)).collect::<Vec<_>>();
        assert!(share(&notes(1), &steps(&bass)) > 0.9, "{:?}", notes(1));
        assert!(share(&notes(2), &steps(&chords)) > 0.9, "{:?}", notes(2));
        let kick = p.channels.iter().find(|c| c.name == "Kick").unwrap().id;
        let kicks = notes(0).iter().filter(|n| n.ch == kick).count();
        // the project's own kick plays them: no second one is added
        assert_eq!((kicks, notes(0).len()), (24, 36));
        assert_eq!(p.channels.iter().filter(|c| c.name == "Kick").count(), 1);
        // the notes wait silently under the stems
        assert!(p.clips.iter().filter(|c| c.kind == ClipKind::Pat).all(|c| c.muted));
        assert!(e.undo());
        let after = e.project();
        assert_eq!(
            (after.bpm, after.clips.len(), after.channels.len(), after.tracks.len()),
            (before.bpm, before.clips.len(), before.channels.len(), before.tracks.len())
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The whole journey with the real splitter (its model must be installed):
    /// `cargo test -p wave-app --lib map_actions -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs the stem model"]
    fn one_file_in_and_its_notes_come_out() {
        let dir = std::env::temp_dir().join(format!("stin-map-real-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bass: Vec<_> = (0..24).map(|i| (i as f64, 0.9, [33u8, 36, 29, 31][i % 4])).collect();
        let chords: Vec<_> = (0..12).flat_map(|i| [[57u8, 60, 64], [53, 57, 60]][i % 2].map(|k| (i as f64 * 2.0, 1.9, k))).collect();
        let (d, b, c) = (drums(24.0), stem(&bass, 24.0), stem(&chords, 24.0));
        let mix: Vec<f32> = (0..d.len()).map(|i| (d[i] + b[i] + c[i]) * 0.6).collect();
        let song = dir.join("song.wav");
        write_wav(&song, &mix, 44100).unwrap();
        let e = Engine::new(wave_engine::Project::empty(), std::sync::Arc::new(wave_engine::NoPlugins));
        e.import_audio(std::slice::from_ref(&song), Some((0, 0.0))).unwrap();
        let id = e.project().clips[0].id;
        let which: Vec<String> = crate::stems_actions::STEMS.iter().map(|s| s.0.to_string()).collect();
        let t = std::time::Instant::now();
        let (placed, told) = crate::stems_actions::extract(&e, id, &which, true, &AtomicBool::new(false), &|_, _| {}).unwrap().unwrap();
        println!("{:.0} s: {told}", t.elapsed().as_secs_f64());
        let p = e.project();
        let start = p.clips.iter().find(|c| c.id == placed.clip_ids[0]).unwrap().start;
        let shift = start.rem_euclid(4.0) * 4.0;
        let notes: Vec<(String, Vec<Note>)> = told["parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| {
                (
                    x["stem"].as_str().unwrap().into(),
                    p.patterns.iter().find(|q| Some(q.id) == x["patternId"].as_u64()).unwrap().notes.clone(),
                )
            })
            .collect();
        let ch = |name: &str| p.channels.iter().find(|c| c.name == name).unwrap().id;
        let of = |stem: &str| notes.iter().find(|n| n.0 == stem).map(|n| n.1.clone()).unwrap_or_default();
        let score = |what: &str, got: Vec<Note>, want: Vec<(f64, Option<u8>)>| {
            let same = |n: &Note, w: &(f64, Option<u8>)| n.p == w.1 && (f64::from(n.step) - w.0 - shift).abs() < 0.6;
            let hit = want.iter().filter(|w| got.iter().any(|n| same(n, w))).count();
            let sure: Vec<_> = got.iter().filter(|n| !n.muted).collect();
            let right = sure.iter().filter(|n| want.iter().any(|w| same(n, w))).count();
            println!("{what}: found {hit} of {}, right {right} of {} sure ones, {} dimmed", want.len(), sure.len(), got.len() - sure.len());
            let extra: Vec<_> = sure
                .iter()
                .filter(|n| !want.iter().any(|w| same(n, w)))
                .map(|n| (n.step - shift as f32, n.p.unwrap_or(0), (n.v * 100.0) as i32, n.len))
                .take(14)
                .collect();
            println!("  extra {extra:?}");
            hit as f64 / want.len() as f64
        };
        let pitched = |v: &[(f64, f64, u8)]| v.iter().map(|n| (n.0 * p.bpm / 15.0, Some(n.2))).collect::<Vec<_>>();
        let only = |c: u64| of("drums").into_iter().filter(|n| n.ch == c).collect::<Vec<_>>();
        let k = score("kick", only(ch("Kick")), (0..48).map(|i| (f64::from(i) * 0.5 * p.bpm / 15.0, None)).collect());
        let s = score("clap", only(ch("Snare")), (0..24).map(|i| ((f64::from(i) + 0.5) * p.bpm / 15.0, None)).collect());
        let b = score("bass", of("bass"), pitched(&bass));
        let c = score("chords", of("other"), pitched(&chords));
        std::fs::remove_dir_all(&dir).ok();
        assert!((p.bpm - 120.0).abs() < 0.5 && k > 0.8 && s > 0.8 && b > 0.8 && c > 0.7);
    }
}
