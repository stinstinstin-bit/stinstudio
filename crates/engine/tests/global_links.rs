//! Global MIDI links: the app-level bindings that survive projects (`set_global_cc_maps`,
//! persisted by the app layer beside `settings.json`). A project's own map shadows the
//! global one on the same CC until it is gone (FL: project links win); the selected-channel
//! targets follow the UI's selection, and without one they stay dormant. An offline render
//! never sees them — a render has no controller.

use std::sync::Arc;
use tempfile::tempdir;
use wave_engine::*;

const SR: f32 = 48000.0;
const BLOCK: usize = 256;
const CC: u8 = 20;

/// One CC 20 binding on `target`, full range, no smoothing.
fn map_on(id: Id, target: AutoTarget) -> MidiMap {
    MidiMap { id, cc: CC, target, min: 0.0, max: 1.0, enabled: true, curve: CcCurve::Linear, time_ms: 0 }
}

/// An 8 s 440 Hz tone (peak 0.5) as `a440.wav` in `dir` — long enough that the pan slot's
/// own slow ramp still has signal inside the settle windows.
fn a440_wav(dir: &std::path::Path) -> std::path::PathBuf {
    let wav = dir.join("a440.wav");
    let spec = hound::WavSpec { channels: 1, sample_rate: SR as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    for i in 0..(8.0 * SR) as u32 {
        w.write_sample((i as f64 / SR as f64 * 440.0 * std::f64::consts::TAU).sin() as f32 * 0.5).unwrap();
    }
    w.finalize().unwrap();
    wav
}

fn channel(id: Id, name: &str, pan: f32, src: ChannelSrc) -> Channel {
    Channel {
        func: Default::default(),
        midi_out: None,
        frozen: false,
        id,
        name: name.into(),
        color: "#ffc2de".into(),
        src,
        vol: VOL_UNITY,
        pan,
        mute: false,
        solo: false,
        insert: None,
        root: SAMPLE_ROOT,
        group: None,
        harmony_of: None,
    }
}

fn sample_source(srcs: &[Id], sampler: SamplerState) -> ChannelSrc {
    ChannelSrc::Sample { source: srcs[0], sampler, slices: vec![], chop: None }
}

/// A routed song with two tone channels (A hard left, B hard right, `SamplerState`s) and a
/// 16-beat pattern clip of both on track 0. Returns the two channel ids.
fn routed_pair(e: &Engine, wav: &std::path::Path) -> (Id, Id) {
    let (srcs, ..) = e.import_audio(&[wav.to_path_buf()], None).unwrap();
    let p = e.project();
    let (a, b) = (p.next_id, p.next_id + 1);
    let pat = Pattern {
        id: 50,
        name: "tone".into(),
        color: "#fff".into(),
        len: 16.0,
        min_len: 16.0,
        bar: 4.0,
        notes: vec![Note::new(a, 0.0, 16.0, None), Note::new(b, 0.0, 16.0, None)],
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
            &[
                Op::PutChannel { channel: channel(a, "A", -1.0, sample_source(&srcs, SamplerState::default())), index: None },
                Op::PutChannel { channel: channel(b, "B", 1.0, sample_source(&srcs, SamplerState::default())), index: None },
                Op::PutPattern { pattern: pat },
                Op::PutClips { clips: vec![clip] },
            ],
        ]
        .concat(),
        false,
        None,
    )
    .unwrap();
    (a, b)
}

/// The routed pair with a global CC 20 binding already set. Returns the engine and the
/// live stream (the transport plays; the audition of the pattern clip is the sound).
fn pair_with_global(e_map: MidiMap) -> (Arc<Engine>, Rt, Id, Id) {
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let (a, b) = routed_pair(&e, &wav);
    e.set_global_cc_maps(vec![e_map]).unwrap();
    let rt = e.create_rt(SR, BLOCK);
    e.midi_configure(None, true);
    e.play(0.0);
    std::mem::forget(dir); // the tone lives in it; the render reads it on every block
    (e, rt, a, b)
}

/// The loudest sample of the next `blocks` output blocks, per channel.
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

/// The loudest sample of the next `blocks` output blocks.
fn peak_of(rt: &mut Rt, blocks: usize) -> f32 {
    let (l, r) = stereo_peaks(rt, blocks);
    l.max(r)
}

/// One controller move on the test CC.
fn cc(e: &Engine, val: u8) {
    e.midi_event(midi::MidiMsg::Controller { ch: 0, cc: CC, value: val });
}

#[test]
fn a_global_link_drives_the_master_fader() {
    let (e, mut rt, ..) = pair_with_global(map_on(1, AutoTarget::InsertVol { id: 0 }));
    let base = peak_of(&mut rt, 20);
    assert!(base > 0.05, "the tone reached the master: {base}");
    e.cc_learn_arm(CC, 0.8, None);
    // first event arms the controller's direction, the second crosses the anchor and the
    // glide lands the master fader at the top of its travel: louder than unity
    cc(&e, 100);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 127);
    let loud = peak_of(&mut rt, 40);
    assert!(loud > base * 1.3, "the global link drove the master volume up: {base} -> {loud}");
}

#[test]
fn a_project_link_shadows_the_global_one_until_it_is_gone() {
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let (a, _) = routed_pair(&e, &wav);
    e.set_global_cc_maps(vec![map_on(1, AutoTarget::InsertVol { id: 0 })]).unwrap();
    // the project binds the same CC to the master's pan: it wins, the global fader waits
    e.apply(&[Op::SetCcMaps { maps: vec![map_on(2, AutoTarget::InsertPan { id: 0 })] }], false, None).unwrap();
    let mut rt = e.create_rt(SR, BLOCK);
    e.midi_configure(None, true);
    e.play(0.0);
    e.cc_learn_arm(CC, 0.5, None);
    cc(&e, 60);
    let _ = stereo_peaks(&mut rt, 6);
    cc(&e, 127);
    // let the glide and the slot's own declick ramp settle before reading the steady state
    let _ = stereo_peaks(&mut rt, 80);
    let (l, r) = stereo_peaks(&mut rt, 40);
    assert!(r > l * 2.0, "the project's pan binding drove, not the global fader: {l} vs {r}");
    let _ = a;
    // the project link is gone: the global fader takes the CC back — the pan glides home
    // and the volume rises past unity (the fader's cubic law doubles the gain at 1.0)
    e.apply(&[Op::SetCcMaps { maps: vec![] }], false, None).unwrap();
    e.cc_learn_arm(CC, 0.5, None);
    cc(&e, 60);
    let _ = stereo_peaks(&mut rt, 6);
    cc(&e, 127);
    let _ = stereo_peaks(&mut rt, 80);
    let (l, r) = stereo_peaks(&mut rt, 40);
    // the volume binding drove past unity (the fader's cubic law doubles the gain at 1.0);
    // the pan KEEPS the value the controller wrote into the project during its link —
    // unlinking must not undo the twists the knob made
    assert!(r > 0.9, "the global fader took over and drove past unity: {r}");
    assert!(l < r * 0.5, "the written pan survives the unlink: {l} vs {r}");
    std::mem::forget(dir);
}

#[test]
fn a_selection_change_hands_the_binding_to_the_new_channel() {
    let (e, mut rt, a, b) = pair_with_global(map_on(1, AutoTarget::SelChanVol));
    let base = peak_of(&mut rt, 20);
    assert!(base > 0.05, "the tone reached the master: {base}");
    e.set_selected_channel(Some(a));
    e.cc_learn_arm(CC, 0.8, None);
    cc(&e, 100);
    let _ = stereo_peaks(&mut rt, 6);
    cc(&e, 127);
    let (l, r) = stereo_peaks(&mut rt, 40);
    assert!(l > r * 1.5, "the selected channel A (left) swept up: {l} vs {r}");
    // the selection moves to B: the binding hands over INERT — the old channel's glide and
    // anchor must not fire on the new one, so B keeps its own value until the controller
    // crosses it (FL pickup), then rises
    e.set_selected_channel(Some(b));
    let (_, r2) = stereo_peaks(&mut rt, 40);
    assert!(r2 < base * 1.15, "B keeps its own value across the hand-over: {r2} vs base {base}");
    // arm at B's own position (its fader is 0.25) and cross it: the last raw was 1.0, so
    // 1.0 -> 0.866 travels down through 0.25 and the pickup engages
    e.cc_learn_arm(CC, 0.25, None);
    cc(&e, 20); // the first step after an anchor only records the direction reference — below it
    let _ = stereo_peaks(&mut rt, 6);
    cc(&e, 127); // rising through 0.25 crosses the parameter: the pickup engages
    let (_, r3) = stereo_peaks(&mut rt, 60);
    assert!(r3 > base * 1.2, "B picked up from its own crossing and rose: {r3} vs base {base}");
    let _ = (r2, a);
}

#[test]
fn without_a_selection_a_selected_channel_binding_is_dormant() {
    let (e, mut rt, ..) = pair_with_global(map_on(1, AutoTarget::SelChanVol));
    let base = peak_of(&mut rt, 20);
    assert!(base > 0.05, "the tone reached the master: {base}");
    e.cc_learn_arm(CC, 0.8, None);
    cc(&e, 100);
    let _ = peak_of(&mut rt, 6);
    cc(&e, 127);
    let after = peak_of(&mut rt, 40);
    assert!((after - base).abs() < base * 0.1, "no selection: the binding must move nothing: {base} -> {after}");
}

#[test]
fn a_disabled_project_link_releases_the_cc_to_its_global_twin() {
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    routed_pair(&e, &wav);
    e.set_global_cc_maps(vec![map_on(1, AutoTarget::InsertVol { id: 0 })]).unwrap();
    let mut off = map_on(2, AutoTarget::InsertPan { id: 0 });
    off.enabled = false;
    e.apply(&[Op::SetCcMaps { maps: vec![off] }], false, None).unwrap();
    let mut rt = e.create_rt(SR, BLOCK);
    e.midi_configure(None, true);
    e.play(0.0);
    // the baseline: the global fader must drive the volume PAST unity, not merely leave the
    // tone audible (a blocked global map would keep both channels centred and unchanged)
    let base = peak_of(&mut rt, 20);
    assert!(base > 0.05, "the tone plays: {base}");
    e.cc_learn_arm(CC, 0.8, None);
    cc(&e, 100);
    let _ = stereo_peaks(&mut rt, 6);
    cc(&e, 127);
    let (l, r) = stereo_peaks(&mut rt, 40);
    assert!((l - r).abs() < (l + r) * 0.3, "pan must stay centred: {l} vs {r}");
    let loud = l.max(r);
    assert!(loud > base * 1.3, "the global fader drove past unity: {base} -> {loud}");
    std::mem::forget(dir);
}

#[test]
fn a_global_batch_refuses_a_project_scoped_target() {
    let (e, mut rt, a, _) = pair_with_global(map_on(1, AutoTarget::SelChanVol));
    assert_eq!(e.global_cc_maps().len(), 1, "the legal map is in");
    let err = e.set_global_cc_maps(vec![map_on(1, AutoTarget::SelChanVol), map_on(2, AutoTarget::ChanVol { id: a })]).unwrap_err();
    assert!(err.contains("cannot be a global link"), "{err}");
    assert_eq!(e.global_cc_maps().len(), 1, "a refused batch leaves the list as it was");
    let _ = peak_of(&mut rt, 4);
}

#[test]
fn a_selected_channel_target_cannot_live_in_a_project_file() {
    let dir = tempdir().unwrap();
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let mut p = e.project();
    p.cc_maps.push(MidiMap {
        id: 1,
        cc: CC,
        target: AutoTarget::SelChanVol,
        min: 0.0,
        max: 1.0,
        enabled: true,
        curve: CcCurve::Linear,
        time_ms: 0,
    });
    let path = dir.path().join("song.synkopa");
    std::fs::write(&path, serde_json::to_string(&p).unwrap()).unwrap();
    e.open(&path).unwrap();
    assert!(e.project().cc_maps.is_empty(), "migrate drops the global-only target from a file");
}

#[test]
fn normalize_cc_maps_clamps_like_migrate_and_drops_bad_ccs() {
    use wave_engine::normalize_cc_maps;
    let maps = vec![
        MidiMap {
            id: 1,
            cc: 7,
            target: AutoTarget::InsertVol { id: 0 },
            min: f32::NAN,
            max: 5.0,
            enabled: true,
            curve: CcCurve::Linear,
            time_ms: 99_999,
        },
        MidiMap {
            id: 2,
            cc: 64,
            target: AutoTarget::InsertVol { id: 0 },
            min: 0.0,
            max: 1.0,
            enabled: true,
            curve: CcCurve::Linear,
            time_ms: 0,
        },
        MidiMap {
            id: 3,
            cc: 7,
            target: AutoTarget::InsertVol { id: 0 },
            min: -3.0,
            max: 1.0,
            enabled: true,
            curve: CcCurve::Linear,
            time_ms: 40,
        },
    ];
    let out = normalize_cc_maps(maps);
    assert_eq!(out.len(), 1, "reserved CC drops, the repeat replaces: {out:?}");
    // the surviving map is the last one on its CC: its own endpoints clamp, its own time cap
    assert_eq!((out[0].min, out[0].max, out[0].time_ms), (0.0, 1.0, 40));
}

#[test]
fn a_dormant_selected_channel_link_does_not_engage_from_the_stale_anchor() {
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let (a, b) = routed_pair(&e, &wav);
    e.set_global_cc_maps(vec![map_on(1, AutoTarget::SelChanVol)]).unwrap();
    // B sits well below unity: engaging on it must move it, refusing must leave it
    let p = e.project();
    let mut low = p.channels.iter().find(|c| c.id == b).cloned().unwrap();
    low.vol = 0.25;
    e.apply(&[Op::PutChannel { channel: low, index: None }], false, None).unwrap();
    let mut rt = e.create_rt(SR, BLOCK);
    e.midi_configure(None, true);
    e.play(0.0);
    // A (left) is selected: the link engages upward past the anchor and A sweeps to the top
    e.set_selected_channel(Some(a));
    e.cc_learn_arm(CC, 0.8, None);
    cc(&e, 100);
    let _ = stereo_peaks(&mut rt, 6);
    cc(&e, 127);
    let _ = stereo_peaks(&mut rt, 60);
    // dormancy: no selection — nothing may move
    e.set_selected_channel(None);
    let before = stereo_peaks(&mut rt, 40);
    // the selection moves to B (fader 0.25): the old channel's glide/anchor must not fire on
    // it — a controller move that crosses nothing of B's own position leaves it alone
    e.set_selected_channel(Some(b));
    let _ = stereo_peaks(&mut rt, 20);
    cc(&e, 110);
    let _ = stereo_peaks(&mut rt, 40);
    let (l, r) = stereo_peaks(&mut rt, 40);
    assert!(r < 0.45, "B must not take the stale glide/anchor: {r}");
    let _ = before;
    // the link still works on B once armed at B's own position (0.25): the controller's
    // travel from 0.866 down through the anchor engages, and B follows the controller down
    e.cc_learn_arm(CC, 0.25, None);
    cc(&e, 20); // record the reference below the anchor…
    let _ = stereo_peaks(&mut rt, 6);
    cc(&e, 127); // …then rise through it: the crossing engages
    let (_, r2) = stereo_peaks(&mut rt, 60);
    assert!(r2 > 0.45, "B picked up from its own crossing and rose: {r2}");
    let _ = l;
    std::mem::forget(dir);
}

#[test]
fn a_mid_glide_hand_over_leaves_the_new_channel_alone() {
    let dir = tempdir().unwrap();
    let wav = a440_wav(dir.path());
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let (a, b) = routed_pair(&e, &wav);
    // a slow glide: A publishes changing landed values block after block, so words of its
    // glide are in flight right up to the selection swap
    let mut slow = map_on(1, AutoTarget::SelChanVol);
    slow.time_ms = 1900;
    e.set_global_cc_maps(vec![slow]).unwrap();
    let p = e.project();
    let mut low = p.channels.iter().find(|c| c.id == b).cloned().unwrap();
    low.vol = 0.25;
    e.apply(&[Op::PutChannel { channel: low, index: None }], false, None).unwrap();
    let mut rt = e.create_rt(SR, BLOCK);
    e.midi_configure(None, true);
    e.play(0.0);
    e.set_selected_channel(Some(a));
    e.cc_learn_arm(CC, 0.25, None);
    cc(&e, 20); // direction reference below the anchor
    let _ = stereo_peaks(&mut rt, 6);
    cc(&e, 127); // crossing engages; A glides toward the top over ~2 s
    let _ = stereo_peaks(&mut rt, 25); // hand over mid-glide
    e.set_selected_channel(Some(b));
    let _ = stereo_peaks(&mut rt, 80);
    let (l, r) = stereo_peaks(&mut rt, 40);
    assert!(r < 0.45, "B must not receive the hand-over's in-flight glide: {r}");
    // B still picks up from its own crossing afterwards
    e.cc_learn_arm(CC, 0.25, None);
    cc(&e, 20);
    let _ = stereo_peaks(&mut rt, 6);
    cc(&e, 127);
    // the binding's own smoothing is 1900 ms: give the glide most of its travel
    let (_, r2) = stereo_peaks(&mut rt, 130);
    assert!(r2 > 0.45, "B picked up from its own crossing: {r2}");
    let _ = (a, l);
    std::mem::forget(dir);
}
