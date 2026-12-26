//! The Harmonize action (issue #570): chord progression alternatives under a melody, and
//! their audition. The plan is read-only; applying it is the UI's ordinary op batch (a new
//! channel plus the melody pattern's notes), so the app layer only answers questions.
//! The same functions answer the app, the session socket and `stinstudio --project FILE harmonize-plan`.
//! Auto chords (`harmonize_song`) does the same for what the Playlist plays between two beats.

use serde::Deserialize;
use serde_json::{json, Value};
use wave_engine::harmonize::{HarmonyStyle, KeyChoice};
use wave_engine::{Engine, EngineError};

use crate::actions::{Host, R};

fn default_key() -> KeyChoice {
    KeyChoice::Project
}

fn default_style() -> HarmonyStyle {
    HarmonyStyle::Basic
}

fn default_density() -> u32 {
    1
}

#[derive(Deserialize)]
struct PlanArgs {
    pattern: u64,
    channel: u64,
    #[serde(default)]
    select: Option<wave_engine::ops::TransformSelect>,
    #[serde(default = "default_key", rename = "keyChoice")]
    key_choice: KeyChoice,
    #[serde(default = "default_style")]
    style: HarmonyStyle,
    #[serde(default = "default_density")]
    density: u32,
}

pub fn control(app: &dyn Host, cmd: &str, a: &Value, _if_revision: Option<u64>) -> Option<R<Value>> {
    // the browser transport delivers the UI's `{ args: … }` envelope (the Tauri command's
    // parameter name), the app and CLI hand the payload directly — both shapes parse
    let a = a.get("args").cloned().unwrap_or_else(|| a.clone());
    Some(match cmd {
        "harmonize_plan" => (|| {
            let e: &Engine = app.engine();
            let a: PlanArgs = serde_json::from_value(a.clone()).map_err(|e| e.to_string())?;
            let plan = e.harmonize_plan(a.pattern, a.channel, a.select, a.key_choice, a.style, a.density).map_err(|e| e.to_string())?;
            Ok(json!(plan))
        })(),
        "harmonize_preview" => (|| {
            #[derive(Deserialize)]
            struct PreviewArgs {
                pattern: u64,
                #[serde(default)]
                exclude: Option<u64>,
                notes: Vec<wave_engine::harmonize::PlanNote>,
                #[serde(default)]
                token: Option<u64>,
            }
            let e: &Engine = app.engine();
            let a: PreviewArgs = serde_json::from_value(a.clone()).map_err(|e| e.to_string())?;
            let beats = e
                .harmonize_preview(a.token, a.pattern, a.exclude, &a.notes, |id| app.audition_keys(id).map_err(EngineError::Msg))
                .map_err(|e| e.to_string())?;
            Ok(json!({ "beats": beats }))
        })(),
        "harmonize_song" => (|| {
            #[derive(Deserialize)]
            struct SongArgs {
                from: f64,
                to: f64,
                #[serde(default = "default_key", rename = "keyChoice")]
                key_choice: KeyChoice,
                #[serde(default = "default_style")]
                style: HarmonyStyle,
                #[serde(default = "default_density")]
                density: u32,
            }
            let e: &Engine = app.engine();
            let a: SongArgs = serde_json::from_value(a.clone()).map_err(|e| e.to_string())?;
            let plan = e.harmonize_song(a.from, a.to, a.key_choice, a.style, a.density).map_err(|e| e.to_string())?;
            Ok(json!(plan))
        })(),
        "harmonize_song_preview" => (|| {
            #[derive(Deserialize)]
            struct SongPreviewArgs {
                from: f64,
                to: f64,
                #[serde(default)]
                exclude: Option<u64>,
                notes: Vec<wave_engine::harmonize::PlanNote>,
                #[serde(default)]
                token: Option<u64>,
            }
            let e: &Engine = app.engine();
            let a: SongPreviewArgs = serde_json::from_value(a.clone()).map_err(|e| e.to_string())?;
            let beats = e
                .harmonize_song_preview(a.token, a.from, a.to, a.exclude, &a.notes, |id| app.audition_keys(id).map_err(EngineError::Msg))
                .map_err(|e| e.to_string())?;
            Ok(json!({ "beats": beats }))
        })(),
        _ => return None,
    })
}
