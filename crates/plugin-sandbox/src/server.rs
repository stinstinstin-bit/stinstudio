//! The plugin host process: one plugin, an audio thread serving the shared block, and a main
//! thread answering the control channel.
//!
//! The main thread is the plugin's UI thread (VST3 and CLAP want state, parameters and editors
//! there), so control requests run on it, and so do jobs a plugin posts from its audio thread
//! ([`post_to_main`]). A reader thread feeds both in; when the parent's end of stdin closes
//! (the parent exited or crashed) it ends the process, even if the plugin is stuck.

use std::io::{BufRead, Write};
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use base64::Engine as _;
use wave_engine::{InstEvent, Instrument, Processor, Sidechain, MAX_INST_EVENTS};

use crate::block::{self, Block};
use crate::doorbell::Doorbell;
use crate::protocol::{self, Envelope, OpenSpec, Opened, Reply, Request};
use crate::shm::Region;

/// What the format host gives back for a loaded plugin: the audio object for the audio
/// thread, and the control side for the main thread.
pub struct Loaded {
    pub audio: Audio,
    pub control: Box<dyn Control>,
}

pub enum Audio {
    Effect(Box<dyn Processor>),
    Instrument(Box<dyn Instrument>),
}

/// The non-real-time side of a loaded plugin, called on the host's main thread.
pub trait Control {
    fn state(&self) -> Result<Vec<u8>, String>;
    /// The parameter list as JSON (whatever shape the parent's format code expects).
    fn params(&self) -> Result<serde_json::Value, String>;
    fn set_param(&self, id: u32, value: f64) -> Result<(), String>;
    fn latency(&self) -> usize;
    fn take_state_changed(&self) -> bool {
        false
    }
    /// The plugin's window and its header ([`Request::Ui`]): whatever the application asks.
    fn ui(&self, call: serde_json::Value) -> Result<serde_json::Value, String> {
        let _ = call;
        Err("this plugin process shows no windows".to_owned())
    }
}

/// Loads the plugin `spec` names, with its saved state decoded. Runs on the main thread.
pub type OpenFn = fn(&OpenSpec, Option<&[u8]>) -> Result<Loaded, String>;

/// What the main thread is asked to do.
enum Msg {
    Request(u64, Request),
    Job(Box<dyn FnOnce() + Send>),
}

static MAIN: OnceLock<mpsc::Sender<Msg>> = OnceLock::new();
/// The control channel's writing end, shared by replies and [`send_event`].
static OUT: OnceLock<parking_lot::Mutex<std::fs::File>> = OnceLock::new();

/// In a host process: tell the parent something happened (the user clicked the plugin
/// window's gear, a key StinStudio takes). The parent's [`crate::Host::set_event_handler`] gets
/// `event`. Returns false outside a host process.
pub fn send_event(event: serde_json::Value) -> bool {
    let Some(out) = OUT.get() else { return false };
    let mut out = out.lock();
    out.write_all(protocol::line(&protocol::Event { event }).as_bytes()).and_then(|_| out.flush()).is_ok()
}

/// In a host process: run `job` on its main thread (soon, in order). Used as the format
/// hosts' main-thread executor, so a plugin's request from its audio thread is not served on
/// the audio thread. Returns false outside a host process.
pub fn post_to_main(job: Box<dyn FnOnce() + Send>) -> bool {
    MAIN.get().is_some_and(|tx| tx.send(Msg::Job(job)).is_ok())
}

/// Whether this process is a plugin host (it was started with `WAVE_SCAN_WORKER=plugin-host`).
pub fn requested() -> bool {
    std::env::var(wave_plugin_scan::worker::FORMAT_ENV).is_ok_and(|f| f == crate::FORMAT)
}

/// **Call first in `main`.** In a plugin host process this serves the parent until it is
/// done and exits the process; elsewhere it returns at once. `idle` runs on the main thread
/// between messages (what a platform's UI loop needs pumping) and says how long the loop may
/// wait for a message before it runs again (at most 10 ms is used).
pub fn serve_if_requested(open: OpenFn, idle: fn() -> Duration) {
    if !requested() {
        return;
    }
    let out = match take_stdout() {
        Ok(out) => out,
        Err(e) => {
            // before the handshake: the parent reports a host that failed to start
            eprintln!("plugin host: could not set the control channel apart from stdout: {e}");
            std::process::exit(3);
        }
    };
    let code = serve(open, idle, out);
    // without the plugin's static destructors: some crash there (Cardinal)
    wave_plugin_scan::worker::leave_now(code as u32);
}

/// The control channel's writing end: the process's original stdout. Fd/handle 1 is pointed
/// at stderr (or, with none, at the null device) so whatever the plugin prints cannot end up
/// in the channel. `Err`: the channel could not be set apart, and the host must not start.
fn take_stdout() -> std::io::Result<std::fs::File> {
    #[cfg(unix)]
    {
        use std::os::fd::FromRawFd;
        // SAFETY: plain descriptor juggling at start-up, before any plugin code runs
        unsafe {
            // a host started without a stderr has one all the same: Rust's runtime opens the
            // null device for a closed standard descriptor before `main`
            let fd = libc::dup(1);
            if fd < 0 {
                return Err(std::io::Error::last_os_error());
            }
            let ch = std::fs::File::from_raw_fd(fd);
            if libc::dup2(2, 1) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(ch)
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Console::{GetStdHandle, SetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        unsafe extern "C" {
            // the C runtime's descriptor 1 was bound to the pipe at start-up, apart from the
            // Win32 handle: a plugin's printf through the shared C runtime goes there
            fn _dup2(from: i32, to: i32) -> i32;
            fn _open(path: *const std::ffi::c_char, flags: i32, ...) -> i32;
            fn _open_osfhandle(handle: isize, flags: i32) -> i32;
            fn _close(fd: i32) -> i32;
        }
        const O_WRONLY: i32 = 1;
        let usable = |h: HANDLE| !h.is_null() && h != INVALID_HANDLE_VALUE;
        // SAFETY: as above; the handle is the pipe the parent gave as stdout. The channel
        // keeps a duplicate of it: re-pointing descriptor 1 closes the handle it held, which
        // the C runtime may share with the Win32 standard handle.
        unsafe {
            let me = GetCurrentProcess();
            let h = GetStdHandle(STD_OUTPUT_HANDLE);
            let mut own = h;
            if !usable(h) || DuplicateHandle(me, h, me, &mut own, 0, 0, DUPLICATE_SAME_ACCESS) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            let ch = std::fs::File::from_raw_handle(own);
            // descriptor 1 gets a descriptor of its own for stderr's handle, or for the null
            // device when there is none (the release app has no console). Never descriptor 2
            // itself: the C runtime stops the process on a descriptor that is not open.
            let err = GetStdHandle(STD_ERROR_HANDLE);
            let mut fd = -1;
            let mut copy: HANDLE = std::ptr::null_mut();
            if usable(err) && DuplicateHandle(me, err, me, &mut copy, 0, 0, DUPLICATE_SAME_ACCESS) != 0 {
                fd = _open_osfhandle(copy as isize, 0);
                if fd < 0 {
                    windows_sys::Win32::Foundation::CloseHandle(copy);
                }
            }
            if fd < 0 {
                fd = _open(c"NUL".as_ptr(), O_WRONLY);
            }
            if fd < 0 {
                return Err(std::io::Error::other("the null device could not be opened"));
            }
            let moved = _dup2(fd, 1) == 0;
            _close(fd);
            if !moved {
                return Err(std::io::Error::other("the C runtime's stdout could not be pointed away from the control channel"));
            }
            SetStdHandle(STD_OUTPUT_HANDLE, if usable(err) { err } else { std::ptr::null_mut() });
            Ok(ch)
        }
    }
}

fn reply(id: u64, r: Result<serde_json::Value, String>) {
    let (ok, err) = match r {
        Ok(v) => (Some(v), None),
        Err(e) => (None, Some(e)),
    };
    if let Some(out) = OUT.get() {
        let mut out = out.lock();
        let _ = out.write_all(protocol::line(&Reply { id, ok, err }).as_bytes());
        let _ = out.flush();
    }
}

/// The audio thread's half of a loaded plugin.
struct AudioThread {
    handle: std::thread::JoinHandle<()>,
    region: Arc<Region>,
    bell_req: Arc<Doorbell>,
}

fn serve(open: OpenFn, idle: fn() -> Duration, out: std::fs::File) -> i32 {
    let _ = OUT.set(parking_lot::Mutex::new(out));
    let (tx, rx) = mpsc::channel::<Msg>();
    let _ = MAIN.set(tx.clone());
    let reader = std::thread::Builder::new().name("wave-host-control".into()).spawn(move || {
        let stdin = std::io::stdin();
        let mut lock = stdin.lock();
        let mut line = String::new();
        loop {
            line.clear();
            match lock.read_line(&mut line) {
                Ok(0) | Err(_) => {
                    // the parent is gone: so is this process, whatever the plugin is doing
                    wave_plugin_scan::worker::leave_now(0);
                }
                Ok(_) => {}
            }
            if let Some(e) = protocol::parse::<Envelope>(&line) {
                if tx.send(Msg::Request(e.id, e.req)).is_err() {
                    wave_plugin_scan::worker::leave_now(0);
                }
            }
        }
    });
    if reader.is_err() {
        return 3;
    }

    let mut control: Option<Box<dyn Control>> = None;
    let mut audio: Option<AudioThread> = None;
    let mut wait = Duration::from_millis(10);
    let mut idled = std::time::Instant::now();
    loop {
        // a steady stream of messages must not starve the UI loop
        let left = wait.saturating_sub(idled.elapsed());
        let msg = if left.is_zero() { Err(mpsc::RecvTimeoutError::Timeout) } else { rx.recv_timeout(left) };
        let msg = match msg {
            Ok(m) => m,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                wait = idle().min(Duration::from_millis(10));
                idled = std::time::Instant::now();
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return 0,
        };
        let (id, req) = match msg {
            Msg::Job(job) => {
                job();
                continue;
            }
            Msg::Request(id, req) => (id, req),
        };
        let result = match req {
            Request::Open { spec, block: block_name, bell_req, bell_done } => {
                if control.is_some() {
                    Err("this plugin process already hosts a plugin".to_owned())
                } else {
                    match open_plugin(open, &spec, &block_name, &bell_req, &bell_done) {
                        Ok((c, a, latency, sidechain)) => {
                            control = Some(c);
                            audio = Some(a);
                            serde_json::to_value(Opened { protocol: protocol::PROTOCOL, latency, sidechain }).map_err(|e| e.to_string())
                        }
                        Err(e) => Err(e),
                    }
                }
            }
            Request::Shutdown => {
                if let Some(a) = audio.take() {
                    stop_audio(a);
                }
                drop(control.take());
                reply(id, Ok(serde_json::Value::Null));
                return 0;
            }
            other => match control.as_deref() {
                None => Err("no plugin is loaded".to_owned()),
                Some(c) => handle(c, other),
            },
        };
        reply(id, result);
        // a window opened by the request wants its loop turned at once, not after a wait
        wait = idle().min(Duration::from_millis(10));
        idled = std::time::Instant::now();
    }
}

fn handle(c: &dyn Control, req: Request) -> Result<serde_json::Value, String> {
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match req {
        Request::State => c.state().map(|b| serde_json::Value::String(base64::engine::general_purpose::STANDARD.encode(b))),
        Request::Params => c.params(),
        Request::SetParam { param, value } => c.set_param(param, value).map(|_| serde_json::Value::Null),
        Request::Latency => Ok(serde_json::Value::from(c.latency())),
        Request::StateChanged => Ok(serde_json::Value::Bool(c.take_state_changed())),
        Request::Ui { call } => c.ui(call),
        Request::Open { .. } | Request::Shutdown => Err("unexpected request".to_owned()),
    }));
    r.unwrap_or_else(|_| Err("the plugin panicked".to_owned()))
}

fn open_plugin(
    open: OpenFn,
    spec: &OpenSpec,
    block_name: &str,
    bell_req: &str,
    bell_done: &str,
) -> Result<(Box<dyn Control>, AudioThread, usize, bool), String> {
    let capacity = spec.max_block.max(1) as usize;
    let region = Arc::new(Region::open(block_name, block::size(capacity)).map_err(|e| format!("shared memory: {e}"))?);
    // SAFETY: mapped with block::size(capacity) bytes, page-aligned
    let check = unsafe { Block::new(region.as_ptr(), capacity) };
    check.check()?;
    let bell_req = Arc::new(Doorbell::open(bell_req).map_err(|e| e.to_string())?);
    let bell_done = Arc::new(Doorbell::open(bell_done).map_err(|e| e.to_string())?);
    let state = match &spec.state {
        Some(s) => Some(base64::engine::general_purpose::STANDARD.decode(s).map_err(|e| format!("bad saved state: {e}"))?),
        None => None,
    };
    let loaded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| open(spec, state.as_deref())))
        .unwrap_or_else(|_| Err("the plugin panicked while loading".to_owned()))?;
    let latency = loaded.control.latency();
    let sidechain = matches!(&loaded.audio, Audio::Effect(p) if p.has_sidechain_input());
    let (r, req, done) = (region.clone(), bell_req.clone(), bell_done.clone());
    let mut plugin = loaded.audio;
    // the mono sum of a sidechain, for `process_sidechain` (allocated here, not on the audio thread)
    let mut mono = vec![0.0f32; capacity];
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let offline = spec.offline;
    let rate = spec.sample_rate as u32;
    let period = spec.max_block;
    let handle = std::thread::Builder::new()
        .name("wave-host-audio".into())
        .spawn(move || {
            // may take a while (rtkit over D-Bus on Linux): done before the first block is due
            // Offline plugin hosts (bounces and Find Clashes) must not compete
            // at realtime priority with the device callback.
            if !offline {
                wave_engine::pool::boost_priority_for(period, rate);
            }
            let _ = ready_tx.send(());
            // SAFETY: as above; the region outlives this thread (joined before it is dropped)
            let block = unsafe { Block::new(r.as_ptr(), capacity) };
            audio_loop(&block, &mut plugin, &mut mono, &req, &done);
            drop(plugin);
        })
        .map_err(|e| e.to_string())?;
    // the parent sends its first block as soon as `open` is answered
    let _ = ready_rx.recv_timeout(Duration::from_secs(5));
    Ok((loaded.control, AudioThread { handle, region, bell_req }, latency, sidechain))
}

fn stop_audio(a: AudioThread) {
    // SAFETY: the region is still mapped (held by `a`)
    let block = unsafe { Block::new(a.region.as_ptr(), 1) };
    block.quit().store(1, Ordering::Release);
    // the audio thread waits on `req`: move it so the wait ends at once
    block.req().fetch_add(0x8000_0000, Ordering::AcqRel);
    a.bell_req.ring(block.req());
    let _ = a.handle.join();
}

/// Serve blocks until told to quit. Real-time: no allocation, no lock, no I/O.
/// `mono`: room for a sidechain's mono sum, `capacity` frames.
fn audio_loop(block: &Block, plugin: &mut Audio, mono: &mut [f32], bell_req: &Doorbell, bell_done: &Doorbell) {
    let _no_denormals = wave_engine::processor::NoDenormals::new();
    let mut events = [InstEvent { offset: 0, msg: wave_engine::InstMsg::Bend(0.5) }; MAX_INST_EVENTS];
    // the last request answered (none yet: the counters start equal), not the request counter
    // now: the parent may already have rung for its first block before this thread got here
    let mut seen = block.done().load(Ordering::Acquire);
    loop {
        if !bell_req.wait_change(block.req(), seen, Duration::from_millis(250)) {
            if block.quit().load(Ordering::Acquire) != 0 {
                return;
            }
            continue;
        }
        if block.quit().load(Ordering::Acquire) != 0 {
            return;
        }
        seen = block.req().load(Ordering::Acquire);
        // SAFETY: the parent handed the block over (`req` moved) and does not touch it until
        // `done` catches up below; `h` is not used once the audio is borrowed
        let h = unsafe { block.call_mut() };
        let ctx = h.ctx();
        let n = (h.frames as usize).min(block.capacity());
        let np = (h.n_params as usize).min(block::MAX_BLOCK_PARAMS);
        let ne = (h.n_events as usize).min(MAX_INST_EVENTS);
        let mut k = 0;
        for w in &h.events[..ne] {
            if let Some(e) = w.to_event() {
                if (e.offset as usize) < n {
                    events[k] = e;
                    k += 1;
                }
            }
        }
        let params = h.params;
        let side = h.side != 0 && mono.len() >= n;
        // SAFETY: as above
        let (l, r) = unsafe { block.audio_mut() };
        let (l, r) = (&mut l[..n], &mut r[..n]);
        match plugin {
            Audio::Effect(p) => {
                for w in &params[..np] {
                    p.set_plugin_param(w.id, w.value);
                }
                if side {
                    // SAFETY: as above; disjoint from the audio buffers
                    let (kl, kr) = unsafe { block.key_mut() };
                    let (kl, kr) = (&kl[..n], &kr[..n]);
                    for ((m, a), b) in mono[..n].iter_mut().zip(kl).zip(kr) {
                        *m = 0.5 * (a + b);
                    }
                    p.process_sidechain(l, r, Sidechain { mono: &mono[..n], l: kl, r: kr }, &ctx);
                } else {
                    p.process(l, r, &ctx);
                }
            }
            Audio::Instrument(i) => {
                for w in &params[..np] {
                    i.set_plugin_param(w.id, w.value);
                }
                i.process(&events[..k], l, r, &ctx);
            }
        }
        block.done().store(seen, Ordering::Release);
        bell_done.ring(block.done());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Half;
    impl Processor for Half {
        fn prepare(&mut self, _: f32, _: usize) {}
        fn process(&mut self, l: &mut [f32], r: &mut [f32], _: &wave_engine::ProcessCtx) {
            l.iter_mut().chain(r.iter_mut()).for_each(|v| *v *= 0.5);
        }
    }

    #[test]
    fn a_block_rung_before_the_audio_thread_starts_is_still_answered() {
        let capacity = 64;
        let name = crate::shm::unique_name();
        let region = Arc::new(Region::create(&name, block::size(capacity)).unwrap());
        // SAFETY: just mapped with block::size(capacity) bytes
        let b = unsafe { Block::new(region.as_ptr(), capacity) };
        b.init();
        let (req, done) =
            (Arc::new(Doorbell::create(&format!("{name}-q")).unwrap()), Arc::new(Doorbell::create(&format!("{name}-d")).unwrap()));
        // the parent's first block, sent while the host's audio thread is not running yet
        // SAFETY: the host thread has not started: the block is ours
        unsafe {
            b.call_mut().frames = 8;
            b.audio_mut().0[..8].fill(1.0);
        }
        b.req().fetch_add(1, Ordering::AcqRel);
        req.ring(b.req());
        let (r, q, d) = (region.clone(), req.clone(), done.clone());
        let t = std::thread::spawn(move || {
            // SAFETY: the region outlives the thread (joined below)
            let b = unsafe { Block::new(r.as_ptr(), capacity) };
            audio_loop(&b, &mut Audio::Effect(Box::new(Half)), &mut [0.0; 64], &q, &d);
        });
        assert!(done.wait_change(b.done(), 0, Duration::from_secs(2)), "the first block was never answered");
        assert_eq!(b.done().load(Ordering::Acquire), 1);
        // SAFETY: answered (`done` caught up): the block is ours again
        assert_eq!(unsafe { b.audio_mut() }.0[..8], [0.5; 8]);
        b.quit().store(1, Ordering::Release);
        b.req().fetch_add(0x8000_0000, Ordering::AcqRel);
        req.ring(b.req());
        t.join().unwrap();
    }
}
