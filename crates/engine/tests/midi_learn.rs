//! MIDI learn: a learned CC binding drives its parameter through the shared automation
//! seam — FL-style pickup (the controller takes over only once its own position crosses
//! the value the parameter sits at, so linking never jumps the mix) and a short glide.

use std::sync::Arc;
use tempfile::tempdir;
use wave_engine::*;

const SR: f32 = 48000.0;
const BLOCK: usize = 256;
const CC: u8 = 7;

/// One CC 7 binding on the master insert's volume (full range).
fn master_cc7(id: Id) -> MidiMap {
    MidiMap { id, cc: CC, target: AutoTarget::InsertVol { id: 0 }, min: 0.0, max: 1.0, enabled: true, curve: CcCurve::Linear, time_ms: 0 }
}

/// A 1 s 440 Hz tone (peak 0.5) as `a440.wav` in `dir`.
fn a440_wav(dir: &std::path::Path) -> std::path::PathBuf {
    let wav = dir.join("a440.wav");
    let spec = hound::WavSpec { channels: 1, sample_rate: SR as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    for i in 0..SR as u32 {
        w.write_sample((i as f64 / SR as f64 * 440.0 * std::f64::consts::TAU).sin() as f32 * 0.5).unwrap();
    }
    w.finalize().unwrap();
    wav
}

/// A routed song with the tone from `wav` through the master (its limiter removed): the
/// channel and a 16-beat pattern clip of it on track 0. Returns the channel's id (an
/// audition plays it while the transport is stopped).
fn routed_tone(e: &Engine, wav: &std::path::Path) -> Id {
    let (srcs, ..) = e.import_audio(&[wav.to_path_buf()], None).unwrap();
    let p = e.project();
    let id = p.next_id;
    let ch = Channel {
        func: Default::default(),
        midi_out: None,
        frozen: false,
        id,
        name: "A440".into(),
        color: "#ffc2de".into(),
        src: ChannelSrc::Sample { source: srcs[0], sampler: SamplerState::default(), slices: vec![], chop: None },
        vol: VOL_UNITY,
        pan: 0.0,
        mute: false,
        solo: false,
        insert: None,
        root: SAMPLE_ROOT,
        group: None,
        harmony_of: None,
    };
    let pat = Pattern {
        id: 50,
        name: "tone".into(),
        color: "#fff".into(),
        len: 16.0,
        min_len: 16.0,
        bar: 4.0,
        notes: vec![Note::new(id, 0.0, 8.0, None)],
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    let lim: Vec<Op> = p.inserts[0].fx.iter().map(|f| Op::RemoveFx { fx_id: f.id }).collect();
    let clip = Clip {
        id: 60,
        track: 0,
        start: 0.0,
        len: 16.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: 50,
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
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        root: 60,
        group: None,
    };
    e.apply(
        &[
            lim.as_slice(),
            &[Op::PutChannel { channel: ch, index: None }, Op::PutPattern { pattern: pat }, Op::PutClips { clips: vec![clip] }],
        ]
        .concat(),
        false,
        None,
    )
    .unwrap();
    id
}

/// A routed project with a constant 440 Hz tone through the master (no limiter) and
/// CC 7 learned onto the master insert's volume, whose pickup anchor is `anchor`
/// (normalized fader position; unity gain sits at 0.7937). The transport plays; the
/// returned `Rt` is the live stream (every engine call after `create_rt` rides its ring).
fn tone_with_master_cc7(anchor: f32) -> (Arc<Engine>, Rt) {
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    routed_tone(&e, &wav);
    e.apply(&[Op::SetCcMaps { maps: vec![master_cc7(1)] }], false, None).unwrap();
    let rt = e.create_rt(SR, BLOCK);
    e.midi_configure(None, true);
    e.cc_learn_arm(CC, anchor, None);
    e.play(0.0);
    (e, rt)
}

/// The song of `routed_tone` with CC 7 on the master fader, saved as `song.synkopa` beside
/// its tone: `open(&path)` switches to another copy of it at any time. Returns the temp
/// folder (keep it: the open reloads the tone from disk), the engine, the live stream and
/// the file. The transport is stopped and nothing is armed.
fn saved_tone() -> (tempfile::TempDir, Arc<Engine>, Rt, std::path::PathBuf) {
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    routed_tone(&e, &wav);
    e.apply(&[Op::SetCcMaps { maps: vec![master_cc7(1)] }], false, None).unwrap();
    let path = dir.path().join("song.synkopa");
    e.save(&path).unwrap();
    let rt = e.create_rt(SR, BLOCK);
    e.midi_configure(None, true);
    (dir, e, rt, path)
}

/// A live song with CC 7 on the master fader whose anchor (0.2) was armed and never
/// followed by a controller move — then opened again from its own file: the same binding,
/// but another project. Returns the engine, the stream, the revision before the switch
/// and the tone's level at the saved (unity) fader. The transport is stopped.
fn reopened_tone() -> (Arc<Engine>, Rt, u64, f32) {
    let (_dir, e, mut rt, path) = saved_tone();
    e.cc_learn_arm(CC, 0.2, None);
    e.play(0.0);
    let base = peak_of(&mut rt, 20);
    assert!(base > 0.05, "the tone reached the master: {base}");
    let old_rev = e.revision();
    e.open(&path).unwrap();
    (e, rt, old_rev, base)
}

/// The loudest sample of the next `blocks` output blocks.
fn peak_of(rt: &mut Rt, blocks: usize) -> f32 {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut peak = 0f32;
    for _ in 0..blocks {
        rt.process(&mut l, &mut r, None);
        peak = peak.max(l.iter().fold(0f32, |a, &v| a.max(v.abs())));
    }
    peak
}

/// The loudest sample of the `blocks` blocks AFTER the next one — for a controller event
/// that must engage nothing. The fader ramps to a new value over one block (declick): a
/// window that starts on that block still holds the old level in its first samples, so a
/// wrong engage that moves the fader DOWN would hide in it (an upward one cannot: the
/// window's peak is where it lands).
fn level_past_ramp(rt: &mut Rt, blocks: usize) -> f32 {
    let _ = peak_of(rt, 1);
    peak_of(rt, blocks)
}

/// The loudest sample of the next `blocks` blocks, per channel.
fn stereo_peaks(rt: &mut Rt, blocks: usize) -> (f32, f32) {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let (mut pl, mut pr) = (0f32, 0f32);
    for _ in 0..blocks {
        rt.process(&mut l, &mut r, None);
        pl = pl.max(l.iter().fold(0f32, |a, &v| a.max(v.abs())));
        pr = pr.max(r.iter().fold(0f32, |a, &v| a.max(v.abs())));
    }
    (pl, pr)
}

/// One controller move on CC 7.
fn cc(e: &Engine, val: u8) {
    e.midi_event(midi::MidiMsg::Controller { ch: 0, cc: CC, value: val });
}

#[test]
fn a_learned_cc_takes_over_only_after_crossing_then_glide_lands() {
    let (e, mut rt) = tone_with_master_cc7(0.8);
    let base = peak_of(&mut rt, 20);
    assert!(base > 0.05, "the tone reached the master: {base}");
    // first event arms the controller (direction reference), the second moves up but its
    // position (45/127 = 0.354) is far below the parameter (0.8): pickup refuses — the mix
    // must not jump
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 45);
    assert!((level_past_ramp(&mut rt, 8) - base).abs() < base * 0.03, "a CC below the parameter must not move it");
    // still below after the refused step
    cc(&e, 50);
    assert!((level_past_ramp(&mut rt, 6) - base).abs() < base * 0.03, "no creep from refused CCs");
    // past the anchor (110/127 = 0.866 > 0.8): the controller takes over and glides —
    // the master gain lands at fader_gain(0.866) = 2·0.866³ ≈ 1.30× the unity baseline
    cc(&e, 110);
    let mut last = 0f32;
    for _ in 0..12 {
        last = peak_of(&mut rt, 1);
    }
    assert!(last > base * 1.2, "the glide is on its way up: {last} vs {base}");
    let landed = peak_of(&mut rt, 24);
    assert!((landed - base * 1.30).abs() < base * 0.06, "the fader lands at the mapped CC position: {landed} vs {}", base * 1.30);
    e.stop().unwrap();
}

#[test]
fn a_controller_below_the_parameter_must_not_drag_it_down() {
    let (e, mut rt) = tone_with_master_cc7(0.7937);
    let base = peak_of(&mut rt, 20);
    assert!(base > 0.05, "the tone reached the master: {base}");
    // moving down from below the parameter (100→90→60, positions 0.709 / 0.472) refuses:
    // FL pickup — the knob never drags the fader down to meet itself
    cc(&e, 100);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 90);
    assert!((level_past_ramp(&mut rt, 8) - base).abs() < base * 0.03, "a downward CC below the parameter refuses");
    cc(&e, 60);
    assert!((level_past_ramp(&mut rt, 8) - base).abs() < base * 0.03, "more downward travel keeps refusing");
    // a small step up from below still refuses (60→61, 0.480 < 0.79)
    cc(&e, 61);
    assert!((level_past_ramp(&mut rt, 8) - base).abs() < base * 0.03, "upward travel below the parameter refuses too");
    // crossing the parameter takes over, and the glide must never dip below where it was
    cc(&e, 105);
    let mut floor = f32::MAX;
    for _ in 0..30 {
        floor = floor.min(peak_of(&mut rt, 1));
    }
    // 105/127 = 0.827 → fader gain 2·0.827³ ≈ 1.13× the unity baseline
    assert!(
        (peak_of(&mut rt, 4) - base * 1.13).abs() < base * 0.06,
        "the fader lands at the mapped position: {} vs {}",
        peak_of(&mut rt, 1),
        base * 1.13
    );
    assert!(floor > base * 0.95, "the glide never dips: floor {floor} vs base {base}");
    e.stop().unwrap();
}

#[test]
fn an_unrelated_edit_keeps_a_running_glide_going() {
    // a timeline swap (here: a loop change) must not cut a glide that is mid-flight on an
    // unchanged binding — only a replaced binding re-arms
    let (e, mut rt) = tone_with_master_cc7(0.8);
    let base = peak_of(&mut rt, 20);
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 110); // crossing engages: the glide is now on its way to 0.866
    let _ = peak_of(&mut rt, 3);
    // an unrelated project edit lands mid-glide (a loop change swaps the timeline)
    e.apply(&[Op::SetLoop { range: Some(LoopRange { a: 0.0, b: 8.0 }) }], false, None).unwrap();
    let landed = peak_of(&mut rt, 30);
    assert!(
        (landed - base * 1.30).abs() < base * 0.08,
        "the glide survived the unrelated swap and still lands: {landed} vs {}",
        base * 1.30
    );
    e.stop().unwrap();
}

#[test]
fn a_cc_glide_to_full_zero_that_sweeps_back_revives_the_voice() {
    // issue #413: with the binding picked up, a glide that drives the fader to the full
    // bottom (position 0 → gain 0) and then sweeps back up left the level at exactly 0
    // while a long note was still sounding. One long note on purpose: a loop wrap or a
    // fresh note-on re-spawns a voice and would mask the stuck one.
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    routed_tone(&e, &wav);
    let chan = e.project().patterns.iter().find(|pt| pt.id == 50).unwrap().notes[0].ch;
    let mut pat = e.project().patterns.iter().find(|pt| pt.id == 50).unwrap().clone();
    pat.notes = vec![Note::new(chan, 0.0, 16.0, None)];
    e.apply(&[Op::PutPattern { pattern: pat }], false, None).unwrap();
    e.apply(&[Op::SetCcMaps { maps: vec![master_cc7(1)] }], false, None).unwrap();
    let mut rt = e.create_rt(SR, BLOCK);
    e.midi_configure(None, true);
    e.cc_learn_arm(CC, 0.4, None);
    e.play(0.0);
    let base = peak_of(&mut rt, 20);
    assert!(base > 0.005, "the tone plays at the armed fader: {base}");
    // pick up: a first event records the direction, the second crosses the anchor (0.4 ≈ 50.8)
    cc(&e, 30);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 60);
    let _ = peak_of(&mut rt, 40); // the glide lands at 60/127 ≈ 0.47
                                  // drive to the full bottom, let the glide land: the fader is at gain 0
    cc(&e, 0);
    let mut last = 1f32;
    for _ in 0..40 {
        last = peak_of(&mut rt, 1);
    }
    assert!(last < 1e-4, "the full-zero glide lands in silence: {last}");
    // sweep back up on the same held note: the level must come back with it
    cc(&e, 100);
    let mut revived = 0f32;
    for _ in 0..60 {
        revived = revived.max(peak_of(&mut rt, 1));
    }
    assert!(revived > 0.02, "the voice revives after the sweep back: {revived}");
    e.stop().unwrap();
}

#[test]
fn a_late_anchor_arms_a_restored_binding_after_a_reload() {
    // a project with a binding lands in a running Rt (reload/undo): the UI arms the
    // parameter's position afterwards, and pickup must hold to THAT value, not to the
    // 0.5 a stateless binding would guess
    let dir = tempdir().unwrap();
    let wav = dir.path().join("a440.wav");
    let spec = hound::WavSpec { channels: 1, sample_rate: SR as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    for i in 0..SR as u32 {
        w.write_sample((i as f64 / SR as f64 * 440.0 * std::f64::consts::TAU).sin() as f32 * 0.5).unwrap();
    }
    w.finalize().unwrap();
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let (srcs, ..) = e.import_audio(&[wav], None).unwrap();
    let p = e.project();
    let id = p.next_id;
    let ch = Channel {
        func: Default::default(),
        midi_out: None,
        frozen: false,
        id,
        name: "A440".into(),
        color: "#ffc2de".into(),
        src: ChannelSrc::Sample { source: srcs[0], sampler: SamplerState::default(), slices: vec![], chop: None },
        vol: VOL_UNITY,
        pan: 0.0,
        mute: false,
        solo: false,
        insert: None,
        root: SAMPLE_ROOT,
        group: None,
        harmony_of: None,
    };
    let pat = Pattern {
        id: 50,
        name: "tone".into(),
        color: "#fff".into(),
        len: 16.0,
        min_len: 16.0,
        bar: 4.0,
        notes: vec![Note::new(id, 0.0, 8.0, None)],
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    let clip = Clip {
        id: 60,
        track: 0,
        start: 0.0,
        len: 16.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: 50,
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
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        root: 60,
        group: None,
    };
    let lim: Vec<Op> = p.inserts[0].fx.iter().map(|f| Op::RemoveFx { fx_id: f.id }).collect();
    e.apply(
        &[
            lim.as_slice(),
            &[Op::PutChannel { channel: ch, index: None }, Op::PutPattern { pattern: pat }, Op::PutClips { clips: vec![clip] }],
        ]
        .concat(),
        false,
        None,
    )
    .unwrap();
    // the binding comes with the project (loaded), the Rt runs, THEN the UI arms the
    // parameter's true position (0.9 — above unity)
    e.apply(
        &[Op::SetCcMaps {
            maps: vec![MidiMap {
                id: 1,
                cc: CC,
                target: AutoTarget::InsertVol { id: 0 },
                min: 0.0,
                max: 1.0,
                enabled: true,
                curve: CcCurve::Linear,
                time_ms: 0,
            }],
        }],
        false,
        None,
    )
    .unwrap();
    let mut rt = e.create_rt(SR, BLOCK);
    e.midi_configure(None, true);
    e.cc_learn_arm(CC, 0.9, None);
    e.play(0.0);
    let base = peak_of(&mut rt, 20);
    assert!(base > 0.05, "the tone reached the master: {base}");
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    // 70/127 = 0.551: past the 0.5 a stateless binding would guess, far below the true 0.9
    cc(&e, 70);
    assert!((level_past_ramp(&mut rt, 10) - base).abs() < base * 0.03, "the late anchor holds: no engage at the guessed crossing");
    // crossing the real 0.9 (120/127 = 0.945) engages and lands at 2·0.945³ ≈ 1.69×
    cc(&e, 120);
    let landed = peak_of(&mut rt, 30);
    assert!((landed - base * 1.69).abs() < base * 0.1, "the controller takes over from the real position: {landed} vs {}", base * 1.69);
    e.stop().unwrap();
}

#[test]
fn a_repeated_controller_value_engages_nothing() {
    // a wiggle that comes back to the same value is not a crossing: engaging on it would
    // drag the parameter to a far knob position without ever sweeping across it
    let (e, mut rt) = tone_with_master_cc7(0.7937);
    let base = peak_of(&mut rt, 20);
    cc(&e, 40); // arms the controller (direction reference only)
    let _ = peak_of(&mut rt, 6);
    cc(&e, 40); // the same value again: d == 0 engages nothing
    assert!((level_past_ramp(&mut rt, 8) - base).abs() < base * 0.03, "a repeated value must not engage");
    // one step up from there still refuses (40 -> 41 sweeps nowhere near the anchor)
    cc(&e, 41);
    assert!((level_past_ramp(&mut rt, 8) - base).abs() < base * 0.03, "no engagement from a far step");
    // the real crossing still takes over
    cc(&e, 110);
    let landed = peak_of(&mut rt, 30);
    assert!(landed > base * 1.2, "the crossing engages: {landed} vs {base}");
    e.stop().unwrap();
}

#[test]
fn removing_and_relearning_the_same_cc_starts_fresh() {
    let (e, mut rt) = tone_with_master_cc7(0.8);
    let base = peak_of(&mut rt, 20);
    // engage and glide part-way, then remove the binding mid-flight
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 110);
    let _ = peak_of(&mut rt, 3);
    e.apply(&[Op::SetCcMaps { maps: vec![] }], false, None).unwrap();
    // re-learn the SAME CC onto the SAME target: the removed binding's glide and pickup
    // must be gone — the fresh arm (0.8) and a fresh direction recording govern
    e.apply(
        &[Op::SetCcMaps {
            maps: vec![MidiMap {
                id: 2,
                cc: CC,
                target: AutoTarget::InsertVol { id: 0 },
                min: 0.0,
                max: 1.0,
                enabled: true,
                curve: CcCurve::Linear,
                time_ms: 0,
            }],
        }],
        false,
        None,
    )
    .unwrap();
    e.cc_learn_arm(CC, 0.8, None);
    // the fader stays where the removed binding left it — in the PROJECT too, which is what
    // plays (the removal committed what the controller had landed and put the audio there),
    // and nothing GLIDES: two windows read the same level without a new anchor or a knob move
    let vol = e.project().inserts[0].vol;
    assert!(vol > VOL_UNITY + 0.005, "the controller's move landed in the project: {vol}");
    let p1 = level_past_ramp(&mut rt, 10);
    let p2 = peak_of(&mut rt, 10);
    assert!((p1 - p2).abs() < p1 * 0.03, "no stale glide writes before pickup: {p1} vs {p2}");
    let expect = base * fader_gain(vol) / fader_gain(VOL_UNITY);
    assert!((p1 - expect).abs() < expect * 0.03, "audio and project agree: {p1} vs {expect}");
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    // a step that would cross the OLD glide's 0.866 but not the new 0.8 anchor's reach
    // from below refuses (0.394..0.433 sweeps neither): the level stays frozen
    cc(&e, 55);
    assert!((level_past_ramp(&mut rt, 8) - p1).abs() < p1 * 0.03, "pickup waits for the new anchor");
    // the real crossing takes over and lands at the mapped position
    cc(&e, 110);
    let landed = peak_of(&mut rt, 30);
    assert!((landed - base * 1.30).abs() < base * 0.08, "the fresh binding engages: {landed} vs {}", base * 1.30);
    e.stop().unwrap();
}

#[test]
fn an_anchor_arriving_after_the_first_step_still_governs_pickup() {
    // a hosted plugin's value is fetched async: a CC step can land while the anchor is
    // still in flight — the late anchor must re-arm the unpicked binding, so the next
    // steps judge against the true position (a reused Rt, not a fresh one)
    let (e, mut rt) = tone_with_master_cc7(0.8);
    let base = peak_of(&mut rt, 20);
    cc(&e, 40); // lands while the "lookup" is pending: arms the direction at the default
    let _ = peak_of(&mut rt, 6);
    e.cc_learn_arm(CC, 0.9, None); // the fetched anchor arrives: re-arms the unpicked binding
    let _ = peak_of(&mut rt, 2);
    cc(&e, 50); // fresh direction recording against 0.9
    let _ = peak_of(&mut rt, 6);
    cc(&e, 60); // sweeps 0.394..0.472, nowhere near 0.9: refuses
    assert!((level_past_ramp(&mut rt, 8) - base).abs() < base * 0.03, "the late anchor governs: no engage at the guessed crossing");
    cc(&e, 120); // 0.945 crosses the true 0.9
    let landed = peak_of(&mut rt, 30);
    assert!((landed - base * 1.69).abs() < base * 0.1, "the crossing engages from the true position: {landed} vs {}", base * 1.69);
    e.stop().unwrap();
}

#[test]
fn a_binding_engages_nothing_until_its_anchor_arrives() {
    // a learned binding is INERT on the audio thread until the UI arms its anchor — a
    // hosted plugin's value is fetched after the load, and the window before it arrives is
    // closed here, not by a message racing it. Even a genuine crossing of the guessed 0.5
    // engages nothing; only the anchor wakes the binding. The rig gets NO anchor (a
    // non-finite one is refused)
    let (e, mut rt) = tone_with_master_cc7(f32::NAN);
    let base = peak_of(&mut rt, 20);
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 70); // 0.551 crosses the 0.5 an anchor-less pickup would guess: inert refuses
    assert!((level_past_ramp(&mut rt, 10) - base).abs() < base * 0.03, "no anchor yet: no engage at the guessed crossing");
    cc(&e, 71);
    assert!((level_past_ramp(&mut rt, 8) - base).abs() < base * 0.03, "no anchor yet: still nothing");
    // the fetched anchor arrives: the binding wakes at the true 0.9 and judges from it
    e.cc_learn_arm(CC, 0.9, None);
    let _ = peak_of(&mut rt, 2);
    cc(&e, 50); // fresh direction recording against 0.9
    let _ = peak_of(&mut rt, 6);
    cc(&e, 60); // sweeps 0.394..0.472: far below 0.9, refuses
    assert!((level_past_ramp(&mut rt, 8) - base).abs() < base * 0.03, "the true anchor governs once it arrived");
    cc(&e, 120); // 0.945 crosses the real 0.9
    let landed = peak_of(&mut rt, 30);
    assert!((landed - base * 1.69).abs() < base * 0.1, "the crossing engages from the true position: {landed} vs {}", base * 1.69);
    e.stop().unwrap();
}

#[test]
fn a_fresh_learn_keeps_its_anchor_across_its_own_edit() {
    // the UI's real sequence on a live stream: it reads the fader's position at revision
    // R, sends the learn op (the engine moves to R + 1), then arms the anchor naming R.
    // The revision is not a project identity — every edit moves it — so the learn's own
    // edit must not drop the anchor, or each fresh binding would pick up against the
    // guessed 0.5 and drag the fader down to it
    let (e, mut rt) = tone_with_master_cc7(0.7937);
    let base = peak_of(&mut rt, 20);
    // the knob's CC is bound elsewhere (pan), so the learn replaces its binding
    e.apply(
        &[Op::SetCcMaps {
            maps: vec![MidiMap {
                id: 2,
                cc: CC,
                target: AutoTarget::InsertPan { id: 0 },
                min: 0.0,
                max: 1.0,
                enabled: true,
                curve: CcCurve::Linear,
                time_ms: 0,
            }],
        }],
        false,
        None,
    )
    .unwrap();
    let rev = e.revision();
    e.apply(&[Op::SetCcMaps { maps: vec![master_cc7(3)] }], false, None).unwrap();
    assert!(e.revision() > rev, "the learn's own edit moved the revision");
    // the fader's true position (unity), read before the edit and armed after it
    e.cc_learn_arm(CC, 0.7937, Some(rev));
    let _ = peak_of(&mut rt, 2);
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    // 70/127 = 0.551 crosses the 0.5 a dropped anchor falls back to; it is far below 0.7937
    cc(&e, 70);
    assert!(
        (level_past_ramp(&mut rt, 10) - base).abs() < base * 0.03,
        "the fresh learn keeps its anchor: no engage at the guessed crossing"
    );
    cc(&e, 110); // 0.866 crosses the true position
    let landed = peak_of(&mut rt, 30);
    assert!((landed - base * 1.30).abs() < base * 0.08, "the controller takes over from the parameter: {landed} vs {}", base * 1.30);
    e.stop().unwrap();
}

#[test]
fn a_late_anchor_of_the_replaced_project_is_dropped_behind_a_real_project_switch() {
    let (e, mut rt, old_rev, base) = reopened_tone();
    // the opened project's own load path arms its fader's position (0.9)...
    e.cc_learn_arm(CC, 0.9, Some(e.revision()));
    // ...then the replaced project's anchor arrives, delayed behind the switch
    e.cc_learn_arm(CC, 0.2, Some(old_rev));
    e.play(0.0);
    let _ = peak_of(&mut rt, 20);
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    // 60/127 sweeps 0.315..0.472: across the stale 0.2, nowhere near the live 0.9
    cc(&e, 60);
    assert!(
        (level_past_ramp(&mut rt, 8) - base).abs() < base * 0.03,
        "the replaced project's anchor is dropped: no engage at 0.2's crossing"
    );
    cc(&e, 120); // 0.945 crosses the live 0.9
    let landed = peak_of(&mut rt, 30);
    assert!((landed - base * 1.69).abs() < base * 0.1, "the opened project's anchor governs: {landed} vs {}", base * 1.69);
    e.stop().unwrap();
}

#[test]
fn a_restored_binding_waits_for_its_anchor_and_takes_over_from_it() {
    // the replaced project's anchor waited for a controller move that never came; the song
    // opened again binds the same CC to the same fader. Before the opened project's load
    // path arms it, a controller crossing — of the stale 0.2 or of the guessed 0.5 — must
    // engage nothing: the binding is inert, not anchored at a guess
    let (e, mut rt, _old_rev, base) = reopened_tone();
    e.play(0.0);
    let _ = peak_of(&mut rt, 20);
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 25); // 0.197 sweeps back across the stale 0.2
    assert!((level_past_ramp(&mut rt, 8) - base).abs() < base * 0.03, "the stale anchor is gone: no engage at 0.2's crossing");
    cc(&e, 70); // 0.551 crosses the default 0.5 from below
    assert!((level_past_ramp(&mut rt, 8) - base).abs() < base * 0.03, "no anchor yet: the guessed crossing engages nothing");
    // the load path arms the opened project's fader position (unity): pickup judges from there
    e.cc_learn_arm(CC, 0.7937, Some(e.revision()));
    cc(&e, 40); // fresh direction recording
    let _ = peak_of(&mut rt, 6);
    cc(&e, 70); // below the anchor: refuses
    assert!((level_past_ramp(&mut rt, 8) - base).abs() < base * 0.03, "pickup waits for the anchor's crossing");
    cc(&e, 110); // 0.866 crosses it
    let landed = peak_of(&mut rt, 30);
    assert!((landed - base * 1.30).abs() < base * 0.08, "the restored binding takes over from its anchor: {landed} vs {}", base * 1.30);
    e.stop().unwrap();
}

#[test]
fn an_arm_queued_right_before_a_project_switch_is_cleared_with_it() {
    // the arm and the switch reach the audio thread with no block in between: the arm was
    // valid when it was sent (this project, this revision), but a switch began right after
    // it — the audio thread must not apply it behind that switch (it drains the command
    // ring before the MIDI ring, so the arm has to ride the command ring to keep its place)
    let (_dir, e, mut rt, path) = saved_tone();
    e.play(0.0);
    let base = peak_of(&mut rt, 20);
    assert!(base > 0.05, "the tone reached the master: {base}");
    let rev = e.revision();
    e.cc_learn_arm(CC, 0.2, Some(rev));
    e.open(&path).unwrap();
    e.play(0.0);
    let _ = peak_of(&mut rt, 20);
    // the opened project's load path arms its fader (unity): had the stale 0.2 landed, this
    // step would sweep back across it and engage
    e.cc_learn_arm(CC, 0.7937, Some(e.revision()));
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 25);
    assert!((level_past_ramp(&mut rt, 8) - base).abs() < base * 0.03, "an arm queued before the switch does not outlive it");
    cc(&e, 110); // 0.866 crosses the opened project's own anchor
    let landed = peak_of(&mut rt, 30);
    assert!((landed - base * 1.30).abs() < base * 0.08, "the opened project's anchor governs: {landed} vs {}", base * 1.30);
    e.stop().unwrap();
}

#[test]
fn a_rebuilt_stream_is_handed_the_bindings_anchors() {
    // the audio stream is rebuilt (another device, another rate): the new Rt starts with
    // no anchors of its own and its bindings inert — the engine hands over what the UI
    // armed, so the knob picks up exactly where it did
    let (e, mut rt) = tone_with_master_cc7(0.9);
    let base = peak_of(&mut rt, 20);
    assert!(base > 0.05, "the tone reached the master: {base}");
    let mut rt = e.create_rt(SR, BLOCK);
    e.play(0.0);
    let _ = peak_of(&mut rt, 20);
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    // 70/127 = 0.551 crosses the 0.5 a stream without anchors would guess, far below 0.9
    cc(&e, 70);
    assert!(
        (level_past_ramp(&mut rt, 8) - base).abs() < base * 0.03,
        "the rebuilt stream kept the anchor: no engage at the guessed crossing"
    );
    cc(&e, 120); // 0.945 crosses the handed-over 0.9
    let landed = peak_of(&mut rt, 30);
    assert!((landed - base * 1.69).abs() < base * 0.1, "the rebuilt stream's binding answers from its anchor: {landed} vs {}", base * 1.69);
    e.stop().unwrap();
}

#[test]
fn a_rebuilt_stream_is_handed_no_anchor_of_a_relearned_cc() {
    // CC 7 was armed for the fader; it is then linked to the pan instead (the new binding's
    // anchor still on its way) and the stream is rebuilt in that window: the remembered
    // fader anchor must not be handed to the pan binding, which stays inert until armed
    let (e, mut rt) = tone_with_master_cc7(0.9);
    let _ = peak_of(&mut rt, 20);
    e.apply(
        &[Op::SetCcMaps {
            maps: vec![MidiMap {
                id: 2,
                cc: CC,
                target: AutoTarget::InsertPan { id: 0 },
                min: 0.0,
                max: 1.0,
                enabled: true,
                curve: CcCurve::Linear,
                time_ms: 0,
            }],
        }],
        false,
        None,
    )
    .unwrap();
    let mut rt = e.create_rt(SR, BLOCK);
    e.play(0.0);
    let (l0, r0) = stereo_peaks(&mut rt, 20);
    assert!(l0 > 0.05 && (l0 - r0).abs() < r0 * 0.05, "the master pan is centred: {l0}/{r0}");
    cc(&e, 40);
    let _ = stereo_peaks(&mut rt, 6);
    // 120/127 = 0.945 sweeps across the fader's old anchor: had it been handed over, the pan
    // would swing hard right and the left channel drop to about a tenth
    cc(&e, 120);
    let (l, r) = stereo_peaks(&mut rt, 12);
    assert!((l - r).abs() < r * 0.05, "the new binding is inert, not anchored at the old binding's value: {l}/{r}");
    e.stop().unwrap();
}

#[test]
fn a_binding_restored_by_undo_is_not_handed_its_former_anchor() {
    // CC 7 armed for the fader (0.9, not yet followed by a controller move), the binding
    // removed, then restored by undo — and the stream rebuilt before the UI's new anchor
    // arrives: the remembered anchor belonged to a binding that ceased to exist
    let (_dir, e, mut rt, _path) = saved_tone();
    e.cc_learn_arm(CC, 0.9, None);
    e.play(0.0);
    let base = peak_of(&mut rt, 20);
    assert!(base > 0.05, "the tone reached the master: {base}");
    e.apply(&[Op::SetCcMaps { maps: vec![] }], false, None).unwrap();
    assert!(e.undo());
    assert_eq!(e.project().cc_maps.len(), 1, "the binding is back");
    let mut rt = e.create_rt(SR, BLOCK);
    e.play(0.0);
    let _ = peak_of(&mut rt, 20);
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    // 120/127 = 0.945 sweeps across the former anchor: it must engage nothing
    cc(&e, 120);
    assert!(
        (level_past_ramp(&mut rt, 10) - base).abs() < base * 0.03,
        "the former anchor was forgotten with the removed binding: the restored one is inert until armed"
    );
    // the UI's undo path arms it: now the crossing takes over
    e.cc_learn_arm(CC, 0.9, Some(e.revision()));
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 120);
    let landed = peak_of(&mut rt, 30);
    assert!((landed - base * 1.69).abs() < base * 0.1, "armed again, the restored binding answers: {landed} vs {}", base * 1.69);
    e.stop().unwrap();
}

#[test]
fn a_reloaded_binding_picks_up_again_from_its_new_anchor() {
    // the knob took the fader over and holds it; the song is opened again: the same binding,
    // but another project — the old glide must stop writing into it, pickup re-arms, and the
    // opened project's own anchor (its fader's position) governs
    let (_dir, e, mut rt, path) = saved_tone();
    e.cc_learn_arm(CC, 0.7937, None);
    e.play(0.0);
    let base = peak_of(&mut rt, 20);
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 110); // the crossing takes over: the knob holds the fader at 0.866 (1.30×)
    let held = peak_of(&mut rt, 30);
    assert!((held - base * 1.30).abs() < base * 0.08, "the knob holds the fader: {held} vs {}", base * 1.30);
    e.open(&path).unwrap();
    // the opened project's load path arms its fader's position (unity)
    e.cc_learn_arm(CC, 0.7937, Some(e.revision()));
    e.play(0.0);
    let fresh = level_past_ramp(&mut rt, 20);
    assert!((fresh - base).abs() < base * 0.03, "the old glide stopped: the fader is the opened project's own: {fresh} vs {base}");
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 70); // 0.551 is below the anchor: pickup was re-armed and refuses
    assert!((level_past_ramp(&mut rt, 10) - base).abs() < base * 0.03, "pickup re-armed against the new anchor");
    cc(&e, 110);
    let landed = peak_of(&mut rt, 30);
    assert!((landed - base * 1.30).abs() < base * 0.08, "the crossing takes over again: {landed} vs {}", base * 1.30);
    e.stop().unwrap();
}

#[test]
fn a_target_moved_between_ccs_and_back_starts_fresh() {
    // CC 7 mid-glide → the target moves to CC 8 → back to CC 7: the old CC 7 state
    // (glide, picked, seen) must be gone, or it would resume over the new learn
    let (e, mut rt) = tone_with_master_cc7(0.8);
    let base = peak_of(&mut rt, 20);
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 110);
    let _ = peak_of(&mut rt, 3);
    let map_on = |cc: u8, id: Id| MidiMap {
        id,
        cc,
        target: AutoTarget::InsertVol { id: 0 },
        min: 0.0,
        max: 1.0,
        enabled: true,
        curve: CcCurve::Linear,
        time_ms: 0,
    };
    e.apply(&[Op::SetCcMaps { maps: vec![map_on(8, 2)] }], false, None).unwrap();
    e.apply(&[Op::SetCcMaps { maps: vec![map_on(7, 3)] }], false, None).unwrap();
    e.cc_learn_arm(CC, 0.8, None);
    let p1 = peak_of(&mut rt, 10);
    let p2 = peak_of(&mut rt, 10);
    assert!((p1 - p2).abs() < p1 * 0.03, "no stale glide resumes: {p1} vs {p2}");
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 55); // sweeps 0.394..0.433: refuses against the fresh 0.8 anchor
    assert!((level_past_ramp(&mut rt, 8) - p1).abs() < p1 * 0.03, "pickup waits for the fresh anchor");
    cc(&e, 110);
    let landed = peak_of(&mut rt, 30);
    assert!((landed - base * 1.30).abs() < base * 0.08, "the fresh binding engages: {landed} vs {}", base * 1.30);
    e.stop().unwrap();
}

#[test]
fn a_landed_value_holds_the_parameter_while_stopped() {
    // the hold is audible while STOPPED through the typing piano: the audition plays
    // through the master insert, whose fader the knob holds at its mapped position
    let dir = tempdir().unwrap();
    let wav = dir.path().join("a440.wav");
    let spec = hound::WavSpec { channels: 1, sample_rate: SR as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    for i in 0..SR as u32 {
        w.write_sample((i as f64 / SR as f64 * 440.0 * std::f64::consts::TAU).sin() as f32 * 0.5).unwrap();
    }
    w.finalize().unwrap();
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let (srcs, ..) = e.import_audio(&[wav], None).unwrap();
    let p = e.project();
    let id = p.next_id;
    let ch = Channel {
        func: Default::default(),
        midi_out: None,
        frozen: false,
        id,
        name: "A440".into(),
        color: "#ffc2de".into(),
        src: ChannelSrc::Sample { source: srcs[0], sampler: SamplerState::default(), slices: vec![], chop: None },
        vol: VOL_UNITY,
        pan: 0.0,
        mute: false,
        solo: false,
        insert: None,
        root: SAMPLE_ROOT,
        group: None,
        harmony_of: None,
    };
    let lim: Vec<Op> = p.inserts[0].fx.iter().map(|f| Op::RemoveFx { fx_id: f.id }).collect();
    e.apply(&[lim.as_slice(), &[Op::PutChannel { channel: ch, index: None }]].concat(), false, None).unwrap();
    e.apply(
        &[Op::SetCcMaps {
            maps: vec![MidiMap {
                id: 1,
                cc: CC,
                target: AutoTarget::InsertVol { id: 0 },
                min: 0.0,
                max: 1.0,
                enabled: true,
                curve: CcCurve::Linear,
                time_ms: 0,
            }],
        }],
        false,
        None,
    )
    .unwrap();
    let mut rt = e.create_rt(SR, BLOCK);
    e.midi_configure(None, true);
    e.cc_learn_arm(CC, 0.8, None);
    // stopped: an audition plays a short note through the unity master
    // (fader_gain(0.7937) = 1.0); its 0.35 s cut means each probe dies by itself
    e.note_audition(id, Some(60), 1.0, None).unwrap();
    let unity = peak_of(&mut rt, 30);
    let _ = peak_of(&mut rt, 80);
    assert!(unity > 0.05, "the audition sounds at unity: {unity}");
    // the knob crosses 0.8 and lands at 0.945: fader_gain = 2·0.945³ ≈ 1.69× the unity key
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 120);
    let _ = peak_of(&mut rt, 30);
    let _ = peak_of(&mut rt, 80);
    e.note_audition(id, Some(60), 1.0, None).unwrap();
    let held = peak_of(&mut rt, 30);
    assert!((held - unity * 1.69).abs() < unity * 0.12, "the stopped hold is audible: {held} vs {} (unity {unity})", unity * 1.69);
}

#[test]
fn a_knob_landed_under_an_envelope_holds_the_fader_once_playback_stops() {
    // while an envelope drives the same fader, a landed knob is silent (the envelope is
    // the last writer of every block) — and the moment playback stops the knob holds the
    // fader. Measured through an audition after Stop, with no further controller event.
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let ch = routed_tone(&e, &wav);
    e.apply(&[Op::SetCcMaps { maps: vec![master_cc7(1)] }], false, None).unwrap();
    let mut rt = e.create_rt(SR, BLOCK);
    e.midi_configure(None, true);
    e.cc_learn_arm(CC, 0.7937, None);
    // stopped and never played: the reference audition through the untouched (unity) fader
    e.note_audition(ch, Some(60), 1.0, None).unwrap();
    let key = peak_of(&mut rt, 30);
    assert!(key > 0.05, "the audition sounds at unity: {key}");
    let _ = peak_of(&mut rt, 80);
    // an envelope rides the master fader at 0.5 through an auto clip across the song
    let clip = e.project().clips.iter().find(|c| c.id == 60).cloned().unwrap();
    e.apply(
        &[
            Op::PutAutomation {
                automation: Automation {
                    id: 70,
                    name: "master ride".into(),
                    color: "#fff".into(),
                    target: AutoTarget::InsertVol { id: 0 },
                    points: vec![AutoPoint { t: 0.0, v: 0.5, ..Default::default() }, AutoPoint { t: 16.0, v: 0.5, ..Default::default() }],
                },
            },
            Op::PutClips { clips: vec![Clip { id: 61, kind: ClipKind::Auto, source: 70, track: 1, start: 0.0, ..clip }] },
        ],
        false,
        None,
    )
    .unwrap();
    e.play(0.0);
    // the fader ramps down to the envelope over its first block (declick): measured past it
    let _ = peak_of(&mut rt, 2);
    let env = peak_of(&mut rt, 20);
    assert!(env < key * 0.6 && env > key * 0.1, "the envelope holds the fader down while playing: {env} vs {key}");
    // the knob crosses the fader's position and lands at 0.866: nothing moves while the
    // envelope drives
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 110);
    let under = peak_of(&mut rt, 40);
    assert!((under - env).abs() < env * 0.06, "the envelope wins over the landed knob while playing: {under} vs {env}");
    // Stop: the envelope stops writing, and the knob's landed value is what sounds —
    // fader_gain(0.866) = 2·0.866³ ≈ 1.30× the unity key
    e.stop().unwrap();
    let _ = peak_of(&mut rt, 120);
    e.note_audition(ch, Some(60), 1.0, None).unwrap();
    let held = peak_of(&mut rt, 30);
    assert!(
        (held - key * 1.30).abs() < key * 0.12,
        "the landed knob holds the fader once playback stops: {held} vs {} (unity {key})",
        key * 1.30
    );
}

#[test]
fn migrate_drops_reserved_maps_and_repairs_the_id_counter() {
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let mut v = serde_json::to_value(e.project()).unwrap();
    // a hand-edited file: the pedal bound to a parameter, and a binding whose id the
    // project's counter never reached
    v["ccMaps"] = serde_json::json!([
        { "id": 70, "cc": 64, "target": { "kind": "insertVol", "id": 0 }, "min": 0.0, "max": 1.0, "enabled": true },
        { "id": 900, "cc": 7, "target": { "kind": "insertVol", "id": 0 }, "min": 0.0, "max": 1.0, "enabled": true }
    ]);
    let mut p = Project::from_json(v).unwrap();
    p.migrate();
    assert_eq!(p.cc_maps.len(), 1, "the reserved CC is dropped (a later learn must pass the op)");
    assert_eq!(p.cc_maps[0].cc, 7);
    assert!(p.next_id > 900, "the counter moves past the retained map's id: {}", p.next_id);
    // and a learn commit on the migrated project is accepted (the reserved map would have
    // poisoned the whole list)
    let e2 = Engine::new(p, Arc::new(NoPlugins));
    e2.apply(
        &[Op::SetCcMaps {
            maps: vec![
                MidiMap {
                    id: 900,
                    cc: 7,
                    target: AutoTarget::InsertVol { id: 0 },
                    min: 0.0,
                    max: 1.0,
                    enabled: true,
                    curve: CcCurve::Linear,
                    time_ms: 0,
                },
                MidiMap {
                    id: 901,
                    cc: 8,
                    target: AutoTarget::InsertPan { id: 0 },
                    min: 0.0,
                    max: 1.0,
                    enabled: true,
                    curve: CcCurve::Linear,
                    time_ms: 0,
                },
            ],
        }],
        false,
        None,
    )
    .unwrap();
    assert_eq!(e2.project().cc_maps.len(), 2, "the learn lands on the migrated project");
}

#[test]
fn a_disabled_map_is_inert_and_the_op_validates_the_bindings() {
    let (e, mut rt) = tone_with_master_cc7(0.7937);
    // disable the map: the same controller now does nothing
    e.apply(
        &[Op::SetCcMaps {
            maps: vec![MidiMap {
                id: 1,
                cc: CC,
                target: AutoTarget::InsertVol { id: 0 },
                min: 0.0,
                max: 1.0,
                enabled: false,
                curve: CcCurve::Linear,
                time_ms: 0,
            }],
        }],
        false,
        None,
    )
    .unwrap();
    let base = peak_of(&mut rt, 20);
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 110);
    assert!((level_past_ramp(&mut rt, 16) - base).abs() < base * 0.03, "a disabled map never drives");
    e.stop().unwrap();

    // op validation: reserved CCs and the map count are refused; ranges clamp; one map per CC
    let mk = |cc: u8, target: AutoTarget| MidiMap {
        id: cc as Id + 10,
        cc,
        target,
        min: 0.0,
        max: 1.0,
        enabled: true,
        curve: CcCurve::Linear,
        time_ms: 0,
    };
    let err = e.apply(&[Op::SetCcMaps { maps: vec![mk(64, AutoTarget::InsertVol { id: 0 })] }], false, None).unwrap_err();
    assert!(err.to_string().contains("reserved"), "the pedal CC is refused: {err}");
    let many: Vec<MidiMap> = (0u8..=127).filter(|c| !RESERVED_CCS.contains(c)).map(|c| mk(c, AutoTarget::InsertVol { id: 0 })).collect();
    assert_eq!(many.len(), 124);
    // the cap counts the raw list (like the tempo op's): 124 legal + 5 repeats = refused
    // before the per-CC dedupe collapses them
    let err = e
        .apply(
            &[Op::SetCcMaps { maps: many.into_iter().chain((0..5).map(|_| mk(CC, AutoTarget::InsertPan { id: 0 }))).collect() }],
            false,
            None,
        )
        .unwrap_err();
    assert!(err.to_string().contains("at most"), "over the cap refused: {err}");
    // a CC beyond 127 is refused (parse can never produce one; project data must not
    // reach the audio thread's 128-slot per-CC state)
    let err = e.apply(&[Op::SetCcMaps { maps: vec![mk(200, AutoTarget::InsertVol { id: 0 })] }], false, None).unwrap_err();
    assert!(err.to_string().contains("out of range"), "cc > 127 refused: {err}");
    // a non-finite endpoint reads as the default full range (clamp passes NaN through)
    e.apply(
        &[Op::SetCcMaps {
            maps: vec![MidiMap {
                id: 120,
                cc: CC,
                target: AutoTarget::InsertVol { id: 0 },
                min: f32::NAN,
                max: f32::INFINITY,
                enabled: true,
                curve: CcCurve::Linear,
                time_ms: 0,
            }],
        }],
        false,
        None,
    )
    .unwrap();
    let nan_maps = e.project().cc_maps.clone();
    assert_eq!(nan_maps.len(), 1);
    assert_eq!((nan_maps[0].min, nan_maps[0].max), (0.0, 1.0), "NaN/∞ normalize to the full range");
    e.apply(
        &[Op::SetCcMaps {
            maps: vec![
                mk(CC, AutoTarget::InsertVol { id: 0 }),
                MidiMap {
                    id: 99,
                    cc: CC,
                    target: AutoTarget::InsertPan { id: 0 },
                    min: 0.8,
                    max: 0.2,
                    enabled: true,
                    curve: CcCurve::Linear,
                    time_ms: 0,
                },
            ],
        }],
        false,
        None,
    )
    .unwrap();
    let maps = &e.project().cc_maps;
    assert_eq!(maps.len(), 1, "a repeated CC replaces (the learn moves a binding)");
    assert_eq!(maps[0].target, AutoTarget::InsertPan { id: 0 }, "the last map for a CC wins");
    assert_eq!((maps[0].min, maps[0].max), (0.8, 0.2), "an inverted range is kept (the manager's swap)");
    // undo walks back every binding change (the disable set, then the learned one)
    while e.undo() {}
    assert!(e.project().cc_maps.is_empty(), "undo clears the bindings");
}

#[test]
fn bindings_survive_a_save_and_load_and_migrate_dedupes_a_hand_edited_file() {
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    e.apply(
        &[Op::SetCcMaps {
            maps: vec![
                MidiMap {
                    id: 1,
                    cc: 7,
                    target: AutoTarget::InsertVol { id: 0 },
                    min: 0.0,
                    max: 1.0,
                    enabled: true,
                    curve: CcCurve::Linear,
                    time_ms: 0,
                },
                MidiMap {
                    id: 2,
                    cc: 10,
                    target: AutoTarget::Mix { fx_id: 5 },
                    min: 0.0,
                    max: 1.0,
                    enabled: true,
                    curve: CcCurve::Linear,
                    time_ms: 0,
                },
            ],
        }],
        false,
        None,
    )
    .unwrap();
    let mut v = serde_json::to_value(e.project()).unwrap();
    // a hand-edited file: a repeated CC (last wins), an out-of-range range and a CC
    // number no device can send (migrate drops it — a file is data, nothing refuses)
    v["ccMaps"].as_array_mut().unwrap().push(serde_json::json!({
        "id": 3, "cc": 7, "target": { "kind": "insertPan", "id": 0 }, "min": -3.0, "max": 5.0, "enabled": true
    }));
    v["ccMaps"].as_array_mut().unwrap().push(serde_json::json!({
        "id": 4, "cc": 200, "target": { "kind": "insertVol", "id": 0 }, "min": 0.9, "max": 0.1, "enabled": true
    }));
    let mut p = Project::from_json(v).unwrap();
    p.migrate();
    assert_eq!(p.cc_maps.len(), 2, "one map per CC after migrate; cc 200 is dropped");
    assert_eq!(p.cc_maps.iter().find(|m| m.cc == 7).unwrap().target, AutoTarget::InsertPan { id: 0 });
    let kept = p.cc_maps.iter().find(|m| m.cc == 7).unwrap();
    assert_eq!((kept.min, kept.max), (0.0, 1.0), "out-of-range endpoints clamp into 0..1");
    let cc10 = p.cc_maps.iter().find(|m| m.cc == 10).unwrap();
    assert_eq!((cc10.min, cc10.max), (0.0, 1.0), "the stored full range stays");
    assert!(p.cc_maps.iter().all(|m| m.cc <= 127), "no out-of-range CC survives migrate");
    assert_eq!(p.version, PROJECT_VERSION, "the loaded file carries the current format");
}

/// An inverted range (min > max, the mappings manager's swap) turns a rising controller
/// sweep into a falling fader: the pickup must cross in value space, not follow the
/// hardware's direction of travel — and the picked binding tracks both ways afterwards.
#[test]
fn an_inverted_range_drives_the_fader_down_as_the_controller_rises() {
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let channel = routed_tone(&e, &wav);
    // the rig's note is 8 steps (2 beats): this journey sweeps well past it, so the
    // pattern holds one long note instead and every phase has audio under it
    let mut pat = e.project().patterns.iter().find(|p| p.id == 50).unwrap().clone();
    pat.notes = vec![Note::new(channel, 0.0, 60.0, None)];
    e.apply(&[Op::PutPattern { pattern: pat }], false, None).unwrap();
    // CC 7 inverted on the master fader: raw 0 → fader 0.8, raw 127 → fader 0
    e.apply(
        &[Op::SetCcMaps {
            maps: vec![MidiMap {
                id: 1,
                cc: CC,
                target: AutoTarget::InsertVol { id: 0 },
                min: 0.8,
                max: 0.0,
                enabled: true,
                curve: CcCurve::Linear,
                time_ms: 0,
            }],
        }],
        false,
        None,
    )
    .unwrap();
    let mut rt = e.create_rt(SR, BLOCK);
    e.midi_configure(None, true);
    e.cc_learn_arm(CC, 0.4, None);
    e.play(0.0);
    let base = peak_of(&mut rt, 20);
    assert!(base > 0.05);
    // raw 30 sits above the anchor in value space (0.8 − 0.8·30/127 ≈ 0.61): a move to 90
    // sweeps across 0.4 from above — the crossing a direction-gated rule would refuse
    cc(&e, 30);
    let _ = peak_of(&mut rt, 4);
    assert!(level_past_ramp(&mut rt, 8) > base * 0.3, "not picked up below the crossing");
    cc(&e, 90);
    let low = level_past_ramp(&mut rt, 60);
    assert!(low < base * 0.4, "a rising controller drove the fader down: {low} vs {base}");
    // sweeping the hardware back down hands the range upward again
    cc(&e, 30);
    let _ = peak_of(&mut rt, 60);
    let up = level_past_ramp(&mut rt, 20);
    assert!(up > low * 3.0, "a falling controller drove the fader back up: {up} vs {low}");
    // raw 127 is the bottom of the inverted fader: silence (the top of the travel)
    cc(&e, 127);
    let _ = peak_of(&mut rt, 2);
    let _ = peak_of(&mut rt, 60); // the glide and its declick land
    assert!(level_past_ramp(&mut rt, 20) < 1e-5, "the top of the travel is silence");
}

#[test]
fn a_manual_master_fader_edit_releases_midi_until_it_crosses_the_new_value() {
    let (e, mut rt) = tone_with_master_cc7(0.8);
    let base = peak_of(&mut rt, 20);
    assert!(base > 0.05);
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 110);
    let _ = peak_of(&mut rt, 60);
    assert!(peak_of(&mut rt, 8) > base * 1.15, "MIDI took over");

    let mut master = e.project().inserts[0].clone();
    master.vol = 0.0;
    e.apply(&[Op::PutInsert { insert: master }], false, None).unwrap();
    let muted = level_past_ramp(&mut rt, 8);
    assert!(muted < 1e-4, "a Master fader set to zero still outputs {muted}");
    cc(&e, 100);
    assert!(level_past_ramp(&mut rt, 8) < 1e-4, "the knob has not reached zero");
    cc(&e, 0);
    cc(&e, 120);
    let _ = peak_of(&mut rt, 40);
    assert!(peak_of(&mut rt, 8) > base * 1.15, "MIDI can pick up again");
}

#[test]
fn clip_midi_pickup_survives_inserting_an_earlier_clip() {
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let channel = routed_tone(&e, &wav);
    let p = e.project();
    let ChannelSrc::Sample { source, .. } = p.channels.iter().find(|c| c.id == channel).unwrap().src else {
        panic!("expected sample channel");
    };
    let original = &p.clips[0];
    let earlier = Clip { id: 61, start: 0.0, len: 1.0, ..original.clone() };
    let clip = Clip { kind: ClipKind::Audio, source, start: 4.0, len: 2.0, ..original.clone() };
    let map = MidiMap { target: AutoTarget::ClipGain { id: clip.id }, ..master_cc7(62) };
    e.apply(&[Op::PutClips { clips: vec![clip] }, Op::SetCcMaps { maps: vec![map] }], false, None).unwrap();
    let mut rt = e.create_rt(SR, BLOCK);
    e.midi_configure(None, true);
    e.cc_learn_arm(CC, 2.0 / 3.0, None);
    e.play(4.1);
    let base = peak_of(&mut rt, 20);
    assert!(base > 0.05);
    e.apply(&[Op::PutClips { clips: vec![earlier] }], false, None).unwrap();
    e.play(4.1);
    assert!((peak_of(&mut rt, 20) - base).abs() < base * 0.1);
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 110);
    let _ = peak_of(&mut rt, 20);
    let moved = peak_of(&mut rt, 8);
    assert!(moved > base * 1.30, "the CC should still control clip gain: {moved} vs {base}");
}

#[test]
fn removing_an_insert_before_the_linked_fader_keeps_midi_on_the_same_insert() {
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let channel = routed_tone(&e, &wav);
    let p = e.project();
    let preceding = p.inserts[1].id;
    let linked = p.inserts[2].id;
    let mut ch = p.channels.iter().find(|c| c.id == channel).unwrap().clone();
    ch.insert = Some(linked);
    let map = MidiMap { target: AutoTarget::InsertVol { id: linked }, ..master_cc7(101) };
    e.apply(&[Op::PutChannel { channel: ch, index: None }, Op::SetCcMaps { maps: vec![map] }], false, None).unwrap();
    let mut rt = e.create_rt(SR, BLOCK);
    e.midi_configure(None, true);
    e.cc_learn_arm(CC, p.inserts[2].vol, None);
    e.play(0.0);
    let base = peak_of(&mut rt, 20);
    assert!(base > 0.05);
    e.apply(&[Op::RemoveInsert { id: preceding }], false, None).unwrap();
    e.play(0.0);
    let _ = peak_of(&mut rt, 20);
    cc(&e, 10);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 126);
    let _ = peak_of(&mut rt, 40);
    let moved = peak_of(&mut rt, 8);
    assert!(moved > base * 1.15, "the linked insert should still respond: {moved} vs {base}");
}

// ---- the controller moves the real parameter (project, undo, save, removal) ----

#[test]
fn a_controller_move_lands_in_the_project_as_one_undo_step() {
    let (e, mut rt) = tone_with_master_cc7(VOL_UNITY);
    let base = peak_of(&mut rt, 20);
    let undo_before = e.state().undo_label;
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 110);
    let _ = peak_of(&mut rt, 20);
    cc(&e, 115);
    let _ = peak_of(&mut rt, 60);
    e.flush_midi_cc();
    // the fader on screen (the project) sits where the controller put it: 115/127
    let vol = e.project().inserts[0].vol;
    assert!((vol - 115.0 / 127.0).abs() < 0.01, "the project follows the controller: {vol}");
    let st = e.state();
    assert!(st.dirty, "the move is an unsaved change");
    assert_eq!(st.undo_label.as_deref(), Some("MIDI controller"), "one undo step for the burst");
    // the controller's own commit did not release the pickup: the next move glides at once
    cc(&e, 100);
    let _ = peak_of(&mut rt, 60);
    e.flush_midi_cc();
    let vol2 = e.project().inserts[0].vol;
    assert!((vol2 - 100.0 / 127.0).abs() < 0.01, "still picked up after a commit: {vol2}");
    // undo walks the bursts back: the second, then the first — the audio follows the project
    assert!(e.undo());
    assert!((e.project().inserts[0].vol - vol).abs() < 1e-6, "undo takes back the last burst");
    assert!(e.undo());
    assert_eq!(e.project().inserts[0].vol, VOL_UNITY);
    assert_eq!(e.state().undo_label, undo_before, "two bursts, two steps");
    let back = level_past_ramp(&mut rt, 10);
    assert!((back - base).abs() < base * 0.03, "after undo the audio plays the project again: {back} vs {base}");
    e.stop().unwrap();
}

#[test]
fn a_save_writes_the_value_the_controller_left() {
    let (dir, e, mut rt, path) = saved_tone();
    e.cc_learn_arm(CC, VOL_UNITY, None);
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 120);
    let _ = peak_of(&mut rt, 60);
    // no explicit flush: Save commits what landed
    e.save(&path).unwrap();
    let saved = Engine::new(Project::routed(), Arc::new(NoPlugins));
    saved.open(&path).unwrap();
    let vol = saved.project().inserts[0].vol;
    assert!((vol - 120.0 / 127.0).abs() < 0.01, "the file holds the controller's value: {vol}");
    drop(dir);
}

#[test]
fn removing_a_binding_mid_glide_leaves_project_and_audio_agreeing() {
    let (e, mut rt) = tone_with_master_cc7(VOL_UNITY);
    let base = peak_of(&mut rt, 20);
    cc(&e, 40);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 120);
    let _ = peak_of(&mut rt, 2); // mid-glide
    e.apply(&[Op::SetCcMaps { maps: vec![] }], false, None).unwrap();
    let _ = peak_of(&mut rt, 30);
    let vol = e.project().inserts[0].vol;
    let heard = peak_of(&mut rt, 10);
    let expect = base * fader_gain(vol) / fader_gain(VOL_UNITY);
    assert!((heard - expect).abs() < expect * 0.02, "what plays is the project's fader: {heard} vs {expect} (vol {vol})");
    // and undoing the removal does not make them part either
    assert!(e.undo());
    let _ = peak_of(&mut rt, 4);
    let vol = e.project().inserts[0].vol;
    let heard = peak_of(&mut rt, 10);
    let expect = base * fader_gain(vol) / fader_gain(VOL_UNITY);
    assert!((heard - expect).abs() < expect * 0.02, "after undo: {heard} vs {expect}");
    e.stop().unwrap();
}

// ---- hosted plugin parameters ----

/// Counts what the audio thread tells a hosted plugin's parameter.
struct ParamProbe {
    writes: Arc<std::sync::atomic::AtomicUsize>,
}
impl Processor for ParamProbe {
    fn prepare(&mut self, _sample_rate: f32, _max_block: usize) {}
    fn process(&mut self, _l: &mut [f32], _r: &mut [f32], _ctx: &ProcessCtx) {}
    fn set_plugin_param(&mut self, _param_id: u32, _normalized: f32) {
        self.writes.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

struct ProbeFactory {
    writes: Arc<std::sync::atomic::AtomicUsize>,
}
impl PluginFactory for ProbeFactory {
    fn create(&self, _fx_id: Id, _p: &PluginRef, _sr: f32, _max_block: usize, _live: bool) -> Result<Box<dyn Processor>, String> {
        Ok(Box::new(ParamProbe { writes: self.writes.clone() }))
    }
    fn has_plugin_param(&self, _fx_id: Id, _param_id: u32) -> bool {
        true
    }
}

#[test]
fn a_plugin_parameter_is_sent_only_on_change_and_a_manual_edit_releases_it() {
    use std::sync::atomic::Ordering::Relaxed;
    let writes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let e = Engine::new(Project::routed(), Arc::new(ProbeFactory { writes: writes.clone() }));
    let mut rt = e.create_rt(SR, BLOCK);
    let ins = e.project().inserts[0].id;
    let mut fx = catalog::new_fx(7100, FxKind::Plugin, 120.0);
    fx.plugin = Some(PluginRef {
        format: "vst3".into(),
        path: "/x.vst3".into(),
        cid: "probe".into(),
        name: "Probe".into(),
        vendor: "Test".into(),
        state: None,
    });
    e.apply(&[Op::PutFx { insert_id: ins, fx, index: None }], false, None).unwrap();
    let target = AutoTarget::Plugin { fx_id: 7100, param_id: 3 };
    e.apply(
        &[Op::SetCcMaps {
            maps: vec![MidiMap { id: 1, cc: CC, target, min: 0.0, max: 1.0, enabled: true, curve: CcCurve::Linear, time_ms: 0 }],
        }],
        false,
        None,
    )
    .unwrap();
    e.midi_configure(None, true);
    e.cc_learn_arm(CC, 0.5, None);
    cc(&e, 40);
    let _ = peak_of(&mut rt, 4);
    cc(&e, 100); // crosses 0.5: picks up and glides to 0.787
    let _ = peak_of(&mut rt, 80);
    let landed = writes.load(Relaxed);
    assert!(landed > 0, "the glide reached the plugin");
    let _ = peak_of(&mut rt, 40);
    assert_eq!(writes.load(Relaxed), landed, "a held value is not resent every block");
    // a hand on the parameter (the generic slider) lets the controller go
    e.plugin_param_manual(7100, 3, 0.2);
    let _ = peak_of(&mut rt, 4);
    let after_edit = writes.load(Relaxed);
    cc(&e, 101); // above the edited 0.2 and moving away from it: no crossing, no write
    let _ = peak_of(&mut rt, 20);
    assert_eq!(writes.load(Relaxed), after_edit, "the manual value stays");
    // crossing the edited value picks it up again
    cc(&e, 10);
    let _ = peak_of(&mut rt, 20);
    assert!(writes.load(Relaxed) > after_edit, "pickup at the manual value");
}

#[test]
fn a_controller_narrows_an_inserts_stereo_width_to_mono() {
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let ch = routed_tone(&e, &wav);
    // the tone hard left: all of it is stereo image (side), which the width scales
    let mut c = e.project().channels.iter().find(|c| c.id == ch).unwrap().clone();
    c.pan = -1.0;
    let width = MidiMap {
        id: 1,
        cc: CC,
        target: AutoTarget::InsertWidth { id: 0 },
        min: 0.0,
        max: 1.0,
        enabled: true,
        curve: CcCurve::Linear,
        time_ms: 0,
    };
    e.apply(&[Op::PutChannel { channel: c, index: None }, Op::SetCcMaps { maps: vec![width] }], false, None).unwrap();
    let mut rt = e.create_rt(SR, BLOCK);
    e.midi_configure(None, true);
    // the width sits at 100 % (normalized 0.5)
    e.cc_learn_arm(CC, 0.5, None);
    e.play(0.0);
    let (l, r) = stereo_peaks(&mut rt, 20);
    assert!(l > 0.05 && r < l * 0.05, "hard left at 100 %: {l} / {r}");
    // crossing 0.5 from above picks the width up; the controller then pulls it to mono
    cc(&e, 70);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 0);
    let _ = peak_of(&mut rt, 60);
    let (l, r) = stereo_peaks(&mut rt, 20);
    assert!(r > 0.02 && (l - r).abs() < l * 0.03, "mono: both sides alike: {l} / {r}");
    e.flush_midi_cc();
    let w = e.project().inserts[0].width;
    assert!(w.abs() < 0.01, "the project's width follows the controller: {w}");
    assert_eq!(e.state().undo_label.as_deref(), Some("MIDI controller"));
    e.stop().unwrap();
}
