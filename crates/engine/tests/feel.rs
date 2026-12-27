//! The groove pool and non-destructive quantize (`docs/stinstudio/specs/groove.md` and
//! "Non-destructive quantize" in `midi-effects-and-audio-workflow.md`): where notes play, that
//! what is written never changes, and grooves taken from audio and patterns.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use wave_engine::feel::{self, Feel, Groove, GrooveBase, GroovePoint, GrooveUse, Placed, Placer, Quantize};
use wave_engine::ops::apply_all;
use wave_engine::*;

const SR: u32 = 48_000;
/// Frames of a 16th at 120 BPM.
const STEP: f64 = 6000.0;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("stin-feel-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A mono-in-both-channels file with a 4 ms 3 kHz click at each (second, level).
fn clicks(path: &Path, secs: f64, at: &[(f64, f32)]) {
    let mut x = vec![0f32; (secs * f64::from(SR)) as usize * 2];
    for &(t, level) in at {
        let from = (t * f64::from(SR)).round() as usize;
        for i in 0..192 {
            let v = level * (1.0 - i as f32 / 192.0) * (std::f32::consts::TAU * 3000.0 * i as f32 / SR as f32).cos();
            if let Some(f) = x.get_mut((from + i) * 2..(from + i) * 2 + 2) {
                f.fill(v);
            }
        }
    }
    wave_engine::sources::write_wav(path, &x, SR).unwrap();
}

fn point(shift: f32, vel: f32) -> GroovePoint {
    GroovePoint { shift, vel }
}

fn groove(id: Id, points: Vec<GroovePoint>) -> Groove {
    Groove { id, name: format!("G{id}"), base: GrooveBase::Sixteenth, points }
}

fn use_of(groove: Id) -> GrooveUse {
    GrooveUse { groove, timing: 1.0, velocity: 0.0, random: 0.0 }
}

fn q(grid: f32, amount: f32) -> Quantize {
    Quantize { grid, amount, ends: false }
}

fn clip(id: Id, kind: &str, source: Id, len: f64) -> Clip {
    serde_json::from_value(serde_json::json!({
        "id": id, "track": 0, "start": 0.0, "len": len, "offset": 0.0, "kind": kind, "ref": source, "muted": false, "gain": 0.0
    }))
    .unwrap()
}

const PAT: Id = 90_001;
const CLIP: Id = 90_002;

/// 120 BPM, one sampler channel playing a click, one pattern of `steps` (trigger notes) in a clip
/// at beat 0. Returns the engine and the channel.
fn hats(name: &str, steps: &[f32], bars: f64) -> (Arc<Engine>, Id) {
    let mut p = Project::empty();
    p.bpm = 120.0;
    p.inserts[0].fx.clear();
    let e = Engine::new(p, Arc::new(NoPlugins));
    let wav = dir(name).join("click.wav");
    clicks(&wav, 0.05, &[(0.0, 0.8)]);
    let (srcs, ..) = e.import_audio(&[wav], None).unwrap();
    let ch = e.project().alloc_id();
    let src = ChannelSrc::Sample { source: srcs[0], sampler: SamplerState::default(), slices: vec![], chop: None };
    let len = bars * 4.0;
    let pattern: Pattern = serde_json::from_value(serde_json::json!({
        "id": PAT, "name": "Hats", "color": "#4f8ef7", "len": len, "minLen": len, "notes": []
    }))
    .unwrap();
    // a note past the end would make the pattern a bar longer than its clip
    let note = |s: f32| Note { len: (len as f32 * 4.0 - s).min(1.0), ..Note::trigger(ch, s, None) };
    let pattern = Pattern { notes: steps.iter().map(|&s| note(s)).collect(), ..pattern };
    e.apply(
        &[
            Op::PutChannel { channel: Channel::new(ch, "Hat", "#4f8ef7", src), index: None },
            Op::PutPattern { pattern },
            Op::PutClips { clips: vec![clip(CLIP, "pat", PAT, len)] },
        ],
        false,
        None,
    )
    .unwrap();
    (e, ch)
}

fn pattern(e: &Engine) -> Pattern {
    e.project().patterns.into_iter().find(|p| p.id == PAT).unwrap()
}

fn set_feel(e: &Engine, feel: Feel) {
    e.apply(&[Op::PutPattern { pattern: Pattern { feel, ..pattern(e) } }], false, None).unwrap();
}

fn render(e: &Engine, beats: f64) -> Vec<f32> {
    e.render(0.0, beats, 0.0, SR).unwrap()
}

/// The frames where a click starts: the first audible frame after 30 ms of near silence.
fn onsets(stereo: &[f32]) -> Vec<usize> {
    let mut out = vec![];
    let mut quiet = usize::MAX;
    for (i, f) in stereo.as_chunks::<2>().0.iter().enumerate() {
        if f[0].abs() > 1e-4 {
            if quiet > SR as usize * 3 / 100 {
                out.push(i);
            }
            quiet = 0;
        } else {
            quiet = quiet.saturating_add(1);
        }
    }
    out
}

fn at_frames(got: &[usize], want: &[f64]) {
    assert_eq!(got.len(), want.len(), "{got:?} against {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!((*g as f64 - w).abs() <= 2.0, "a click at frame {g}, expected {w}");
    }
}

/// The starter song with one note in its (empty) first pattern.
fn with_a_note() -> Project {
    let mut p = Project::routed();
    let ch = p.channels[0].id;
    p.patterns[0].notes = vec![Note::new(ch, 0.0, 1.0, Some(60))];
    p
}

fn sixteen() -> Vec<f32> {
    (0..16).map(|s| s as f32).collect()
}

#[test]
fn a_groove_moves_notes_by_the_formula_and_the_render_agrees() {
    let (e, ch) = hats("golden", &sixteen(), 1.0);
    let points = vec![point(0.0, 1.0), point(0.25, 0.5), point(-0.125, 1.0), point(0.5, 0.5)];
    e.apply(&[Op::PutGroove { groove: groove(500, points.clone()) }, Op::SetGrooveAmount { amount: 0.5 }], false, None).unwrap();
    set_feel(&e, Feel { groove: Some(GrooveUse { timing: 0.5, velocity: 1.0, ..use_of(500) }), ..Feel::default() });
    let p = e.project();
    let pt = pattern(&e);
    let placer = Placer::new(&p, &pt);
    let mut want = vec![];
    for s in 0..16 {
        let x = points[s % 4];
        let to = placer.place(ch, 60, 0.0, Placed { step: s as f64, len: 1.0, vel: 0.8 });
        let step = s as f64 + f64::from(x.shift) * 0.5 * 0.5;
        assert!((to.step - step).abs() < 1e-9 && to.len == 1.0, "step {s}: {to:?}");
        assert!((to.vel - 0.8 * (1.0 + (x.vel - 1.0) * 0.5)).abs() < 1e-6, "step {s}: {to:?}");
        want.push(step * STEP);
    }
    // between two grid steps the timing is interpolated
    let mid = placer.place(ch, 60, 0.0, Placed { step: 0.5, len: 1.0, vel: 1.0 });
    assert!((mid.step - (0.5 + 0.125 * 0.25)).abs() < 1e-9, "{mid:?}");
    at_frames(&onsets(&render(&e, 4.0)), &want);
    // live playback puts them on the same frames whatever the block size
    for block in [64usize, 997] {
        let mut rt = e.create_rt(SR as f32, block);
        e.play(0.0);
        let mut out = vec![];
        let (mut l, mut r) = (vec![0f32; block], vec![0f32; block]);
        while out.len() < 2 * 90_000 {
            rt.process(&mut l, &mut r, None);
            out.extend(l.iter().zip(&r).flat_map(|(a, b)| [*a, *b]));
        }
        let got = onsets(&out);
        let first = got[0] as f64 - want[0];
        let want: Vec<f64> = want.iter().map(|w| w + first).filter(|w| *w < 89_000.0).collect();
        at_frames(&got[..want.len()], &want);
        let _ = e.stop();
    }
}

#[test]
fn a_feel_never_touches_the_written_notes_and_undoes_in_one_step() {
    let (e, ch) = hats("written", &[0.1, 1.0, 2.2, 3.0], 1.0);
    let (notes, plain) = (pattern(&e).notes, render(&e, 4.0));
    e.apply(&[Op::PutGroove { groove: groove(500, vec![point(0.0, 1.2), point(0.3, 0.8)]) }], false, None).unwrap();
    assert_eq!(render(&e, 4.0), plain, "a groove nothing uses changes nothing");
    let feel = Feel { groove: Some(GrooveUse { velocity: 0.5, random: 0.2, ..use_of(500) }), quantize: [(ch, q(1.0, 0.7))].into() };
    set_feel(&e, feel.clone());
    assert_eq!(pattern(&e).notes, notes);
    let felt = render(&e, 4.0);
    assert_ne!(felt, plain);
    assert_eq!(render(&e, 4.0), felt, "the random timing is seeded");
    // save, open
    let path = dir("written").join("song.stinstudio");
    e.save(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"stinFeel\"") && text.contains("\"grooves\""));
    let other = Engine::new(Project::empty(), Arc::new(NoPlugins));
    other.open(&path).unwrap();
    assert_eq!(other.project().patterns, e.project().patterns);
    assert_eq!(other.project().stin.grooves, e.project().stin.grooves);
    // undo brings the previous feel back, in one step
    set_feel(&e, Feel::default());
    assert_eq!(render(&e, 4.0), plain, "without its feel the pattern plays as it always did");
    assert!(e.undo());
    assert_eq!(pattern(&e).feel, feel);
    // removing the groove takes it off its patterns and leaves their quantize
    e.apply(&[Op::RemoveGroove { id: 500 }], false, None).unwrap();
    assert_eq!(pattern(&e).feel, Feel { groove: None, quantize: feel.quantize.clone() });
    assert!(e.undo());
    assert_eq!(pattern(&e).feel, feel);
}

#[test]
fn nothing_is_written_for_a_song_without_feel() {
    let (e, _) = hats("absent", &[0.0], 1.0);
    let v = serde_json::to_value(e.project()).unwrap();
    assert!(v["patterns"].as_array().unwrap().iter().all(|p| p.get("stinFeel").is_none()));
    assert!(v["stin"].get("grooves").is_none() && v["stin"].get("grooveAmount").is_none());
}

#[test]
fn quantize_plays_what_the_old_quantize_wrote() {
    let off = [0.2f32, 1.1, 2.4, 4.6, 7.3, 9.9];
    let (feel_e, ch) = hats("quantize", &off, 1.0);
    let written = render(&feel_e, 4.0);
    set_feel(&feel_e, Feel { groove: None, quantize: [(ch, q(1.0, 1.0))].into() });
    assert_eq!(pattern(&feel_e).notes.iter().map(|n| n.step).collect::<Vec<_>>(), off);
    let (hard, _) = hats("quantize-hard", &off.map(f32::round), 1.0);
    assert_eq!(render(&feel_e, 4.0), render(&hard, 4.0));
    // half way, and off again
    set_feel(&feel_e, Feel { groove: None, quantize: [(ch, q(1.0, 0.5))].into() });
    at_frames(&onsets(&render(&feel_e, 4.0)), &off.map(|s| f64::from(s + (s.round() - s) * 0.5) * STEP));
    set_feel(&feel_e, Feel::default());
    assert_eq!(render(&feel_e, 4.0), written);
}

#[test]
fn quantize_keeps_lengths_unless_it_moves_ends_too() {
    let p = Project::routed();
    let ch = p.channels[0].id;
    let mut pt = p.patterns[0].clone();
    pt.feel.quantize.insert(ch, q(4.0, 1.0));
    let n = Placed { step: 3.5, len: 3.75, vel: 1.0 };
    assert_eq!(Placer::new(&p, &pt).place(ch, 60, 0.0, n), Placed { step: 4.0, ..n });
    pt.feel.quantize.insert(ch, Quantize { ends: true, ..q(4.0, 1.0) });
    assert_eq!(Placer::new(&p, &pt).place(ch, 60, 0.0, n), Placed { step: 4.0, len: 4.0, vel: 1.0 });
    // a note shorter than the grid would vanish: it keeps its length
    let short = Placed { step: 3.5, len: 0.5, vel: 1.0 };
    assert_eq!(Placer::new(&p, &pt).place(ch, 60, 0.0, short).len, 0.5);
    // another channel is not touched
    assert_eq!(Placer::new(&p, &pt).place(ch + 1, 60, 0.0, n), n);
}

#[test]
fn a_note_pushed_to_the_pattern_end_still_plays_in_its_pass() {
    // written just before the bar line and quantized onto it: heard on the line, once
    let (e, ch) = hats("late", &[15.8], 1.0);
    set_feel(&e, Feel { groove: None, quantize: [(ch, q(4.0, 1.0))].into() });
    at_frames(&onsets(&render(&e, 8.0)), &[16.0 * STEP]);
    // triplet grids do not divide into exact numbers: up to rounding on the line is on it
    for grid in [2.0 / 3.0, 4.0 / 3.0, 8.0 / 3.0] {
        set_feel(&e, Feel { groove: None, quantize: [(ch, q(grid, 1.0))].into() });
        at_frames(&onsets(&render(&e, 8.0)), &[16.0 * STEP]);
    }
}

#[test]
fn a_groove_replaces_the_swing() {
    let (e, _) = hats("swing", &sixteen(), 1.0);
    e.apply(&[Op::PutGroove { groove: groove(500, vec![point(0.0, 1.0), point(0.1, 1.0)]) }], false, None).unwrap();
    set_feel(&e, Feel { groove: Some(use_of(500)), ..Feel::default() });
    let grooved = render(&e, 4.0);
    e.apply(&[Op::PutPattern { pattern: Pattern { swing: 0.5, ..pattern(&e) } }], false, None).unwrap();
    assert_eq!(render(&e, 4.0), grooved, "the swing is ignored while a groove is on");
    set_feel(&e, Feel::default());
    assert_ne!(render(&e, 4.0), grooved, "and back without one");
}

#[test]
fn a_groove_never_reorders_the_notes_of_a_channel() {
    let mut p = Project::routed();
    let mut seed = 7u64;
    let mut rnd = || {
        seed = wave_engine::chanfunc::splitmix(seed);
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for round in 0..200 {
        let n = 1 + (rnd() * 63.0) as usize;
        let base = [GrooveBase::Sixteenth, GrooveBase::Eighth, GrooveBase::SixteenthTriplet, GrooveBase::EighthTriplet][round % 4];
        let points = (0..n).map(|_| point((rnd() - 0.5) as f32, 1.0)).collect();
        p.stin.grooves = vec![Groove { base, ..groove(500, points) }];
        let mut pt = p.patterns[0].clone();
        pt.feel.groove = Some(GrooveUse { timing: rnd() as f32, ..use_of(500) });
        let mut steps: Vec<f64> = (0..60).map(|_| rnd() * 64.0).collect();
        steps.sort_by(f64::total_cmp);
        let placer = Placer::new(&p, &pt);
        let played: Vec<f64> = steps.iter().map(|&step| placer.place(1, 60, 0.0, Placed { step, len: 1.0, vel: 1.0 }).step).collect();
        assert!(played.windows(2).all(|w| w[0] <= w[1] + 1e-9), "round {round}");
    }
}

/// Two bars of 16th clicks at 120 BPM, the odd ones 20 ms late and half as loud; `speed` 1.25
/// writes them faster, for a clip stretched back to the song.
fn swung_loop(speed: f64) -> Vec<(f64, f32)> {
    (0..32).map(|s| ((f64::from(s) * 0.125 + if s % 2 == 1 { 0.02 } else { 0.0 }) / speed, if s % 2 == 1 { 0.45 } else { 0.9 })).collect()
}

fn audio_clip(name: &str, speed: f64) -> Arc<Engine> {
    let mut p = Project::empty();
    p.bpm = 120.0;
    let e = Engine::new(p, Arc::new(NoPlugins));
    let wav = dir(name).join("break.wav");
    clicks(&wav, 4.0 / speed, &swung_loop(speed));
    let (srcs, ..) = e.import_audio(&[wav], None).unwrap();
    let mut c = clip(CLIP, "audio", srcs[0], 8.0);
    c.stretch = speed;
    if speed != 1.0 {
        c.warp = vec![WarpPoint { at: 1.6, to: 2.0 }];
    }
    e.apply(&[Op::PutClips { clips: vec![c] }], false, None).unwrap();
    e
}

fn swung(g: &Groove) {
    assert_eq!((g.base, g.points.len()), (GrooveBase::Sixteenth, 16));
    for (i, x) in g.points.iter().enumerate() {
        let want = if i % 2 == 1 { 0.16 } else { 0.0 };
        assert!((x.shift - want).abs() <= 0.01, "step {i}: {x:?}");
    }
    for w in g.points.as_chunks::<2>().0 {
        assert!(w[1].vel < w[0].vel, "{w:?}");
    }
}

#[test]
fn a_groove_is_read_from_a_clips_transients_through_its_stretch() {
    let e = audio_clip("extract", 1.0);
    let g = e.extract_groove(CLIP, GrooveBase::Sixteenth, Some(1), None).unwrap();
    assert_eq!(g.name, "break groove");
    swung(&g);
    assert_eq!(e.extract_groove(CLIP, GrooveBase::Sixteenth, Some(1), None).unwrap(), g, "the same audio gives the same groove");
    // the whole clip when no length is asked for
    assert_eq!(e.extract_groove(CLIP, GrooveBase::Sixteenth, None, None).unwrap().points.len(), 32);
    swung(&audio_clip("extract-stretched", 1.25).extract_groove(CLIP, GrooveBase::Sixteenth, Some(1), None).unwrap());
    assert!(e.extract_groove(4242, GrooveBase::Sixteenth, None, None).unwrap_err().contains("no clip"));
}

#[test]
fn straight_hats_with_the_groove_of_a_loop_play_where_the_loop_does() {
    let g = audio_clip("round-trip", 1.0).extract_groove(CLIP, GrooveBase::Sixteenth, Some(1), None).unwrap();
    let (e, _) = hats("round-trip-hats", &sixteen(), 1.0);
    e.apply(&[Op::PutGroove { groove: Groove { id: 500, ..g } }], false, None).unwrap();
    set_feel(&e, Feel { groove: Some(use_of(500)), ..Feel::default() });
    let got = onsets(&render(&e, 4.0));
    assert_eq!(got.len(), 16);
    for (g, (t, _)) in got.iter().zip(swung_loop(1.0)) {
        assert!((*g as f64 / f64::from(SR) - t).abs() <= 0.001, "a hat at {} s, the loop's hit at {t} s", *g as f64 / f64::from(SR));
    }
}

#[test]
fn a_sparse_clip_and_a_grid_that_does_not_fit_are_refused() {
    let hit = |step| feel::Hit { step, strength: 1.0 };
    let e = feel::extract(&[hit(0.0), hit(4.0), hit(8.0)], GrooveBase::Sixteenth, 1, 16.0, "x").unwrap_err();
    assert!(e.contains("too few hits"), "{e}");
    assert!(feel::extract(&[hit(0.0), hit(4.0), hit(8.0), hit(12.0)], GrooveBase::Sixteenth, 1, 16.0, "x").is_ok());
    // a 7/8 bar is 14 steps: no whole number of 1/8 triplets
    assert!(feel::extract(&[hit(0.0)], GrooveBase::EighthTriplet, 1, 14.0, "x").unwrap_err().contains("whole bars"));
    assert!(feel::extract(&[hit(0.0)], GrooveBase::Sixteenth, 5, 16.0, "x").unwrap_err().contains("64"));
}

#[test]
fn a_groove_is_read_from_a_patterns_notes() {
    let mut p = Project::routed();
    let ch = p.channels[0].id;
    let id = p.patterns[0].id;
    p.patterns[0].name = "Break".into();
    p.patterns[0].notes = (0..16)
        .map(|s| Note { v: if s % 2 == 1 { 0.5 } else { 1.0 }, ..Note::new(ch, s as f32 + if s % 2 == 1 { 0.25 } else { 0.0 }, 1.0, None) })
        .collect();
    let g = feel::from_pattern(&p, id, Some(ch), GrooveBase::Sixteenth, Some(1)).unwrap();
    assert_eq!((g.id, g.name.as_str(), g.points.len()), (0, "Break groove", 16));
    for x in g.points.as_chunks::<2>().0 {
        assert!(x[0].shift == 0.0 && (x[1].shift - 0.25).abs() < 1e-6, "{x:?}");
        assert!((x[0].vel - 4.0 / 3.0).abs() < 1e-5 && (x[1].vel - 2.0 / 3.0).abs() < 1e-5, "{x:?}");
    }
    assert!(feel::from_pattern(&p, id, Some(ch + 999), GrooveBase::Sixteenth, None).unwrap_err().contains("too few hits"));
}

#[test]
fn the_factory_grooves_are_valid_and_named_once() {
    let mut p = Project::routed();
    let mut ids = std::collections::HashSet::new();
    for (i, f) in feel::factory().iter().enumerate() {
        assert!(ids.insert(&f.id), "{}", f.id);
        let g = Groove { id: 700 + i as Id, name: f.name.clone(), base: f.base, points: f.points.clone() };
        apply_all(&mut p, &[Op::PutGroove { groove: g }]).unwrap();
    }
    // MPC 75 % is full swing
    let mpc = feel::factory().iter().find(|f| f.id == "mpc75").unwrap();
    assert_eq!(mpc.points[1].shift, wave_engine::model::swing_offset(1.0, 1.0));
}

#[test]
fn the_ops_refuse_what_cannot_play() {
    let mut p = with_a_note();
    let pt = p.patterns[0].clone();
    let mut refused = |op: Op| assert!(apply_all(&mut p, std::slice::from_ref(&op)).is_err(), "{op:?}");
    refused(Op::PutGroove { groove: groove(1, vec![]) });
    refused(Op::PutGroove { groove: groove(1, vec![point(0.0, 1.0); 65]) });
    refused(Op::PutGroove { groove: groove(1, vec![point(0.6, 1.0)]) });
    refused(Op::PutGroove { groove: groove(1, vec![point(0.0, 2.1)]) });
    refused(Op::PutGroove { groove: Groove { name: "x".repeat(81), ..groove(1, vec![point(0.0, 1.0)]) } });
    refused(Op::RemoveGroove { id: 1 });
    refused(Op::SetGrooveAmount { amount: 1.4 });
    refused(Op::SetGrooveAmount { amount: f32::NAN });
    let mut with = |feel: Feel| refused(Op::PutPattern { pattern: Pattern { feel, ..pt.clone() } });
    with(Feel { groove: Some(use_of(1)), ..Feel::default() });
    with(Feel { groove: None, quantize: [(424_242, q(1.0, 1.0))].into() });
    let ch = pt.notes[0].ch;
    with(Feel { groove: None, quantize: [(ch, q(0.1, 1.0))].into() });
    with(Feel { groove: None, quantize: [(ch, q(1.0, 1.5))].into() });
}

#[test]
fn a_feel_arrives_in_json_ops_and_leaves_with_its_channel() {
    // the channel ids are string keys inside a tagged op, as the UI sends them
    let mut p = with_a_note();
    let ch = p.patterns[0].notes[0].ch;
    let mut pt = serde_json::to_value(&p.patterns[0]).unwrap();
    pt["stinFeel"] = serde_json::json!({ "groove": { "groove": 500 }, "quantize": { ch.to_string(): { "grid": 2.0, "amount": 0.5 } } });
    let ops: Vec<Op> = serde_json::from_value(serde_json::json!([
        { "op": "putGroove", "groove": { "id": 500, "name": "G", "base": "sixteenthTriplet", "points": [{}, { "shift": 0.25 }] } },
        { "op": "putPattern", "pattern": pt },
        { "op": "setGrooveAmount", "amount": 1.25 },
    ]))
    .unwrap();
    apply_all(&mut p, &ops).unwrap();
    assert_eq!(p.patterns[0].feel, Feel { groove: Some(use_of(500)), quantize: [(ch, q(2.0, 0.5))].into() });
    assert_eq!(p.stin.grooves[0].points, vec![point(0.0, 1.0), point(0.25, 1.0)]);
    assert!(p.next_id > 500);
    apply_all(&mut p, &[Op::RemoveChannel { id: ch }]).unwrap();
    assert!(p.patterns[0].feel.quantize.is_empty());
}

#[test]
fn a_hand_edited_file_is_brought_to_what_the_ops_accept() {
    let mut p = Project::routed();
    let ch = p.channels[0].id;
    let second = Pattern { id: p.alloc_id(), ..p.patterns[0].clone() };
    p.patterns.push(second);
    p.stin.groove_amount = 9.0;
    p.stin.grooves = vec![
        groove(500, vec![point(3.0, -1.0); 80]),
        groove(500, vec![point(0.0, 1.0)]),
        groove(501, vec![]),
        groove(800_000, vec![point(0.0, 1.0)]),
    ];
    p.patterns[0].feel = Feel {
        groove: Some(GrooveUse { groove: 500, timing: 4.0, velocity: -9.0, random: f32::NAN }),
        quantize: [(ch, q(0.0, 7.0)), (999_999, q(1.0, 1.0))].into(),
    };
    p.patterns[1].feel.groove = Some(use_of(501));
    p.migrate();
    assert_eq!(p.stin.groove_amount, 1.3);
    assert_eq!(p.stin.grooves, vec![groove(500, vec![point(0.5, 0.0); 64]), groove(800_000, vec![point(0.0, 1.0)])]);
    assert_eq!(
        p.patterns[0].feel,
        Feel { groove: Some(GrooveUse { velocity: -1.0, ..use_of(500) }), quantize: [(ch, q(0.25, 1.0))].into() }
    );
    assert_eq!(p.patterns[1].feel, Feel::default());
    assert!(p.next_id > 800_000);
    let once = p.clone();
    p.migrate();
    assert_eq!(p, once);
}

#[test]
fn the_quantize_verb_sets_the_channels_feel_and_leaves_the_notes() {
    let mut p = Project::routed();
    let (a, b) = (p.channels[0].id, p.channels[1].id);
    let id = p.patterns[0].id;
    p.patterns[0].notes = vec![Note::new(a, 0.3, 1.0, Some(60)), Note::new(b, 1.2, 1.0, Some(61))];
    let notes = p.patterns[0].notes.clone();
    let run = |p: &mut Project, grid: f32, amount: f32, select| {
        let verb = wave_engine::transform::TransformVerb::Quantize { grid, amount, scale_aware: false };
        apply_all(p, &[Op::TransformNotes { pattern: id, verb, seed: None, select }])
    };
    run(&mut p, 2.0, 0.5, Some(wave_engine::ops::TransformSelect::Indices { indices: vec![0] })).unwrap();
    assert_eq!(p.patterns[0].feel.quantize, [(a, q(2.0, 0.5))].into());
    run(&mut p, 1.0, 1.0, None).unwrap();
    assert_eq!(p.patterns[0].feel.quantize, [(a, q(1.0, 1.0)), (b, q(1.0, 1.0))].into());
    run(&mut p, 1.0, 0.0, None).unwrap();
    assert!(p.patterns[0].feel.is_empty());
    assert_eq!(p.patterns[0].notes, notes);
    assert!(run(&mut p, f32::NAN, 1.0, None).is_err());
}
