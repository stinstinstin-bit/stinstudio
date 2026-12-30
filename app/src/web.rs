//! `synkopa-web`: the browser demo's engine server. Each WebSocket connection gets an engine
//! of its own (the CLI's [`Headless`] host without plugins, so every edit goes through the
//! same engine and actions as the desktop app), played by a clock thread instead of a sound
//! card. The browser receives:
//!
//! - text `{"id":n,"ok":value}` / `{"id":n,"err":"message"}`: the reply to command `n`;
//! - text `{"event":name,"payload":value}`: an engine event (`state`, `export-progress`, …),
//!   `ready` once the session is set up, or `busy` when the server is full;
//! - binary `[1, frame…]`: a telemetry frame, the same bytes the desktop UI's channel gets;
//! - binary `[2, i16 stereo interleaved…]`: 48 kHz audio, continuous while anything sounds
//!   (and for a second after), so gaps keep their length;
//! - binary `[3, id u32 LE, bytes…]`: the reply to a command whose answer is bytes
//!   (waveforms, a saved project, an exported file).
//!
//! Requests are text `{"id":n,"cmd":"apply_ops","args":{…}}` with the desktop commands' names
//! and camelCase arguments. Only the commands a visitor can use without a file system, audio
//! device or plugins are served; the rest are refused with a message the UI shows. A visitor
//! reads only the shared sample library and the files they uploaded into their own session
//! folder, which goes away with the session.

use std::io::ErrorKind;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use tungstenite::{Message, WebSocket};
use wave_engine::{Op, Project};

use crate::actions::{self, Host};
use crate::headless::Headless;

type R<T> = Result<T, String>;

/// Output rate and the block the clock thread renders at a time (5 ms).
const SR: u32 = 48_000;
const BLOCK: usize = 240;
/// Silence keeps streaming this many blocks (1 s) after the last sound, so short gaps and
/// tails arrive with their real length.
const SILENT_TAIL: u32 = 200;
/// A visitor that sends nothing for this long is disconnected (their engine is dropped).
const IDLE: Duration = Duration::from_secs(30 * 60);
/// A browser that stops reading for this long is disconnected.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// Messages waiting for a slow browser (about 5 s of audio): past that the session ends.
const QUEUE: usize = 1024;
/// Largest single upload, and all uploads of a session together.
const MAX_UPLOAD: usize = 32 << 20;
const MAX_SESSION_BYTES: u64 = 256 << 20;
/// A project archive may unpack to at most this much.
const MAX_UNPACKED: u64 = 512 << 20;
/// Requests of one visitor running at the same time.
const MAX_JOBS: usize = 4;

enum Out {
    Text(String),
    Bin(Vec<u8>),
}

pub struct Config {
    pub addr: String,
    pub max_sessions: usize,
}

impl Config {
    pub fn from_env() -> Self {
        let addr = std::env::var("SYNKOPA_WEB_ADDR").unwrap_or_else(|_| "127.0.0.1:8787".into());
        let max_sessions = std::env::var("SYNKOPA_WEB_MAX_SESSIONS").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
        Self { addr, max_sessions }
    }
}

/// Serves until the process is killed.
pub fn serve(cfg: Config) -> std::io::Result<()> {
    crate::ensure_c_numeric_locale();
    let listener = TcpListener::bind(&cfg.addr)?;
    eprintln!("synkopa-web: listening on ws://{} (at most {} sessions)", cfg.addr, cfg.max_sessions);
    let live = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let live = live.clone();
        let max = cfg.max_sessions;
        std::thread::spawn(move || {
            if let Err(e) = connection(stream, &live, max) {
                eprintln!("synkopa-web: session ended: {e}");
            }
        });
    }
    Ok(())
}

struct Slot<'a>(&'a AtomicUsize);
impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// One visitor: their engine, their upload folder and the limits on what they may start.
struct Session {
    host: Headless,
    /// Uploads, unpacked projects and renders; removed with the session.
    dir: tempfile::TempDir,
    tx: SyncSender<Out>,
    /// The browser fell behind and a message could not be queued: the session ends.
    lagging: AtomicBool,
    /// Set by `export_cancel` and when the visitor leaves: stops the running export.
    cancel: AtomicBool,
    /// An upload, open, save or export is running (one at a time).
    heavy: AtomicBool,
    jobs: AtomicUsize,
    uploaded: AtomicU64,
    next_file: AtomicUsize,
    /// What `midi_status` reports: never a device, but the channel the UI asked keys to play.
    midi: std::sync::Mutex<wave_midi_in::MidiStatus>,
}

impl Session {
    fn send(&self, m: Out) {
        if let Err(TrySendError::Full(_)) = self.tx.try_send(m) {
            self.lagging.store(true, Ordering::Relaxed);
        }
    }

    fn event(&self, name: &str, payload: Value) {
        self.send(Out::Text(json!({ "event": name, "payload": payload }).to_string()));
    }

    /// Where a visitor may read from: the shared library and their own folder.
    fn roots(&self) -> Vec<PathBuf> {
        [crate::library::library_dir(), self.dir.path().to_path_buf()].into_iter().filter_map(|p| p.canonicalize().ok()).collect()
    }

    /// A path a visitor may read: a `lib:` path that stays in the library, or a file under
    /// [`Self::roots`]; returned in the form the engine loads.
    fn readable(&self, path: &str) -> R<String> {
        readable_path(&self.roots(), path)
    }

    /// A new file in the visitor's folder for `name`'s bytes (never overwrites another).
    fn store(&self, name: &str, bytes: &[u8]) -> R<PathBuf> {
        let total = self.uploaded.fetch_add(bytes.len() as u64, Ordering::SeqCst) + bytes.len() as u64;
        if total > MAX_SESSION_BYTES {
            self.uploaded.fetch_sub(bytes.len() as u64, Ordering::SeqCst);
            return Err(format!(
                "the browser demo keeps at most {} MB of your files: download StinStudio for bigger projects",
                MAX_SESSION_BYTES >> 20
            ));
        }
        let n = self.next_file.fetch_add(1, Ordering::SeqCst);
        let folder = self.dir.path().join(format!("{n}"));
        std::fs::create_dir(&folder).map_err(es)?;
        let path = folder.join(sanitize(name));
        std::fs::write(&path, bytes).map_err(es)?;
        Ok(path)
    }
}

/// Holds the session's one heavy job; released on drop.
struct Heavy<'a>(&'a AtomicBool);
impl Drop for Heavy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}
fn heavy(s: &Session) -> R<Heavy<'_>> {
    s.heavy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .map(|_| Heavy(&s.heavy))
        .map_err(|_| "another file operation is still running: wait for it to finish".to_string())
}

fn connection(stream: TcpStream, live: &AtomicUsize, max: usize) -> R<()> {
    stream.set_nodelay(true).ok();
    // anything that is not a WebSocket (a health check, a crawler) is dropped quietly
    let Ok(mut ws) = tungstenite::accept(stream) else { return Ok(()) };
    if live.fetch_add(1, Ordering::SeqCst) >= max {
        live.fetch_sub(1, Ordering::SeqCst);
        let _ = ws.send(Message::Text(json!({ "event": "busy", "payload": max }).to_string().into()));
        let _ = ws.close(None);
        return Ok(());
    }
    let _slot = Slot(live);
    let (tx, rx) = mpsc::sync_channel::<Out>(QUEUE);
    let s = Arc::new(Session {
        host: Headless::without_plugins(Project::demo()),
        dir: tempfile::Builder::new().prefix("synkopa-web-").tempdir().map_err(es)?,
        tx,
        lagging: AtomicBool::new(false),
        cancel: AtomicBool::new(false),
        heavy: AtomicBool::new(false),
        jobs: AtomicUsize::new(0),
        uploaded: AtomicU64::new(0),
        midi: Default::default(),
        next_file: AtomicUsize::new(0),
    });
    let engine = s.host.engine().clone();
    // one core per visitor: the server shares two between all of them
    engine.set_render_workers(1);
    // there is no microphone here: recording takes notes and automation
    engine.set_rec_filter(Some(false), None, None, None);
    let keys = keys_loader(Arc::downgrade(&s));
    {
        let (tx, keys) = (s.tx.clone(), keys.clone());
        engine.on_change(move |dto| {
            let _ = tx.try_send(Out::Text(json!({ "event": "state", "payload": dto }).to_string()));
            // a piano channel added or opened: its instrument loads off this thread
            let _ = keys.try_send(());
        });
    }
    let _ = keys.try_send(());
    let stop = Arc::new(AtomicBool::new(false));
    let clock = {
        let rt = engine.create_rt(SR as f32, BLOCK);
        let (s, stop) = (s.clone(), stop.clone());
        std::thread::Builder::new().name("synkopa-web-clock".into()).spawn(move || play(rt, &s, &stop)).map_err(es)?
    };
    s.event("ready", Value::Null);
    let r = pump(&mut ws, &s, &rx);
    stop.store(true, Ordering::Relaxed);
    s.cancel.store(true, Ordering::Relaxed);
    let _ = clock.join();
    engine.set_frame_sink(None);
    r
}

/// Loads the StinStudio Instruments banks the song needs, whenever it may need a new one.
fn keys_loader(s: Weak<Session>) -> SyncSender<()> {
    let (tx, rx) = mpsc::sync_channel::<()>(1);
    std::thread::spawn(move || {
        while rx.recv().is_ok() {
            let Some(s) = s.upgrade() else { return };
            if let Err(e) = s.host.wait_keys() {
                s.event("keys-error", json!(e));
            }
        }
    });
    tx
}

/// The sound card: renders a block every 5 ms of wall-clock time and sends it while anything
/// sounds (and a second after); long silence is not sent.
fn play(mut rt: wave_engine::Rt, s: &Session, stop: &AtomicBool) {
    let period = Duration::from_secs_f64(BLOCK as f64 / SR as f64);
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut next = Instant::now();
    let mut quiet = SILENT_TAIL;
    while !stop.load(Ordering::Relaxed) {
        rt.process(&mut l, &mut r, None);
        if l.iter().chain(r.iter()).any(|x| x.abs() > 1e-6) {
            quiet = 0;
        } else {
            quiet = quiet.saturating_add(1);
        }
        if quiet < SILENT_TAIL {
            let mut b = Vec::with_capacity(1 + BLOCK * 4);
            b.push(2u8);
            for (a, c) in l.iter().zip(r.iter()) {
                b.extend_from_slice(&((a.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
                b.extend_from_slice(&((c.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
            }
            s.send(Out::Bin(b));
        }
        next += period;
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else if now - next > Duration::from_millis(200) {
            // fell far behind (the machine was busy): skip ahead instead of rushing
            next = now;
        }
    }
}

fn pump(ws: &mut WebSocket<TcpStream>, s: &Arc<Session>, rx: &Receiver<Out>) -> R<()> {
    ws.get_mut().set_read_timeout(Some(Duration::from_millis(2))).map_err(es)?;
    ws.get_mut().set_write_timeout(Some(WRITE_TIMEOUT)).map_err(es)?;
    let mut last = Instant::now();
    loop {
        if s.lagging.load(Ordering::Relaxed) {
            let _ = ws.close(None);
            return Err("the browser fell behind; disconnected".into());
        }
        while let Ok(m) = rx.try_recv() {
            let m = match m {
                Out::Text(t) => Message::Text(t.into()),
                Out::Bin(b) => Message::Binary(b.into()),
            };
            ws.write(m).map_err(es)?;
        }
        ws.flush().or_else(would_block).map_err(es)?;
        match ws.read() {
            Ok(Message::Text(t)) => {
                last = Instant::now();
                request(s, &t);
            }
            Ok(Message::Close(_)) => return Ok(()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => return Ok(()),
            Err(e) => return Err(e.to_string()),
        }
        if last.elapsed() > IDLE {
            let _ = ws.close(None);
            return Ok(());
        }
    }
}

fn would_block(e: tungstenite::Error) -> Result<(), tungstenite::Error> {
    match e {
        tungstenite::Error::Io(ref io) if io.kind() == ErrorKind::WouldBlock => Ok(()),
        e => Err(e),
    }
}

enum Reply {
    Json(Value),
    Bytes(Vec<u8>),
}

struct Job<'a>(&'a AtomicUsize);
impl Drop for Job<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Runs one request, replying through the session's queue. Typing and auditions answer at
/// once and in order; the rest run on a worker thread (at most [`MAX_JOBS`] per visitor) so a
/// render or an import does not stall the audio.
fn request(s: &Arc<Session>, text: &str) {
    let Ok(req) = serde_json::from_str::<Value>(text) else { return };
    let id = req["id"].as_u64().unwrap_or(0);
    let cmd = req["cmd"].as_str().unwrap_or("").to_owned();
    let args = req.get("args").cloned().unwrap_or(Value::Null);
    let reply = move |s: &Session, r: std::thread::Result<R<Reply>>| {
        s.send(match r {
            Ok(Ok(Reply::Json(v))) => Out::Text(json!({ "id": id, "ok": v }).to_string()),
            Ok(Ok(Reply::Bytes(b))) => {
                let mut m = Vec::with_capacity(b.len() + 5);
                m.push(3u8);
                m.extend_from_slice(&(id as u32).to_le_bytes());
                m.extend_from_slice(&b);
                Out::Bin(m)
            }
            Ok(Err(e)) => Out::Text(json!({ "id": id, "err": e }).to_string()),
            Err(_) => Out::Text(json!({ "id": id, "err": "the command failed" }).to_string()),
        })
    };
    if cmd == "telemetry_subscribe" {
        let t = s.tx.clone();
        s.host.engine().set_frame_sink(Some(Box::new(move |bytes: Vec<u8>| {
            let mut b = Vec::with_capacity(bytes.len() + 1);
            b.push(1u8);
            b.extend_from_slice(&bytes);
            // a frame that does not fit is skipped: the next one carries the same meters
            let _ = t.try_send(Out::Bin(b));
        })));
        reply(s, Ok(Ok(Reply::Json(Value::Null))));
        return;
    }
    let inline = matches!(
        cmd.as_str(),
        "typing_note" | "note_audition" | "transport_play" | "transport_stop" | "preview_stop" | "export_cancel" | "get_state"
    );
    if inline {
        reply(s, std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dispatch(s, &cmd, &args))));
        return;
    }
    if s.jobs.fetch_add(1, Ordering::SeqCst) >= MAX_JOBS {
        s.jobs.fetch_sub(1, Ordering::SeqCst);
        reply(s, Ok(Err("too many requests at once: wait for the running ones".into())));
        return;
    }
    let s = s.clone();
    std::thread::spawn(move || {
        let r = {
            let _job = Job(&s.jobs);
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dispatch(&s, &cmd, &args)))
        };
        // the slot is free before the reply goes out: the browser sends its next queued request on it
        reply(&s, r);
    });
}

fn arg<'a>(a: &'a Value, k: &str) -> Option<&'a Value> {
    a.get(k).filter(|v| !v.is_null())
}
fn u(a: &Value, k: &str) -> R<u64> {
    arg(a, k).and_then(Value::as_u64).ok_or_else(|| format!("missing `{k}`"))
}
fn f(a: &Value, k: &str) -> Option<f64> {
    arg(a, k).and_then(Value::as_f64)
}
fn b(a: &Value, k: &str) -> Option<bool> {
    arg(a, k).and_then(Value::as_bool)
}
fn s<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    arg(a, k).and_then(Value::as_str)
}
fn es<E: ToString>(e: E) -> String {
    e.to_string()
}
fn to_json<T: serde::Serialize>(v: T) -> R<Reply> {
    serde_json::to_value(v).map(Reply::Json).map_err(es)
}
fn f32_bytes(x: impl IntoIterator<Item = f32>) -> Reply {
    Reply::Bytes(x.into_iter().flat_map(f32::to_le_bytes).collect())
}

/// Commands that read or change the visitor's computer rather than the song: answered
/// as "nothing here" so the UI shows its empty states instead of errors.
fn empty_answer(cmd: &str) -> Option<Value> {
    Some(match cmd {
        "recent_projects"
        | "draft_list"
        | "template_list"
        | "recovery_list"
        | "take_project_open_requests"
        | "plugin_crash_suspects"
        | "global_midi_maps"
        | "midi_list_devices"
        | "controllers_list"
        | "controllers_set"
        | "audio_hosts" => json!([]),
        "midi_list_outputs" => json!({ "devices": [], "clock": [] }),
        "fx_chain" => json!({ "dir": "", "presets": [] }),
        // no plugins on the server: the effect picker lists the built-in effects and says why
        "plugin_scan" => {
            let why = "plugins run in the desktop app, not in the browser demo";
            json!({ "plugins": [], "instruments": [], "unavailable": { "vst3": why, "clap": why, "lv2": why } })
        }
        "opening_crash" | "crash_report" => Value::Null,
        "set_selected_channel"
        | "midi_set_clock_ports"
        | "update_mark_seen"
        | "recent_forget"
        | "recovery_write"
        | "midi_learn_listen"
        | "controllers_show"
        | "plugin_typing_keys"
        | "draft_keep" => Value::Null,
        _ => return None,
    })
}

fn dispatch(ss: &Session, cmd: &str, a: &Value) -> R<Reply> {
    let host = &ss.host;
    let e = host.engine();
    if let Some(v) = empty_answer(cmd) {
        if cmd == "set_selected_channel" {
            e.set_selected_channel(arg(a, "id").and_then(Value::as_u64));
        }
        return Ok(Reply::Json(v));
    }
    Ok(Reply::Json(match cmd {
        "get_state" => serde_json::to_value(e.state()).map_err(es)?,
        "apply_ops" => {
            let ops: Vec<Op> = serde_json::from_value(a.get("ops").cloned().unwrap_or(json!([]))).map_err(es)?;
            let rev = e
                .apply_labeled(&ops, b(a, "transient").unwrap_or(false), arg(a, "ifRevision").and_then(Value::as_u64), s(a, "label"))
                .map_err(es)?;
            json!({ "revision": rev })
        }
        "begin_gesture" => {
            e.begin_gesture(s(a, "label").map(str::to_owned));
            Value::Null
        }
        "end_gesture" => {
            e.end_gesture();
            Value::Null
        }
        "undo" => {
            e.undo();
            serde_json::to_value(e.state()).map_err(es)?
        }
        "redo" => {
            e.redo();
            serde_json::to_value(e.state()).map_err(es)?
        }
        "fx_catalog" => return to_json(wave_engine::catalog::catalog()),
        "transport_play" => {
            e.play(f(a, "fromBeat").unwrap_or(0.0));
            Value::Null
        }
        "transport_stop" => {
            e.stop().map_err(es)?;
            Value::Null
        }
        "transport_silence" => {
            e.silence();
            Value::Null
        }
        // the Session view's launches (no undo step); `actions` holds their checks
        "session_launch" | "session_launch_scene" | "session_stop" | "session_stop_all" | "session_back_to_arrangement" => {
            actions::session_control(e, cmd, a, None, None).unwrap_or_else(|| Err(format!("unknown command {cmd}")))?;
            Value::Null
        }
        "transport_set" => {
            if let Some(beat) = f(a, "startBeat") {
                e.set_start(beat);
            }
            if let Some(q) = f(a, "recQuantize") {
                e.set_rec_quantize(q);
            }
            // each recording choice applies on its own; audio stays off (no microphone)
            let (notes, auto, latch) = (b(a, "recNotes"), b(a, "recAutomation"), b(a, "recAutoLatch"));
            if notes.is_some() || auto.is_some() || latch.is_some() || arg(a, "recAudio").is_some() {
                e.set_rec_filter(Some(false), notes, auto, latch);
            }
            let monitor = arg(a, "monitor").map(|_| false);
            return to_json(e.set_transport(b(a, "metro"), b(a, "countIn"), b(a, "rec"), monitor));
        }
        "automation_override" => return to_json(e.automation_override(u(a, "id")?, b(a, "on").unwrap_or(false))),
        "watch_fx" => {
            let ids: Vec<u64> = serde_json::from_value(a.get("ids").cloned().unwrap_or(json!([]))).map_err(es)?;
            e.watch_fx(&ids);
            Value::Null
        }
        "source_peaks" => {
            let p = e.source_peaks(u(a, "id")?, b(a, "norm").unwrap_or(false), b(a, "rev").unwrap_or(false)).ok_or("no such source")?;
            return Ok(f32_bytes(p.iter().copied()));
        }
        "source_wave_tile" => {
            let level = u(a, "level")? as u32;
            let tile = u(a, "tile")? as usize;
            let p = e
                .source_wave_tile(u(a, "id")?, b(a, "norm").unwrap_or(false), b(a, "rev").unwrap_or(false), level, tile)
                .ok_or("no such source")?;
            return Ok(f32_bytes(p.iter().copied()));
        }
        "source_onsets" => {
            let o = e.source_onsets(u(a, "id")?).ok_or("no such source")?;
            return Ok(f32_bytes(o.iter().flat_map(|x| [x.pos, x.strength])));
        }
        "clip_peaks" => {
            let p = e.clip_peaks(u(a, "clipId")?).ok_or("no such clip")?;
            return Ok(f32_bytes(p.iter().copied()));
        }
        "note_audition" => {
            e.note_audition(
                u(a, "ch")?,
                arg(a, "key").and_then(Value::as_u64).map(|k| k as u8),
                f(a, "vel").unwrap_or(0.8) as f32,
                arg(a, "pattern").and_then(Value::as_u64),
            )
            .map_err(es)?;
            Value::Null
        }
        "typing_note" => {
            e.typing_note_input(
                u(a, "ch")?,
                u(a, "key")? as u8,
                f(a, "vel").unwrap_or(0.8) as f32,
                b(a, "on").unwrap_or(false),
                b(a, "capture").unwrap_or(false),
            );
            Value::Null
        }
        "midi_capture_arm" => {
            e.midi_capture_arm(u(a, "target")?).map_err(es)?;
            Value::Null
        }
        "midi_capture_clear" => {
            e.midi_capture_clear();
            Value::Null
        }
        "midi_capture_commit" => json!(e.midi_capture_commit().map_err(es)?),
        "pattern_play" => {
            let range = arg(a, "range").and_then(|r| Some((r.get(0)?.as_f64()?, r.get(1)?.as_f64()?)));
            e.pattern_play(arg(a, "pattern").and_then(Value::as_u64), f(a, "from").unwrap_or(0.0), range).map_err(es)?;
            Value::Null
        }
        "pattern_loop" => {
            let range = arg(a, "range").and_then(|r| Some((r.get(0)?.as_f64()?, r.get(1)?.as_f64()?)));
            e.pattern_loop(range).map_err(es)?;
            Value::Null
        }
        "preview_stop" => {
            actions::preview_stop(host, arg(a, "token").and_then(Value::as_u64));
            Value::Null
        }
        "preview_synth_preset" => {
            e.preview_synth_preset(u(a, "ch")?, s(a, "name").unwrap_or(""));
            Value::Null
        }
        "preview_clip" => {
            e.preview_clip(u(a, "clipId")?, f(a, "from")).map_err(es)?;
            Value::Null
        }
        "preview_clip_key" => {
            e.preview_clip_key(u(a, "clipId")?, u(a, "key")? as u8, f(a, "vel").unwrap_or(0.8) as f32).map_err(es)?;
            Value::Null
        }
        "preview_source" => return to_json(e.preview_source_span(u(a, "id")?, f(a, "from").zip(f(a, "to"))).map_err(es)?),
        "comp_audition" => {
            e.audition(u(a, "compId")?, arg(a, "takeId").and_then(Value::as_u64)).map_err(es)?;
            Value::Null
        }
        "trim_clip" => json!({ "sourceId": e.trim_clip(u(a, "clipId")?).map_err(es)? }),
        "make_unique" => {
            let ids: Vec<u64> = serde_json::from_value(a.get("clipIds").cloned().unwrap_or(json!([]))).map_err(es)?;
            actions::make_unique(host, &ids)?
        }
        "rack" => {
            let args = a.get("args").cloned().unwrap_or(json!({}));
            let verb = s(a, "cmd").unwrap_or("");
            match crate::rack_actions::control(host, verb, &args, None, arg(&args, "label").and_then(Value::as_str)) {
                Some(r) => r?,
                None => return Err(format!("not a rack command: {verb}")),
            }
        }
        "flatten_comp" => actions::flatten_comp(host, u(a, "clipId")?)?,
        "project_key" => return to_json(e.project_key()),
        "harmonize_plan" | "harmonize_preview" | "harmonize_song" | "harmonize_song_preview" => {
            let _h = heavy(ss)?;
            match crate::harmonize_actions::control(host, cmd, a, None) {
                Some(r) => return to_json(r?),
                None => return Err(format!("{cmd} is not available in the browser demo: download StinStudio for it")),
            }
        }
        "melody_channels" => actions::melody_channels(e, u(a, "clipId")?)?,
        "program_volume" => json!(wave_engine::VOL_UNITY),
        "set_program_volume" => {
            let vol = f(a, "vol").map(|v| v.clamp(0.0, 1.0) as f32).unwrap_or(wave_engine::VOL_UNITY);
            e.set_program_volume(vol);
            json!(vol)
        }
        "metronome_sound" => {
            let sound = arg(a, "sound").map(|v| serde_json::from_value(v.clone())).transpose().map_err(es)?;
            if let Some(sound) = sound {
                e.set_metronome_sound(sound);
            }
            serde_json::to_value(sound.unwrap_or_default()).map_err(es)?
        }
        "project_new" => {
            let demo = arg(a, "demo").cloned().map(serde_json::from_value).transpose().map_err(es)?;
            e.new_project(demo.and_then(crate::DemoChoice::project).unwrap_or_else(Project::empty)).map_err(es)?;
            serde_json::to_value(e.state()).map_err(es)?
        }
        "app_info" => json!({ "version": env!("CARGO_PKG_VERSION"), "web": true }),
        // no keyboard reaches the server; the target is kept so the UI's "follow the selected
        // channel" sees its request answered (a status without it asked again on every update)
        "midi_status" | "midi_set_target" => {
            let mut st = ss.midi.lock().unwrap_or_else(|p| p.into_inner());
            if cmd == "midi_set_target" {
                st.target = a.get("channel").and_then(Value::as_u64);
            }
            return to_json(&*st);
        }
        "midi_get_transport" => return to_json(wave_midi_in::transport::Config::default()),
        // the "device" is the browser: what it plays is streamed from here
        "audio_get_config" => json!({
            "host": "browser", "output": "This browser", "input": null, "sampleRate": SR, "bufferSize": BLOCK,
            "inputChannel": null, "recOffsetMs": 0, "running": true, "actualRate": SR, "actualBuffer": BLOCK,
            "latencyMs": 100, "inputChannels": 0, "error": null, "asioCompiled": false, "unavailableOutput": null,
            "inputUnderruns": 0, "inputOverruns": 0, "inputDriftPpm": 0, "restarts": 0, "inputError": null,
            "note": "Sound streams from the StinStudio engine on the server. The browser demo has no microphone input."
        }),
        // the sample library: the server's shared copy of the downloadable kits, read only
        "library_list" => json!({ "kits": crate::library::kits(), "folders": [] }),
        "library_install" => {
            let _h = heavy(ss)?;
            let id = s(a, "id").ok_or("missing `id`")?.to_owned();
            crate::library::install(&id, |done, total| ss.event("library-progress", json!({ "id": id, "done": done, "total": total })))?;
            Value::Null
        }
        "library_files" => {
            return to_json(crate::library::kit_files(s(a, "kit").ok_or("only the StinStudio library is available in the browser demo")?)?)
        }
        "preview_file" => return to_json(e.preview_file(Path::new(&ss.readable(s(a, "path").unwrap_or(""))?)).map_err(es)?),
        "import_audio" => {
            let _h = heavy(ss)?;
            let paths = a.get("paths").and_then(Value::as_array).ok_or("missing `paths`")?;
            let paths = paths.iter().map(|p| ss.readable(p.as_str().unwrap_or(""))).collect::<R<Vec<_>>>()?;
            actions::import(
                host,
                &json!({ "paths": paths, "track": arg(a, "track"), "beat": arg(a, "beat"), "step": b(a, "step").unwrap_or(true), "fit": b(a, "fit").unwrap_or(false) }),
            )?
        }
        "export_cancel" => {
            ss.cancel.store(true, Ordering::Relaxed);
            Value::Null
        }
        // --- the browser's own files (`web_*`): uploaded into the session folder, downloaded as bytes
        "web_upload" => {
            let _h = heavy(ss)?;
            let path = ss.store(s(a, "name").unwrap_or("sound.wav"), &upload(a)?)?;
            json!({ "path": path.display().to_string() })
        }
        "web_project_save" => {
            let _h = heavy(ss)?;
            return save(ss);
        }
        "web_project_open" => {
            let _h = heavy(ss)?;
            open(ss, a)?
        }
        "web_export_audio" => {
            let _h = heavy(ss)?;
            return export_audio(ss, a);
        }
        c => {
            eprintln!("synkopa-web: refused `{c}`");
            return Err(format!("{c} is not available in the browser demo: download StinStudio for it"));
        }
    }))
}

fn upload(a: &Value) -> R<Vec<u8>> {
    let data = s(a, "data").ok_or("missing file")?;
    if data.len() > MAX_UPLOAD * 4 / 3 + 4 {
        return Err(format!("files over {} MB cannot be opened in the browser demo", MAX_UPLOAD >> 20));
    }
    base64::engine::general_purpose::STANDARD.decode(data).map_err(es)
}

/// `path` if it is inside one of `roots` (after following links and `..`), else an error.
/// `lib:` paths are kept as they are (the engine reads the standard library from the binary
/// and the rest from the library folder); `resolve` refuses one that would leave the library.
fn readable_path(roots: &[PathBuf], path: &str) -> R<String> {
    if path.starts_with(wave_engine::factory::SCHEME) {
        return match wave_engine::factory::resolve(path) {
            Some(_) => Ok(path.into()),
            None => Err(format!("{path}: not a library path")),
        };
    }
    readable_in(roots, Path::new(path)).map(|p| p.display().to_string())
}

fn readable_in(roots: &[PathBuf], path: &Path) -> R<PathBuf> {
    let p = path.canonicalize().map_err(|_| format!("{}: no such file", path.display()))?;
    if roots.iter().any(|r| p.starts_with(r)) {
        Ok(p)
    } else {
        Err("only your own files and the StinStudio library can be opened in the browser demo".into())
    }
}

fn sanitize(name: &str) -> String {
    let n: String = name.chars().filter(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ')).take(80).collect();
    if n.trim_matches('.').is_empty() {
        "file".into()
    } else {
        n
    }
}

/// Refuses a project that names audio outside `roots` (another visitor's or the server's
/// files). Library sounds (`lib:`) and files that do not exist are fine: nothing is read.
fn vet_sources(project_file: &Path, roots: &[PathBuf]) -> R<()> {
    let text = std::fs::read_to_string(project_file).map_err(es)?;
    let doc: Value = serde_json::from_str(&text).map_err(|e| format!("not a StinStudio project: {e}"))?;
    let pj = doc.get("project").unwrap_or(&doc);
    let dir = project_file.parent().unwrap_or(Path::new("."));
    for src in pj.get("sources").and_then(Value::as_array).into_iter().flatten() {
        let Some(p) = src.get("path").and_then(Value::as_str) else { continue };
        if p.starts_with(wave_engine::factory::SCHEME) {
            continue;
        }
        let p = Path::new(p);
        let abs = if p.is_absolute() { p.to_path_buf() } else { dir.join(p) };
        if abs.exists() && readable_in(roots, &abs).is_err() {
            return Err(format!(
                "this project uses audio from outside it ({}): put its audio in a project ZIP",
                src["name"].as_str().unwrap_or("a sound")
            ));
        }
    }
    Ok(())
}

/// A ZIP must unpack to a bounded size before anything is written.
fn check_zip(path: &Path) -> R<()> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).map_err(es)?).map_err(|_| "not a ZIP archive".to_string())?;
    let mut total = 0u64;
    for i in 0..zip.len() {
        total = total.saturating_add(zip.by_index_raw(i).map_err(es)?.size());
    }
    if zip.len() > 2000 || total > MAX_UNPACKED {
        return Err(format!("the browser demo opens projects of at most {} MB", MAX_UNPACKED >> 20));
    }
    Ok(())
}

fn open(ss: &Session, a: &Value) -> R<Value> {
    let name = s(a, "name").unwrap_or("song.stinstudio");
    let file = ss.store(name, &upload(a)?)?;
    let project = if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        check_zip(&file)?;
        wave_engine::extract_project_zip(&file)?.project
    } else {
        file
    };
    vet_sources(&project, &ss.roots())?;
    let e = ss.host.engine();
    let warnings = e.open(&project).map_err(es)?;
    Ok(json!({ "state": e.state(), "warnings": warnings }))
}

/// `[kind u8][file]`: kind 0 = a `.stinstudio` (every sound is from the library), 1 = a project
/// ZIP that carries the visitor's own audio with it.
fn save(ss: &Session) -> R<Reply> {
    let e = ss.host.engine();
    let own_audio = e.state().project.sources.iter().any(|s| !s.path.starts_with(wave_engine::factory::SCHEME));
    let dir = tempfile::tempdir_in(ss.dir.path()).map_err(es)?;
    let (kind, path) = if own_audio {
        let p = dir.path().join("Song.zip");
        e.export_project_zip(&p, None).map_err(es)?;
        (1u8, p)
    } else {
        let p = dir.path().join("Song.stinstudio");
        e.save(&p).map_err(es)?;
        (0u8, p)
    };
    let mut out = vec![kind];
    out.extend(std::fs::read(&path).map_err(es)?);
    Ok(Reply::Bytes(out))
}

fn export_audio(ss: &Session, a: &Value) -> R<Reply> {
    let fmt = actions::ExportFormat::parse(
        s(a, "format"),
        arg(a, "mp3Kbps").and_then(Value::as_u64).map(|k| k as u32),
        arg(a, "wavBits").and_then(Value::as_u64).map(|k| k as u32),
        b(a, "dither").unwrap_or(false),
    )?;
    let wrap = b(a, "wrapTail").unwrap_or(false);
    fmt.check_wrap(wrap)?;
    let rate = arg(a, "sampleRate").and_then(Value::as_u64).unwrap_or(48_000) as u32;
    if !(rate == 44_100 || rate == 48_000) {
        return Err("sample rate must be 44100 or 48000".into());
    }
    let auto_tail = b(a, "autoTail").unwrap_or(false);
    let tail = f(a, "tail").unwrap_or(2.0);
    if !(tail == 0.0 || tail == 2.0 || tail == 8.0) {
        return Err("tail must be 0, 2 or 8 seconds".into());
    }
    let pattern = arg(a, "pattern").and_then(Value::as_u64);
    let st = ss.host.engine().state();
    let (from, to) = crate::export_span(&st.project, b(a, "useLoop").unwrap_or(false), wrap, pattern)?;
    let bounce = actions::Bounce { from, to, tail, rate, wrap, auto_tail, pattern };
    let dir = tempfile::tempdir_in(ss.dir.path()).map_err(es)?;
    let out = dir.path().join(format!("song.{}", fmt.extension()));
    let progress = |p: &actions::ExportStatus| ss.event("export-progress", json!(p));
    ss.cancel.store(false, Ordering::Relaxed);
    let report = match actions::render_to_file(&ss.host, &out, bounce, &ss.cancel, fmt, None, &progress) {
        Err(e) if e == "cancelled" => return Ok(Reply::Json(json!({ "cancelled": true }))),
        r => r?,
    };
    let bytes = std::fs::read(&out).map_err(es)?;
    // the report rides in front of the file: [len u32 LE][report JSON][file]
    let report = serde_json::to_vec(&report).map_err(es)?;
    let mut m = Vec::with_capacity(4 + report.len() + bytes.len());
    m.extend_from_slice(&(report.len() as u32).to_le_bytes());
    m.extend_from_slice(&report);
    m.extend_from_slice(&bytes);
    Ok(Reply::Bytes(m))
}

#[cfg(test)]
mod tests {
    use super::{readable_in, readable_path, sanitize, vet_sources};
    use serde_json::json;

    #[test]
    fn uploaded_names_cannot_leave_the_session_folder() {
        assert_eq!(sanitize("../../etc/passwd"), "....etcpasswd");
        assert_eq!(sanitize(".."), "file");
        assert_eq!(sanitize("My Song (v2).synkopa"), "My Song v2.synkopa");
    }

    #[test]
    fn only_files_under_the_roots_are_readable() {
        let root = tempfile::tempdir().unwrap();
        let inside = root.path().join("a.wav");
        std::fs::write(&inside, b"x").unwrap();
        let roots = vec![root.path().canonicalize().unwrap()];
        assert!(readable_in(&roots, &inside).is_ok());
        let outside = std::env::current_exe().unwrap();
        assert!(readable_in(&roots, &outside).is_err(), "a server file outside the roots is refused");
        assert!(readable_in(&roots, &root.path().join("..").join("..")).is_err(), "`..` out of the roots is refused");
        assert!(readable_in(&roots, std::path::Path::new("/definitely/not/here.wav")).is_err());
        assert_eq!(
            readable_path(&roots, "lib:Standard/kick-trap-top.flac").as_deref(),
            Ok("lib:Standard/kick-trap-top.flac"),
            "the standard library"
        );
        assert!(readable_path(&roots, "lib:Standard/../../etc/passwd").is_err(), "a library path cannot leave the library");
    }

    #[test]
    fn a_project_naming_server_files_is_refused() {
        let session = tempfile::tempdir().unwrap();
        let roots = vec![session.path().canonicalize().unwrap()];
        let own = session.path().join("loop.wav");
        std::fs::write(&own, b"x").unwrap();
        let file = session.path().join("song.synkopa");
        let write = |path: &str| {
            let doc = json!({ "project": { "sources": [{ "name": "s", "path": path }] } });
            std::fs::write(&file, doc.to_string()).unwrap();
        };
        write(&std::env::current_exe().unwrap().display().to_string());
        assert!(vet_sources(&file, &roots).is_err(), "an absolute path to a server file");
        write("../../../../../../../../etc/hostname");
        let escape = session.path().join("../../../../../../../../etc/hostname");
        assert_eq!(vet_sources(&file, &roots).is_err(), escape.exists(), "a relative path out of the session");
        write("loop.wav");
        assert!(vet_sources(&file, &roots).is_ok(), "the visitor's own uploaded audio");
        write("lib:drums/kick.wav");
        assert!(vet_sources(&file, &roots).is_ok(), "a library sound");
        write("/missing/file.wav");
        assert!(vet_sources(&file, &roots).is_ok(), "a missing file reads nothing");
    }
}
