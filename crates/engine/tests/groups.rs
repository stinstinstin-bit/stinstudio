//! Playlist groups: clip groups (FL's "Group selected", Shift+G) and track groups (FL's "Group
//! with above track"). The engine keeps their invariants at the end of every batch
//! (`ops::normalize_groups`), carries them through track removal, and treats a group's fold like a
//! lane height: saved with the song, not an undo step.

use std::sync::Arc;

use wave_engine::*;

fn project() -> Project {
    let mut p = wave_engine::demo::routed_project();
    let clip = |id: Id, track: u32, start: f64| Clip {
        id,
        track,
        start,
        len: 4.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: 1,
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
        root: CLIP_ROOT,
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        group: None,
    };
    p.clips = vec![clip(500, 0, 0.0), clip(501, 1, 4.0), clip(502, 2, 8.0)];
    p.next_id = p.next_id.max(600);
    p
}

fn grouped(p: &Project, ids: &[Id], g: Id) -> Vec<Clip> {
    p.clips.iter().filter(|c| ids.contains(&c.id)).map(|c| Clip { group: Some(g), ..c.clone() }).collect()
}

#[test]
fn old_projects_load_without_groups_and_write_none() {
    let p = project();
    let text = serde_json::to_string(&p).unwrap();
    assert!(!text.contains("\"group\""), "an ungrouped clip writes no group");
    assert!(!text.contains("\"grouped\"") && !text.contains("\"collapsed\""), "a plain track writes no group fields");
    // a project saved before groups existed (no such fields) reads as ungrouped
    let back: Project = serde_json::from_str(&text).unwrap();
    assert!(back.clips.iter().all(|c| c.group.is_none()));
    assert!(back.tracks.iter().all(|t| !t.grouped && !t.collapsed));
}

#[test]
fn groups_round_trip_through_the_project_file() {
    let mut p = project();
    let g = p.next_id;
    let clips = grouped(&p, &[500, 501], g);
    let mut t1 = p.tracks[1].clone();
    t1.grouped = true;
    let mut t0 = p.tracks[0].clone();
    t0.collapsed = true;
    ops::apply_all(&mut p, &[Op::PutClips { clips }, Op::PutTrack { track: t1 }, Op::PutTrack { track: t0 }]).unwrap();
    assert!(p.next_id > g, "a group id is never handed out again");
    let back: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert_eq!(back, p);
    assert_eq!(back.clips.iter().filter(|c| c.group == Some(g)).count(), 2);
    assert!(back.tracks[1].grouped && back.tracks[0].collapsed);
}

#[test]
fn a_clip_group_left_with_one_clip_dissolves() {
    let mut p = project();
    let g = 900;
    let clips = grouped(&p, &[500, 501, 502], g);
    ops::apply_all(&mut p, &[Op::PutClips { clips }]).unwrap();
    // deleting one member leaves a group of two
    ops::apply_all(&mut p, &[Op::RemoveClips { ids: vec![502] }]).unwrap();
    assert_eq!(p.clips.iter().filter(|c| c.group == Some(g)).count(), 2);
    // deleting another leaves one clip: it is no longer grouped
    ops::apply_all(&mut p, &[Op::RemoveClips { ids: vec![501] }]).unwrap();
    assert!(p.clips.iter().all(|c| c.group.is_none()));
    // a group of one is never stored
    let mut q = project();
    let one = grouped(&q, &[500], 901);
    ops::apply_all(&mut q, &[Op::PutClips { clips: one }]).unwrap();
    assert!(q.clips.iter().all(|c| c.group.is_none()));
}

#[test]
fn removing_a_track_takes_its_grouped_clips_out_of_the_group() {
    let mut p = project();
    let clips = grouped(&p, &[500, 501], 900);
    ops::apply_all(&mut p, &[Op::PutClips { clips }]).unwrap();
    let id = p.tracks[1].id;
    ops::apply_all(&mut p, &[Op::RemoveTrack { id }]).unwrap();
    assert!(p.clips.iter().all(|c| c.group.is_none()), "the one clip left is no longer grouped");
}

#[test]
fn the_first_track_never_is_a_sub_track_and_only_a_group_folds() {
    let mut p = project();
    let mut t0 = p.tracks[0].clone();
    t0.grouped = true;
    let mut t3 = p.tracks[3].clone();
    t3.collapsed = true; // track 3 has no sub-tracks
    ops::apply_all(&mut p, &[Op::PutTrack { track: t0 }, Op::PutTrack { track: t3 }]).unwrap();
    assert!(!p.tracks[0].grouped);
    assert!(!p.tracks[3].collapsed);
}

#[test]
fn removing_a_groups_first_track_hands_the_group_to_its_first_sub_track() {
    let mut p = project();
    // tracks 2, 3, 4 form a group led by track 2 (folded); track 5 stands alone
    let mut puts = Vec::new();
    for i in [3usize, 4] {
        let mut t = p.tracks[i].clone();
        t.grouped = true;
        puts.push(Op::PutTrack { track: t });
    }
    let mut lead = p.tracks[2].clone();
    lead.collapsed = true;
    puts.push(Op::PutTrack { track: lead.clone() });
    ops::apply_all(&mut p, &puts).unwrap();
    ops::apply_all(&mut p, &[Op::RemoveTrack { id: lead.id }]).unwrap();
    // old tracks 3, 4 are now 2, 3: still one group, led by the first, still folded; it did not join track 1
    assert!(!p.tracks[2].grouped && p.tracks[2].collapsed);
    assert!(p.tracks[3].grouped);
    assert!(!p.tracks[4].grouped);
    // removing a sub-track leaves the rest of the group as it was
    let sub = p.tracks[3].id;
    ops::apply_all(&mut p, &[Op::RemoveTrack { id: sub }]).unwrap();
    assert!(!p.tracks[2].grouped && !p.tracks[2].collapsed, "a group with no sub-tracks left does not stay folded");
}

#[test]
fn folding_a_group_is_view_state_not_an_undo_step() {
    let e = Engine::new(project(), Arc::new(NoPlugins));
    let p0 = e.project();
    // grouping is an edit: one undo step
    let mut t1 = p0.tracks[1].clone();
    t1.grouped = true;
    e.apply(&[Op::PutTrack { track: t1 }], false, None).unwrap();
    // an ordinary edit after it
    let mut t5 = e.project().tracks[5].clone();
    t5.muted = true;
    e.apply(&[Op::PutTrack { track: t5 }], false, None).unwrap();
    // folding the group adds no undo step
    let mut t0 = e.project().tracks[0].clone();
    t0.collapsed = true;
    e.apply(&[Op::PutTrack { track: t0 }], false, None).unwrap();
    assert!(e.project().tracks[0].collapsed);
    // the first undo takes back the mute, and the group stays folded
    assert!(e.undo());
    assert!(!e.project().tracks[5].muted);
    assert!(e.project().tracks[0].collapsed, "undoing an older edit keeps the fold as it is now");
    // the next one ungroups (the fold goes with the group)
    assert!(e.undo());
    assert!(!e.project().tracks[1].grouped);
    assert!(!e.project().tracks[0].collapsed);
    assert!(!e.undo());
}

#[test]
fn a_batch_that_groups_clips_is_one_undo_step() {
    let e = Engine::new(project(), Arc::new(NoPlugins));
    let p0 = e.project();
    let clips = grouped(&p0, &[500, 501, 502], 900);
    e.apply_labeled(&[Op::PutClips { clips }], false, None, Some("Group clips")).unwrap();
    assert_eq!(e.project().clips.iter().filter(|c| c.group == Some(900)).count(), 3);
    assert!(e.undo());
    assert!(e.project().clips.iter().all(|c| c.group.is_none()));
}
