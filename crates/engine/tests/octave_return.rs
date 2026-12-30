//! Test the exact UI wet-return recipe against actual native DSP and routed stems.
use std::sync::{atomic::AtomicBool, Arc};
use wave_engine::{
    catalog, dsp,
    model::{FxKind, InsertSend},
    processor::{ProcessCtx, Processor},
    *,
};
const SR: u32 = 48000;
fn recipe() -> serde_json::Value {
    serde_json::from_str(include_str!("../../../ui/src/lib/octaveReturn.json")).unwrap()
}
fn effect(key: &str, kind: FxKind, id: Id) -> Fx {
    let mut f = catalog::new_fx(id, kind, 120.0);
    f.params = catalog::default_params(kind);
    for (k, v) in recipe()[key].as_object().unwrap() {
        assert!(f.params.contains_key(k), "missing native parameter {k}");
        f.params.insert(k.clone(), v.as_f64().unwrap());
    }
    f.preset = None;
    f
}
fn make(f: &Fx) -> Box<dyn Processor> {
    let mut p = dsp::create(f.kind).unwrap();
    if f.kind.is_suite() {
        use dsp::suite::studio;
        let _ = p.swap_data(studio::values_data(f.kind, &studio::values(f, None)).unwrap());
        p.prepare(SR as f32, 128);
    } else {
        p.prepare(SR as f32, 128);
        p.set_params(&catalog::param_block(f));
    }
    p
}
fn process(p: &mut dyn Processor, l: &mut [f32], r: &mut [f32]) {
    for (i, (a, b)) in l.chunks_mut(128).zip(r.chunks_mut(128)).enumerate() {
        p.process(a, b, &ProcessCtx { sample_rate: SR as f32, bpm: 120., beat: i as f64 * 256. / f64::from(SR), playing: true });
    }
}
fn energy(x: &[f32], f: f32) -> f64 {
    let (mut s, mut c) = (0_f64, 0_f64);
    for (i, &v) in x.iter().enumerate() {
        let a = std::f64::consts::TAU * f64::from(f) * i as f64 / f64::from(SR);
        s += f64::from(v) * a.sin();
        c += f64::from(v) * a.cos();
    }
    s * s + c * c
}
fn peak(x: &[f32]) -> f32 {
    x.iter().map(|x| x.abs()).fold(0., f32::max)
}
#[test]
fn octave_wet_processor_has_octave_and_reverb_tail() {
    let mut l: Vec<_> = (0..SR as usize * 3)
        .map(|i| if i < SR as usize * 2 { 0.12 * (std::f32::consts::TAU * 220. * i as f32 / SR as f32).sin() } else { 0. })
        .collect();
    let mut r = l.clone();
    let mut pitch = make(&effect("lyric", FxKind::Lyric, 9001));
    process(pitch.as_mut(), &mut l, &mut r);
    let steady = &l[SR as usize..SR as usize * 2];
    let ratio = energy(steady, 440.) / energy(steady, 220.).max(1e-10);
    println!("octave/fundamental energy ratio {ratio:.2}");
    assert!(ratio > 10., "shift must be an octave, not a dry leak: {ratio}");
    let mut reverb = make(&effect("reverb", FxKind::Reverb, 9002));
    process(reverb.as_mut(), &mut l, &mut r);
    assert!(l.iter().chain(&r).all(|x| x.is_finite()));
    let tail = peak(&l[SR as usize * 2 + SR as usize / 4..]);
    println!("wet-tail peak {tail}");
    assert!(tail > 1e-5, "reverb must have a real tail");
}
#[test]
fn adding_wet_return_does_not_change_rendered_dry_lead() {
    let e = Engine::new(demo::sketch_project(), Arc::new(NoPlugins));
    let src = e.project().inserts[3].clone();
    let cancel = AtomicBool::new(false);
    let before = e.render_stem(src.id, 0., 8., 0.5, SR, &cancel).unwrap();
    assert!(peak(&before) > 1e-4);
    let mut bus = e.project().inserts[0].clone();
    bus.id = 99000;
    bus.name = "Octave-up reverb return".into();
    bus.fx.clear();
    bus.sends.clear();
    bus.master = true;
    bus.vol = VOL_UNITY;
    let mut send = src.clone();
    send.sends.push(InsertSend { to: bus.id, gain: recipe()["sendGain"].as_f64().unwrap() as f32 });
    e.apply(
        &[
            Op::PutInsert { insert: bus.clone() },
            Op::PutFx { insert_id: bus.id, fx: effect("lyric", FxKind::Lyric, 99001), index: None },
            Op::PutFx { insert_id: bus.id, fx: effect("reverb", FxKind::Reverb, 99002), index: None },
            Op::PutInsert { insert: send },
        ],
        false,
        None,
    )
    .unwrap();
    let after = e.render_stem(src.id, 0., 8., 0.5, SR, &cancel).unwrap();
    assert_eq!(before.len(), after.len());
    let max_difference = before.iter().zip(&after).map(|(a, b)| (a - b).abs()).fold(0., f32::max);
    println!("dry peak difference {max_difference}");
    assert!(max_difference < 1e-6, "dry stem changed after adding separate return: {max_difference}");
    let wet = e.render_stem(bus.id, 0., 8., 0.5, SR, &cancel).unwrap();
    assert!(peak(&wet) > 1e-5, "wet return is silent");
}
