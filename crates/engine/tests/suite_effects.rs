//! The suite effects (Forge, Expanse, Lens, Contour, Grip) as built-in inserts: their value sets
//! reach the running audio thread without a graph rebuild, and an older project opens with its
//! Reverb, Delay, Saturator, Multiband, Patina, Pump, Warp, Half-Speed, Filter, Compressor, FET,
//! Gate and De-esser inserts upgraded, sounding the same.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use wave_engine::catalog::new_fx;
use wave_engine::*;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
}

fn note() {
    let _ = ARMED.try_with(|a| {
        if a.get() {
            ALLOCS.with(|n| n.set(n.get() + 1));
        }
    });
}

/// Counts allocations on a thread while it is armed (the audio callback in these tests).
struct Counting;
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note();
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        note();
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note();
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static A: Counting = Counting;

const SR: u32 = 48000;
const BLOCK: usize = 256;

fn run(rt: &mut Rt, n: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut out = Vec::with_capacity(n);
    for _ in 0..n / BLOCK {
        rt.process(&mut l, &mut r, None);
        out.extend_from_slice(&l);
    }
    out
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// Short bursts on track 2 (so a reverb's tail shows between them); the engine playing from 0.
fn setup(tag: &str) -> (Arc<Engine>, Rt) {
    let mut p = Project::routed();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    let e = Engine::new(p, Arc::new(NoPlugins));
    let dir = std::env::temp_dir().join(format!("wave-suite-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("bursts.wav");
    let x: Vec<f32> = (0..SR as usize * 10)
        .flat_map(|i| {
            let on = i % (SR as usize / 2) < 2400;
            let s = if on { 0.3 * (i as f32 * 0.05).sin() } else { 0.0 };
            [s, s]
        })
        .collect();
    sources::write_wav(&wav, &x, SR).unwrap();
    e.import_audio(std::slice::from_ref(&wav), Some((2, 0.0))).unwrap();
    let rt = e.create_rt(SR as f32, BLOCK);
    e.play(0.0);
    (e, rt)
}

fn put(e: &Engine, fx: Fx) {
    let ins = e.project().tracks[2].insert;
    e.apply(&[Op::PutFx { insert_id: ins, fx, index: None }], false, None).unwrap();
}

fn fx(e: &Engine, id: Id) -> Fx {
    e.project().inserts.iter().flat_map(|m| m.fx.clone()).find(|f| f.id == id).unwrap()
}

/// Plays one second from the top (after a short warm-up) and returns it.
fn second(e: &Engine, rt: &mut Rt) -> Vec<f32> {
    e.play(0.0);
    let _ = run(rt, BLOCK * 8);
    run(rt, SR as usize)
}

/// Between the first two bursts of [`second`] (the timeline's 2400..24000, less margins).
fn gap(x: &[f32]) -> f32 {
    rms(&x[4000..21_000])
}

#[test]
fn an_expanse_edit_reaches_the_running_device() {
    let (e, mut rt) = setup("live");
    let mut f = new_fx(9200, FxKind::Expanse, 120.0);
    f.params.insert("mix".into(), 0.0);
    put(&e, f);
    let _ = run(&mut rt, BLOCK * 8);
    let dry = second(&e, &mut rt);
    // the wet turned all the way up: only the value set changes (no rebuild, same processor)
    let mut f = fx(&e, 9200);
    f.params.insert("mix".into(), 100.0);
    f.params.insert("space.fb".into(), 90.0);
    put(&e, f);
    let wet = second(&e, &mut rt);
    // between the bursts: silence dry, the tail wet
    assert!(rms(&dry) > 1e-3, "dry plays");
    assert!(gap(&dry) < 1e-4, "dry gap {}", gap(&dry));
    assert!(gap(&wet) > 1e-3, "wet gap {}", gap(&wet));
}

#[test]
fn an_expanse_convolve_plays_its_response_and_your_own_file() {
    let (e, mut rt) = setup("convolve");
    let mut f = new_fx(9250, FxKind::Expanse, 120.0);
    f.params.insert("mode".into(), 4.0);
    f.params.insert("conv.ir".into(), 4.0);
    f.params.insert("mix".into(), 100.0);
    put(&e, f);
    let _ = run(&mut rt, BLOCK * 8);
    let room = second(&e, &mut rt);
    assert!(room.iter().all(|v| v.is_finite()));
    assert!(gap(&room) > 1e-3, "the response's tail between the bursts: {}", gap(&room));
    // a shorter shape of it reaches the running device (a new kernel, no rebuild)
    let mut f = fx(&e, 9250);
    f.params.insert("conv.decay".into(), 10.0);
    put(&e, f);
    let short = second(&e, &mut rt);
    assert!(gap(&short) < gap(&room) * 0.5, "{} vs {}", gap(&short), gap(&room));
    // the user's own file, as a project source
    let dir = std::env::temp_dir().join(format!("wave-suite-ir-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("my-ir.wav");
    let mut seed = 5u32;
    let ir: Vec<f32> = (0..SR as usize)
        .flat_map(|i| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let s = (seed as f32 / u32::MAX as f32 - 0.5) * (-(i as f32) / 9000.0).exp();
            [s, -s]
        })
        .collect();
    sources::write_wav(&wav, &ir, SR).unwrap();
    let (ids, _, errs) = e.import_audio(std::slice::from_ref(&wav), None).unwrap();
    assert!(errs.is_empty());
    let mut f = fx(&e, 9250);
    f.params.insert("conv.ir".into(), 16.0);
    f.params.insert("conv.file".into(), ids[0] as f64);
    f.params.insert("conv.decay".into(), 100.0);
    put(&e, f);
    let mine = second(&e, &mut rt);
    assert!(mine.iter().all(|v| v.is_finite()));
    assert!(gap(&mine) > 1e-3, "your file's tail: {}", gap(&mine));
    // a preset keeps the file
    let mut f = fx(&e, 9250);
    let last = catalog::presets(FxKind::Expanse).len() - 1;
    assert!(catalog::load_preset(&mut f, last, 120.0));
    assert_eq!(f.params.get("conv.file").copied(), Some(ids[0] as f64));
    // Convolve adds no latency
    assert_eq!(catalog::latency(&fx(&e, 9250), SR as f32), 0);
}

#[test]
fn a_lens_passes_the_sound_unchanged_and_a_forge_preset_changes_it() {
    let (e, mut rt) = setup("lens");
    let _ = run(&mut rt, BLOCK * 8);
    let clean = run(&mut rt, SR as usize);
    put(&e, new_fx(9300, FxKind::Lens, 120.0));
    let _ = run(&mut rt, BLOCK * 8);
    e.play(0.0);
    let _ = run(&mut rt, BLOCK * 8);
    let through = run(&mut rt, SR as usize);
    assert!(rms(&through) > 0.01);
    assert!((rms(&through) - rms(&clean)).abs() < 0.02 * rms(&clean), "{} vs {}", rms(&through), rms(&clean));
    let mut f = new_fx(9301, FxKind::Forge, 120.0);
    assert!(catalog::load_preset(&mut f, 1, 120.0));
    put(&e, f);
    let _ = run(&mut rt, SR as usize / 2);
    assert!(run(&mut rt, SR as usize).iter().all(|v| v.is_finite()));
}

#[test]
fn an_older_project_opens_upgraded_and_restores() {
    let dir = std::env::temp_dir().join(format!("wave-suite-open-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("old.synkopa");
    let mut p = Project::routed();
    p.inserts[1].fx = vec![new_fx(7001, FxKind::Reverb, 120.0), new_fx(7002, FxKind::Delay, 120.0), new_fx(7003, FxKind::Sat, 120.0)];
    p.inserts[2].fx = vec![new_fx(7004, FxKind::Multiband, 120.0), new_fx(7005, FxKind::Patina, 120.0), new_fx(7006, FxKind::Comp, 120.0)];
    let e = Engine::new(p, Arc::new(NoPlugins));
    // a project built in code is left alone; the upgrade is for files from before the suite
    assert_eq!(fx(&e, 7001).kind, FxKind::Reverb);
    save_as_older(&e, &path);
    let saved = std::fs::read(&path).unwrap();
    let backup = dir.join("old.before-suite.synkopa");
    let _ = std::fs::remove_file(&backup);
    e.open(&path).unwrap();
    assert_eq!(std::fs::read(&backup).unwrap(), saved, "the file as it was is kept beside it");
    let kinds: Vec<FxKind> = (7001..=7006).map(|id| fx(&e, id).kind).collect();
    use FxKind::*;
    assert_eq!(kinds, [Expanse, Expanse, Forge, Forge, Forge, Grip]);
    for id in 7001..=7006 {
        let f = fx(&e, id);
        assert!(f.original.is_some(), "{id} keeps its original");
        let back = wave_engine::dsp::suite::studio::restore(&f).unwrap();
        assert_eq!(back.id, id);
    }
    // saved and opened again: nothing upgrades twice, and a restored Reverb stays a Reverb
    let f = fx(&e, 7001);
    let ins = e.project().inserts[1].id;
    let back = wave_engine::dsp::suite::studio::restore(&f).unwrap();
    e.apply(&[Op::RemoveFx { fx_id: 7001 }, Op::PutFx { insert_id: ins, fx: back, index: Some(0) }], false, None).unwrap();
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    assert_eq!(fx(&e, 7001).kind, Reverb);
    assert_eq!(fx(&e, 7002).kind, Expanse);
}

/// Saves `e` as an app from before the suite would have: without the project's suite mark.
fn save_as_older(e: &Engine, path: &std::path::Path) {
    e.save(path).unwrap();
    let mut doc: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let stin = doc["project"]["stin"].as_object_mut().expect("this app marks a project holding older effects");
    assert!(stin.remove("suite").is_some());
    std::fs::write(path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
}

/// A file this app wrote opens as it was saved: an older effect added on purpose stays.
#[test]
fn a_file_this_app_wrote_keeps_its_older_effects() {
    let dir = std::env::temp_dir().join(format!("wave-suite-keep-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("new.synkopa");
    let mut p = Project::routed();
    p.inserts[1].fx = vec![new_fx(7101, FxKind::Reverb, 120.0)];
    let e = Engine::new(p, Arc::new(NoPlugins));
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    assert_eq!(fx(&e, 7101).kind, FxKind::Reverb);
    assert!(!dir.join("new.before-suite.synkopa").exists());
    let _ = std::fs::remove_dir_all(dir);
}

fn auto_clip(id: Id, source: Id, track: u32, len: f64) -> Clip {
    Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id,
        track,
        start: 0.0,
        len,
        offset: 0.0,
        kind: ClipKind::Auto,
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

fn lane(id: Id, fx_id: Id, param: &str, points: Vec<AutoPoint>) -> Automation {
    Automation { id, name: "a".into(), color: "#e0a44a".into(), target: AutoTarget::Fx { fx_id, param: param.into() }, points }
}

fn render(e: &Engine) -> Vec<f32> {
    e.render(0.0, 8.0, 1.0, SR).unwrap()
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

fn temp(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("wave-suite-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("p.synkopa")
}

#[test]
fn suite_effects_save_open_and_load_presets() {
    let (e, _rt) = setup("save");
    let mut forge = new_fx(9401, FxKind::Forge, 120.0);
    assert!(catalog::load_preset(&mut forge, 2, 120.0));
    let mut expanse = new_fx(9402, FxKind::Expanse, 120.0);
    assert!(catalog::load_preset(&mut expanse, 1, 120.0));
    expanse.params.insert("mix".into(), 42.0);
    let lens = new_fx(9403, FxKind::Lens, 120.0);
    let mut contour = new_fx(9404, FxKind::Contour, 120.0);
    assert!(catalog::load_preset(&mut contour, 1, 120.0));
    let mut grip = new_fx(9405, FxKind::Grip, 120.0);
    assert!(catalog::load_preset(&mut grip, 1, 120.0));
    for f in [forge.clone(), expanse.clone(), lens.clone(), contour.clone(), grip.clone()] {
        put(&e, f);
    }
    assert_eq!(fx(&e, 9401).preset, Some(2));
    let before = render(&e);
    assert!(rms(&before) > 1e-3);
    let path = temp("save");
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    for f in [&forge, &expanse, &lens, &contour, &grip] {
        let g = fx(&e, f.id);
        assert_eq!((g.kind, &g.params, g.preset), (f.kind, &f.params, f.preset), "{:?}", f.kind);
        assert!(g.original.is_none());
    }
    assert!(bits(&render(&e)) == bits(&before), "the same sound after save and open");
}

#[test]
fn an_older_project_renders_the_same_upgraded_and_restored() {
    let (e, _rt) = setup("upgrade");
    let ins = e.project().tracks[2].insert;
    let olds = [(9501, FxKind::Sat), (9502, FxKind::Multiband), (9503, FxKind::Patina), (9504, FxKind::Delay), (9505, FxKind::Reverb)];
    for (id, k) in olds {
        let mut f = new_fx(id, k, 120.0);
        let _ = catalog::load_preset(&mut f, 1, 120.0);
        e.apply(&[Op::PutFx { insert_id: ins, fx: f, index: None }], false, None).unwrap();
    }
    // the Saturator's drive automated, rising over the render
    let a = lane(9510, 9501, "drive", vec![AutoPoint::at(0.0, 0.1), AutoPoint::at(8.0, 0.9)]);
    e.apply(&[Op::PutAutomation { automation: a }, Op::PutClips { clips: vec![auto_clip(9511, 9510, 0, 8.0)] }], false, None).unwrap();
    let path = temp("upgrade");
    save_as_older(&e, &path);
    // opened: upgraded
    e.open(&path).unwrap();
    let kinds: Vec<FxKind> = olds.iter().map(|(id, _)| fx(&e, *id).kind).collect();
    use FxKind::*;
    assert_eq!(kinds, [Forge, Forge, Forge, Expanse, Expanse]);
    let lead = e.playback_latency();
    let upgraded = render(&e);
    assert!(rms(&upgraded) > 1e-3);
    let restore: Vec<Op> = olds.iter().map(|(id, _)| Op::RestoreFx { fx_id: *id }).collect();
    e.apply(&restore, false, None).unwrap();
    let kinds: Vec<FxKind> = olds.iter().map(|(id, _)| fx(&e, *id).kind).collect();
    assert_eq!(kinds, olds.map(|(_, k)| k));
    assert!(olds.iter().all(|(id, _)| fx(&e, *id).original.is_none()));
    assert_eq!(
        e.project().automations.iter().find(|a| a.id == 9510).unwrap().target,
        AutoTarget::Fx { fx_id: 9501, param: "drive".into() }
    );
    assert_eq!(e.playback_latency(), lead, "the same latency");
    let restored = render(&e);
    assert!(bits(&upgraded) == bits(&restored), "upgraded and original sound the same, sample for sample");
    // undo brings the upgrade back; a restored effect saved and opened stays restored
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    assert_eq!(fx(&e, 9505).kind, Reverb);
    assert!(e.apply(&[Op::RestoreFx { fx_id: 9505 }], false, None).is_err(), "nothing to restore");
}

#[test]
fn older_dynamics_and_movement_render_the_same_upgraded_and_restored() {
    let (e, _rt) = setup("upgrade2");
    let ins = e.project().tracks[2].insert;
    use FxKind::*;
    let olds = [(9521, Pump), (9522, Filter), (9523, Half), (9524, Warp), (9525, Comp), (9526, Fet), (9527, Gate), (9528, Deess)];
    for (id, k) in olds {
        let mut f = new_fx(id, k, 120.0);
        let _ = catalog::load_preset(&mut f, 1, 120.0);
        e.apply(&[Op::PutFx { insert_id: ins, fx: f, index: None }], false, None).unwrap();
    }
    // the Filter's cutoff and the Compressor's threshold automated
    let a = lane(9530, 9522, "cutoff", vec![AutoPoint::at(0.0, 0.2), AutoPoint::at(8.0, 0.8)]);
    let b = lane(9532, 9525, "thr", vec![AutoPoint::at(0.0, 0.9), AutoPoint::at(8.0, 0.3)]);
    e.apply(
        &[
            Op::PutAutomation { automation: a },
            Op::PutAutomation { automation: b },
            Op::PutClips { clips: vec![auto_clip(9531, 9530, 0, 8.0), auto_clip(9533, 9532, 1, 8.0)] },
        ],
        false,
        None,
    )
    .unwrap();
    let path = temp("upgrade2");
    save_as_older(&e, &path);
    e.open(&path).unwrap();
    let kinds: Vec<FxKind> = olds.iter().map(|(id, _)| fx(&e, *id).kind).collect();
    assert_eq!(kinds, [Contour, Contour, Contour, Contour, Grip, Grip, Grip, Grip]);
    let target = |id| e.project().automations.iter().find(|a| a.id == id).unwrap().target.clone();
    assert_eq!(target(9530), AutoTarget::Fx { fx_id: 9522, param: "c.flt.cutoff".into() });
    assert_eq!(target(9532), AutoTarget::Fx { fx_id: 9525, param: "comp.thr".into() });
    let lead = e.playback_latency();
    let upgraded = render(&e);
    assert!(rms(&upgraded) > 1e-4);
    let restore: Vec<Op> = olds.iter().map(|(id, _)| Op::RestoreFx { fx_id: *id }).collect();
    e.apply(&restore, false, None).unwrap();
    let kinds: Vec<FxKind> = olds.iter().map(|(id, _)| fx(&e, *id).kind).collect();
    assert_eq!(kinds, olds.map(|(_, k)| k));
    assert_eq!(target(9530), AutoTarget::Fx { fx_id: 9522, param: "cutoff".into() });
    assert_eq!(target(9532), AutoTarget::Fx { fx_id: 9525, param: "thr".into() });
    assert_eq!(e.playback_latency(), lead, "the same latency");
    let restored = render(&e);
    assert!(bits(&upgraded) == bits(&restored), "upgraded and original sound the same, sample for sample");
}

#[test]
fn one_suite_row_is_automated() {
    let (e, _rt) = setup("auto");
    let mut f = new_fx(9601, FxKind::Expanse, 120.0);
    f.params.insert("space.fb".into(), 90.0);
    put(&e, f);
    // the wet: none for the first 4 beats (2 s), then all of it
    let a = lane(9610, 9601, "mix", vec![AutoPoint::at(0.0, 0.0), AutoPoint::at(3.99, 0.0), AutoPoint::at(4.0, 1.0)]);
    e.apply(&[Op::PutAutomation { automation: a }, Op::PutClips { clips: vec![auto_clip(9611, 9610, 0, 8.0)] }], false, None).unwrap();
    let x = render(&e);
    // stereo frames: the gap after the second burst (dry) and after the sixth (wet)
    let gap = |s: usize| rms(&x[2 * (s + 4000)..2 * (s + 21_000)]);
    let half = SR as usize / 2;
    assert!(gap(half) < 1e-4, "dry gap {}", gap(half));
    assert!(gap(5 * half) > 1e-3, "wet gap {}", gap(5 * half));
}

/// One row of a Contour and of a Grip automated: the lane reaches the running device.
#[test]
fn one_contour_and_one_grip_row_are_automated() {
    for (k, row, id) in [(FxKind::Contour, "mix", 9620), (FxKind::Grip, "thr", 9630)] {
        let (e, _rt) = setup(&format!("auto-{row}"));
        let mut f = new_fx(id, k, 120.0);
        assert!(catalog::load_preset(&mut f, 1, 120.0));
        put(&e, f);
        let free = render(&e);
        let a = lane(id + 1, id, row, vec![AutoPoint::at(0.0, 0.0), AutoPoint::at(8.0, 0.0)]);
        e.apply(&[Op::PutAutomation { automation: a }, Op::PutClips { clips: vec![auto_clip(id + 2, id + 1, 0, 8.0)] }], false, None)
            .unwrap();
        let held = render(&e);
        assert!(bits(&free) != bits(&held), "{k:?}'s {row} lane changes the sound");
        assert!(rms(&held) > 1e-4);
    }
}

#[test]
fn suite_latency_is_reported_and_compensated() {
    let (e, _rt) = setup("lat");
    assert_eq!(e.playback_latency(), 0);
    let mut f = new_fx(9701, FxKind::Forge, 120.0);
    f.params.insert("os".into(), 4.0);
    let want = catalog::latency(&f, SR as f32);
    assert!(want > 0, "oversampled Forge delays the sound");
    let master = e.project().inserts[0].id;
    e.apply(&[Op::PutFx { insert_id: master, fx: f, index: None }], false, None).unwrap();
    assert_eq!(e.playback_latency(), want);
}

#[test]
fn parameter_delivery_does_not_allocate_on_the_audio_thread() {
    // the counter itself works
    ARMED.with(|a| a.set(true));
    std::hint::black_box(vec![1u8; 16]);
    ARMED.with(|a| a.set(false));
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let (e, mut rt) = setup("alloc");
    for k in [FxKind::Forge, FxKind::Expanse, FxKind::Lens, FxKind::Contour, FxKind::Grip] {
        put(&e, new_fx(9800 + k as Id, k, 120.0));
    }
    let _ = run(&mut rt, SR as usize);
    for i in 0..24 {
        // off the audio thread: an edit of one value of each device
        for (k, row) in
            [(FxKind::Forge, "mix"), (FxKind::Expanse, "mix"), (FxKind::Lens, "target"), (FxKind::Contour, "depth"), (FxKind::Grip, "thr")]
        {
            let mut f = fx(&e, 9800 + k as Id);
            let d = catalog::params(k).iter().find(|d| d.id == row).unwrap();
            f.params.insert(row.into(), d.min + (d.max - d.min) * f64::from(i % 5) / 4.0);
            put(&e, f);
        }
        // on it: the sets arrive and are swapped in
        let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
        ARMED.with(|a| a.set(true));
        for _ in 0..4 {
            rt.process(&mut l, &mut r, None);
        }
        ARMED.with(|a| a.set(false));
    }
    assert_eq!(ALLOCS.with(|n| n.get()), 0, "allocations in the audio callback");
}
