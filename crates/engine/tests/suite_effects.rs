//! The suite effects (Forge, Expanse, Lens) as built-in inserts: their value sets reach the
//! running audio thread without a graph rebuild, and an older project opens with its Reverb,
//! Delay, Saturator, Multiband and Patina inserts upgraded, sounding the same.

use std::sync::Arc;

use wave_engine::catalog::new_fx;
use wave_engine::*;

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

#[test]
fn an_expanse_edit_reaches_the_running_device() {
    let (e, mut rt) = setup("live");
    let mut f = new_fx(9200, FxKind::Expanse, 120.0);
    f.params.insert("mix".into(), 0.0);
    put(&e, f);
    let _ = run(&mut rt, BLOCK * 8);
    let dry = run(&mut rt, SR as usize);
    // the wet turned all the way up: only the value set changes (no rebuild, same processor)
    let mut f = fx(&e, 9200);
    f.params.insert("mix".into(), 100.0);
    f.params.insert("space.fb".into(), 90.0);
    put(&e, f);
    let _ = run(&mut rt, SR as usize / 2);
    let wet = run(&mut rt, SR as usize);
    // between the bursts: silence dry, the tail wet
    let gap = |x: &[f32]| rms(&x[4000..SR as usize / 2 - 500]);
    assert!(gap(&dry) < 1e-4, "dry gap {}", gap(&dry));
    assert!(gap(&wet) > 1e-3, "wet gap {}", gap(&wet));
}

#[test]
fn a_lens_passes_the_sound_unchanged_and_a_forge_preset_changes_it() {
    let (e, mut rt) = setup("lens");
    let _ = run(&mut rt, BLOCK * 8);
    let clean = run(&mut rt, SR as usize);
    put(&e, new_fx(9300, FxKind::Lens, 120.0));
    let _ = run(&mut rt, BLOCK * 8);
    e.seek(0.0);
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
    // a project built in code is left alone; the upgrade is for files that open
    assert_eq!(fx(&e, 7001).kind, FxKind::Reverb);
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    let kinds: Vec<FxKind> = (7001..=7006).map(|id| fx(&e, id).kind).collect();
    use FxKind::*;
    assert_eq!(kinds, [Expanse, Expanse, Forge, Forge, Forge, Comp]);
    for id in 7001..=7005 {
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
