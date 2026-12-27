//! The groove pool through the shared action, as `stinstudio --project FILE grooves …` and the
//! app's agents use it: take a groove from a pattern, use it, set the amount, remove it.

use serde_json::{json, Value};
use wave_cli::Files as _;

use crate::headless::Files;

fn call(doc: &dyn wave_cli::Doc, cmd: &str, a: Value) -> Value {
    doc.call(cmd, &a, None).unwrap_or_else(|e| panic!("{cmd}: {e}"))
}

#[test]
fn a_patterns_groove_goes_into_the_pool_and_onto_the_pattern() {
    let doc = Files.create("sketch").unwrap();
    let ctx = call(&*doc, "context", json!({ "full": true }));
    let ch = ctx["project"]["channels"][0]["id"].as_u64().unwrap();
    let notes: Vec<Value> =
        (0..16).map(|s| json!({ "ch": ch, "step": f64::from(s) + if s % 2 == 1 { 0.25 } else { 0.0 }, "len": 0.5 })).collect();
    let pattern = json!({ "id": 9000, "name": "Break", "color": "#4f8ef7", "len": 4, "notes": notes });
    call(&*doc, "apply", json!({ "ops": [{ "op": "putPattern", "pattern": pattern }] }));

    // reading one changes nothing
    let g = call(&*doc, "extract_groove", json!({ "patternId": 9000, "ch": ch }));
    assert_eq!((g["id"].as_u64(), g["name"].as_str(), g["points"].as_array().unwrap().len()), (Some(0), Some("Break groove"), 16));
    assert_eq!(call(&*doc, "grooves", json!({}))["grooves"], json!([]));

    let r = call(&*doc, "grooves", json!({ "extractPattern": 9000, "name": "Lazy", "pattern": 9000, "timing": 80, "random": 10 }));
    assert_eq!((r["grooves"][0]["name"].as_str(), &r["grooves"][0]["patterns"]), (Some("Lazy"), &json!([9000])));
    let id = r["added"].as_u64().unwrap();
    // the pattern's use keeps what a later command does not name
    call(&*doc, "grooves", json!({ "pattern": 9000, "velocity": -50 }));
    let r = call(&*doc, "grooves", json!({ "factory": "mpc62", "amount": 125 }));
    assert_eq!((r["amount"].as_f64(), r["grooves"].as_array().unwrap().len()), (Some(125.0), 2));
    let r = call(&*doc, "grooves", json!({ "remove": "lazy" }));
    assert_eq!(r["grooves"].as_array().unwrap().len(), 1);
    assert_ne!(r["grooves"][0]["id"], json!(id));

    let err = |a: Value| doc.call("grooves", &a, None).unwrap_err();
    assert!(err(json!({ "factory": "nope" })).contains("no factory groove"));
    assert!(err(json!({ "pattern": 9000, "groove": "Lazy" })).contains("no groove"));
    assert!(err(json!({ "pattern": 9000, "timing": 50 })).contains("which groove"));
    assert!(err(json!({ "extractPattern": 9000, "base": "third" })).contains("base"));
    assert!(err(json!({ "amount": 200 })).contains("1.3"));
}

#[test]
fn the_command_line_edits_a_projects_pool() {
    let d = std::env::temp_dir().join(format!("wave-grooves-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let file = d.join("song.stinstudio").display().to_string();
    let run = |args: &[&str]| {
        let mut raw = vec!["--project".to_string(), file.clone()];
        raw.extend(args.iter().map(|s| s.to_string()));
        wave_cli::execute(raw, Some(&Files)).unwrap_or_else(|e| panic!("{args:?}: {e}"))
    };
    wave_cli::execute(vec!["new".into(), file.clone(), "--template".into(), "sketch".into()], Some(&Files)).unwrap();
    run(&["grooves", "--factory", "shuffle8"]);
    assert_eq!(run(&["grooves"])["grooves"][0]["name"], json!("Shuffle 8"));
    let _ = std::fs::remove_dir_all(d);
}
