//! The built-in effects' parameters and presets, as the engine serves them (`fx_catalog`), written
//! to `ui/src/lib/__fixtures__/fx-catalog.json`. The UI's in-browser mock keeps its own copy
//! (`ui/src/api/mockData.ts`); a UI test checks the copy against this file, so the mock cannot
//! drift from the engine unnoticed.

use wave_engine::catalog::{catalog, params, sets_latency, BUILTIN};

#[test]
fn the_ui_fx_catalog_fixture_matches() {
    let c = catalog();
    let mut v = serde_json::json!({ "types": c.types, "presets": c.presets, "suite": c.suite });
    // only what the mock mirrors: built-in types and their presets
    v["order"] = serde_json::to_value(&BUILTIN[..]).unwrap();
    // the parameters automation leaves alone because they move latency (`sets_latency`)
    let lat: Vec<String> = BUILTIN
        .iter()
        .flat_map(|&k| {
            params(k)
                .iter()
                .filter(move |d| sets_latency(k, d.id))
                .map(move |d| format!("{}.{}", serde_json::to_value(k).unwrap().as_str().unwrap(), d.id))
        })
        .collect();
    v["latencyParams"] = serde_json::to_value(lat).unwrap();
    let text = serde_json::to_string_pretty(&v).unwrap() + "\n";
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/lib/__fixtures__/fx-catalog.json");
    if std::env::var("WAVE_WRITE_FIXTURES").is_ok() {
        std::fs::write(&path, &text).unwrap();
    }
    let on_disk = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
    assert_eq!(
        on_disk, text,
        "ui/src/lib/__fixtures__/fx-catalog.json is stale: run with WAVE_WRITE_FIXTURES=1 cargo test -p wave-engine --test ui_fx_catalog_fixture"
    );
}

/// The suite effects' tables, presets and faces (and Vertex's) are too long to copy by hand into
/// the mock: the mock loads them from `ui/src/api/suiteCatalog.json`, written here.
#[test]
fn the_ui_suite_catalog_matches() {
    let c = catalog();
    let suite: Vec<_> = c.suite.keys().copied().collect();
    let pick = |m: serde_json::Value| -> serde_json::Value {
        let m = m.as_object().unwrap();
        suite.iter().map(|k| serde_json::to_value(k).unwrap().as_str().unwrap().to_owned()).map(|k| (k.clone(), m[&k].clone())).collect()
    };
    let v = serde_json::json!({
        "types": pick(serde_json::to_value(&c.types).unwrap()),
        "presets": pick(serde_json::to_value(&c.presets).unwrap()),
        "suite": c.suite,
        "vertex": c.vertex,
        "chop": c.chop,
        "pulse": c.pulse,
        "grove": c.grove,
    });
    let text = serde_json::to_string(&v).unwrap() + "\n";
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/api/suiteCatalog.json");
    if std::env::var("WAVE_WRITE_FIXTURES").is_ok() {
        std::fs::write(&path, &text).unwrap();
    }
    let on_disk = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
    assert!(
        on_disk == text,
        "ui/src/api/suiteCatalog.json is stale: run with WAVE_WRITE_FIXTURES=1 cargo test -p wave-engine --test ui_fx_catalog_fixture"
    );
}
