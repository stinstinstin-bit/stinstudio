//! AI variations: the clip's range is rendered alone (before its insert), and a chosen take
//! replaces that range with a plain audio clip on the same track. No comps are made.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use wave_engine::engine::VariationInput;
use wave_engine::*;

const SR: u32 = 48000;

fn audio_clip(id: Id, source: Id, start: f64, len: f64) -> Clip {
    Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id,
        track: 0,
        start,
        len,
        offset: 0.0,
        kind: ClipKind::Audio,
        source,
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
        root: 60,
        group: None,
    }
}

/// A project with no effects, one 0.4-level source of 8 beats as a clip on track 0 at `start`.
fn project_with_audio(dir: &std::path::Path, start: f64) -> (Arc<Engine>, Clip) {
    let mut p = Project::empty();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    let e = Engine::new(p, Arc::new(NoPlugins));
    e.save(&dir.join("v.synkopa")).unwrap();
    let secs = 8.0 * 60.0 / e.project().bpm;
    let path = dir.join("src.wav");
    wave_engine::sources::write_wav(&path, &vec![0.4; (secs * SR as f64) as usize * 2], SR).unwrap();
    let src = e.import_audio(&[path], None).unwrap().0[0];
    let clip = audio_clip(7000, src, start, 8.0);
    e.apply(&[Op::PutClips { clips: vec![clip.clone()] }], false, None).unwrap();
    (e, clip)
}

fn take(dir: &std::path::Path, input: &VariationInput, level: f32) -> std::path::PathBuf {
    let frames = ((input.mask[1] - input.mask[0]) * SR as f64).round() as usize;
    let path = dir.join(format!("take{level}.wav"));
    wave_engine::sources::write_wav(&path, &vec![level; frames * 2], SR).unwrap();
    path
}

fn at(x: &[f32], beat: f64, bpm: f64) -> f32 {
    x[(beat * 60.0 / bpm * SR as f64) as usize * 2]
}

#[test]
fn replace_cuts_the_clip_and_plays_the_take_in_the_range_in_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let (e, clip) = project_with_audio(dir.path(), 4.0);
    let never = AtomicBool::new(false);
    let input = e.variation_input(clip.id, 6.0, 8.0, None, &never).unwrap();
    // the context holds the clip only, so the original is its level
    let orig = input.original();
    assert!(!orig.is_empty() && orig.iter().all(|v| (v - 0.4).abs() < 1e-3));
    let before = e.project();
    let path = take(dir.path(), &input, 0.1);
    let id = e.replace_with_variation(&input, &path).unwrap();
    let p = e.project();
    assert!(p.comps.is_empty(), "a variation makes no comp");
    let mut on_track: Vec<_> = p.clips.iter().filter(|c| c.track == 0).map(|c| (c.start, c.len, c.kind)).collect();
    on_track.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(on_track, vec![(4.0, 2.0, ClipKind::Audio), (6.0, 2.0, ClipKind::Audio), (8.0, 4.0, ClipKind::Audio)]);
    assert!(p.clips.iter().any(|c| c.id == clip.id && c.start == 4.0), "the part before keeps the id");
    let after = p.clips.iter().find(|c| c.start == 8.0).unwrap();
    assert_eq!(after.offset, 4.0);
    let bpm = p.bpm;
    let r = e.render(0.0, 12.0, 0.0, SR).unwrap();
    assert!((at(&r, 5.0, bpm) - 0.4).abs() < 1e-3);
    assert!((at(&r, 7.0, bpm) - 0.1).abs() < 1e-3);
    assert!((at(&r, 10.0, bpm) - 0.4).abs() < 1e-3);
    assert_eq!(p.clips.iter().find(|c| c.id == id).unwrap().kind, ClipKind::Audio);
    // one undo step brings the whole clip back
    assert!(e.undo());
    assert_eq!(e.project().clips, before.clips);
    // and a replace of a range at the clip's start leaves no part before it
    let input = e.variation_input(clip.id, 4.0, 5.0, None, &never).unwrap();
    e.replace_with_variation(&input, &take(dir.path(), &input, 0.2)).unwrap();
    assert_eq!(e.project().clips.iter().filter(|c| c.track == 0).count(), 2);
}

#[test]
fn the_render_is_taken_before_the_clips_insert_and_the_take_goes_back_into_it() {
    let dir = tempfile::tempdir().unwrap();
    let (e, clip) = project_with_audio(dir.path(), 0.0);
    // the track's insert at -12 dB: the context ignores it, the replacement plays through it again
    let p = e.project();
    let ins = p.clip_insert(&clip);
    let mut m = p.inserts.iter().find(|m| m.id == ins).unwrap().clone();
    m.vol *= 0.25;
    e.apply(&[Op::PutInsert { insert: m }], false, None).unwrap();
    let input = e.variation_input(clip.id, 2.0, 4.0, None, &AtomicBool::new(false)).unwrap();
    assert!(input.original().iter().all(|v| (v - 0.4).abs() < 1e-3));
    let id = e.replace_with_variation(&input, &take(dir.path(), &input, 0.4)).unwrap();
    let p = e.project();
    assert_eq!(p.clip_insert(p.clips.iter().find(|c| c.id == id).unwrap()), ins);
    let bpm = p.bpm;
    let r = e.render(0.0, 8.0, 0.0, SR).unwrap();
    assert!((at(&r, 1.0, bpm) - at(&r, 3.0, bpm)).abs() < 1e-3, "same level through the same insert");
}

#[test]
fn a_changed_clip_refuses_the_replace() {
    let dir = tempfile::tempdir().unwrap();
    let (e, clip) = project_with_audio(dir.path(), 0.0);
    let input = e.variation_input(clip.id, 2.0, 4.0, None, &AtomicBool::new(false)).unwrap();
    let path = take(dir.path(), &input, 0.1);
    e.apply(&[Op::PutClips { clips: vec![Clip { start: 1.0, ..clip }] }], false, None).unwrap();
    let moved = e.project();
    assert!(e.replace_with_variation(&input, &path).unwrap_err().to_string().contains("changed"));
    assert_eq!(e.project(), moved);
    // a take of the wrong length is refused too
    let input = e.variation_input(7000, 2.0, 4.0, None, &AtomicBool::new(false)).unwrap();
    let short = dir.path().join("short.wav");
    wave_engine::sources::write_wav(&short, &[0.1; 200], SR).unwrap();
    assert!(e.replace_with_variation(&input, &short).is_err());
}

#[test]
fn ranges_outside_the_clip_silence_and_automation_clips_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (e, clip) = project_with_audio(dir.path(), 0.0);
    let never = AtomicBool::new(false);
    assert!(e.variation_input(clip.id, 6.0, 10.0, None, &never).is_err());
    assert!(e.variation_input(clip.id, 2.0, 2.01, None, &never).is_err());
    assert!(e.variation_input(9999, 0.0, 1.0, None, &never).is_err());
    let rev = e.revision();
    assert!(matches!(e.variation_input(clip.id, 0.0, 2.0, Some(rev - 1), &never), Err(x) if x.to_string().contains("REVISION_CONFLICT")));
    let silent = dir.path().join("silent.wav");
    wave_engine::sources::write_wav(&silent, &vec![0.0; SR as usize * 8], SR).unwrap();
    let src = e.import_audio(&[silent], None).unwrap().0[0];
    let mut quiet = audio_clip(7001, src, 0.0, 4.0);
    quiet.track = 1;
    e.apply(&[Op::PutClips { clips: vec![quiet] }], false, None).unwrap();
    assert!(e.variation_input(7001, 0.0, 2.0, None, &never).err().unwrap().to_string().contains("silent"));
}

#[test]
fn a_pattern_range_is_replaced_by_audio_and_the_pattern_keeps_playing_around_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    let kick = p.channels.iter().find(|c| c.name == "Kick").unwrap().id;
    p.patterns = vec![Pattern {
        id: 1,
        name: "Beat".into(),
        color: "#4f8ef7".into(),
        len: 8.0,
        min_len: 8.0,
        bar: 4.0,
        notes: (0..8).map(|b| Note::trigger(kick, b as f32 * 4.0, None)).collect(),
        swing: 0.0,
        channel_loops: Default::default(),
        channel_rates: Default::default(),
        channel_loop_modes: Default::default(),
        cc: Vec::new(),
        feel: Default::default(),
    }];
    let mut pc = audio_clip(1, 1, 0.0, 8.0);
    pc.kind = ClipKind::Pat;
    p.clips = vec![pc];
    let e = Engine::new(p, Arc::new(NoPlugins));
    e.save(&dir.path().join("pat.synkopa")).unwrap();
    let input = e.variation_input(1, 4.0, 8.0, None, &AtomicBool::new(false)).unwrap();
    assert!(input.original().iter().any(|v| v.abs() > 1e-3), "the pattern renders");
    e.replace_with_variation(&input, &take(dir.path(), &input, 0.05)).unwrap();
    let p = e.project();
    let mut kinds: Vec<_> = p.clips.iter().map(|c| (c.start, c.len, c.kind)).collect();
    kinds.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(kinds, vec![(0.0, 4.0, ClipKind::Pat), (4.0, 4.0, ClipKind::Audio)]);
    assert!(e.undo());
    assert_eq!(e.project().clips.len(), 1);
}

#[test]
fn takes_come_back_at_the_original_level() {
    let dir = tempfile::tempdir().unwrap();
    let (e, clip) = project_with_audio(dir.path(), 0.0);
    let input = e.variation_input(clip.id, 2.0, 4.0, None, &AtomicBool::new(false)).unwrap();
    let ctx = dir.path().join("ctx.wav");
    // the model hears the quiet (0.4) part normalized to −1 dBFS
    let gain = input.write_context(&ctx).unwrap();
    assert!((gain * 0.4 - 0.89).abs() < 1e-3);
    let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    let n = input.original().len();
    // a take the model made 10 dB louder than it heard comes back at the original's level
    let mut take = vec![0.89 * 3.16; n];
    input.match_level(&mut take, gain).unwrap();
    assert!((rms(&take) - 0.4).abs() < 1e-3, "{}", rms(&take));
    // a quiet take is lifted at most +12 dB; one 24 dB under the original is refused
    let mut quiet = vec![0.05; n];
    input.match_level(&mut quiet, 1.0).unwrap();
    assert!((rms(&quiet) - 0.2).abs() < 1e-4);
    let mut dropped = vec![0.01; n];
    assert!(input.match_level(&mut dropped, 1.0).is_err());
    // a take that stops halfway through is refused, one with short gaps is not
    let mut half: Vec<f32> = (0..n).map(|i| if i < n / 2 { 0.4 } else { 0.0 }).collect();
    assert!(input.match_level(&mut half, 1.0).unwrap_err().to_string().contains("dropped"));
    let mut gaps: Vec<f32> = (0..n).map(|i| if i % 48000 < 4800 { 0.0 } else { 0.4 }).collect();
    input.match_level(&mut gaps, 1.0).unwrap();
    // nothing goes past −0.5 dBFS
    let mut loud: Vec<f32> = (0..n).map(|i| if i % 100 == 0 { 0.9 } else { 0.05 }).collect();
    input.match_level(&mut loud, 1.0).unwrap();
    assert!(loud.iter().all(|v| v.abs() <= 0.945));
}

#[test]
fn the_default_prompt_names_the_instrument() {
    let dir = tempfile::tempdir().unwrap();
    let (e, clip) = project_with_audio(dir.path(), 0.0);
    let never = AtomicBool::new(false);
    let caption = |e: &Engine| e.variation_input(clip.id, 2.0, 4.0, None, &never).unwrap().default_caption();
    let mut t = e.project().tracks[0].clone();
    // names match word by word: "Padded" is no pad, so the (DC, all-low) signal is called a bass line
    for (name, part) in [("Bass", "bass line"), ("Hats 2", "drum beat"), ("Rhodes keys", "keys part"), ("Padded", "bass line")] {
        t.name = name.into();
        e.apply(&[Op::PutTrack { track: t.clone() }], false, None).unwrap();
        assert!(caption(&e).contains(part), "{name}: {}", caption(&e));
    }
}

#[test]
fn an_unnamed_low_part_is_prompted_as_a_bass_line() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::empty();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    let e = Engine::new(p, Arc::new(NoPlugins));
    e.save(&dir.path().join("b.synkopa")).unwrap();
    let secs = 8.0 * 60.0 / e.project().bpm;
    let n = (secs * SR as f64) as usize;
    let sine =
        |hz: f32| -> Vec<f32> { (0..n).flat_map(|i| [0.3 * (std::f32::consts::TAU * hz * i as f32 / SR as f32).sin(); 2]).collect() };
    let never = AtomicBool::new(false);
    for (hz, part) in [(55.0, "bass line"), (880.0, "instrumental phrase")] {
        let path = dir.path().join(format!("Audio {hz}.wav"));
        wave_engine::sources::write_wav(&path, &sine(hz), SR).unwrap();
        let clip = e.import_audio(&[path], Some((0, 0.0))).unwrap().1[0];
        let caption = e.variation_input(clip, 2.0, 4.0, None, &never).unwrap().default_caption();
        assert!(caption.contains(part), "{hz} Hz: {caption}");
        e.apply(&[Op::RemoveClips { ids: vec![clip] }], false, None).unwrap();
    }
}

fn auto_clip(id: Id, source: Id, track: u32, start: f64, len: f64) -> Clip {
    Clip { kind: ClipKind::Auto, ..audio_clip(id, source, start, len) }.with_track(track)
}

trait WithTrack {
    fn with_track(self, track: u32) -> Self;
}
impl WithTrack for Clip {
    fn with_track(mut self, track: u32) -> Self {
        self.track = track;
        self
    }
}

fn envelope(id: Id, target: AutoTarget, v: f32) -> Automation {
    Automation { id, name: "a".into(), color: "#e0a44a".into(), target, points: vec![AutoPoint::at(0.0, v), AutoPoint::at(16.0, v)] }
}

#[test]
fn the_part_after_the_range_keeps_the_clips_automation() {
    let dir = tempfile::tempdir().unwrap();
    let (e, clip) = project_with_audio(dir.path(), 0.0);
    // the clip's gain automated down: both parts left must keep playing it
    let env = envelope(9000, AutoTarget::ClipGain { id: clip.id }, 0.3);
    e.apply(&[Op::PutAutomation { automation: env }, Op::PutClips { clips: vec![auto_clip(9001, 9000, 3, 0.0, 8.0)] }], false, None)
        .unwrap();
    let bpm = e.project().bpm;
    let before = e.render(0.0, 8.0, 0.0, SR).unwrap();
    let input = e.variation_input(clip.id, 2.0, 4.0, None, &AtomicBool::new(false)).unwrap();
    e.replace_with_variation(&input, &take(dir.path(), &input, 0.1)).unwrap();
    let p = e.project();
    let right = p.clips.iter().find(|c| c.kind == ClipKind::Audio && c.start == 4.0).unwrap().id;
    let targets: Vec<_> = p.automations.iter().map(|a| a.target.clone()).collect();
    assert!(targets.contains(&AutoTarget::ClipGain { id: clip.id }) && targets.contains(&AutoTarget::ClipGain { id: right }));
    assert_eq!(p.clips.iter().filter(|c| c.kind == ClipKind::Auto).count(), 2, "the copy has its own automation clip");
    let after = e.render(0.0, 8.0, 0.0, SR).unwrap();
    for beat in [1.0, 6.0] {
        assert!((at(&after, beat, bpm) - at(&before, beat, bpm)).abs() < 1e-3, "beat {beat} plays as before");
    }
    assert!(e.undo());
    assert_eq!(e.project().automations.len(), 1);
}

#[test]
fn track_and_insert_volume_automation_stay_out_of_the_render() {
    let dir = tempfile::tempdir().unwrap();
    let (e, clip) = project_with_audio(dir.path(), 0.0);
    let p = e.project();
    let (track, ins) = (p.tracks[0].id, p.clip_insert(&clip));
    e.apply(
        &[
            Op::PutAutomation { automation: envelope(9100, AutoTarget::TrackVol { id: track }, 0.2) },
            Op::PutAutomation { automation: envelope(9102, AutoTarget::InsertVol { id: ins }, 0.2) },
            Op::PutClips { clips: vec![auto_clip(9101, 9100, 3, 0.0, 8.0), auto_clip(9103, 9102, 4, 0.0, 8.0)] },
        ],
        false,
        None,
    )
    .unwrap();
    // playback applies them to the replacement: the take is the clip before them
    let input = e.variation_input(clip.id, 2.0, 4.0, None, &AtomicBool::new(false)).unwrap();
    assert!(input.original().iter().all(|v| (v - 0.4).abs() < 1e-3), "{}", input.original()[0]);
}

#[test]
fn a_pattern_edited_since_generating_refuses_the_replace() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    let kick = p.channels.iter().find(|c| c.name == "Kick").unwrap().id;
    p.patterns = vec![Pattern {
        id: 1,
        name: "Beat".into(),
        color: "#4f8ef7".into(),
        len: 8.0,
        min_len: 8.0,
        bar: 4.0,
        notes: (0..8).map(|b| Note::trigger(kick, b as f32 * 4.0, None)).collect(),
        swing: 0.0,
        channel_loops: Default::default(),
        channel_rates: Default::default(),
        channel_loop_modes: Default::default(),
        cc: Vec::new(),
        feel: Default::default(),
    }];
    p.clips = vec![Clip { kind: ClipKind::Pat, ..audio_clip(1, 1, 0.0, 8.0) }];
    let e = Engine::new(p, Arc::new(NoPlugins));
    e.save(&dir.path().join("pat.synkopa")).unwrap();
    let input = e.variation_input(1, 4.0, 8.0, None, &AtomicBool::new(false)).unwrap();
    // a note moved: same pattern length, same clip, different music
    let mut pat = e.project().patterns[0].clone();
    pat.notes[5].step += 1.0;
    e.apply(&[Op::PutPattern { pattern: pat }], false, None).unwrap();
    assert!(e.replace_with_variation(&input, &take(dir.path(), &input, 0.05)).unwrap_err().to_string().contains("changed"));
}

#[test]
fn a_replace_waits_for_a_fader_drag_so_undo_steps_stay_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let (e, clip) = project_with_audio(dir.path(), 0.0);
    let input = e.variation_input(clip.id, 2.0, 4.0, None, &AtomicBool::new(false)).unwrap();
    let path = take(dir.path(), &input, 0.1);
    let mut m = e.project().inserts[0].clone();
    e.begin_gesture(Some("Fader".into()));
    let worker = {
        let e = e.clone();
        std::thread::spawn(move || e.replace_with_variation(&input, &path).map(|_| ()))
    };
    std::thread::sleep(std::time::Duration::from_millis(150));
    assert!(!worker.is_finished(), "the replace waits for the gesture");
    m.vol *= 0.5;
    e.apply(&[Op::PutInsert { insert: m.clone() }], true, None).unwrap();
    e.end_gesture();
    worker.join().unwrap().unwrap();
    // one undo takes back the replace only; the fader move stays
    assert!(e.undo());
    let p = e.project();
    assert_eq!(p.clips.iter().filter(|c| c.track == 0).count(), 1);
    assert_eq!(p.inserts[0].vol, m.vol);
}
