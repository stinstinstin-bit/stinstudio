//! `synkopa-plugin-check`: does a VST3 plugin work in StinStudio?
//!
//! ```text
//! synkopa-plugin-check <bundle.vst3 | folder> [--class NAME] [--screenshot out.png]
//!                      [--json report.json] [--timeout SECS] [--editor-wait MS] [--max-classes N]
//!                      [--no-editor]
//! ```
//!
//! Runs the checks in a child process (a crashing or hanging plugin is a result, not a
//! crash of the checker) with StinStudio's own VST3 host, the same code the app runs:
//!
//! 1. `scan`: the bundle's classes, through StinStudio's crash-proof scanner;
//! 2. `instantiate`: each class (up to `--max-classes`) loads at 48 kHz / 512;
//! 3. `audio`: an effect processes a test signal, an instrument holds middle C, then plays a
//!    chord; the output must stay finite; silence, one note above full scale and an effect that
//!    leaves the signal as it was are reported as warnings;
//! 4. `rates`: the screenshot class also runs at 44.1 kHz / 64 and 96 kHz / 1024;
//! 5. `state`: its state saves and loads into a fresh instance with the same parameters, which
//!    still sounds if the first one did;
//! 6. `editor`: its editor opens in StinStudio's plugin window and stays open (`--no-editor`:
//!    no window is opened, only whether it has an editor is reported);
//! 7. `screenshot`: that window (StinStudio's header included) is captured to a PNG;
//! 8. `teardown`: everything closes and unloads without crashing.
//!
//! The report (stdout, or `--json`) is the record the plugin catalog keeps per OS.
//! Exit status: 0 works, 1 works with issues, 2 fails, 3 usage error.

mod capture;
mod inner;

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

pub(crate) const INNER_FLAG: &str = "--inner";

#[derive(Debug, Clone)]
pub(crate) struct Args {
    pub target: PathBuf,
    pub class: Option<String>,
    pub screenshot: Option<PathBuf>,
    pub json: Option<PathBuf>,
    pub timeout: u64,
    pub editor_wait_ms: u64,
    pub max_classes: usize,
    pub no_editor: bool,
}

fn usage() -> ExitCode {
    eprintln!(
        "usage: synkopa-plugin-check <bundle.vst3 | folder> [--class NAME] [--screenshot out.png] [--json report.json] \
         [--timeout SECS] [--editor-wait MS] [--max-classes N] [--no-editor]"
    );
    ExitCode::from(3)
}

fn parse(mut it: impl Iterator<Item = String>) -> Option<(Args, bool)> {
    let mut inner = false;
    let mut target = None;
    let mut a = Args {
        target: PathBuf::new(),
        class: None,
        screenshot: None,
        json: None,
        timeout: 120,
        editor_wait_ms: 2500,
        max_classes: 4,
        no_editor: false,
    };
    while let Some(arg) = it.next() {
        match arg.as_str() {
            INNER_FLAG => inner = true,
            "--no-editor" => a.no_editor = true,
            "--class" => a.class = Some(it.next()?),
            "--screenshot" => a.screenshot = Some(it.next()?.into()),
            "--json" => a.json = Some(it.next()?.into()),
            "--timeout" => a.timeout = it.next()?.parse().ok()?,
            "--editor-wait" => a.editor_wait_ms = it.next()?.parse().ok()?,
            "--max-classes" => a.max_classes = it.next()?.parse().ok()?,
            s if s.starts_with("--") => return None,
            s => target = Some(PathBuf::from(s)),
        }
    }
    a.target = target?;
    Some((a, inner))
}

fn main() -> ExitCode {
    // the checker is its own scan worker, like the app
    if wave_vst3::run_scan_worker_if_requested() {
        return ExitCode::SUCCESS;
    }
    let Some((args, inner)) = parse(std::env::args().skip(1)) else { return usage() };
    if inner {
        inner::run(&args);
        return ExitCode::SUCCESS;
    }
    if !args.target.exists() {
        eprintln!("{} does not exist", args.target.display());
        return ExitCode::from(3);
    }
    let report = orchestrate(&args);
    let text = serde_json::to_string_pretty(&report).unwrap();
    match &args.json {
        Some(path) => {
            if let Err(e) = std::fs::write(path, &text) {
                eprintln!("cannot write {}: {e}", path.display());
                return ExitCode::from(3);
            }
        }
        None => println!("{text}"),
    }
    match report["status"].as_str() {
        Some("works") => ExitCode::SUCCESS,
        Some("issues") => ExitCode::from(1),
        _ => ExitCode::from(2),
    }
}

/// StinStudio's release version, from the app's manifest.
fn synkopa_version() -> String {
    let conf: Value = serde_json::from_str(include_str!("../../../app/tauri.conf.json")).unwrap_or_default();
    conf["version"].as_str().unwrap_or("unknown").to_string()
}

fn os_name() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// Runs the child, collects its check lines and turns a crash or a hang into a result.
fn orchestrate(args: &Args) -> Value {
    let exe = std::env::current_exe().expect("own path");
    let mut cmd = Command::new(exe);
    cmd.arg(INNER_FLAG).arg(&args.target);
    if let Some(c) = &args.class {
        cmd.arg("--class").arg(c);
    }
    if let Some(s) = &args.screenshot {
        cmd.arg("--screenshot").arg(s);
    }
    cmd.arg("--editor-wait").arg(args.editor_wait_ms.to_string());
    cmd.arg("--max-classes").arg(args.max_classes.to_string());
    if args.no_editor {
        cmd.arg("--no-editor");
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::inherit()).stdin(Stdio::null());
    let started = Instant::now();
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return finish(args, vec![check("start", false, &format!("cannot start the check process: {e}"))], started),
    };
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<Value>();
    // Detached: a helper process the plugin started may inherit the pipe and keep it open
    // after the child is gone, so the reader is never joined, only drained with a deadline.
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if v.get("check").is_some() || v.get("stage").is_some() {
                    let _ = tx.send(v);
                }
            }
        }
    });
    let deadline = started + Duration::from_secs(args.timeout);
    let mut checks = vec![];
    // the stage the child announced last: what a crash or a hang is blamed on
    let mut stage = "scan".to_string();
    let take = |v: Value, checks: &mut Vec<Value>, stage: &mut String| {
        if let Some(s) = v.get("stage").and_then(Value::as_str) {
            *stage = s.to_string();
        } else {
            progress(&v);
            checks.push(v);
        }
    };
    let exit = loop {
        while let Ok(v) = rx.try_recv() {
            take(v, &mut checks, &mut stage);
        }
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => break None,
        }
    };
    // the last lines: until the pipe closes, at most a second
    let grace = Instant::now() + Duration::from_secs(1);
    while let Ok(v) = rx.recv_timeout(grace.saturating_duration_since(Instant::now())) {
        take(v, &mut checks, &mut stage);
    }
    let finished = checks.iter().any(|c| c["check"] == "done");
    checks.retain(|c| c["check"] != "done");
    if !finished {
        let stage = stage.as_str();
        let why = match exit {
            None => format!("the plugin hung during `{stage}` (no result after {} s)", args.timeout),
            Some(s) => format!("the plugin crashed during `{stage}` ({s})"),
        };
        eprintln!("  FAIL {stage}: {why}");
        checks.push(check(stage, false, &why));
    }
    finish(args, checks, started)
}

fn progress(v: &Value) {
    if v["check"] == "done" {
        return;
    }
    let tag = if v["ok"] == false {
        "FAIL"
    } else if v["warn"] == true {
        "WARN"
    } else {
        "ok  "
    };
    eprintln!("  {tag} {}: {}", v["check"].as_str().unwrap_or("?"), v["detail"].as_str().unwrap_or(""));
}

pub(crate) fn check(id: &str, ok: bool, detail: &str) -> Value {
    json!({ "check": id, "ok": ok, "warn": false, "detail": detail })
}

fn finish(args: &Args, checks: Vec<Value>, started: Instant) -> Value {
    let failed = checks.iter().any(|c| c["ok"] == false);
    let warned = checks.iter().any(|c| c["warn"] == true);
    let status = if failed {
        "fails"
    } else if warned {
        "issues"
    } else {
        "works"
    };
    let mut classes = Value::Null;
    let mut metrics = Map::new();
    let mut screenshot = Value::Null;
    for c in &checks {
        if let Some(list) = c.get("classes") {
            classes = list.clone();
        }
        if let Some(m) = c.get("metrics").and_then(Value::as_object) {
            metrics.extend(m.clone());
        }
        if c["check"] == "screenshot" && c["ok"] == true && c["warn"] != true {
            screenshot = c.get("file").cloned().unwrap_or(Value::Null);
        }
    }
    let checks: Vec<Value> = checks
        .into_iter()
        .map(|mut c| {
            if let Some(o) = c.as_object_mut() {
                o.remove("classes");
                o.remove("metrics");
                o.remove("file");
            }
            c
        })
        .collect();
    json!({
        "tool": "synkopa-plugin-check",
        "synkopa": synkopa_version(),
        "os": os_name(),
        "arch": std::env::consts::ARCH,
        "target": args.target.file_name().map(|n| n.to_string_lossy().to_string()),
        "status": status,
        "seconds": (started.elapsed().as_secs_f64() * 10.0).round() / 10.0,
        "classes": classes,
        "metrics": metrics,
        "screenshot": screenshot,
        "checks": checks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Option<(Args, bool)> {
        parse(v.iter().map(|s| s.to_string()))
    }

    #[test]
    fn parses_the_command_line() {
        let (a, inner) = args(&["x.vst3", "--class", "Surge", "--timeout", "30", "--screenshot", "s.png"]).unwrap();
        assert!(!inner);
        assert!(!a.no_editor);
        assert!(args(&["x.vst3", "--no-editor"]).unwrap().0.no_editor);
        assert_eq!(a.target, PathBuf::from("x.vst3"));
        assert_eq!(a.class.as_deref(), Some("Surge"));
        assert_eq!(a.timeout, 30);
        assert_eq!(a.screenshot, Some(PathBuf::from("s.png")));
        assert!(args(&["--inner", "x"]).unwrap().1);
        assert!(args(&[]).is_none(), "a target is required");
        assert!(args(&["x", "--bogus"]).is_none());
        assert!(args(&["x", "--timeout", "soon"]).is_none());
    }

    #[test]
    fn the_status_is_the_worst_check() {
        let a = args(&["x"]).unwrap().0;
        let t = Instant::now();
        assert_eq!(finish(&a, vec![check("scan", true, "")], t)["status"], "works");
        let mut w = check("audio", true, "silent");
        w["warn"] = json!(true);
        assert_eq!(finish(&a, vec![check("scan", true, ""), w.clone()], t)["status"], "issues");
        assert_eq!(finish(&a, vec![w, check("editor", false, "")], t)["status"], "fails");
    }

    #[test]
    fn the_report_lifts_classes_metrics_and_the_screenshot_out_of_the_checks() {
        let a = args(&["x"]).unwrap().0;
        let mut scan = check("scan", true, "");
        scan["classes"] = json!([{ "name": "A" }]);
        let mut inst = check("instantiate", true, "");
        inst["metrics"] = json!({ "instantiate_ms": 12.0 });
        let mut shot = check("screenshot", true, "");
        shot["file"] = json!("s.png");
        let r = finish(&a, vec![scan, inst, shot], Instant::now());
        assert_eq!(r["classes"][0]["name"], "A");
        assert_eq!(r["metrics"]["instantiate_ms"], 12.0);
        assert_eq!(r["screenshot"], "s.png");
        assert!(r["checks"].as_array().unwrap().iter().all(|c| c.get("classes").is_none() && c.get("file").is_none()));
    }
}
