//! The notes played into an effect's key insert reach it with their keys and velocities
//! (`Processor::note_events`): Forge's "Feedback follows: Note" tunes its feedback to the note
//! played, so keying it to the Drums changes its sound, which it can't without the notes' keys.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use wave_engine::catalog::new_fx;
use wave_engine::model::*;
use wave_engine::{Engine, NoPlugins, Op};

const SR: u32 = 48000;

fn insert_id(p: &Project, name: &str) -> Id {
    p.inserts.iter().find(|m| m.name == name).unwrap_or_else(|| panic!("no insert {name}")).id
}

/// Forge in Drive with feedback tuned by `follow` (0 Off, 2 Note), keyed to `key`.
fn forge(id: Id, follow: f64, key: Option<Id>, bpm: f64) -> Fx {
    let mut f = new_fx(id, FxKind::Forge, bpm);
    for (k, v) in [("mode", 1.0), ("drive.bands", 5.0), ("drive.feedback", 50.0), ("drive.follow", follow)] {
        f.params.insert(k.into(), v);
    }
    f.key = key;
    f
}

fn diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}

#[test]
fn a_keyed_effect_follows_the_notes_played_into_its_key() {
    let p = wave_engine::demo::sketch_project();
    let (drums, bass, bpm) = (insert_id(&p, "Drums"), insert_id(&p, "Bass"), p.bpm);
    let e = Engine::new(p, Arc::new(NoPlugins));
    let cancel = AtomicBool::new(false);
    let take = |fx: Fx| {
        e.apply(&[Op::PutFx { insert_id: bass, fx, index: None }], false, None).unwrap();
        let out = e.render_stem(bass, 0.0, 4.0, 0.0, SR, &cancel).unwrap();
        e.apply(&[Op::RemoveFx { fx_id: 7300 }], false, None).unwrap();
        out
    };
    let off_keyed = take(forge(7300, 0.0, Some(drums), bpm));
    let off_unkeyed = take(forge(7300, 0.0, None, bpm));
    let note_keyed = take(forge(7300, 2.0, Some(drums), bpm));
    let note_unkeyed = take(forge(7300, 2.0, None, bpm));
    assert!(diff(&off_keyed, &off_unkeyed) < 1e-6, "keying alone leaves Forge's Drive as it was");
    let d = diff(&note_keyed, &note_unkeyed);
    assert!(d > 1e-3, "the drums' notes retune the feedback: {d}");
}

/// Forge's Morph blends toward the B side stored on the effect ("Store B"), in a render and
/// after a live edit stores or clears it.
#[test]
fn forge_morphs_toward_its_stored_b_side() {
    let p = wave_engine::demo::sketch_project();
    let (bass, bpm) = (insert_id(&p, "Bass"), p.bpm);
    let e = Engine::new(p, Arc::new(NoPlugins));
    let cancel = AtomicBool::new(false);
    let mut fx = new_fx(7400, FxKind::Forge, bpm);
    fx.params.insert("morph".into(), 100.0);
    fx.params.insert("morph.on".into(), 1.0);
    let mut b = fx.params.clone();
    b.insert("bass.drive".into(), 100.0);
    b.insert("out".into(), -12.0);
    let put = |f: &Fx| e.apply(&[Op::PutFx { insert_id: bass, fx: f.clone(), index: None }], false, None).unwrap();
    let take = || e.render_stem(bass, 0.0, 2.0, 0.0, SR, &cancel).unwrap();
    put(&fx);
    let a_only = take();
    fx.morph = Some(b);
    put(&fx);
    let morphed = take();
    fx.morph = None;
    put(&fx);
    let cleared = take();
    assert!(diff(&a_only, &morphed) > 1e-3, "the stored B side changes the sound");
    assert!(diff(&a_only, &cleared) < 1e-6, "Clear B goes back to the A side alone");
}
