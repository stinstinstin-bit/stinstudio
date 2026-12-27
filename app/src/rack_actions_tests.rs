//! Racks through the shared action, as the app and `stinstudio --project FILE rack …` use it.

use serde_json::{json, Value};
use wave_cli::Files as _;

use crate::headless::Files;

fn call(doc: &dyn wave_cli::Doc, cmd: &str, a: Value) -> Value {
    doc.call(cmd, &a, None).unwrap_or_else(|e| panic!("{cmd}: {e}"))
}
fn project(doc: &dyn wave_cli::Doc) -> Value {
    call(doc, "context", json!({ "full": true }))["project"].clone()
}

#[test]
fn make_and_take_apart_give_back_the_same_channels() {
    let doc = Files.create("sketch").unwrap();
    let before = project(&*doc)["channels"].as_array().unwrap().clone();
    let ids: Vec<u64> = before.iter().take(2).map(|c| c["id"].as_u64().unwrap()).collect();
    let r = call(&*doc, "rack_make", json!({ "channels": [ids[0], before[1]["name"]], "mode": "drums" }));
    let p = project(&*doc);
    let rack = &p["channels"][0];
    assert_eq!(rack["id"], r["id"]);
    assert_eq!(rack["name"], json!("Drum rack"));
    let pads: Vec<_> = rack["rack"]["chains"].as_array().unwrap().iter().map(|c| (c["chan"].clone(), c["pad"].clone())).collect();
    assert_eq!(pads, [(json!(ids[0]), json!(36)), (json!(ids[1]), json!(37))]);
    assert_eq!(p["channels"][1]["id"], json!(ids[0]), "its channels sit under it");
    assert_eq!(p["channels"][2]["id"], json!(ids[1]));

    let r = call(&*doc, "rack_explode", json!({ "id": "drum rack" }));
    assert_eq!(r["channels"], json!(ids));
    assert_eq!(project(&*doc)["channels"].as_array().unwrap(), &before);
}

#[test]
fn an_empty_rack_and_what_is_refused() {
    let doc = Files.create("sketch").unwrap();
    call(&*doc, "rack_make", json!({ "name": "Stack" }));
    let p = project(&*doc);
    let chans = p["channels"].as_array().unwrap();
    assert_eq!(chans.last().unwrap()["name"], json!("Stack"));
    let first = chans[0]["id"].clone();
    let err = |cmd: &str, a: Value| doc.call(cmd, &a, None).unwrap_err();
    assert!(err("rack_explode", json!({ "id": first })).contains("not a rack"));
    assert!(err("rack_make", json!({ "channels": [first, first] })).contains("twice"));
    assert!(err("rack_make", json!({ "channels": ["Stack"] })).contains("cannot hold a rack"));
    assert!(err("rack_make", json!({ "channels": ["nope"] })).contains("no channel"));
    assert!(err("rack_make", json!({ "mode": "x" })).contains("mode"));
    call(&*doc, "rack_make", json!({ "channels": [first] }));
    assert!(err("rack_make", json!({ "channels": [first] })).contains("another rack"));
}
