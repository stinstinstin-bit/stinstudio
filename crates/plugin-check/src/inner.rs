//! The child process: hosts the plugin and prints one JSON line per finished check.

use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use wave_engine::{InstEvent, InstMsg, Instrument, ProcessCtx, Processor};
use wave_plugin_windows::event_loop::PollLoop;
use wave_vst3::{MainThreadJob, PluginInfo, Vst3Handle};

use crate::{check, Args};

const SR: f32 = 48_000.0;
const BLOCK: usize = 512;
/// The editor window's tag (what StinStudio's header reports back).
const TAG: u64 = 1;
/// How long the UI loop runs between steps that create or destroy an instance.
const IDLE: Duration = Duration::from_millis(100);

fn emit(v: Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

/// Announces the stage about to run: what a crash or a hang from here on is blamed on.
fn stage(id: &str) {
    emit(json!({ "stage": id }));
}

fn warn(id: &str, detail: &str) -> Value {
    json!({ "check": id, "ok": true, "warn": true, "detail": detail })
}

enum Live {
    Fx(Box<dyn Processor>),
    Inst(Box<dyn Instrument>),
}

struct Class {
    info: PluginInfo,
    instrument: bool,
}

fn load(c: &Class, state: Option<&[u8]>, sr: f32, block: usize) -> Result<(Live, Vst3Handle), String> {
    let r = if c.instrument {
        wave_vst3::instantiate_instrument(&c.info.path, &c.info.cid, state, sr, block, false).map(|(i, h)| (Live::Inst(i), h))
    } else {
        wave_vst3::instantiate(&c.info.path, &c.info.cid, state, sr, block).map(|(p, h)| (Live::Fx(p), h))
    };
    r.map_err(|e| e.to_string())
}

/// The first parameter (of 100) that changes the test signal when it is turned to either end, on
/// an instance of its own.
fn first_control_that_changes(c: &Class, idle: &dyn Fn(Duration)) -> Option<String> {
    let (mut live, handle) = load(c, None, SR, BLOCK).ok()?;
    let mut by = None;
    'all: for p in handle.params().iter().take(100) {
        for v in [0.0, 1.0] {
            let _ = handle.set_param(p.id, v);
            if play(&mut live, SR, BLOCK, 1.0, CHORD, handle.latency()).change > 1e-3 {
                by = Some(p.name.clone());
                break 'all;
            }
        }
        let _ = handle.set_param(p.id, p.value);
        play(&mut live, SR, BLOCK, 0.1, CHORD, 0);
    }
    idle(IDLE);
    by
}

struct Audio {
    finite: bool,
    peak: f32,
    /// When the output first passed −60 dBFS.
    first_ms: Option<f64>,
    /// An effect: the largest difference between its output and the test signal, delayed by the
    /// latency it reports.
    change: f32,
    mean_us: f64,
    max_us: f64,
}

/// Middle C alone: what a musician tries first.
const NOTE: &[u8] = &[60];
const CHORD: &[u8] = &[48, 60, 64, 67];

/// `secs` of audio through `live`: a sine-plus-noise signal into an effect, `keys` (released
/// halfway) into an instrument. `latency`: the samples the effect says it delays by.
fn play(live: &mut Live, sr: f32, block: usize, secs: f32, keys: &[u8], latency: usize) -> Audio {
    let (mut l, mut r) = (vec![0f32; block], vec![0f32; block]);
    let blocks = ((secs * sr) as usize / block).max(4);
    let mut seed = 0x2545_f491_u32;
    let (mut finite, mut peak, mut times) = (true, 0f32, Vec::with_capacity(blocks));
    let (mut first_ms, mut change) = (None, 0f32);
    let mut input: Vec<(f32, f32)> = Vec::with_capacity(blocks * block);
    for b in 0..blocks {
        // the song moves on: a tempo-synced effect (a gate, a time warp) follows the position
        let beat = (b * block) as f64 / f64::from(sr) * 2.0;
        let ctx = ProcessCtx { sample_rate: sr, bpm: 120.0, beat, playing: true };
        let mut t0 = Instant::now();
        match live {
            Live::Fx(p) => {
                for i in 0..block {
                    let t = (b * block + i) as f32 / sr;
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    let noise = (seed as f32 / u32::MAX as f32 - 0.5) * 0.1;
                    l[i] = (t * 220.0 * std::f32::consts::TAU).sin() * 0.3 + noise;
                    r[i] = (t * 330.0 * std::f32::consts::TAU).sin() * 0.3 - noise;
                }
                input.extend(l.iter().copied().zip(r.iter().copied()));
                t0 = Instant::now();
                p.process(&mut l, &mut r, &ctx);
            }
            Live::Inst(inst) => {
                let events: Vec<InstEvent> = if b == 0 {
                    keys.iter()
                        .enumerate()
                        .map(|(n, &key)| InstEvent { offset: 0, msg: InstMsg::NoteOn { key, vel: 0.8, id: n as i32 + 1, tuning: 0.0 } })
                        .collect()
                } else if b == blocks / 2 {
                    keys.iter()
                        .enumerate()
                        .map(|(n, &key)| InstEvent { offset: 0, msg: InstMsg::NoteOff { key, id: n as i32 + 1 } })
                        .collect()
                } else {
                    vec![]
                };
                inst.process(&events, &mut l, &mut r, &ctx);
            }
        }
        times.push(t0.elapsed().as_secs_f64() * 1e6);
        for v in l.iter().chain(&r) {
            if !v.is_finite() {
                finite = false;
            } else {
                peak = peak.max(v.abs());
            }
        }
        for i in 0..block {
            let at = b * block + i;
            if first_ms.is_none() && l[i].abs().max(r[i].abs()) > 1e-3 {
                first_ms = Some(at as f64 / f64::from(sr) * 1e3);
            }
            if let Some((x, y)) = at.checked_sub(latency).and_then(|k| input.get(k)) {
                change = change.max((l[i] - x).abs()).max((r[i] - y).abs());
            }
        }
    }
    // the first blocks pay for lazy setup; time the steady state
    let steady = &times[times.len().min(8)..];
    let steady = if steady.is_empty() { &times[..] } else { steady };
    let mean_us = steady.iter().sum::<f64>() / steady.len() as f64;
    let max_us = steady.iter().cloned().fold(0.0, f64::max);
    Audio { finite, peak, first_ms, change, mean_us, max_us }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

pub fn run(args: &Args) {
    platform_setup();
    // the UI thread is this one: jobs posted to it run while the loop below pumps
    let (tx, rx) = std::sync::mpsc::channel::<MainThreadJob>();
    let tx = std::sync::Mutex::new(tx);
    wave_vst3::set_main_thread_executor(move |job| {
        let _ = tx.lock().unwrap().send(job);
    });
    let lp = PollLoop::new();
    wave_plugin_windows::event_loop::install(lp.clone());
    let windows = wave_plugin_windows::Service::new();

    // between steps the UI loop runs, as it always does in a host: a plugin may post work to
    // it (JUCE's async updates after a state load) that must run before the instance goes
    let idle = |for_: Duration| pump(&rx, &lp, for_);
    let primary = scan_and_load(args, &idle);
    if let Some((class, handle, live)) = primary {
        if args.no_editor {
            let has = if handle.has_editor() {
                "has its own window"
            } else {
                "no window of its own: StinStudio shows its generic parameter view"
            };
            emit(check("editor", true, &format!("not opened (--no-editor); {has}")));
        } else {
            editor_checks(args, &class, &handle, &windows, &rx, &lp);
        }
        stage("teardown");
        // the processor lives while the editor is open, as in StinStudio
        drop(live);
        drop(handle);
    }
    pump(&rx, &lp, Duration::from_millis(100));
    emit(check("teardown", true, "closed and unloaded cleanly"));
    emit(json!({ "check": "done" }));
}

/// Scan, load, play, other rates, state. Returns the class the editor checks use, still loaded.
fn scan_and_load(args: &Args, idle: &dyn Fn(Duration)) -> Option<(Class, Vst3Handle, Live)> {
    let exe = std::env::current_exe().ok();
    let roots = vec![args.target.clone()];
    stage("scan");
    let t = Instant::now();
    let (effects, _, blocked) = wave_vst3::testing::scan_roots(&roots, exe.as_deref());
    let instruments = wave_vst3::testing::scan_instrument_roots(&roots, exe.as_deref());
    let scan_ms = t.elapsed().as_secs_f64() * 1e3;
    let mut classes: Vec<Class> = instruments.into_iter().map(|info| Class { info, instrument: true }).collect();
    for info in effects {
        if !classes.iter().any(|c| c.info.cid == info.cid) {
            classes.push(Class { info, instrument: false });
        }
    }
    let listed: Vec<Value> = classes
        .iter()
        .map(|c| {
            json!({ "name": c.info.name, "vendor": c.info.vendor, "cid": c.info.cid, "category": c.info.category,
                    "kind": if c.instrument { "instrument" } else { "effect" },
                    "file": PathBuf::from(&c.info.path).file_name().map(|n| n.to_string_lossy().to_string()) })
        })
        .collect();
    if classes.is_empty() {
        let unopenable = if blocked.is_empty() { wave_vst3::testing::unopenable_modules(&roots) } else { vec![] };
        let why = if let Some((path, e)) = unopenable.first() {
            let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().to_string());
            format!("{name} does not load here: {e}")
        } else if blocked.is_empty() {
            "no stereo VST3 effect or instrument found (mono-only, surround-only or not a VST3)".to_string()
        } else {
            format!(
                "the scanner blocked {}: it crashed or hung while being opened",
                blocked.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")
            )
        };
        emit(check("scan", false, &why));
        return None;
    }
    let mut scan = check("scan", true, &format!("{} class(es) in {:.0} ms", classes.len(), scan_ms));
    scan["classes"] = json!(listed);
    scan["metrics"] = json!({ "scan_ms": round1(scan_ms), "classes": classes.len() });
    emit(scan);

    // the class to look at first: the one asked for, else the first instrument, else the first effect
    if let Some(want) = args.class.as_ref().map(|s| s.to_lowercase()) {
        match classes.iter().position(|c| c.info.name.to_lowercase().contains(&want)) {
            Some(i) => classes.swap(0, i),
            None => {
                emit(check("instantiate", false, &format!("no class named like {want:?} in this bundle")));
                return None;
            }
        }
    }
    let tested = classes.len().min(args.max_classes.max(1));

    // load and play each tested class
    let mut loaded_ms = vec![];
    let mut primary: Option<(Live, Vst3Handle)> = None;
    let mut audio = vec![];
    for (n, c) in classes.iter().take(tested).enumerate() {
        stage("instantiate");
        let t = Instant::now();
        match load(c, None, SR, BLOCK) {
            Ok((mut live, handle)) => {
                loaded_ms.push(t.elapsed().as_secs_f64() * 1e3);
                stage("audio");
                // an instrument: one held note as it loads, then the chord (its time and its peak)
                let latency = handle.latency();
                let note = c.instrument.then(|| play(&mut live, SR, BLOCK, 2.0, NOTE, latency));
                audio.push((c.info.name.clone(), play(&mut live, SR, BLOCK, 2.0, CHORD, latency), note));
                if n == 0 {
                    primary = Some((live, handle));
                }
            }
            Err(e) => {
                emit(check("instantiate", false, &format!("{} does not load: {e}", c.info.name)));
                return None;
            }
        }
    }
    let slowest = loaded_ms.iter().cloned().fold(0.0, f64::max);
    let mut inst = check("instantiate", true, &format!("{tested} of {} class(es) loaded; slowest {:.0} ms", classes.len(), slowest));
    inst["metrics"] = json!({ "instantiate_ms": round1(loaded_ms[0]) });
    emit(inst);

    let broken: Vec<&str> =
        audio.iter().filter(|(_, a, note)| !a.finite || note.as_ref().is_some_and(|n| !n.finite)).map(|(n, ..)| n.as_str()).collect();
    let (_, main, note) = &audio[0];
    let period_us = BLOCK as f64 / SR as f64 * 1e6;
    let mut metrics = json!({
        "output_peak": (main.peak as f64 * 1000.0).round() / 1000.0,
        "block_us_mean": round1(main.mean_us),
        "block_us_max": round1(main.max_us),
        "cpu_pct": round1(main.mean_us / period_us * 100.0),
    });
    match note {
        Some(n) => {
            metrics["note_peak"] = json!((n.peak as f64 * 1000.0).round() / 1000.0);
            metrics["note_first_ms"] = json!(n.first_ms.map(round1));
        }
        None => metrics["change"] = json!((main.change as f64 * 10_000.0).round() / 10_000.0),
    }
    let sounds = note.as_ref().unwrap_or(main).peak >= 1e-3;
    let mut a = if !broken.is_empty() {
        check("audio", false, &format!("non-finite output (NaN or infinity) from {}", broken.join(", ")))
    } else if !sounds {
        let what = if classes[0].instrument { "a held note" } else { "a test signal" };
        warn("audio", &format!("{} stays silent for {what} with its default settings", classes[0].info.name))
    } else if let Some(n) = note.as_ref().filter(|n| n.peak > 1.0) {
        warn("audio", &format!("one held note peaks at {:.2}, above full scale, with its default settings", n.peak))
    } else if note.is_none() && main.change < 1e-4 {
        warn("audio", "passes the test signal unchanged with its default settings")
    } else {
        check(
            "audio",
            true,
            &format!("finite output, peak {:.2}, {:.1}% of one core at 48 kHz/512", main.peak, main.mean_us / period_us * 100.0),
        )
    };
    a["metrics"] = metrics;
    emit(a);
    let (mut live, handle) = primary?;

    // the same class at other rates and block sizes
    stage("rates");
    let c = &classes[0];
    let mut bad = vec![];
    for (sr, block) in [(44_100.0, 64), (96_000.0, 1024)] {
        match load(c, None, sr, block) {
            Ok((mut live, _h)) => {
                if !play(&mut live, sr, block, 0.5, CHORD, 0).finite {
                    bad.push(format!("non-finite output at {sr} Hz / {block}"));
                }
                idle(IDLE);
            }
            Err(e) => bad.push(format!("does not load at {sr} Hz / {block}: {e}")),
        }
    }
    emit(if bad.is_empty() { check("rates", true, "44.1 kHz / 64 and 96 kHz / 1024 run") } else { check("rates", false, &bad.join("; ")) });

    // an effect that leaves the signal alone as it loads: one of its controls must change it
    let changed_by = (!c.instrument && main.change < 1e-4).then(|| first_control_that_changes(c, idle)).flatten();

    // state: move some parameters off their defaults (a restore that ignores the saved bytes
    // would otherwise pass), save, load into a fresh instance, compare
    stage("state");
    let params = handle.params();
    for p in params.iter().filter(|p| p.value > 0.0 && p.value < 1.0).take(8) {
        let v = if p.value < 0.5 { p.value + 0.3 } else { p.value - 0.3 };
        // a choice moves to one of its positions, as its control does
        let v = p.steps.filter(|&n| n > 1).map_or(v, |n| (v * f64::from(n - 1)).round() / f64::from(n - 1));
        let _ = handle.set_param(p.id, v);
    }
    play(&mut live, SR, BLOCK, 0.1, CHORD, 0); // the changes reach the processor
    let now = handle.params();
    let moved: Vec<&wave_vst3::ParamInfo> =
        now.iter().zip(&params).filter(|(n, p)| n.id == p.id && (n.value - p.value).abs() > 1e-3).map(|(n, _)| n).collect();
    // nothing moved (no continuous parameters): every parameter must come back as it is
    let expect: Vec<&wave_vst3::ParamInfo> = if moved.is_empty() { now.iter().collect() } else { moved.clone() };
    match handle.get_state() {
        Err(e) => emit(check("state", false, &format!("saving its state failed: {e}"))),
        Ok(state) => match load(c, Some(&state), SR, BLOCK) {
            Err(e) => emit(check("state", false, &format!("its saved state does not load back: {e}"))),
            Ok((mut again_live, restored)) => {
                idle(IDLE);
                let (was, is) = (play(&mut live, SR, BLOCK, 1.0, NOTE, 0), play(&mut again_live, SR, BLOCK, 1.0, NOTE, 0));
                let again = restored.params();
                // what the musician sees: a stepped parameter (a choice, a count) snaps to its step
                // when restored, so its normalized value may move while its text does not
                let same = |want: &wave_vst3::ParamInfo, got: &wave_vst3::ParamInfo| {
                    if !want.display.is_empty() && !got.display.is_empty() {
                        // a count may round to a whole number when restored (140.5 voices, 140)
                        want.display == got.display || (want.value - got.value).abs() <= 0.005
                    } else {
                        (want.value - got.value).abs() <= 0.02
                    }
                };
                let wrong: Vec<&str> = expect
                    .iter()
                    .filter(|w| again.iter().find(|p| p.id == w.id).is_none_or(|g| !same(w, g)))
                    .map(|w| w.name.as_str())
                    .collect();
                let differ = wrong.len();
                if std::env::var_os("CHECK_DEBUG").is_some() {
                    for w in &expect {
                        let g = again.iter().find(|p| p.id == w.id);
                        eprintln!(
                            "  param {} {}: set {} ({}) restored {:?}",
                            w.id,
                            w.name,
                            w.value,
                            w.display,
                            g.map(|g| (g.value, &g.display))
                        );
                    }
                }
                let what = if moved.is_empty() { "parameters".to_string() } else { format!("changed parameters (of {})", params.len()) };
                // one stray value (a plugin may keep a view setting such as the edited scene out of
                // its saved sound) is noted; more than a quarter is a restore that does not work
                let mut s = if was.peak >= 1e-3 && !(is.finite && is.peak >= 1e-3) {
                    check(
                        "state",
                        false,
                        &format!("it sounded before saving (peak {:.3}) and not after loading ({:.3})", was.peak, is.peak),
                    )
                } else if differ * 4 > expect.len() {
                    warn(
                        "state",
                        &format!(
                            "{differ} of {} {what} come back different after loading the saved state ({})",
                            expect.len(),
                            wrong.join(", ")
                        ),
                    )
                } else if differ > 0 {
                    check(
                        "state",
                        true,
                        &format!(
                            "{} bytes; {} of {} {what} restore ({} does not)",
                            state.len(),
                            expect.len() - differ,
                            expect.len(),
                            wrong.join(", ")
                        ),
                    )
                } else {
                    check("state", true, &format!("{} bytes; {} {what} restore", state.len(), expect.len()))
                };
                s["metrics"] = json!({ "params": params.len(), "state_bytes": state.len() });
                if !c.instrument {
                    // an effect that is neutral as it loads must do something once it is set
                    if let Some(name) = &changed_by {
                        s["metrics"]["changed_by"] = json!(name);
                    }
                    s["metrics"]["change_when_set"] = json!((f64::from(was.change) * 10_000.0).round() / 10_000.0);
                }
                emit(s);
            }
        },
    }
    Some((Class { info: c.info.clone(), instrument: c.instrument }, handle, live))
}

fn editor_checks(
    args: &Args,
    class: &Class,
    handle: &Vst3Handle,
    windows: &wave_plugin_windows::Service,
    rx: &Receiver<MainThreadJob>,
    lp: &Rc<PollLoop>,
) {
    if !handle.has_editor() {
        emit(warn("editor", "no editor of its own: StinStudio shows its generic parameter view"));
        emit(warn("screenshot", "no editor to capture"));
        return;
    }
    let label = wave_plugin_windows::Label {
        title: class.info.name.clone(),
        subtitle: format!("VST3 {}", if class.instrument { "instrument" } else { "effect" }),
        tag: TAG,
    };
    stage("editor");
    let t = Instant::now();
    if let Err(e) = handle.open_editor(windows, &label) {
        emit(check("editor", false, &format!("the editor does not open: {e}")));
        return;
    }
    let open_ms = t.elapsed().as_secs_f64() * 1e3;
    // let it draw: OpenGL and web-view editors take a moment
    pump(rx, lp, Duration::from_millis(args.editor_wait_ms));
    if !handle.is_editor_open() {
        emit(check("editor", false, "the editor closed itself right after opening"));
        return;
    }
    let rect = windows.window_rect(TAG);
    let mut e = check("editor", true, &format!("opened in {open_ms:.0} ms and stays open"));
    if let Some((_, _, w, h)) = rect {
        e["metrics"] = json!({ "editor_open_ms": round1(open_ms), "window_size": [w, h] });
    }
    emit(e);

    match (&args.screenshot, rect) {
        (None, _) => emit(check("screenshot", true, "skipped (not requested)")),
        (Some(_), None) => emit(warn("screenshot", "the editor window has no on-screen rectangle")),
        (Some(path), Some(_)) => {
            stage("screenshot");
            // in front, at the top-left corner, so nothing covers it and little is clipped
            let _ = windows.set_visible(TAG, true, Some((16, 16)));
            pump(rx, lp, Duration::from_millis(500));
            let rect = windows.window_rect(TAG).unwrap_or_default();
            emit(match crate::capture::screen_rect(rect) {
                Err(e) => warn("screenshot", &format!("capture failed: {e}")),
                Ok(shot) if shot.uniform => warn("screenshot", "the editor drew nothing (one flat colour)"),
                Ok(shot) => match shot.image.save(path) {
                    Err(e) => warn("screenshot", &format!("cannot write {}: {e}", path.display())),
                    Ok(()) => {
                        let mut s = check(
                            "screenshot",
                            true,
                            &format!(
                                "{}x{}{}",
                                shot.image.width(),
                                shot.image.height(),
                                if shot.clipped { " (clipped by the screen edge)" } else { "" }
                            ),
                        );
                        // a screen smaller than the editor (CI runners) is not the plugin's fault
                        s["file"] = json!(path.file_name().map(|n| n.to_string_lossy().to_string()));
                        s
                    }
                },
            });
        }
    }
    stage("teardown");
    let _ = handle.close_editor();
    pump(rx, lp, Duration::from_millis(200));
}

fn pump(rx: &Receiver<MainThreadJob>, lp: &Rc<PollLoop>, for_: Duration) {
    let end = Instant::now() + for_;
    loop {
        while let Ok(job) = rx.try_recv() {
            job();
        }
        pump_native();
        lp.run_once(Duration::from_millis(5));
        if Instant::now() >= end {
            break;
        }
    }
}

/// Lets the window system draw for `for_` (the Windows screen capture waits on it).
#[cfg(windows)]
pub fn settle(for_: Duration) {
    let end = Instant::now() + for_;
    while Instant::now() < end {
        pump_native();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(windows)]
fn platform_setup() {
    use windows_sys::Win32::System::Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX};
    use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    // SAFETY: process-wide flags set before any window exists. A crashing plugin then ends the
    // process at once instead of waiting on Windows' error dialog, and window rectangles are
    // device pixels, the same pixels the screen capture reads.
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        if std::env::var_os("CHECK_NO_DPI").is_none() {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
    }
}

#[cfg(not(windows))]
fn platform_setup() {}

#[cfg(windows)]
fn pump_native() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE};
    // SAFETY: a plain message pump on this thread.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// X11 is read by the installed loop.
#[cfg(not(windows))]
fn pump_native() {}
