//! Carve (the suite EQ) and Crest (limiter, clipper, master) as built-in inserts: added,
//! rendered, saved and opened, presets, one automated row, Carve's Linear phase compensated with
//! its kernel built off the audio thread, an older project's EQ, Limiter and Master opening in
//! their Legacy voices sample for sample (and restored), and no allocation on the audio thread
//! while their values arrive.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use wave_engine::catalog::new_fx;
use wave_engine::dsp::suite::studio;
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

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// Loud bursts on track 2 (a limiter has work to do); the engine playing from 0.
fn setup(tag: &str) -> (Arc<Engine>, Rt) {
    let mut p = Project::routed();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    let e = Engine::new(p, Arc::new(NoPlugins));
    let dir = std::env::temp_dir().join(format!("wave-w3-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("bursts.wav");
    let x: Vec<f32> = (0..SR as usize * 10)
        .flat_map(|i| {
            let on = i % (SR as usize / 2) < 6000;
            let s = if on { 0.9 * (i as f32 * 0.013).sin() + 0.3 * (i as f32 * 0.21).sin() } else { 0.0 };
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
    Automation { id, name: "a".into(), color: "#eba9cf".into(), target: AutoTarget::Fx { fx_id, param: param.into() }, points }
}

fn render(e: &Engine) -> Vec<f32> {
    e.render(0.0, 8.0, 1.0, SR).unwrap()
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

fn temp(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("wave-w3-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("p.synkopa")
}

/// Saves `e` as an app from before wave 3 would have: the project's suite mark at 3.
fn save_as_wave2(e: &Engine, path: &std::path::Path) {
    e.save(path).unwrap();
    let mut doc: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    doc["project"]["stin"]["suite"] = serde_json::json!(3);
    std::fs::write(path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
}

#[test]
fn carve_and_crest_render_save_open_and_load_presets() {
    let (e, _rt) = setup("save");
    let dry = render(&e);
    let mut carve = new_fx(9901, FxKind::Carve, 120.0);
    assert!(catalog::load_preset(&mut carve, 2, 120.0));
    let mut crest = new_fx(9902, FxKind::Crest, 120.0);
    let club = studio::suite_presets(FxKind::Crest).iter().position(|p| p.name == "Club Master").unwrap();
    assert!(catalog::load_preset(&mut crest, club, 120.0));
    put(&e, carve.clone());
    put(&e, crest.clone());
    assert_eq!(fx(&e, 9902).preset, Some(club as u32));
    let before = render(&e);
    assert!(rms(&before) > 1e-3);
    assert!(bits(&before) != bits(&dry), "the chain changes the sound");
    // a loud master that keeps its peaks under the ceiling
    let peak = before.iter().fold(0f32, |m, x| m.max(x.abs()));
    assert!(peak <= 1.0, "peak {peak}");
    let path = temp("save");
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    for f in [&carve, &crest] {
        let g = fx(&e, f.id);
        assert_eq!((g.kind, &g.params, g.preset), (f.kind, &f.params, f.preset), "{:?}", f.kind);
        assert!(g.original.is_none());
    }
    assert!(bits(&render(&e)) == bits(&before), "the same sound after save and open");
}

#[test]
fn an_older_eq_limiter_and_master_render_the_same_upgraded_and_restored() {
    let (e, _rt) = setup("upgrade");
    let ins = e.project().tracks[2].insert;
    use FxKind::*;
    let olds = [(9911, Eq), (9912, Limit), (9913, Master)];
    for (id, k) in olds {
        let mut f = new_fx(id, k, 120.0);
        let _ = catalog::load_preset(&mut f, 1, 120.0);
        e.apply(&[Op::PutFx { insert_id: ins, fx: f, index: None }], false, None).unwrap();
    }
    // the EQ's output and one band's gain, the Limiter's ceiling automated
    let a = lane(9920, 9911, "out", vec![AutoPoint::at(0.0, 0.3), AutoPoint::at(8.0, 0.7)]);
    let b = lane(9922, 9911, "band:1:g", vec![AutoPoint::at(0.0, 0.4), AutoPoint::at(8.0, 0.8)]);
    let c = lane(9924, 9912, "ceil", vec![AutoPoint::at(0.0, 0.9), AutoPoint::at(8.0, 0.4)]);
    e.apply(
        &[
            Op::PutAutomation { automation: a },
            Op::PutAutomation { automation: b },
            Op::PutAutomation { automation: c },
            Op::PutClips { clips: vec![auto_clip(9921, 9920, 0, 8.0), auto_clip(9923, 9922, 1, 8.0), auto_clip(9925, 9924, 3, 8.0)] },
        ],
        false,
        None,
    )
    .unwrap();
    let path = temp("upgrade");
    let backup = path.with_file_name("p.before-suite.synkopa");
    let _ = std::fs::remove_file(&backup);
    save_as_wave2(&e, &path);
    let saved = std::fs::read(&path).unwrap();
    e.open(&path).unwrap();
    assert_eq!(std::fs::read(&backup).unwrap(), saved, "the file as it was is kept beside it");
    let kinds: Vec<FxKind> = olds.iter().map(|(id, _)| fx(&e, *id).kind).collect();
    assert_eq!(kinds, [Carve, Crest, Crest]);
    let target = |id| e.project().automations.iter().find(|a| a.id == id).unwrap().target.clone();
    assert_eq!(target(9920), AutoTarget::Fx { fx_id: 9911, param: "c.eq.out".into() });
    assert_eq!(target(9922), AutoTarget::Fx { fx_id: 9911, param: "band:1:g".into() });
    assert_eq!(target(9924), AutoTarget::Fx { fx_id: 9912, param: "c.lim.ceil".into() });
    assert_eq!(e.project().stin.suite, model::SUITE_UPGRADE);
    let lead = e.playback_latency();
    assert!(lead > 0, "the Limiter's and the Master's look-ahead");
    let upgraded = render(&e);
    assert!(rms(&upgraded) > 1e-4);
    let restore: Vec<Op> = olds.iter().map(|(id, _)| Op::RestoreFx { fx_id: *id }).collect();
    e.apply(&restore, false, None).unwrap();
    let kinds: Vec<FxKind> = olds.iter().map(|(id, _)| fx(&e, *id).kind).collect();
    assert_eq!(kinds, olds.map(|(_, k)| k));
    assert_eq!(target(9920), AutoTarget::Fx { fx_id: 9911, param: "out".into() });
    assert_eq!(target(9924), AutoTarget::Fx { fx_id: 9912, param: "ceil".into() });
    assert!(fx(&e, 9911).bands.is_some(), "the EQ gets its bands back");
    assert_eq!(e.playback_latency(), lead, "the same latency");
    let restored = render(&e);
    assert!(bits(&upgraded) == bits(&restored), "upgraded and original sound the same, sample for sample");
}

#[test]
fn one_carve_and_one_crest_row_are_automated() {
    for (k, row, id) in [(FxKind::Carve, "b1_gain", 9930), (FxKind::Crest, "gain", 9940)] {
        let (e, _rt) = setup(&format!("auto-{row}"));
        let mut f = new_fx(id, k, 120.0);
        f.params.insert(row.into(), 6.0);
        put(&e, f);
        let free = render(&e);
        let a = lane(id + 1, id, row, vec![AutoPoint::at(0.0, 1.0), AutoPoint::at(8.0, 1.0)]);
        e.apply(&[Op::PutAutomation { automation: a }, Op::PutClips { clips: vec![auto_clip(id + 2, id + 1, 0, 8.0)] }], false, None)
            .unwrap();
        let held = render(&e);
        assert!(bits(&free) != bits(&held), "{k:?}'s {row} lane changes the sound");
        assert!(rms(&held) > 1e-4);
    }
}

#[test]
fn carve_linear_phase_is_compensated_and_gets_its_kernel() {
    let (e, _rt) = setup("linear");
    let mut f = new_fx(9951, FxKind::Carve, 120.0);
    f.params.insert("phase".into(), 2.0);
    f.params.insert("b1_gain".into(), -12.0);
    f.params.insert("b1_freq".into(), 400.0);
    let want = catalog::latency(&f, SR as f32);
    assert!(want > 2000, "Linear phase delays the sound ({want})");
    let master = e.project().inserts[0].id;
    e.apply(&[Op::PutFx { insert_id: master, fx: f.clone(), index: None }], false, None).unwrap();
    assert_eq!(e.playback_latency(), want);
    assert!(studio::linear_kernel(FxKind::Carve, &studio::values(&f, None), SR as f32).is_some());
    // the kernel is in from the first sample of a render: the cut shows, and the device's delay is the one reported
    let x = render(&e);
    assert!(rms(&x) > 1e-3);
    let mut dev = studio::create(&f, &e.project(), SR as f32, BLOCK).unwrap();
    assert_eq!(dev.latency_samples(), want);
    let ctx = processor::ProcessCtx { sample_rate: SR as f32, bpm: 120.0, beat: 0.0, playing: true };
    let n = want + 4 * BLOCK;
    let (mut l, mut r) = (vec![0f32; n], vec![0f32; n]);
    l[0] = 1.0;
    r[0] = 1.0;
    for (a, b) in l.chunks_mut(BLOCK).zip(r.chunks_mut(BLOCK)) {
        dev.process(a, b, &ctx);
    }
    let at = l.iter().enumerate().fold((0, 0f32), |m, (i, v)| if v.abs() > m.1 { (i, v.abs()) } else { m }).0;
    assert_eq!(at, want, "the impulse's peak lands at the reported latency");
}

#[test]
fn crest_dither_on_the_master_turns_exports_own_off() {
    let (e, _rt) = setup("dither");
    assert!(!studio::master_dithers(&e.project()));
    let mut f = new_fx(9961, FxKind::Crest, 120.0);
    f.params.insert("dither".into(), 1.0);
    let master = e.project().inserts[0].id;
    e.apply(&[Op::PutFx { insert_id: master, fx: f.clone(), index: None }], false, None).unwrap();
    assert!(studio::master_dithers(&e.project()));
    f.params.insert("mode".into(), 1.0); // Clip does not dither
    e.apply(&[Op::PutFx { insert_id: master, fx: f, index: None }], false, None).unwrap();
    assert!(!studio::master_dithers(&e.project()));
}

#[test]
fn carve_and_crest_parameter_delivery_does_not_allocate_on_the_audio_thread() {
    ARMED.with(|a| a.set(true));
    std::hint::black_box(vec![1u8; 16]);
    ARMED.with(|a| a.set(false));
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let (e, mut rt) = setup("alloc");
    let mut lin = new_fx(9971, FxKind::Carve, 120.0);
    lin.params.insert("phase".into(), 2.0);
    lin.params.insert("lin_res".into(), 0.0);
    put(&e, lin);
    put(&e, new_fx(9972, FxKind::Carve, 120.0));
    put(&e, new_fx(9973, FxKind::Crest, 120.0));
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    for _ in 0..SR as usize / BLOCK {
        rt.process(&mut l, &mut r, None);
    }
    for i in 0..24 {
        // off the audio thread: an edit of each device (the Linear Carve's band: a new kernel)
        for (id, row) in [(9971, "b1_gain"), (9972, "b1_freq"), (9973, "ceiling")] {
            let mut f = fx(&e, id);
            let d = catalog::params(f.kind).iter().find(|d| d.id == row).unwrap();
            f.params.insert(row.into(), d.min + (d.max - d.min) * f64::from(i % 5) / 4.0);
            put(&e, f);
        }
        ARMED.with(|a| a.set(true));
        for _ in 0..8 {
            rt.process(&mut l, &mut r, None);
        }
        ARMED.with(|a| a.set(false));
    }
    assert_eq!(ALLOCS.with(|n| n.get()), 0, "allocations in the audio callback");
}
