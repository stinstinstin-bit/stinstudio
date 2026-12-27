//! The parent's side: start a plugin host, talk to it, and stand in for the plugin in the
//! engine ([`IsolatedEffect`], [`IsolatedInstrument`]).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use wave_engine::{InstEvent, InstMsg, Instrument, ProcessCtx, Processor, Sidechain, MAX_INST_EVENTS};

use crate::block::{self, Block, WireEvent, WireParam, MAX_BLOCK_PARAMS};
use crate::doorbell::Doorbell;
use crate::protocol::{self, Envelope, OpenSpec, Opened, Reply, Request};
use crate::shm::{self, Region};

/// How the parent starts a host process.
#[derive(Clone)]
pub enum Spawn {
    /// StinStudio's own executable as its worker (`WAVE_SCAN_WORKER=plugin-host`), found the way
    /// the scan workers are (`wave_plugin_scan::worker::resolve_worker`).
    Auto,
    /// Build the command by hand (tests: the test binary itself).
    Command(Arc<dyn Fn() -> Command + Send + Sync>),
}

impl std::fmt::Debug for Spawn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Spawn::Auto => "Spawn::Auto",
            Spawn::Command(_) => "Spawn::Command(..)",
        })
    }
}

impl Spawn {
    fn command(&self) -> Result<Command, String> {
        match self {
            Spawn::Command(make) => Ok(make()),
            Spawn::Auto => {
                let program =
                    wave_plugin_scan::worker::resolve_worker(crate::FORMAT).ok_or("this build cannot start a separate plugin process")?;
                let mut c = Command::new(program);
                c.env(wave_plugin_scan::worker::FORMAT_ENV, crate::FORMAT).env(wave_plugin_scan::worker::MODULE_ENV, "-");
                Ok(c)
            }
        }
    }
}

/// Generous: a sample library may read gigabytes before it is ready, and the in-process
/// path has no limit at all. Finite: a plugin waiting for a licence dialog nobody answers.
pub const OPEN_TIMEOUT: Duration = Duration::from_secs(180);
/// State, parameters and the like: a large state can take a while to serialise.
pub const CONTROL_TIMEOUT: Duration = Duration::from_secs(30);
/// A live host still busy with one block after this long is stuck: it is stopped.
const HANG_AFTER: Duration = Duration::from_secs(2);
/// An offline render waits this long for one block (no real-time deadline there), in ms.
static OFFLINE_BLOCK_TIMEOUT_MS: AtomicU64 = AtomicU64::new(60_000);

fn offline_block_timeout() -> Duration {
    Duration::from_millis(OFFLINE_BLOCK_TIMEOUT_MS.load(Ordering::Relaxed))
}

/// Tests only: how long an offline render waits for one block.
#[doc(hidden)]
pub fn set_offline_block_timeout(d: Duration) {
    OFFLINE_BLOCK_TIMEOUT_MS.store(d.as_millis() as u64, Ordering::Relaxed);
}
/// An offline wait looks whether the host is still alive this often.
const OFFLINE_SLICE: Duration = Duration::from_millis(50);
/// A host asked to quit gets this long before it is killed.
const QUIT_GRACE: Duration = Duration::from_secs(3);

/// What happened to a host process, shared by its audio side, its control side and the
/// thread that watches it.
#[derive(Default)]
pub struct Life {
    dead: AtomicBool,
    /// Set by the audio side when a block never came back: the watcher kills the host.
    hung: AtomicBool,
    /// Set when the parent is done with the host: the watcher reaps it.
    closing: AtomicBool,
    why: Mutex<Option<String>>,
}

impl Life {
    pub fn is_dead(&self) -> bool {
        self.dead.load(Ordering::Acquire)
    }

    /// Why the host is gone, once it is.
    pub fn why(&self) -> Option<String> {
        self.is_dead().then(|| self.why.lock().clone().unwrap_or_else(|| "it stopped".into()))
    }

    fn die(&self, why: String) {
        let mut w = self.why.lock();
        if w.is_none() {
            *w = Some(why);
        }
        self.dead.store(true, Ordering::Release);
    }
}

type Waiter = mpsc::SyncSender<Result<serde_json::Value, String>>;
type Answer = mpsc::Receiver<Result<serde_json::Value, String>>;
/// The latency last reported, and the question still out (its id, its answer, when asked).
type LastLatency = (usize, Option<(u64, Answer, Instant)>);
/// What the parent does with a host's [`protocol::Event`]s; runs on the host's reader thread.
pub type EventHandler = Arc<dyn Fn(serde_json::Value) + Send + Sync>;
type Events = Arc<Mutex<Option<EventHandler>>>;

/// The control side of one host process.
struct Conn {
    name: String,
    pid: u32,
    stdin: Mutex<Option<ChildStdin>>,
    waiting: Arc<Mutex<HashMap<u64, Waiter>>>,
    events: Events,
    next: AtomicU64,
    life: Arc<Life>,
}

impl Conn {
    /// Sends `req` without waiting: its answer comes on the receiver (see [`Self::request`]).
    fn send(&self, req: Request) -> Result<(u64, Answer), String> {
        if let Some(why) = self.life.why() {
            return Err(format!("{} is not running: {why}", self.name));
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::sync_channel(1);
        self.waiting.lock().insert(id, tx);
        let sent = match self.stdin.lock().as_mut() {
            Some(w) => w.write_all(protocol::line(&Envelope { id, req }).as_bytes()).and_then(|_| w.flush()),
            None => Err(std::io::ErrorKind::BrokenPipe.into()),
        };
        if sent.is_err() {
            self.waiting.lock().remove(&id);
            return Err(format!("{} is not running: {}", self.name, self.life.why().unwrap_or_else(|| "it stopped".into())));
        }
        Ok((id, rx))
    }

    fn request(&self, req: Request, timeout: Duration) -> Result<serde_json::Value, String> {
        let (id, rx) = self.send(req)?;
        let start = Instant::now();
        loop {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(r) => return r,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if self.life.is_dead() {
                        break;
                    }
                    if start.elapsed() > timeout {
                        self.waiting.lock().remove(&id);
                        return Err(format!("{} did not answer within {} s", self.name, timeout.as_secs()));
                    }
                }
            }
        }
        self.waiting.lock().remove(&id);
        // the pipe closes a moment before the watcher has reaped the process and knows why
        let t0 = Instant::now();
        while !self.life.is_dead() && t0.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Err(format!("{} is not running: {}", self.name, self.life.why().unwrap_or_else(|| "it closed its connection".into())))
    }
}

impl Drop for Conn {
    fn drop(&mut self) {
        // ask it to quit; the watcher gives it QUIT_GRACE and then kills it. No waiting here:
        // this may run wherever the last owner lets go.
        if let Some(mut w) = self.stdin.lock().take() {
            let _ = w.write_all(protocol::line(&Envelope { id: u64::MAX, req: Request::Shutdown }).as_bytes());
            let _ = w.flush();
        }
        self.life.closing.store(true, Ordering::Release);
    }
}

/// The audio side's view of the shared block.
struct Shared {
    region: Region,
    bell_req: Doorbell,
    bell_done: Doorbell,
}

/// A running plugin host: its non-real-time side. Clone freely; the host process lives until
/// the last clone and the audio object are dropped.
#[derive(Clone)]
pub struct Host {
    conn: Arc<Conn>,
    latency: usize,
    /// The latency last reported, and the question still out (its id, its answer, when asked).
    last_latency: Arc<Mutex<LastLatency>>,
}

/// The audio object [`Host::open`] returns with the host.
pub enum Audio {
    Effect(IsolatedEffect),
    Instrument(IsolatedInstrument),
}

impl Host {
    /// Start a host process for `spec` and load the plugin there. Blocks until it is loaded
    /// (or failed, or [`OPEN_TIMEOUT`]); call it where loading the plugin in-process would
    /// have been called.
    pub fn open(spawn: &Spawn, spec: OpenSpec) -> Result<(Host, Audio), String> {
        let name = spec.name.clone();
        let capacity = spec.max_block.max(1) as usize;
        let block_name = shm::unique_name();
        let (req_name, done_name) = (format!("{block_name}-req"), format!("{block_name}-done"));
        let mut region = Region::create(&block_name, block::size(capacity)).map_err(|e| format!("{name}: shared memory: {e}"))?;
        // SAFETY: the region was just created with block::size(capacity) bytes, page-aligned
        let b = unsafe { Block::new(region.as_ptr(), capacity) };
        b.init();
        let bell_req = Doorbell::create(&req_name).map_err(|e| format!("{name}: {e}"))?;
        let bell_done = Doorbell::create(&done_name).map_err(|e| format!("{name}: {e}"))?;

        let mut cmd = spawn.command().map_err(|e| format!("{name}: {e}"))?;
        // stderr is inherited: a plugin's own diagnostics land next to StinStudio's log
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
        let mut child = cmd.spawn().map_err(|e| format!("{name}: the plugin process could not start: {e}"))?;
        let life = Arc::new(Life::default());
        let waiting: Arc<Mutex<HashMap<u64, Waiter>>> = Arc::default();
        let pid = child.id();
        let stdout = child.stdout.take().ok_or("no pipe from the plugin process")?;
        let stdin = child.stdin.take();
        let events: Events = Arc::default();
        spawn_watcher(child, life.clone(), name.clone()).map_err(|e| format!("{name}: {e}"))?;
        // without a reader no answer arrives: dropping the pipe to the host makes it quit
        spawn_reader(stdout, waiting.clone(), events.clone()).map_err(|e| format!("{name}: {e}"))?;
        let conn = Arc::new(Conn {
            name: name.clone(),
            pid,
            stdin: Mutex::new(stdin),
            waiting,
            events,
            next: AtomicU64::new(1),
            life: life.clone(),
        });
        let (instrument, offline) = (spec.instrument, spec.offline);
        let opened = conn.request(Request::Open { spec, block: block_name, bell_req: req_name, bell_done: done_name }, OPEN_TIMEOUT);
        // mapped by the host (or never will be): the name is no longer needed
        region.unlink();
        // on an error, dropping `conn` asks the host to quit (and kills it if it is stuck loading)
        let opened: Opened =
            serde_json::from_value(opened?).map_err(|e| format!("{name}: unexpected answer from the plugin process: {e}"))?;
        if opened.protocol != protocol::PROTOCOL {
            return Err(format!("{name}: the plugin process speaks protocol {} (expected {})", opened.protocol, protocol::PROTOCOL));
        }
        let shared = Arc::new(Shared { region, bell_req, bell_done });
        let rt = Rt::new(shared, conn.clone(), capacity, offline, opened.latency, opened.sidechain);
        let host = Host { conn, latency: opened.latency, last_latency: Arc::new(Mutex::new((opened.latency, None))) };
        let audio = if instrument { Audio::Instrument(IsolatedInstrument { rt }) } else { Audio::Effect(IsolatedEffect { rt }) };
        Ok((host, audio))
    }

    /// The plugin's name, as given to [`Host::open`].
    pub fn name(&self) -> &str {
        &self.conn.name
    }

    /// The host process's id (diagnostics, tests).
    pub fn pid(&self) -> u32 {
        self.conn.pid
    }

    /// `Some(why)` once the host process is gone (crashed, killed after a hang, exited).
    pub fn failure(&self) -> Option<String> {
        self.conn.life.why()
    }

    /// The plugin's state (the bytes a project stores, before base64).
    pub fn state(&self) -> Result<Vec<u8>, String> {
        use base64::Engine as _;
        let v = self.conn.request(Request::State, CONTROL_TIMEOUT)?;
        let s = v.as_str().ok_or("the plugin process sent a state that is not text")?;
        base64::engine::general_purpose::STANDARD.decode(s).map_err(|e| e.to_string())
    }

    /// The parameter list, in the format host's own JSON shape.
    pub fn params(&self) -> Result<serde_json::Value, String> {
        self.conn.request(Request::Params, CONTROL_TIMEOUT)
    }

    pub fn set_param(&self, id: u32, value: f64) -> Result<(), String> {
        self.conn.request(Request::SetParam { param: id, value }, CONTROL_TIMEOUT).map(|_| ())
    }

    /// The latency the plugin last reported, without waiting (the engine asks twice a second,
    /// on a thread with other work): each call takes the answer to the previous one's question
    /// and asks again. A host that is gone or slow to answer keeps the last value.
    pub fn latency(&self) -> usize {
        let mut l = self.last_latency.lock();
        if let Some((id, answer, asked)) = l.1.take() {
            match answer.try_recv() {
                Ok(r) => {
                    if let Some(v) = r.ok().and_then(|v| v.as_u64()) {
                        l.0 = v as usize;
                    }
                }
                Err(mpsc::TryRecvError::Empty) if asked.elapsed() < LATENCY_PATIENCE => {
                    l.1 = Some((id, answer, asked));
                    return l.0;
                }
                // unanswered for long (its main thread is stuck): ask afresh
                Err(_) => {
                    self.conn.waiting.lock().remove(&id);
                }
            }
        }
        if !self.conn.life.is_dead() {
            l.1 = self.conn.send(Request::Latency).ok().map(|(id, answer)| (id, answer, Instant::now()));
        }
        l.0
    }

    /// The latency reported when the plugin was loaded.
    pub fn initial_latency(&self) -> usize {
        self.latency
    }

    pub fn take_state_changed(&self) -> bool {
        !self.conn.life.is_dead()
            && self.conn.request(Request::StateChanged, Duration::from_secs(2)).ok().and_then(|v| v.as_bool()) == Some(true)
    }

    /// Ask the host about the plugin's window ([`crate::Control::ui`]): `call` and the answer
    /// are the application's own JSON. Fails at once once the host is gone.
    pub fn ui(&self, call: serde_json::Value, timeout: Duration) -> Result<serde_json::Value, String> {
        self.conn.request(Request::Ui { call }, timeout)
    }

    /// Where the host's unasked messages go ([`crate::send_event`]), replacing an earlier
    /// handler. It runs on a reader thread: keep it short and never block on this host there.
    pub fn set_event_handler(&self, handler: EventHandler) {
        *self.conn.events.lock() = Some(handler);
    }

    /// The shared fate of this host, for callers that poll it cheaply.
    pub fn life(&self) -> Arc<Life> {
        self.conn.life.clone()
    }
}

/// Reads the host's replies and hands each to whoever waits for it.
fn spawn_reader(stdout: std::process::ChildStdout, waiting: Arc<Mutex<HashMap<u64, Waiter>>>, events: Events) -> Result<(), String> {
    let spawned = std::thread::Builder::new().name("wave-plugin-host-reader".into()).spawn(move || {
        let mut r = BufReader::new(stdout);
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            // bytes, not a String: stray output that is not UTF-8 is skipped like any other
            // line that is not ours, instead of ending the connection
            match r.read_until(b'\n', &mut bytes) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let line = String::from_utf8_lossy(&bytes);
            let Some(reply) = protocol::parse::<Reply>(&line) else {
                if let Some(e) = protocol::parse::<protocol::Event>(&line) {
                    let handler = events.lock().clone();
                    if let Some(h) = handler {
                        h(e.event);
                    }
                }
                continue;
            };
            if let Some(w) = waiting.lock().remove(&reply.id) {
                let r = match (reply.ok, reply.err) {
                    (_, Some(e)) => Err(e),
                    (Some(v), None) => Ok(v),
                    (None, None) => Ok(serde_json::Value::Null),
                };
                let _ = w.try_send(r);
            }
        }
        // the host exited (or closed its end, which is as good as gone): whoever still waits
        // sees its channel close and asks the watcher why
        waiting.lock().clear();
    });
    spawned.map(drop).map_err(|e| format!("its connection could not be read ({e})"))
}

/// Owns the child: notices its death (and why), kills it after a hang or when the parent is
/// done with it, and reaps it so no zombie is left.
fn spawn_watcher(child: Child, life: Arc<Life>, name: String) -> Result<(), String> {
    // the thread may not start: the child must still be stopped then, not left running unwatched
    let handed = Arc::new(Mutex::new(Some(child)));
    let (theirs, ours) = (handed.clone(), life.clone());
    let spawned = std::thread::Builder::new().name("wave-plugin-host-watch".into()).spawn(move || {
        let Some(mut child) = theirs.lock().take() else { return };
        let mut closing_since: Option<Instant> = None;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let closed = life.closing.load(Ordering::Acquire) && status.success();
                    let why = if closed { "it was closed".to_owned() } else { describe_exit(status) };
                    if !closed {
                        log::warn!("plugin process for {name} ended: {why}");
                    }
                    life.die(why);
                    return;
                }
                Ok(None) => {}
                Err(e) => {
                    life.die(format!("its process could not be watched ({e})"));
                    return;
                }
            }
            if life.hung.load(Ordering::Acquire) {
                log::warn!("plugin process for {name} stopped responding; stopping it");
                let _ = child.kill();
                let _ = child.wait();
                life.die("it stopped responding and was stopped".into());
                return;
            }
            if life.closing.load(Ordering::Acquire) {
                let since = *closing_since.get_or_insert_with(Instant::now);
                if since.elapsed() > QUIT_GRACE {
                    let _ = child.kill();
                    let _ = child.wait();
                    life.die("it was closed".into());
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    if let Err(e) = spawned {
        if let Some(mut child) = handed.lock().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let why = format!("its process could not be watched ({e})");
        ours.die(why.clone());
        return Err(why);
    }
    Ok(())
}

/// "it crashed (segmentation fault)" and the like, from how the process ended.
pub fn describe_exit(status: std::process::ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            let what = match sig {
                libc::SIGSEGV => "segmentation fault",
                libc::SIGBUS => "bus error",
                libc::SIGILL => "illegal instruction",
                libc::SIGFPE => "arithmetic exception",
                libc::SIGABRT => "abort",
                libc::SIGKILL => "killed",
                libc::SIGTERM => "terminated",
                _ => "signal",
            };
            return format!("it crashed ({what}, signal {sig})");
        }
    }
    match status.code() {
        Some(0) => "it exited".into(),
        #[cfg(windows)]
        Some(c) if (c as u32) >= 0xC000_0000 => {
            let what = match c as u32 {
                0xC000_0005 => "access violation",
                0xC000_00FD => "stack overflow",
                0xC000_001D => "illegal instruction",
                0xC000_0094 => "integer division by zero",
                0xC000_0409 => "stack buffer overrun",
                0xC000_0374 => "heap corruption",
                _ => "exception",
            };
            format!("it crashed ({what}, 0x{:08X})", c as u32)
        }
        Some(c) => format!("it exited unexpectedly (code {c})"),
        None => "it ended".into(),
    }
}

/// The real-time side shared by effects and instruments.
struct Rt {
    shared: Arc<Shared>,
    block: Block,
    life: Arc<Life>,
    /// The last request sent; the host is idle when `done == sent`.
    sent: u32,
    /// When the host was found still busy with an old block, for hang detection.
    late_since: Option<Instant>,
    /// Parameter changes not yet sent (the audio thread's `set_plugin_param`).
    pending: Box<[WireParam; PENDING]>,
    n_pending: usize,
    /// What skipped blocks carried that changes the plugin's state (note-offs, controllers,
    /// bend): sent at the start of the next block, so no note hangs on after a late block.
    owed: Box<[WireEvent; OWED]>,
    n_owed: usize,
    offline: bool,
    /// The latency the plugin reported when it was loaded.
    latency: usize,
    /// The plugin (an effect) has a sidechain input.
    sidechain: bool,
    /// Keeps the host process alive while the audio object exists.
    _conn: Arc<Conn>,
}

const PENDING: usize = 1024;
/// How long a latency question may stay unanswered before it is asked again.
const LATENCY_PATIENCE: Duration = Duration::from_secs(10);
/// Room for a note-off and a missed note-on's marker for every note the engine can have
/// sounding (at most [`MAX_INST_EVENTS`]), plus the latest value of each controller and the bend.
const OWED: usize = 2 * MAX_INST_EVENTS + 256;
/// [`WireEvent::kind`]s.
const NOTE_ON: u32 = 0;
const NOTE_OFF: u32 = 1;

impl Rt {
    fn new(shared: Arc<Shared>, conn: Arc<Conn>, capacity: usize, offline: bool, latency: usize, sidechain: bool) -> Self {
        // SAFETY: the region holds a block of `capacity` frames (created in Host::open)
        let block = unsafe { Block::new(shared.region.as_ptr(), capacity) };
        let sent = block.req().load(Ordering::Acquire);
        Rt {
            block,
            life: conn.life.clone(),
            shared,
            sent,
            late_since: None,
            pending: Box::new([WireParam::default(); PENDING]),
            n_pending: 0,
            owed: Box::new([WireEvent::default(); OWED]),
            n_owed: 0,
            offline,
            latency,
            sidechain,
            _conn: conn,
        }
    }

    fn queue_param(&mut self, id: u32, value: f32) {
        let pending = &mut self.pending[..self.n_pending];
        if let Some(p) = pending.iter_mut().find(|p| p.id == id) {
            p.value = value;
        } else if self.n_pending < PENDING {
            self.pending[self.n_pending] = WireParam { id, value };
            self.n_pending += 1;
        }
    }

    /// Keep what a block that is not sent carried and the plugin must not miss: note-offs (a
    /// note-on missed is a note not played; an off missed is one that never ends), and the
    /// latest value of each controller and of the bend. A note-on missed is kept as a marker,
    /// never sent, that its own note-off cancels: short notes that came and went while the
    /// host was busy take no room. Bounded: [`OWED`] holds a marker or a note-off for every
    /// note the engine can have sounding, and past that a release takes a marker's place, so
    /// it is not crowded out.
    fn owe<'a>(&mut self, events: impl IntoIterator<Item = &'a InstEvent>) {
        for e in events {
            let w = WireEvent { offset: 0, ..WireEvent::from_event(e) };
            let owed = &self.owed[..self.n_owed];
            let at = |kind: u32, id: bool| owed.iter().position(|o| o.kind == kind && o.key == w.key && (!id || o.id == w.id));
            let same = match e.msg {
                // a marker: this note never reached the plugin
                InstMsg::NoteOn { .. } => None,
                InstMsg::NoteOff { .. } => {
                    if let Some(i) = at(NOTE_ON, true) {
                        self.owed.copy_within(i + 1..self.n_owed, i);
                        self.n_owed -= 1;
                        continue;
                    }
                    at(NOTE_OFF, true)
                }
                InstMsg::Control { .. } | InstMsg::Bend(_) => at(w.kind, false),
            };
            match same {
                Some(i) => self.owed[i] = w,
                None if self.n_owed < OWED => {
                    self.owed[self.n_owed] = w;
                    self.n_owed += 1;
                }
                // full (more notes missed than can sound): what must reach the plugin takes
                // a marker's place; that note's off, if it comes, is then sent for nothing
                None if w.kind != NOTE_ON => {
                    if let Some(i) = self.owed[..self.n_owed].iter().position(|o| o.kind == NOTE_ON) {
                        self.owed.copy_within(i + 1..self.n_owed, i);
                        self.owed[self.n_owed - 1] = w;
                    }
                }
                None => {}
            }
        }
    }

    /// One call of up to `capacity` frames. Returns whether `l`/`r` hold the plugin's output;
    /// when not, the caller writes silence.
    /// `key`: an effect's sidechain (left, right) for these frames, or `None`.
    fn run(&mut self, l: &mut [f32], r: &mut [f32], key: Option<(&[f32], &[f32])>, events: &[InstEvent], ctx: &ProcessCtx) -> bool {
        if self.life.is_dead() {
            return false;
        }
        let done = self.block.done().load(Ordering::Acquire);
        if done != self.sent {
            // still busy with a block it did not finish in time: skip this one, and stop
            // a host that stays stuck
            let since = *self.late_since.get_or_insert_with(Instant::now);
            if since.elapsed() > if self.offline { offline_block_timeout() } else { HANG_AFTER } {
                self.life.hung.store(true, Ordering::Release);
            }
            self.owe(events);
            return false;
        }
        self.late_since = None;
        let n = l.len().min(r.len()).min(self.block.capacity());
        let sent_now;
        {
            // SAFETY: the host is idle (`done == sent`): the block is ours until `req` moves
            let h = unsafe { self.block.call_mut() };
            h.frames = n as u32;
            h.sample_rate = ctx.sample_rate;
            h.bpm = ctx.bpm;
            h.beat = ctx.beat;
            h.playing = u32::from(ctx.playing);
            let np = self.n_pending.min(MAX_BLOCK_PARAMS);
            h.params[..np].copy_from_slice(&self.pending[..np]);
            h.n_params = np as u32;
            self.pending.copy_within(np..self.n_pending, 0);
            self.n_pending -= np;
            // what skipped blocks owe first, at the block's start: a key released then and
            // pressed again now is off before it is on
            // (a missed note-on's marker goes: that note never plays, so nothing ends it)
            let (mut no, mut kept) = (0, 0);
            for i in 0..self.n_owed {
                let w = self.owed[i];
                if w.kind == NOTE_ON {
                    continue;
                }
                if no < MAX_INST_EVENTS {
                    h.events[no] = w;
                    no += 1;
                } else {
                    self.owed[kept] = w;
                    kept += 1;
                }
            }
            self.n_owed = kept;
            let mut ne = no;
            for e in events.iter().filter(|e| (e.offset as usize) < n).take(MAX_INST_EVENTS - no) {
                h.events[ne] = WireEvent::from_event(e);
                ne += 1;
            }
            h.n_events = ne as u32;
            sent_now = ne - no;
            // SAFETY: as above; `h` is no longer used
            let (bl, br) = unsafe { self.block.audio_mut() };
            bl[..n].copy_from_slice(&l[..n]);
            br[..n].copy_from_slice(&r[..n]);
            let key = key.filter(|(kl, kr)| kl.len() >= n && kr.len() >= n);
            if let Some((kl, kr)) = key {
                // SAFETY: as above
                let (bkl, bkr) = unsafe { self.block.key_mut() };
                bkl[..n].copy_from_slice(&kl[..n]);
                bkr[..n].copy_from_slice(&kr[..n]);
            }
            // SAFETY: as above
            unsafe { self.block.call_mut() }.side = u32::from(key.is_some());
        }
        // what did not fit behind the owed events is owed in turn, to the next block
        self.owe(events.iter().filter(|e| (e.offset as usize) < n).skip(sent_now));
        self.sent = self.sent.wrapping_add(1);
        self.block.req().store(self.sent, Ordering::Release);
        self.shared.bell_req.ring(self.block.req());
        let answered = if self.offline {
            // no deadline, but a host that died never answers: look in on it between slices
            let (since, timeout) = (Instant::now(), offline_block_timeout());
            loop {
                if self.shared.bell_done.wait_change(self.block.done(), done, OFFLINE_SLICE) {
                    break self.block.done().load(Ordering::Acquire) == self.sent;
                }
                if self.life.is_dead() {
                    break false;
                }
                if since.elapsed() > timeout {
                    // the render's failure now, before it can finish with silence in this
                    // block (this may be its last); the watcher stops the host
                    self.life.die(format!("it did not finish a block within {} s and was stopped", timeout.as_secs()));
                    self.life.hung.store(true, Ordering::Release);
                    break false;
                }
            }
        } else {
            self.shared.bell_done.wait_change(self.block.done(), done, live_budget(n, ctx.sample_rate))
                && self.block.done().load(Ordering::Acquire) == self.sent
        };
        if !answered {
            self.late_since = Some(Instant::now());
            return false;
        }
        // SAFETY: the host answered this request (`done == sent`): the block is ours again
        let (bl, br) = unsafe { self.block.audio_mut() };
        l[..n].copy_from_slice(&bl[..n]);
        r[..n].copy_from_slice(&br[..n]);
        true
    }

    /// `run` over blocks longer than the shared buffers, in pieces (events re-based).
    fn process(&mut self, l: &mut [f32], r: &mut [f32], key: Option<Sidechain<'_>>, events: &[InstEvent], ctx: &ProcessCtx) {
        let n = l.len().min(r.len());
        let cap = self.block.capacity();
        let mut start = 0;
        let mut ctx = *ctx;
        let mut local = [InstEvent { offset: 0, msg: wave_engine::InstMsg::Bend(0.5) }; 64];
        while start < n {
            let end = (start + cap).min(n);
            let ok = if start == 0 && end == n {
                self.run(&mut l[..n], &mut r[..n], key.map(|k| (k.l, k.r)), events, &ctx)
            } else {
                // a split block (longer than the plugin was prepared for): rare, so events
                // go through a small fixed buffer, 64 per piece
                let mut k = 0;
                for e in events.iter().filter(|e| (start..end).contains(&(e.offset as usize))).take(local.len()) {
                    local[k] = InstEvent { offset: e.offset - start as u32, msg: e.msg };
                    k += 1;
                }
                let key = key.filter(|k| k.l.len() >= end && k.r.len() >= end).map(|k| (&k.l[start..end], &k.r[start..end]));
                let ok = self.run(&mut l[start..end], &mut r[start..end], key, &local[..k], &ctx);
                // past the buffer: what must not be missed goes at the next piece's start
                self.owe(events.iter().filter(|e| (start..end).contains(&(e.offset as usize))).skip(k));
                ok
            };
            if !ok {
                // silence, for an effect too: passing the dry input through a crashed
                // limiter or gain stage could be far louder than what it was making
                l[start..end].fill(0.0);
                r[start..end].fill(0.0);
            }
            ctx.beat += (end - start) as f64 / f64::from(ctx.sample_rate.max(1.0)) * ctx.bpm / 60.0;
            start = end;
        }
    }
}

/// How long the audio thread waits for a live block: the block's own duration (the whole
/// callback has no more than that), at least a millisecond.
fn live_budget(frames: usize, sample_rate: f32) -> Duration {
    let secs = frames as f64 / f64::from(sample_rate.max(1.0));
    let own = Duration::from_secs_f64(secs).max(Duration::from_millis(1));
    match wave_engine::processor::callback_time_left() {
        Some(left) => own.min(left),
        None => own,
    }
}

/// A hosted effect running in a plugin host process.
pub struct IsolatedEffect {
    rt: Rt,
}

impl Processor for IsolatedEffect {
    fn prepare(&mut self, _sample_rate: f32, _max_block: usize) {
        // prepared in the host at load time; longer blocks are split (Rt::process)
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        self.rt.process(l, r, None, &[], ctx);
    }

    fn process_sidechain(&mut self, l: &mut [f32], r: &mut [f32], key: Sidechain<'_>, ctx: &ProcessCtx) {
        self.rt.process(l, r, Some(key), &[], ctx);
    }

    fn has_sidechain_input(&self) -> bool {
        self.rt.sidechain
    }

    fn set_plugin_param(&mut self, param_id: u32, normalized: f32) {
        self.rt.queue_param(param_id, normalized);
    }

    fn latency_samples(&self) -> usize {
        // what the plugin reported when it was loaded; Host::latency follows later changes
        self.rt.latency
    }
}

/// A hosted instrument running in a plugin host process.
pub struct IsolatedInstrument {
    rt: Rt,
}

impl Instrument for IsolatedInstrument {
    fn latency_samples(&self) -> usize {
        self.rt.latency
    }

    fn prepare(&mut self, _sample_rate: f32, _max_block: usize) {}

    fn process(&mut self, events: &[InstEvent], l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        self.rt.process(l, r, None, events, ctx);
    }

    fn set_plugin_param(&mut self, param_id: u32, normalized: f32) {
        self.rt.queue_param(param_id, normalized);
    }
}

impl IsolatedEffect {
    /// Whether the host behind it is gone.
    pub fn is_dead(&self) -> bool {
        self.rt.life.is_dead()
    }
}
