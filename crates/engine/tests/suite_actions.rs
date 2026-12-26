//! Carve's Match and Sketch through the engine: Learn hears the track and its key input while
//! the song plays, Match writes bands toward the key's sound, Save reference keeps the key's
//! curve, and Sketch fits bands to a drawn curve. Lens shows its spectrum while it runs.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use wave_engine::catalog::new_fx;
use wave_engine::model::*;
use wave_engine::{Engine, NoPlugins, Op};

fn insert_id(p: &Project, name: &str) -> Id {
    p.inserts.iter().find(|m| m.name == name).unwrap_or_else(|| panic!("no insert {name}")).id
}

fn carve(e: &Engine, id: Id) -> Fx {
    e.project().inserts.iter().flat_map(|m| m.fx.iter()).find(|f| f.id == id).unwrap().clone()
}

fn bands_on(f: &Fx) -> usize {
    (1..=24).filter(|n| f.params.get(&format!("b{n}_on")).copied().unwrap_or(if *n == 1 { 1.0 } else { 0.0 }) >= 0.5).count()
}

#[test]
fn match_learns_while_playing_then_writes_bands_and_sketch_fits_a_curve() {
    let p = wave_engine::demo::sketch_project();
    let (drums, bass, bpm) = (insert_id(&p, "Drums"), insert_id(&p, "Bass"), p.bpm);
    let e = Arc::new(Engine::new(p, Arc::new(NoPlugins)));
    let mut fx = new_fx(7500, FxKind::Carve, bpm);
    fx.params.insert("mode".into(), 1.0);
    fx.params.insert("match_learn".into(), 1.0);
    fx.key = Some(drums);
    e.apply(&[Op::PutFx { insert_id: bass, fx, index: None }], false, None).unwrap();
    e.apply(&[Op::PutFx { insert_id: bass, fx: new_fx(7501, FxKind::Lens, bpm), index: None }], false, None).unwrap();
    assert!(e.carve_match(7500).is_err(), "no audio running: nothing learned");
    assert!(e.lens_view(7501).is_none(), "no audio running: Lens has nothing to show");

    let mut rt = e.create_rt(48000.0, 256);
    e.play(0.0);
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let audio = std::thread::spawn(move || {
        let (mut l, mut r) = (vec![0f32; 256], vec![0f32; 256]);
        while !s2.load(Ordering::Relaxed) {
            rt.process(&mut l, &mut r, None);
            std::thread::sleep(std::time::Duration::from_micros(500));
        }
    });
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let lens = e.lens_view(7501).expect("Lens answers while running");
    assert_eq!(lens.freqs.len(), lens.main.len());
    assert!(lens.main.iter().any(|&db| db > -100.0), "the spectrum shows the bass");
    let placed = e.carve_match(7500).expect("Match applies");
    assert!(placed > 0, "Match writes bands");
    assert_eq!(bands_on(&carve(&e, 7500)), placed);
    e.carve_save_reference(7500).expect("the key's curve is saved");
    assert_eq!(carve(&e, 7500).curve.as_ref().map(|c| c.len()), Some(240));
    stop.store(true, Ordering::Relaxed);
    audio.join().unwrap();

    let n = e.carve_sketch(7500, &[(80.0, 6.0), (300.0, 0.0), (3000.0, -6.0), (10000.0, 4.0)]).expect("Sketch applies");
    assert!(n > 0, "Sketch writes bands");
    assert_eq!(bands_on(&carve(&e, 7500)), n, "without Draw over the sketch replaces the bands");
    assert!(e.carve_sketch(7500, &[]).is_err());
}

/// Crest's own Master assistant sets its chain for the Target and, with Drop-aware on,
/// measures only the song's drops.
#[test]
fn crest_master_assistant_hits_its_target_and_can_measure_the_drops() {
    let p = wave_engine::demo::sketch_project();
    let bpm = p.bpm;
    let e = Engine::new(p, Arc::new(NoPlugins));
    let mut fx = new_fx(7600, FxKind::Crest, bpm);
    fx.params.insert("mode".into(), 2.0);
    fx.params.insert("target".into(), -10.0);
    e.apply(&[Op::PutFx { insert_id: 0, fx: fx.clone(), index: None }], false, None).unwrap();
    let cancel = AtomicBool::new(false);
    let got = e.crest_assist(7600, &cancel, &mut |_| {}).expect("the assistant runs");
    assert!(!got.explain.is_empty());
    assert!((got.lufs + 10.0).abs() < 1.0, "it reaches the Target: {}", got.lufs);

    let mut f = carve(&e, 7600);
    f.params.insert("m.drop".into(), 1.0);
    e.apply(&[Op::PutFx { insert_id: 0, fx: f, index: None }], false, None).unwrap();
    assert!(e.crest_assist(7600, &cancel, &mut |_| {}).is_err(), "Drop-aware with no Drop marker says so");
    let mut proj = e.project();
    proj.markers.push(serde_json::from_value(serde_json::json!({ "id": 9100, "at": 4.0, "name": "Drop" })).unwrap());
    let e2 = Engine::new(proj, Arc::new(NoPlugins));
    let got = e2.crest_assist(7600, &cancel, &mut |_| {}).expect("Drop-aware measures the drop");
    assert!((got.lufs + 10.0).abs() < 1.0, "the drop reaches the Target: {}", got.lufs);
}
