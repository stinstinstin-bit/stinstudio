//! Warp markers: pinning a source moment to a stretched-audio position, through the
//! render, playback, ops, undo and files.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use wave_engine::*;

const SR: u32 = 48000;

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("wave-warp-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A project with no effects anywhere, at 120 BPM (a beat is 0.5 s).
fn dry_project() -> Project {
    let mut p = Project::empty();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    p.bpm = 120.0;
    p
}

/// A sine at `f1` for `t1` seconds, then `f2` until `secs`.
fn write_tones(path: &Path, f1: f64, t1: f64, f2: f64, secs: f64) {
    let mut ph = 0.0f64;
    let data: Vec<f32> = (0..(secs * SR as f64) as usize)
        .flat_map(|i| {
            let f = if (i as f64) < t1 * SR as f64 { f1 } else { f2 };
            ph += 2.0 * std::f64::consts::PI * f / SR as f64;
            let v = (0.5 * ph.sin()) as f32;
            [v, v]
        })
        .collect();
    wave_engine::sources::write_wav(path, &data, SR).unwrap();
}

/// An engine playing one audio clip of a two-tone file (440 Hz for 1 s, then 880 Hz).
fn engine_with_clip(tag: &str) -> (Arc<Engine>, Clip) {
    let dir = tmp(tag);
    let path = dir.join("tones.wav");
    write_tones(&path, 440.0, 1.0, 880.0, 2.0);
    let e = Engine::new(dry_project(), Arc::new(NoPlugins));
    let (_, clips, _) = e.import_audio(&[path], Some((0, 0.0))).unwrap();
    let clip = e.project().clips.into_iter().find(|c| c.id == clips[0]).unwrap();
    (e, clip)
}

fn left(x: &[f32]) -> Vec<f32> {
    x.chunks(2).map(|f| f[0]).collect()
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// Frequency from upward zero crossings of `x[a..b]`.
fn freq(x: &[f32], a: usize, b: usize) -> f64 {
    let mut cross = vec![];
    for i in a.max(1)..b {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            cross.push((i - 1) as f64 + (-x[i - 1] / (x[i] - x[i - 1])) as f64);
        }
    }
    assert!(cross.len() > 4, "no tone in {a}..{b}");
    (cross.len() - 1) as f64 / ((cross[cross.len() - 1] - cross[0]) / SR as f64)
}

fn sec(t: f64) -> usize {
    (t * SR as f64) as usize
}

fn put(e: &Engine, c: Clip) -> Result<u64, EngineError> {
    e.apply(&[Op::PutClips { clips: vec![c] }], false, None)
}

fn marker(at: f64, to: f64) -> WarpPoint {
    WarpPoint { at, to }
}

/// An exported `.wav` is int16; keep the analysis tone loud enough for it.
#[test]
fn a_marker_retimes_the_material_around_it() {
    let (e, clip) = engine_with_clip("retime");
    // the tone change at 1.0 s plays at 1.4 s instead: the 440 half stretches to cover
    // 0..1.4 s, the 880 half squeezes into 1.4..2 s, and the clip stays 2 s long
    let c = Clip { warp: vec![marker(1.0, 1.4)], ..clip.clone() };
    put(&e, c.clone()).unwrap();
    let out = left(&e.render(0.0, 8.0, 0.0, SR).unwrap()); // 8 beats = 4 s
    let f = |a: f64, b: f64| freq(&out, sec(a), sec(b));
    assert!((f(0.2, 1.2) - 440.0).abs() < 5.0, "the 440 half before the marker: {}", f(0.2, 1.2));
    assert!((f(1.5, 1.9) - 880.0).abs() < 9.0, "the 880 half after it: {}", f(1.5, 1.9));
    // the boundary moved: 440 until ~1.35, 880 from ~1.45 (it was at 1.0)
    assert!((f(1.15, 1.33) - 440.0).abs() < 6.0, "still 440 at 1.15..1.33: {}", f(1.15, 1.33));
    assert!((f(1.47, 1.62) - 880.0).abs() < 12.0, "already 880 at 1.47..1.62: {}", f(1.47, 1.62));
    assert!(rms(&out[sec(2.05)..sec(2.9)]) < 1e-3, "the clip is 2 s still");
    // and the map round-trips through the model
    assert_eq!(c.warped_to(1.0, 2.0), 1.4);
    assert!((c.warped_from(1.4, 2.0) - 1.0).abs() < 1e-9);
    assert!((c.warped_to(0.0, 2.0) - 0.0).abs() < 1e-9);
    assert!((c.warped_to(2.0, 2.0) - 2.0).abs() < 1e-9, "the ends stay put");
}

#[test]
fn markerless_and_empty_maps_map_at_the_baseline() {
    let clip = Clip {
        id: 1,
        track: 0,
        start: 0.0,
        len: 4.0,
        offset: 0.0,
        kind: ClipKind::Audio,
        source: 1,
        muted: false,
        gain: 0.0,
        fade_in: 0.0,
        fade_out: 0.0,
        pan: 0.0,
        norm: false,
        rev: false,
        tune: None,
        stretch: 2.0,
        resample: false,
        stretch_mode: Default::default(),
        stretch_amount: wave_engine::model::STRETCH_AMOUNT,
        pitch: 0.0,
        insert: None,
        root: CLIP_ROOT,
        follow_tempo: false,
        warp: vec![],
        polarity: false,
        swap_stereo: false,
        group: None,
    };
    assert!((clip.warped_to(1.5, 4.0) - 3.0).abs() < 1e-12, "baseline: s·stretch");
    assert!((clip.warped_from(3.0, 4.0) - 1.5).abs() < 1e-12);
    assert!(!clip.warp_active());
    assert!(clip.needs_stretch(), "stretch ≠ 1 renders (the plain path)");
    let plain = Clip { stretch: 1.0, ..clip.clone() };
    assert!(!plain.needs_stretch(), "a markerless clip at plain speed needs no render");
}

#[test]
fn putting_markers_is_checked() {
    let (e, clip) = engine_with_clip("checked");
    // unsorted input is stored sorted
    put(&e, Clip { warp: vec![marker(1.5, 1.6), marker(0.5, 0.5)], ..clip.clone() }).unwrap();
    let got = e.project().clips.into_iter().find(|c| c.id == clip.id).unwrap();
    let ats: Vec<f64> = got.warp.iter().map(|w| w.at).collect();
    assert_eq!(ats, vec![0.5, 1.5], "sorted by `at`");

    let pat = Clip { id: 78_001, kind: ClipKind::Pat, source: 1, warp: vec![marker(1.0, 1.0)], ..clip.clone() };
    assert!(put(&e, pat).is_err(), "only audio clips carry markers");
    let rs = Clip { resample: true, warp: vec![marker(1.0, 1.0)], ..clip.clone() };
    assert!(put(&e, rs).is_err(), "resampling maps linearly, markers cannot apply");
    let past = Clip { warp: vec![marker(2.5, 2.5)], ..clip.clone() };
    assert!(put(&e, past).is_err(), "past the source's 2 s");
    let steep = Clip { warp: vec![marker(0.1, 1.0)], ..clip.clone() };
    assert!(put(&e, steep).is_err(), "the head would stretch by 10");
    let tail = Clip { warp: vec![marker(1.9, 0.2)], ..clip.clone() };
    assert!(put(&e, tail).is_err(), "the tail would stretch by 18");
    let close = Clip { warp: vec![marker(1.0, 1.0), marker(1.002, 1.002)], ..clip.clone() };
    assert!(put(&e, close).is_err(), "two markers 2 ms apart");
    assert!(put(&e, Clip { warp: vec![marker(f64::NAN, 1.0)], ..clip.clone() }).is_err());
    assert!(put(&e, Clip { warp: vec![marker(-0.5, 1.0)], ..clip.clone() }).is_err());
    // a rejected op leaves the project unchanged
    assert_eq!(e.project().clips.iter().find(|c| c.id == clip.id).unwrap().warp.len(), 2);
}

#[test]
fn a_1025_marker_map_is_refused() {
    let dir = tmp("count");
    let path = dir.join("long.wav");
    write_tones(&path, 220.0, 5.0, 330.0, 10.0);
    let e = Engine::new(dry_project(), Arc::new(NoPlugins));
    let (_, clips, _) = e.import_audio(&[path], Some((0, 0.0))).unwrap();
    let clip = e.project().clips.into_iter().find(|c| c.id == clips[0]).unwrap();
    let many: Vec<WarpPoint> = (0..1025).map(|i| marker(0.05 + i as f64 * 0.0097, 0.05 + i as f64 * 0.0097)).collect();
    assert!(put(&e, Clip { warp: many, ..clip }).is_err(), "too many warp markers");
}

#[test]
fn editing_a_marker_re_renders_but_the_tempo_does_not() {
    let (e, clip) = engine_with_clip("recache");
    put(&e, Clip { warp: vec![marker(1.0, 1.3)], ..clip.clone() }).unwrap();
    let t = std::time::Instant::now();
    while e.state().stretching.contains(&clip.id) {
        assert!(t.elapsed().as_secs() < 20, "the warp never finished");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(e.state().stretch_errors.is_empty());
    // a tempo change re-uses the same render (the map is in seconds, not beats)
    e.apply(&[Op::SetBpm { bpm: 90.0 }], false, None).unwrap();
    assert!(!e.state().stretching.contains(&clip.id), "no re-render after a tempo change");
    // moving the marker re-renders (a short file may finish before we look, so wait and
    // then prove the new map by ear: the tone boundary moves from 1.3 s to 1.6 s)
    put(&e, Clip { warp: vec![marker(1.0, 1.6)], ..clip.clone() }).unwrap();
    let t = std::time::Instant::now();
    while e.state().stretching.contains(&clip.id) {
        assert!(t.elapsed().as_secs() < 20, "the warp never finished");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let out = left(&e.render(0.0, 8.0, 0.0, SR).unwrap());
    let f = |a: f64, b: f64| freq(&out, sec(a), sec(b));
    assert!((f(1.3, 1.5) - 440.0).abs() < 6.0, "still 440 at 1.3..1.5: {}", f(1.3, 1.5));
    assert!((f(1.65, 1.8) - 880.0).abs() < 12.0, "already 880 at 1.65..1.8: {}", f(1.65, 1.8));
}

#[test]
fn undo_restores_the_markerless_clip() {
    let (e, clip) = engine_with_clip("undo");
    put(&e, Clip { warp: vec![marker(1.0, 1.4)], ..clip.clone() }).unwrap();
    e.undo();
    let got = e.project().clips.into_iter().find(|c| c.id == clip.id).unwrap();
    assert_eq!(got, clip, "markers gone, everything else identical");
}

#[test]
fn markers_are_saved_and_a_file_without_them_loads() {
    let (e, clip) = engine_with_clip("serde");
    let plain = serde_json::to_value(&clip).unwrap();
    assert!(plain.get("warp").is_none(), "markerless clips are written as before");
    let back: Clip = serde_json::from_value(plain).unwrap();
    assert!(back.warp.is_empty());

    let c = Clip { warp: vec![marker(0.5, 0.75), marker(1.5, 1.25)], ..clip.clone() };
    put(&e, c.clone()).unwrap();
    let json = serde_json::to_value(e.project()).unwrap();
    // the file carries the current format (the warp fields came with version 6; a later
    // addition moves the number, not what this test is about)
    assert_eq!(json["version"], PROJECT_VERSION);
    let saved = json["clips"].as_array().unwrap().iter().find(|c| c["id"] == clip.id).unwrap();
    let warp = saved["warp"].as_array().unwrap();
    assert_eq!(warp.len(), 2);
    assert_eq!((&warp[0]["at"], &warp[0]["to"]), (&serde_json::json!(0.5), &serde_json::json!(0.75)));
    let path = tmp("serde").join("p.wave");
    e.save(&path).unwrap();
    let f = Engine::new(Project::empty(), Arc::new(NoPlugins));
    f.open(&path).unwrap();
    let got = f.project().clips.into_iter().find(|x| x.id == c.id).unwrap();
    assert_eq!(got.warp, vec![marker(0.5, 0.75), marker(1.5, 1.25)]);
    assert_eq!(got.warped_to(1.5, 2.0), 1.25);
}

#[test]
fn the_map_takes_the_stretch_into_account() {
    // with a ×2 stretch the baseline end anchor is the source doubled
    let clip = Clip {
        id: 1,
        track: 0,
        start: 0.0,
        len: 8.0,
        offset: 0.0,
        kind: ClipKind::Audio,
        source: 1,
        muted: false,
        gain: 0.0,
        fade_in: 0.0,
        fade_out: 0.0,
        pan: 0.0,
        norm: false,
        rev: false,
        tune: None,
        stretch: 2.0,
        resample: false,
        stretch_mode: Default::default(),
        stretch_amount: wave_engine::model::STRETCH_AMOUNT,
        pitch: 0.0,
        insert: None,
        root: CLIP_ROOT,
        follow_tempo: false,
        warp: vec![marker(1.0, 3.0)],
        polarity: false,
        swap_stereo: false,
        group: None,
    };
    assert!(clip.warp_active());
    assert!(clip.needs_stretch());
    let anchors = clip.warp_anchors(96000, SR); // 2 s of source at 48 kHz
    let want = [(0.0, 0.0), (48000.0, 144000.0), (96000.0, 192000.0)];
    for ((a, b), (c, d)) in anchors.iter().zip(want) {
        assert!((a - c).abs() < 1e-9 && (b - d).abs() < 1e-9);
    }
    assert_eq!(anchors.len(), 3);
    // past the marker the map walks toward the doubled end
    assert!((clip.warped_to(2.0, 2.0) - 4.0).abs() < 1e-9);
    assert!((clip.warped_to(1.5, 2.0) - 3.5).abs() < 1e-9);
}

#[test]
fn trimming_a_warped_clip_is_refused() {
    let (e, clip) = engine_with_clip("trimwarp");
    put(&e, Clip { warp: vec![marker(1.0, 1.4)], ..clip.clone() }).unwrap();
    let err = e.trim_clip(clip.id).unwrap_err().to_string();
    assert!(err.contains("warp markers"), "the refusal names the markers: {err}");
    // the control: without markers the trim works
    put(&e, clip.clone()).unwrap();
    let _ = e.trim_clip(clip.id).unwrap();
}

#[test]
fn relinking_a_shorter_file_clamps_the_maps() {
    let long = tmp("relink-long").join("long.wav");
    write_tones(&long, 440.0, 3.0, 880.0, 6.0);
    let short = tmp("relink-short").join("short.wav");
    write_tones(&short, 440.0, 1.0, 880.0, 2.0);
    let e = Engine::new(dry_project(), Arc::new(NoPlugins));
    let (_, clips, _) = e.import_audio(&[long], Some((0, 0.0))).unwrap();
    let clip = e.project().clips.into_iter().find(|c| c.id == clips[0]).unwrap();
    put(&e, Clip { warp: vec![marker(0.5, 0.75), marker(5.5, 5.75)], ..clip.clone() }).unwrap();
    e.relink_sources(&[wave_engine::Relink { source_id: clip.source, path: short.display().to_string() }]).unwrap();
    let got = e.project().clips.into_iter().find(|c| c.id == clip.id).unwrap();
    assert_eq!(got.warp, vec![marker(0.5, 0.75)], "the marker past the new 2 s end is gone, the rest stays");
}

#[test]
fn a_crafted_file_s_map_is_normalized_on_open() {
    // a hand-edited file skips the op path's validation: the load path brings the map to
    // what that path would accept instead of refusing the file (or crash-tuning later)
    let (e, clip) = engine_with_clip("craft");
    let mut p = e.project();
    let c = p.clips.iter_mut().find(|c| c.id == clip.id).unwrap();
    // unsorted, one past the source's 2 s, one 1 ms from another, one non-finite
    c.warp = vec![marker(5.0, 5.0), marker(1.0, 1.2), marker(1.002, 1.1), marker(0.5, 0.6), marker(1.0, f64::NAN)];
    let dir = tmp("craft");
    let path = dir.join("crafted.wave");
    e.save(&path).unwrap();
    // hand-edit the file the way an attacker would: the op path never sees it
    let mut doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let clip_json = doc["project"]["clips"].as_array_mut().unwrap().iter_mut().find(|c| c["id"] == clip.id).unwrap();
    clip_json["warp"] = serde_json::json!([
        {"at": 5.0, "to": 5.0},
        {"at": 1.0, "to": 1.2},
        {"at": 1.002, "to": 1.1},
        {"at": 0.5, "to": 0.6},
        {"at": -1.0, "to": 0.5}
    ]);
    std::fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    let f = Engine::new(Project::empty(), Arc::new(NoPlugins));
    f.open(&path).unwrap();
    let got = f.project().clips.into_iter().find(|c| c.id == clip.id).unwrap();
    let ats: Vec<f64> = got.warp.iter().map(|w| w.at).collect();
    assert_eq!(ats, vec![0.5, 1.0], "sorted, the past-the-end and the too-close and the NaN gone");
    for pair in got.warp.windows(2) {
        assert!(pair[1].at - pair[0].at >= 0.005, "spacing holds");
        let slope = (pair[1].to - pair[0].to) / (pair[1].at - pair[0].at);
        assert!((0.25..=4.0).contains(&slope), "segment slope {slope} in range");
    }
}

#[test]
fn a_bpm_change_carries_the_warp_map_with_the_stretch() {
    // follow-tempo clips re-stretch on a BPM change: the markers' destinations must ride
    // the same factor, or a segment can tip below the minimum and the render fails
    let (e, clip) = engine_with_clip("bpmwarp");
    let mut c = clip.clone();
    c.follow_tempo = true;
    c.warp = vec![marker(1.0, 1.5)];
    put(&e, c.clone()).unwrap();
    e.apply(&[Op::SetBpm { bpm: 150.0 }], false, None).unwrap();
    let got = e.project().clips.into_iter().find(|x| x.id == clip.id).unwrap();
    // stretch went 1 → 0.8, so the destination went 1.5 → 1.2 and every slope holds
    assert!((got.stretch - 0.8).abs() < 1e-9);
    assert!((got.warp[0].to - 1.2).abs() < 1e-9, "the pin scaled with the stretch");
    for pair in got.warp.windows(2) {
        let slope = (pair[1].to - pair[0].to) / (pair[1].at - pair[0].at);
        assert!((0.25..=4.0).contains(&slope), "segment slope {slope} in range");
    }
    let head = got.warp[0].to / got.warp[0].at;
    assert!((0.25..=4.0).contains(&head), "head slope {head} in range");
    let tail = (2.0 * got.stretch - got.warp[0].to) / (2.0 - got.warp[0].at);
    assert!((0.25..=4.0).contains(&tail), "tail slope {tail} in range");
    // and the render succeeds where the unscaled map used to fail
    let out = left(&e.render(0.0, 16.0, 0.0, SR).unwrap());
    assert!(out.iter().all(|v| v.is_finite()));
}

#[test]
fn a_bpm_change_that_would_push_a_warp_segment_out_of_range_is_refused() {
    // a head segment at 0.3 is in range; a BPM change ×1.25 scales it by 0.8 to 0.24,
    // below the minimum, though the baseline stretch (0.8) is fine
    let (e, clip) = engine_with_clip("bpmwarp-out");
    let c = Clip { follow_tempo: true, warp: vec![marker(1.0, 0.3)], ..clip.clone() };
    put(&e, c.clone()).unwrap();
    let bpm = e.project().bpm;
    let err = e.apply(&[Op::SetBpm { bpm: bpm * 1.25 }], false, None).unwrap_err().to_string();
    assert!(err.contains("warp segment"), "the refusal names the warp segment: {err}");
    let got = e.project();
    assert_eq!(got.bpm, bpm, "nothing changed");
    let kept = got.clips.into_iter().find(|x| x.id == clip.id).unwrap();
    assert_eq!(kept.warp, c.warp);
    assert_eq!(kept.stretch, c.stretch);
    // a change the map can hold still goes through
    e.apply(&[Op::SetBpm { bpm: bpm * 0.8 }], false, None).unwrap();
}

#[test]
fn an_export_refuses_a_clip_whose_warp_render_failed() {
    // the control, on its own engine: the bounce succeeds while the render is healthy
    let (healthy, hclip) = engine_with_clip("failwarp-ok");
    put(&healthy, Clip { warp: vec![marker(1.0, 1.4)], ..hclip.clone() }).unwrap();
    let _ = healthy.render(0.0, 8.0, 0.0, SR).unwrap();
    // a background render failure poisons the cache (what a real failure leaves behind):
    // on a fresh engine the bounce refuses instead of writing unwarped audio
    let (e, clip) = engine_with_clip("failwarp");
    put(&e, Clip { warp: vec![marker(1.0, 1.4)], ..clip.clone() }).unwrap();
    e.debug_fail_warp_render(clip.id);
    let err = e.render(0.0, 8.0, 0.0, SR).unwrap_err().to_string();
    assert!(err.contains("warp markers"), "the refusal names the markers: {err}");
}

#[test]
fn a_sliced_warped_clip_analyzes_its_true_source_range() {
    // the review's numbers: a 4 s source, marker (2 → 3), the right piece of a slice at
    // 3 s of playback plays source seconds 2..4 — not the linear 3..4
    let c = Clip {
        id: 1,
        track: 0,
        start: 6.0, // beats: the right piece starts at beat 6 (3 s of playback)
        len: 2.0,
        offset: 6.0,
        kind: ClipKind::Audio,
        source: 1,
        muted: false,
        gain: 0.0,
        fade_in: 0.0,
        fade_out: 0.0,
        pan: 0.0,
        norm: false,
        rev: false,
        tune: None,
        stretch: 1.0,
        resample: false,
        stretch_mode: Default::default(),
        stretch_amount: wave_engine::model::STRETCH_AMOUNT,
        follow_tempo: false,
        pitch: 0.0,
        insert: None,
        root: CLIP_ROOT,
        warp: vec![marker(2.0, 3.0)],
        polarity: false,
        swap_stereo: false,
        group: None,
    };
    let (a, b) = c.warped_source_span(120.0, 4.0);
    assert!((a - 2.0).abs() < 1e-9, "region starts where the pin plays: {a}");
    assert!((b - 4.0).abs() < 1e-9, "region ends at the source end: {b}");
    // and the markerless control stays the linear baseline
    let plain = Clip { warp: vec![], polarity: false, swap_stereo: false, ..c };
    assert_eq!(plain.warped_source_span(120.0, 4.0), plain.source_span(120.0));
}

/// Plays `secs` of the live engine through `rt` (left channel).
fn play_live(rt: &mut Rt, secs: f64) -> Vec<f32> {
    const B: usize = 256;
    let (mut l, mut r) = (vec![0f32; B], vec![0f32; B]);
    let mut out = vec![];
    for _ in 0..(secs * SR as f64) as usize / B {
        rt.process(&mut l, &mut r, None);
        out.extend_from_slice(&l);
    }
    out
}

fn wait_rendered(e: &Engine, id: u64) {
    let t = std::time::Instant::now();
    while e.state().stretching.contains(&id) {
        assert!(t.elapsed().as_secs() < 60, "the render never finished");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Moving a marker of a stretched clip while it plays: until the new render is ready the clip
/// keeps playing the last render (at its pitch), never the resampled stand-in (a fifth lower
/// here), and the new render takes over through a crossfade, without a jump in the waveform.
#[test]
fn a_moved_marker_keeps_the_last_render_playing_until_the_new_one_crossfades_in() {
    let dir = tmp("keep-last");
    let path = dir.join("long.wav");
    // a long file, so the re-render takes a while: 440 Hz throughout
    write_tones(&path, 440.0, 30.0, 440.0, 30.0);
    let e = Engine::new(dry_project(), Arc::new(NoPlugins));
    let (_, clips, _) = e.import_audio(&[path], Some((0, 0.0))).unwrap();
    let clip = e.project().clips.into_iter().find(|c| c.id == clips[0]).unwrap();
    // 1.5× slower with the pitch kept: the stand-in would play 440 / 1.5 ≈ 293 Hz
    let len = clip.len * 1.5;
    let stretched = Clip { stretch: 1.5, len, warp: vec![marker(10.0, 15.0)], ..clip.clone() };
    put(&e, stretched.clone()).unwrap();
    let mut rt = e.create_rt(SR as f32, 256);
    wait_rendered(&e, clip.id);
    e.play(0.0);
    let warm = play_live(&mut rt, 0.5);
    assert!((freq(&warm, sec(0.1), warm.len()) - 440.0).abs() < 6.0, "the render plays at its pitch");
    // move the marker: a new render starts, the old one keeps playing meanwhile
    put(&e, Clip { warp: vec![marker(10.0, 16.0)], ..stretched }).unwrap();
    assert!(e.state().stretching.contains(&clip.id), "the new render is on its way");
    let mut out = vec![];
    let t = std::time::Instant::now();
    let mut saw_swap = false;
    while t.elapsed().as_secs() < 60 {
        let busy = e.state().stretching.contains(&clip.id);
        out.extend(play_live(&mut rt, 0.1));
        // about twice real time: the song (45 s) outlasts the render
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(out.len() < sec(40.0), "the render took longer than the clip");
        if !busy {
            // a little more after the new render landed: the swap's crossfade plays
            out.extend(play_live(&mut rt, 0.3));
            saw_swap = true;
            break;
        }
    }
    assert!(saw_swap, "the new render never landed");
    // 100 ms windows: every one at 440, none at the stand-in's 293
    for w in (0..out.len().saturating_sub(sec(0.1))).step_by(sec(0.1)) {
        let f = freq(&out, w, w + sec(0.1));
        assert!((f - 440.0).abs() < 8.0, "at {:.2} s the clip played {f:.0} Hz", w as f64 / SR as f64);
    }
    // the largest step between samples stays a sine's (0.5 · 2π · 440 / 48000 ≈ 0.029)
    let jump = out.windows(2).map(|p| (p[1] - p[0]).abs()).fold(0f32, f32::max);
    assert!(jump < 0.06, "the swap jumped by {jump}");
    let _ = std::fs::remove_dir_all(dir);
}
