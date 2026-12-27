//! Gyre (modulation) and Lyric (vocals) as built-in inserts: added, rendered, saved and opened,
//! presets, one automated row each, Gyre's Through-zero flange compensated, an older project's
//! Chorus, Phaser, Stereo, Tune, Voice, Vocal Leveler, Denoiser and Vocoder opening in their
//! Classic and Legacy voices sample for sample (and restored), Crest's Master width on Gyre's
//! Width code, and no allocation on the audio thread while their values arrive.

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
    let dir = std::env::temp_dir().join(format!("wave-w4-{tag}-{}", std::process::id()));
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
    Automation { id, name: "a".into(), color: "#e0a44a".into(), target: AutoTarget::Fx { fx_id, param: param.into() }, points }
}

fn render(e: &Engine) -> Vec<f32> {
    e.render(0.0, 8.0, 1.0, SR).unwrap()
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

fn temp(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("wave-w4-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("p.synkopa")
}

/// Saves `e` as an app from before wave 4 would have: the project's suite mark at 4.
fn save_as_wave3(e: &Engine, path: &std::path::Path) {
    e.save(path).unwrap();
    let mut doc: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    doc["project"]["stin"]["suite"] = serde_json::json!(4);
    std::fs::write(path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
}

#[test]
fn gyre_and_lyric_render_save_open_and_load_presets() {
    let (e, _rt) = setup("save");
    let dry = render(&e);
    let mut gyre = new_fx(9801, FxKind::Gyre, 120.0);
    assert!(catalog::load_preset(&mut gyre, 1, 120.0));
    let mut lyric = new_fx(9802, FxKind::Lyric, 120.0);
    assert!(catalog::load_preset(&mut lyric, 2, 120.0));
    put(&e, lyric.clone());
    put(&e, gyre.clone());
    assert_eq!(fx(&e, 9801).preset, Some(1));
    let before = render(&e);
    assert!(rms(&before) > 1e-3);
    assert!(bits(&before) != bits(&dry), "the chain changes the sound");
    assert!(before.iter().all(|x| x.is_finite()));
    let path = temp("save");
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    for f in [&gyre, &lyric] {
        let g = fx(&e, f.id);
        assert_eq!((g.kind, &g.params, g.preset), (f.kind, &f.params, f.preset), "{:?}", f.kind);
        assert!(g.original.is_none());
    }
    assert!(bits(&render(&e)) == bits(&before), "the same sound after save and open");
}

#[test]
fn older_modulation_and_vocal_effects_render_the_same_upgraded_and_restored() {
    let (e, _rt) = setup("upgrade");
    // a song key and scale: the old Vocoder reads them, so Lyric's Legacy must too
    e.apply(&[Op::SetKey { key: Some(9), scale: 1 }], false, None).unwrap();
    let ins = e.project().tracks[2].insert;
    use FxKind::*;
    let olds =
        [(9811, Chorus), (9812, Phaser), (9813, Stereo), (9814, Tune), (9815, Voice), (9816, Rider), (9817, Denoise), (9818, Vocoder)];
    for (id, k) in olds {
        let mut f = new_fx(id, k, 120.0);
        let _ = catalog::load_preset(&mut f, 1, 120.0);
        e.apply(&[Op::PutFx { insert_id: ins, fx: f, index: None }], false, None).unwrap();
    }
    // the Chorus's depth and the Leveler's amount automated
    let d = catalog::params(Chorus).iter().find(|d| d.id == "depth").map(|d| d.id).expect("Chorus depth");
    let a = lane(9820, 9811, d, vec![AutoPoint::at(0.0, 0.2), AutoPoint::at(8.0, 0.9)]);
    let b = lane(9822, 9816, "amount", vec![AutoPoint::at(0.0, 0.3), AutoPoint::at(8.0, 0.8)]);
    e.apply(
        &[
            Op::PutAutomation { automation: a },
            Op::PutAutomation { automation: b },
            Op::PutClips { clips: vec![auto_clip(9821, 9820, 0, 8.0), auto_clip(9823, 9822, 1, 8.0)] },
        ],
        false,
        None,
    )
    .unwrap();
    let path = temp("upgrade");
    let backup = path.with_file_name("p.before-suite.synkopa");
    let _ = std::fs::remove_file(&backup);
    save_as_wave3(&e, &path);
    let saved = std::fs::read(&path).unwrap();
    e.open(&path).unwrap();
    assert_eq!(std::fs::read(&backup).unwrap(), saved, "the file as it was is kept beside it");
    let kinds: Vec<FxKind> = olds.iter().map(|(id, _)| fx(&e, *id).kind).collect();
    assert_eq!(kinds, [Gyre, Gyre, Gyre, Lyric, Lyric, Lyric, Lyric, Lyric]);
    let target = |id| e.project().automations.iter().find(|a| a.id == id).unwrap().target.clone();
    assert_eq!(target(9820), AutoTarget::Fx { fx_id: 9811, param: format!("c.cho.{d}") });
    assert_eq!(target(9822), AutoTarget::Fx { fx_id: 9816, param: "lrider.amount".into() });
    assert_eq!(e.project().stin.suite, model::SUITE_UPGRADE);
    assert_eq!(model::SUITE_UPGRADE, 5);
    let lead = e.playback_latency();
    assert!(lead > 0, "the vocal effects' delay");
    let upgraded = render(&e);
    assert!(rms(&upgraded) > 1e-4);
    let restore: Vec<Op> = olds.iter().map(|(id, _)| Op::RestoreFx { fx_id: *id }).collect();
    e.apply(&restore, false, None).unwrap();
    let kinds: Vec<FxKind> = olds.iter().map(|(id, _)| fx(&e, *id).kind).collect();
    assert_eq!(kinds, olds.map(|(_, k)| k));
    assert_eq!(target(9820), AutoTarget::Fx { fx_id: 9811, param: d.into() });
    assert_eq!(target(9822), AutoTarget::Fx { fx_id: 9816, param: "amount".into() });
    assert_eq!(e.playback_latency(), lead, "the same latency");
    let restored = render(&e);
    assert!(bits(&upgraded) == bits(&restored), "upgraded and original sound the same, sample for sample");
}

#[test]
fn one_gyre_and_one_lyric_row_are_automated() {
    for (k, row, id) in [(FxKind::Gyre, "chorus.depth", 9830), (FxKind::Lyric, "out", 9840)] {
        let (e, _rt) = setup(&format!("auto-{row}"));
        let mut f = new_fx(id, k, 120.0);
        f.params.insert("mode".into(), 0.0);
        put(&e, f);
        let free = render(&e);
        let a = lane(id + 1, id, row, vec![AutoPoint::at(0.0, 0.9), AutoPoint::at(8.0, 0.9)]);
        e.apply(&[Op::PutAutomation { automation: a }, Op::PutClips { clips: vec![auto_clip(id + 2, id + 1, 0, 8.0)] }], false, None)
            .unwrap();
        let held = render(&e);
        assert!(bits(&free) != bits(&held), "{k:?}'s {row} lane changes the sound");
        assert!(rms(&held) > 1e-4);
    }
}

#[test]
fn gyre_through_zero_flange_is_compensated() {
    let (e, _rt) = setup("tzf");
    let mut f = new_fx(9851, FxKind::Gyre, 120.0);
    f.params.insert("mode".into(), 1.0);
    f.params.insert("flange.style".into(), 1.0);
    let want = catalog::latency(&f, SR as f32);
    assert!(want > 0, "Through-zero delays the dry to its zero point");
    let master = e.project().inserts[0].id;
    e.apply(&[Op::PutFx { insert_id: master, fx: f.clone(), index: None }], false, None).unwrap();
    assert_eq!(e.playback_latency(), want);
    let dev = studio::create(&f, &e.project(), SR as f32, BLOCK).unwrap();
    assert_eq!(dev.latency_samples(), want);
    assert!(catalog::sets_latency(FxKind::Gyre, "flange.style") && catalog::sets_latency(FxKind::Lyric, "mode"));
}

#[test]
fn crest_master_width_runs_gyres_width_code() {
    use wave_engine::processor::ProcessCtx;
    let side = |width: f64| {
        let mut f = new_fx(1, FxKind::Crest, 120.0);
        f.params.insert("mode".into(), 2.0);
        f.params.insert("m.width".into(), width);
        let p = Project::routed();
        let mut dev = studio::create(&f, &p, SR as f32, BLOCK).unwrap();
        let ctx = ProcessCtx { sample_rate: SR as f32, bpm: 120.0, beat: 0.0, playing: true };
        let n = SR as usize;
        let mut l: Vec<f32> = (0..n).map(|i| 0.2 * (i as f32 * 0.031).sin() + 0.1 * (i as f32 * 0.17).sin()).collect();
        let mut r: Vec<f32> = (0..n).map(|i| 0.2 * (i as f32 * 0.031).sin() - 0.1 * (i as f32 * 0.17).sin()).collect();
        for (a, b) in l.chunks_mut(BLOCK).zip(r.chunks_mut(BLOCK)) {
            dev.process(a, b, &ctx);
        }
        let s: Vec<f32> = l.iter().zip(&r).skip(n / 2).map(|(a, b)| a - b).collect();
        rms(&s)
    };
    let (narrow, flat, wide) = (side(-100.0), side(0.0), side(100.0));
    assert!(narrow < 0.5 * flat && wide > 1.3 * flat, "side {narrow} {flat} {wide}");
}

#[test]
fn gyre_and_lyric_parameter_delivery_does_not_allocate_on_the_audio_thread() {
    ARMED.with(|a| a.set(true));
    std::hint::black_box(vec![1u8; 16]);
    ARMED.with(|a| a.set(false));
    assert!(ALLOCS.with(|n| n.replace(0)) > 0);

    let (e, mut rt) = setup("alloc");
    put(&e, new_fx(9871, FxKind::Gyre, 120.0));
    let mut leg = new_fx(9872, FxKind::Lyric, 120.0);
    leg.params.insert("mode".into(), 6.0);
    leg.params.insert("legacy".into(), 4.0);
    put(&e, leg);
    put(&e, new_fx(9873, FxKind::Lyric, 120.0));
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    for _ in 0..SR as usize / BLOCK {
        rt.process(&mut l, &mut r, None);
    }
    for i in 0..24 {
        for (id, row) in [(9871, "chorus.rate"), (9872, "lvocoder.bands"), (9873, "tune.speed")] {
            let mut f = fx(&e, id);
            let d = catalog::params(f.kind).iter().find(|d| d.id == row).unwrap_or_else(|| panic!("{row}"));
            f.params.insert(row.into(), d.min + (d.max - d.min) * f64::from(i % 5) / 4.0);
            put(&e, f);
        }
        if i == 12 {
            e.apply(&[Op::SetKey { key: Some(2), scale: 1 }], false, None).unwrap();
        }
        ARMED.with(|a| a.set(true));
        for _ in 0..8 {
            rt.process(&mut l, &mut r, None);
        }
        ARMED.with(|a| a.set(false));
    }
    assert_eq!(ALLOCS.with(|n| n.get()), 0, "allocations in the audio callback");
}
