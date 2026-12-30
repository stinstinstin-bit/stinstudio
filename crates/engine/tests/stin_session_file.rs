//! StinStudio project data (`docs/stinstudio/specs/project-migration.md`, the Session part of
//! `session-view.md`): a project without StinStudio data loads and saves byte for byte as the
//! StinStudio writer saved it (golden files written by the code before `Project::stin` existed),
//! and Session data round-trips through the file, written only when present.

use std::sync::Arc;

use wave_engine::*;

/// Eight routed tracks, no effects anywhere, 120 BPM.
fn plain() -> Project {
    let mut p = Project::routed();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    p.bpm = 120.0;
    p
}

fn clip(id: Id, track: u32, kind: &str, source: Id, start: f64, len: f64) -> Clip {
    serde_json::from_value(serde_json::json!({
        "id": id, "track": track, "start": start, "len": len, "offset": 0.0, "kind": kind, "ref": source,
        "muted": false, "gain": 0.0
    }))
    .unwrap()
}

fn scene(id: Id) -> Scene {
    Scene { id, name: format!("Scene {id}"), color: "#cfc4cc".into() }
}

fn slot(scene: Id, clip: Clip) -> SessionSlot {
    SessionSlot { scene, clip }
}

/// `v` with every color blanked.
fn without_colors(mut v: serde_json::Value) -> serde_json::Value {
    match &mut v {
        serde_json::Value::Object(m) => {
            m.iter_mut().for_each(|(k, x)| *x = if k == "color" { "".into() } else { without_colors(x.take()) })
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(|x| *x = without_colors(x.take())),
        _ => {}
    }
    v
}

#[test]
fn a_project_without_session_data_loads_and_saves_unchanged() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for (name, golden) in [("routed", "stin_upstream_routed.synkopa"), ("demo_v1", "stin_upstream_demo_v1.synkopa")] {
        let e = Engine::new(Project::empty(), Arc::new(NoPlugins));
        if name == "routed" {
            e.set_project(Project::routed(), None, None).unwrap();
        } else {
            // a copy: the upgrade on open keeps the file as it was beside it
            let tmp = std::env::temp_dir().join(format!("stin-session-v1-{}.wave", std::process::id()));
            std::fs::copy(fixtures.join("demo_v1.wave"), &tmp).unwrap();
            e.open(&tmp).unwrap();
        }
        let dir = std::env::temp_dir().join(format!("stin-session-file-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.synkopa");
        e.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        // the v1 demo holds a Reverb: it opens upgraded to Expanse (the suite upgrade), and that
        // is StinStudio data, so only its round trip is checked here
        let upgraded = name == "demo_v1";
        let want = if upgraded {
            assert!(text.contains("\"stin\"") && text.contains("\"expanse\""), "{name}: opens upgraded and says so");
            text.clone()
        } else {
            // Its sampler channels open in Chop's Classic (the suite upgrade). The look mark
            // also prevents a later custom color from being remapped when this file reopens.
            // Still require exactly those two migration marks: no session or other new data.
            let mut doc: serde_json::Value = serde_json::from_str(&text).unwrap();
            let stin = doc["project"].as_object_mut().unwrap().remove("stin").expect("the migration marks");
            assert_eq!(
                stin,
                serde_json::json!({ "format": 1, "suite": SUITE_UPGRADE, "look": 1 }),
                "{name}: only the suite and look marks"
            );
            let golden: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(fixtures.join(golden)).unwrap()).unwrap();
            // StinStudio's own track and mixer colors aside: they are the look, not the format
            let (doc, golden) = (without_colors(doc), without_colors(golden));
            assert!(doc == golden, "{name}: saved differently from the StinStudio writer (tests/fixtures/{golden})");
            text.clone()
        };
        assert!(text == want, "{name}: saved differently");
        // and it opens back to the same project, saving the same bytes again
        let before = e.project();
        e.open(&path).unwrap();
        assert_eq!(e.project(), before, "{name}: the round trip changed the project");
        e.save(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), want, "{name}: a second save differs");

        // Explicitly choose a color outside the look's swatches. It must survive
        // both save and reopen, rather than being migrated again as an old color.
        let mut custom = e.project();
        custom.tracks[0].color = "#00ff00".into();
        e.set_project(custom, None, None).unwrap();
        e.save(&path).unwrap();
        let custom_text = std::fs::read_to_string(&path).unwrap();
        e.open(&path).unwrap();
        assert_eq!(e.project().tracks[0].color, "#00ff00", "{name}: a chosen color was remapped");
        e.save(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), custom_text, "{name}: custom color save changed");
    }
}

#[test]
fn session_data_round_trips_through_the_file_and_is_written_only_when_present() {
    let mut p = plain();
    let pid = p.patterns[0].id;
    let (s1, s2) = (p.alloc_id(), p.alloc_id());
    p.stin.session.scenes = vec![scene(s1), scene(s2)];
    let id = p.alloc_id();
    p.stin.session.slots = vec![slot(s2, clip(id, 3, "pat", pid, 0.0, 8.0))];
    p.stin.session.quantize = LaunchQuantize::TwoBars;
    let e = Engine::new(p, Arc::new(NoPlugins));
    let dir = std::env::temp_dir().join(format!("stin-session-rt-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("song.synkopa");
    e.save(&path).unwrap();
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let stin = &v["project"]["stin"];
    assert_eq!(stin["format"], 1);
    assert_eq!(stin["session"]["quantize"], "twoBars");
    assert_eq!(stin["session"]["slots"][0]["clip"]["id"], id);
    let before = e.project();
    let other = Engine::new(Project::empty(), Arc::new(NoPlugins));
    other.open(&path).unwrap();
    assert_eq!(other.project(), before);
    // a hand-edited file: a slot on a missing scene and one on a missing track are dropped
    let mut bad = before.clone();
    bad.stin.session.slots.push(slot(9999, clip(id + 100, 0, "pat", pid, 0.0, 4.0)));
    bad.stin.session.slots.push(slot(s1, clip(id + 101, 99, "pat", pid, 0.0, 4.0)));
    let e2 = Engine::new(Project::empty(), Arc::new(NoPlugins));
    e2.set_project(bad, None, None).unwrap();
    assert_eq!(e2.project().stin.session, before.stin.session);
}
