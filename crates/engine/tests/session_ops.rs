//! StinStudio Session view, phase 2a: the Session ops (`docs/stinstudio/specs/session-view.md`,
//! "Proposed: ops"): success and refusal of each, the session cases of the existing ops, undo,
//! and the file round trip of a grid built by ops.

use std::sync::Arc;

use wave_engine::ops::apply_all;
use wave_engine::*;

fn plain() -> Project {
    let mut p = Project::routed();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    p.bpm = 120.0;
    p
}

fn clip(id: Id, track: u32, kind: &str, source: Id, len: f64) -> Clip {
    serde_json::from_value(serde_json::json!({
        "id": id, "track": track, "start": 0.0, "len": len, "offset": 0.0, "kind": kind, "ref": source,
        "muted": false, "gain": 0.0
    }))
    .unwrap()
}

fn scene(id: Id) -> Scene {
    Scene { id, name: format!("Scene {id}"), color: "#8b93a1".into() }
}

fn slot(scene: Id, clip: Clip) -> SessionSlot {
    SessionSlot { scene, clip }
}

fn put_scene(id: Id) -> Op {
    Op::PutScene { scene: scene(id), index: None }
}

fn put(slots: Vec<SessionSlot>) -> Op {
    Op::PutSessionSlots { slots }
}

/// A project with an audio source (id 900), two scenes (901, 902) and the first pattern's id.
fn grid() -> (Project, Id) {
    let mut p = plain();
    p.sources.push(
        serde_json::from_value(serde_json::json!({
            "id": 900, "name": "loop", "color": "#888888", "path": "loop.wav", "dur": 4.0, "sr": 48000, "ch": 2, "peakDb": 0.0
        }))
        .unwrap(),
    );
    let pid = p.patterns[0].id;
    apply_all(&mut p, &[put_scene(901), put_scene(902)]).unwrap();
    (p, pid)
}

fn refused(p: &Project, ops: &[Op]) -> OpError {
    let mut q = p.clone();
    let e = apply_all(&mut q, ops).unwrap_err();
    assert_eq!(&q, p, "a refused batch leaves the project unchanged");
    e
}

#[test]
fn put_session_slots_inserts_replaces_and_refuses_bad_slots() {
    let (mut p, pid) = grid();
    let d =
        apply_all(&mut p, &[put(vec![slot(901, clip(1000, 0, "pat", pid, 4.0)), slot(902, clip(1001, 1, "audio", 900, 2.0))])]).unwrap();
    assert!(d.timeline);
    assert_eq!(p.stin.session.slots.len(), 2);
    assert!(p.next_id > 1001, "slot ids come from nextId");
    // replace by clip id, in place, even into the cell it already holds
    let mut c = clip(1000, 0, "pat", pid, 8.0);
    c.gain = -3.0;
    apply_all(&mut p, &[put(vec![slot(901, c.clone())])]).unwrap();
    assert_eq!(p.stin.session.slots[0].clip, c);
    // two slots swap columns in one batch (a lane reorder)
    apply_all(&mut p, &[put(vec![slot(901, clip(1002, 1, "pat", pid, 4.0))])]).unwrap();
    apply_all(&mut p, &[put(vec![slot(901, clip(1000, 1, "pat", pid, 4.0)), slot(901, clip(1002, 0, "pat", pid, 4.0))])]).unwrap();

    // a second clip in an occupied cell
    assert!(matches!(refused(&p, &[put(vec![slot(901, clip(1003, 1, "pat", pid, 4.0))])]), OpError::Invalid(_)));
    // a missing scene
    assert_eq!(refused(&p, &[put(vec![slot(7777, clip(1003, 2, "pat", pid, 4.0))])]), OpError::Missing { what: "scene", id: 7777 });
    // a clip that does not start at 0
    let mut c = clip(1003, 2, "pat", pid, 4.0);
    c.start = 1.0;
    assert!(matches!(refused(&p, &[put(vec![slot(901, c)])]), OpError::Invalid(_)));
    // automation and comp clips
    let a = p.alloc_id();
    p.automations.push(
        serde_json::from_value(serde_json::json!({
            "id": a, "name": "A", "color": "#888888", "target": { "kind": "fx", "fxId": 1, "param": "x" }, "points": []
        }))
        .unwrap(),
    );
    assert!(matches!(refused(&p, &[put(vec![slot(901, clip(1003, 2, "auto", a, 4.0))])]), OpError::Invalid(_)));
    // a group
    let mut c = clip(1003, 2, "pat", pid, 4.0);
    c.group = Some(5000);
    assert!(matches!(refused(&p, &[put(vec![slot(901, c)])]), OpError::Invalid(_)));
    // the shared clip checks: a missing track, a missing source, an empty region
    assert!(matches!(refused(&p, &[put(vec![slot(901, clip(1003, 99, "pat", pid, 4.0))])]), OpError::Invalid(_)));
    assert_eq!(refused(&p, &[put(vec![slot(901, clip(1003, 2, "audio", 4242, 4.0))])]), OpError::Missing { what: "clip source", id: 4242 });
    assert!(matches!(refused(&p, &[put(vec![slot(901, clip(1003, 2, "pat", pid, 0.0))])]), OpError::Invalid(_)));
    // ids are unique across Playlist and Session clips, both ways
    p.clips.push(clip(1500, 0, "pat", pid, 4.0));
    assert!(matches!(refused(&p, &[put(vec![slot(901, clip(1500, 3, "pat", pid, 4.0))])]), OpError::Invalid(_)));
    assert!(matches!(refused(&p, &[Op::PutClips { clips: vec![clip(1000, 3, "pat", pid, 4.0)] }]), OpError::Invalid(_)));

    let d = apply_all(&mut p, &[Op::RemoveSessionSlots { ids: vec![1000, 4242] }]).unwrap();
    assert!(d.timeline);
    assert!(p.stin.session.slots.iter().all(|s| s.clip.id != 1000));
}

#[test]
fn scenes_insert_rename_move_and_remove_with_their_slots() {
    let (mut p, pid) = grid();
    apply_all(&mut p, &[Op::PutScene { scene: scene(903), index: Some(0) }, Op::PutScene { scene: scene(904), index: Some(99) }]).unwrap();
    let order = |p: &Project| p.stin.session.scenes.iter().map(|s| s.id).collect::<Vec<_>>();
    assert_eq!(order(&p), vec![903, 901, 902, 904]);
    let mut renamed = scene(901);
    renamed.name = "Drop".into();
    renamed.color = "#ff0000".into();
    apply_all(&mut p, &[Op::PutScene { scene: renamed.clone(), index: Some(3) }]).unwrap();
    assert_eq!(order(&p), vec![903, 901, 902, 904], "a rename keeps the row");
    assert_eq!(p.stin.session.scenes[1], renamed);
    apply_all(&mut p, &[Op::MoveScene { id: 903, to: 2 }]).unwrap();
    assert_eq!(order(&p), vec![901, 902, 903, 904]);
    apply_all(&mut p, &[Op::MoveScene { id: 901, to: 99 }]).unwrap();
    assert_eq!(order(&p), vec![902, 903, 904, 901]);
    assert_eq!(refused(&p, &[Op::MoveScene { id: 1, to: 0 }]), OpError::Missing { what: "scene", id: 1 });

    apply_all(&mut p, &[put(vec![slot(902, clip(1000, 0, "pat", pid, 4.0)), slot(903, clip(1001, 0, "pat", pid, 4.0))])]).unwrap();
    apply_all(&mut p, &[Op::RemoveScene { id: 902 }]).unwrap();
    assert_eq!(order(&p), vec![903, 904, 901]);
    assert_eq!(p.stin.session.slots.iter().map(|s| s.clip.id).collect::<Vec<_>>(), vec![1001]);
    assert_eq!(refused(&p, &[Op::RemoveScene { id: 902 }]), OpError::Missing { what: "scene", id: 902 });

    // at most SESSION_SCENES_MAX scenes
    let mut q = plain();
    let ops: Vec<Op> = (0..SESSION_SCENES_MAX as Id).map(|i| put_scene(10_000 + i)).collect();
    apply_all(&mut q, &ops).unwrap();
    assert!(matches!(refused(&q, &[put_scene(1)]), OpError::Invalid(_)));
}

#[test]
fn launch_quantize_is_a_params_only_op() {
    let mut p = plain();
    let d = apply_all(&mut p, &[Op::SetLaunchQuantize { quantize: LaunchQuantize::FourBars }]).unwrap();
    assert_eq!(d, Dirty { params: true, ..Default::default() });
    assert_eq!(p.stin.session.quantize, LaunchQuantize::FourBars);
    let wire = serde_json::to_value(Op::SetLaunchQuantize { quantize: LaunchQuantize::TwoBars }).unwrap();
    assert_eq!(wire, serde_json::json!({ "op": "setLaunchQuantize", "quantize": "twoBars" }));
}

#[test]
fn removing_a_track_pattern_or_source_takes_its_slots() {
    let (mut p, pid) = grid();
    apply_all(
        &mut p,
        &[put(vec![
            slot(901, clip(1000, 1, "pat", pid, 4.0)),
            slot(901, clip(1001, 2, "audio", 900, 4.0)),
            slot(902, clip(1002, 3, "pat", pid, 4.0)),
            slot(902, clip(1003, 0, "audio", 900, 4.0)),
        ])],
    )
    .unwrap();
    let lanes = |p: &Project| p.stin.session.slots.iter().map(|s| (s.clip.id, s.clip.track)).collect::<Vec<_>>();
    let mut q = p.clone();
    let t1 = q.tracks[1].id;
    apply_all(&mut q, &[Op::RemoveTrack { id: t1 }]).unwrap();
    assert_eq!(lanes(&q), vec![(1001, 1), (1002, 2), (1003, 0)], "the column goes, the ones right of it move left");
    let mut q = p.clone();
    apply_all(&mut q, &[Op::RemovePattern { id: pid }]).unwrap();
    assert_eq!(lanes(&q), vec![(1001, 2), (1003, 0)]);
    let mut q = p.clone();
    apply_all(&mut q, &[Op::RemoveSource { id: 900 }]).unwrap();
    assert_eq!(lanes(&q), vec![(1000, 1), (1002, 3)]);
}

#[test]
fn an_unmuted_pattern_slot_thaws_its_frozen_channel() {
    let (mut p, pid) = grid();
    let ch = p.patterns[0].notes.first().map(|n| n.ch).unwrap_or(p.channels[0].id);
    if p.patterns[0].notes.is_empty() {
        p.patterns[0].notes.push(serde_json::from_value(serde_json::json!({ "ch": ch, "step": 0.0, "len": 1.0 })).unwrap());
    }
    p.clips.retain(|c| !(c.kind == ClipKind::Pat && c.source == pid));
    p.channels.iter_mut().find(|c| c.id == ch).unwrap().frozen = true;
    let mut muted = clip(1000, 0, "pat", pid, 4.0);
    muted.muted = true;
    apply_all(&mut p, &[put(vec![slot(901, muted)])]).unwrap();
    assert!(p.channels.iter().find(|c| c.id == ch).unwrap().frozen, "a muted slot plays nothing");
    apply_all(&mut p, &[put(vec![slot(901, clip(1000, 0, "pat", pid, 4.0))])]).unwrap();
    assert!(!p.channels.iter().find(|c| c.id == ch).unwrap().frozen);
}

#[test]
fn ops_build_a_grid_that_undoes_and_round_trips_through_the_file() {
    let p = plain();
    let pid = p.patterns[0].id;
    let e = Engine::new(p, Arc::new(NoPlugins));
    let scenes = [901, 902, 903];
    e.apply(&scenes.map(put_scene), false, None).unwrap();
    // 10 slots: 4 + 3 + 3
    let mut slots = vec![];
    let mut id = 1000;
    for (i, &sc) in scenes.iter().enumerate() {
        for t in 0..(if i == 0 { 4 } else { 3 }) {
            slots.push(slot(sc, clip(id, t, "pat", pid, 4.0 + t as f64)));
            id += 1;
        }
    }
    e.apply(&[put(slots)], false, None).unwrap();
    e.set_launch_quantize(LaunchQuantize::Half).unwrap();
    let built = e.project();
    assert_eq!(built.stin.session.slots.len(), 10);
    assert_eq!(built.stin.session.quantize, LaunchQuantize::Half);

    // undo of removeScene restores its slots
    e.apply(&[Op::RemoveScene { id: 902 }], false, None).unwrap();
    assert_eq!(e.project().stin.session.slots.len(), 7);
    assert!(e.undo());
    assert_eq!(e.project(), built);
    // undo of setLaunchQuantize
    assert!(e.undo());
    assert_eq!(e.project().stin.session.quantize, LaunchQuantize::Bar);
    assert!(e.redo());

    let dir = std::env::temp_dir().join(format!("stin-session-ops-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("song.synkopa");
    e.save(&path).unwrap();
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(v["project"]["stin"]["session"]["slots"].as_array().unwrap().len(), 10);
    let other = Engine::new(Project::empty(), Arc::new(NoPlugins));
    other.open(&path).unwrap();
    // the file carries the suite mark (its sampler channels are as this app wrote them)
    let mut got = other.project();
    assert_eq!(got.stin.suite, SUITE_UPGRADE);
    got.stin.suite = built.stin.suite;
    assert_eq!(got, built);

    // emptied by ops, the grid is not written at all
    let ops: Vec<Op> =
        scenes.iter().map(|&id| Op::RemoveScene { id }).chain([Op::SetLaunchQuantize { quantize: LaunchQuantize::Bar }]).collect();
    e.apply(&ops, false, None).unwrap();
    e.save(&path).unwrap();
    // (the suite mark stays: the starter kit's sampler channels)
    assert!(!std::fs::read_to_string(&path).unwrap().contains("\"session"));
}

#[test]
fn opening_drops_slots_the_ops_would_refuse() {
    let (mut p, pid) = grid();
    apply_all(&mut p, &[put(vec![slot(901, clip(1000, 0, "pat", pid, 4.0))])]).unwrap();
    let good = p.stin.session.clone();
    let mut bad = p.clone();
    bad.clips.push(clip(1500, 0, "pat", pid, 4.0));
    let good_clips = bad.clips.clone();
    // a clip id the Playlist holds, a missing source, a removed scene
    bad.stin.session.slots.push(slot(902, clip(1500, 1, "pat", pid, 4.0)));
    bad.stin.session.slots.push(slot(902, clip(1501, 2, "audio", 4242, 4.0)));
    bad.stin.session.slots.push(slot(7777, clip(1502, 3, "pat", pid, 4.0)));
    let e = Engine::new(Project::empty(), Arc::new(NoPlugins));
    e.set_project(bad, None, None).unwrap();
    assert_eq!(e.project().stin.session, good);
    assert_eq!(e.project().clips, good_clips);
}
