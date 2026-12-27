//! The mixer insert's built-in EQ (`Insert::eq`): heard in a render, automatable, saved only
//! when it is not the default.

use std::sync::Arc;

use wave_engine::*;

const SR: u32 = 48000;

/// RMS of the first difference: a rough measure of the high end.
fn bright(x: &[f32]) -> f32 {
    let left: Vec<f32> = x.iter().step_by(2).copied().collect();
    let d: Vec<f32> = left.windows(2).map(|w| w[1] - w[0]).collect();
    (d.iter().map(|v| v * v).sum::<f32>() / d.len().max(1) as f32).sqrt()
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// Stereo frame index of `beat` at 128 BPM.
fn at(beat: f64) -> usize {
    (beat * 60.0 / 128.0 * SR as f64) as usize * 2
}

fn drums_only() -> Project {
    let mut p = Project::sketch();
    p.inserts[0].fx.clear();
    for t in p.tracks.iter_mut().skip(1) {
        t.muted = true;
    }
    p
}

fn render(p: Project, beats: f64) -> Vec<f32> {
    Engine::new(p, Arc::new(NoPlugins)).render(0.0, beats, 0.0, SR).unwrap()
}

#[test]
fn a_low_pass_on_the_master_darkens_the_mix() {
    let flat = render(drums_only(), 4.0);
    let mut p = drums_only();
    p.inserts[0].eq.lp = 300.0;
    p.inserts[0].eq.slope = FilterSlope::Hard;
    let dark = render(p.clone(), 4.0);
    assert!(rms(&flat) > 0.01);
    assert!(bright(&dark) < bright(&flat) * 0.2, "low-pass did little: {} vs {}", bright(&dark), bright(&flat));
    // switched off it is the plain mix again, sample for sample
    p.inserts[0].eq.on = false;
    assert_eq!(render(p, 4.0), flat);
}

#[test]
fn the_default_eq_leaves_the_render_bit_exact() {
    let mut p = drums_only();
    let a = render(p.clone(), 2.0);
    p.inserts[0].eq = StripEq::default();
    assert_eq!(render(p, 2.0), a);
}

#[test]
fn an_eq_automation_sweeps_the_filter() {
    let mut p = drums_only();
    let lp = StripEq::param_index("lp").unwrap();
    // the low-pass open for two beats, then down at 150 Hz
    p.automations.push(Automation {
        id: 9000,
        name: "Master · LP".into(),
        color: "#eba9cf".into(),
        target: AutoTarget::InsertEq { id: 0, param: "lp".into() },
        points: vec![AutoPoint::at(0.0, 1.0), AutoPoint::at(1.99, 1.0), AutoPoint::at(2.0, StripEq::norm(lp, 150.0))],
    });
    let mut clip = p.clips.iter().find(|c| c.kind == ClipKind::Pat).unwrap().clone();
    clip.id = 9001;
    clip.kind = ClipKind::Auto;
    clip.source = 9000;
    clip.track = 7;
    clip.start = 0.0;
    clip.len = 8.0;
    clip.offset = 0.0;
    p.clips.push(clip);
    let out = render(p, 4.0);
    let (before, after) = (bright(&out[at(0.0)..at(1.9)]), bright(&out[at(2.2)..at(4.0)]));
    assert!(after < before * 0.25, "automated low-pass did not close: {before} → {after}");
}

#[test]
fn the_eq_is_saved_only_when_set_and_old_projects_load_flat() {
    let mut p = drums_only();
    let json = serde_json::to_string(&p.inserts).unwrap();
    assert!(!json.contains("\"eq\":{"), "a default EQ is not written: {json}");
    p.inserts[1].eq.mid = -4.5;
    p.inserts[1].eq.hp = 80.0;
    p.inserts[1].eq.slope = FilterSlope::Gentle;
    let json = serde_json::to_string(&p).unwrap();
    assert!(json.contains("\"midF\":1000.0") && json.contains("\"slope\":\"gentle\""));
    let back: Project = serde_json::from_str(&json).unwrap();
    assert_eq!(back.inserts[1].eq, p.inserts[1].eq);
    assert_eq!(back.inserts[0].eq, StripEq::default());
    // a partial object (an older or hand-written file) fills in the rest
    let v: serde_json::Value = serde_json::from_str(r#"{"lo": 3}"#).unwrap();
    let e: StripEq = serde_json::from_value(v).unwrap();
    assert_eq!(e, StripEq { lo: 3.0, ..StripEq::default() });
}

#[test]
fn an_insert_eq_target_round_trips_through_the_project_file() {
    let t = AutoTarget::InsertEq { id: 3, param: "hpF".into() };
    let json = serde_json::to_string(&t).unwrap();
    assert_eq!(json, r#"{"kind":"insertEq","id":3,"param":"hpF"}"#);
    assert_eq!(serde_json::from_str::<AutoTarget>(&json).unwrap(), t);
}
