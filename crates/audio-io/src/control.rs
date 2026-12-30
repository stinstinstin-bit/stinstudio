//! The audio-io control thread: it owns the open device, serves the app's requests one at a
//! time and watches the streams.
//!
//! Opening a device is slow and can block for seconds (WASAPI while Windows is still tearing
//! down an unplugged interface, an ASIO driver starting, the engine rebuilding its graph for
//! the new stream). Nothing that only *reads* the audio state waits for that: the status is
//! published into a snapshot that [`AudioIo::status`] reads without going through the
//! thread's queue.
//!
//! A lost output is reopened by itself, but only after the device has had [`SETTLE`] to
//! settle (Windows reports an unplug or a default-device change as a burst of notifications,
//! and every reopen rebuilds the engine), with a growing delay while a reopened stream keeps
//! dying, and never more than [`MAX_REOPENS`] times in a row: then the status says so and the
//! user picks the device again. A lost recording input is closed and reported; the output
//! keeps playing.

use std::sync::atomic::{
    AtomicU64, AtomicU8,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use wave_engine::Engine;

use crate::probe::{self, LatencyReport, Probe};
use crate::{asio_compiled, focusrite_unavailable, is_focusrite_usb, AudioConfig, AudioStatus};

/// How often the control thread checks that the streams are still alive.
pub(crate) const WATCH: Duration = Duration::from_millis(500);

/// Wait after a stream dies before the first reopen: the burst of device notifications an
/// unplug or a default-device change causes is over by then, so it costs one reopen, not one
/// per notification.
pub(crate) const SETTLE: Duration = Duration::from_secs(1);

/// A reopened output that played this long counts as working again: its next failure starts
/// over at [`SETTLE`] instead of continuing the backoff.
pub(crate) const STABLE: Duration = Duration::from_secs(10);

/// Automatic reopens in a row (failed, or dying before [`STABLE`]) before giving up.
pub(crate) const MAX_REOPENS: u32 = 8;

/// After giving up, how often the thread looks whether the chosen output is listed again
/// (a cheap device-list check, no open): a replugged interface comes back by itself.
pub(crate) const REAPPEAR_POLL: Duration = Duration::from_secs(5);

/// Delay before the `n`-th consecutive attempt to reopen a lost output (1, 2, 4 … 30 s).
pub(crate) fn retry_delay(n: u32) -> Duration {
    Duration::from_secs(1u64 << n.min(5)).min(Duration::from_secs(30))
}

/// Delay before an automatic reopen after `streak` earlier attempts that did not last.
fn reopen_delay(streak: u32) -> Duration {
    if streak == 0 {
        SETTLE
    } else {
        retry_delay(streak)
    }
}

/// One open device: the real cpal streams, or a test double.
pub(crate) trait Device {
    /// Why the output is gone for good, if it is.
    fn failure(&self) -> Option<String>;
    /// Whether that is because the sound hangs in an instrument or effect.
    fn hung(&self) -> bool {
        false
    }
    /// Why the recording input stopped, if it did (the output keeps playing).
    fn input_failure(&self) -> Option<String>;
    fn asio(&self) -> bool;
    fn input_open(&self) -> bool;
    fn read_stats(&self, st: &mut AudioStatus);
    fn collect_garbage(&mut self);
    /// Opens or closes the input without touching the output.
    fn set_input(&mut self, on: bool, cfg: &AudioConfig, st: &mut AudioStatus);
    fn set_offset(&self, ms: f32);
    fn start_probe(&mut self, job: Box<Probe>) -> Result<(), String>;
    fn probe_result(&mut self, id: u64) -> Option<Box<Probe>>;
}

/// Opens devices for the control thread.
pub(crate) trait Backend: Send + 'static {
    type Dev: Device;
    fn open(&mut self, engine: &Arc<Engine>, cfg: &AudioConfig, want_input: bool, restarts: u32) -> (Option<Self::Dev>, AudioStatus);
    /// `Some(false)` when the Focusrite USB interface is known to be unplugged.
    fn focusrite_present(&self) -> Option<bool>;
    /// Whether the output `cfg` names is listed by the system right now (nothing is opened).
    fn output_listed(&self, cfg: &AudioConfig) -> bool;
}

enum Req {
    Start(AudioConfig, mpsc::Sender<AudioStatus>),
    Input(bool, mpsc::Sender<AudioStatus>),
    Stop(mpsc::Sender<()>),
    Probe(Box<Probe>, mpsc::Sender<Result<(), String>>),
    ProbeResult(u64, mpsc::Sender<Option<Box<Probe>>>),
}

/// Handle to the audio thread. Cheap to clone.
#[derive(Clone)]
pub struct AudioIo {
    tx: mpsc::Sender<Req>,
    snapshot: Arc<Mutex<AudioStatus>>,
}

/// The same devices and stream settings (everything but the calibration offset).
pub(crate) fn same_streams(a: &AudioConfig, b: &AudioConfig) -> bool {
    AudioConfig { rec_offset_ms: None, ..a.clone() } == AudioConfig { rec_offset_ms: None, ..b.clone() }
}

/// The same output stream: only the input side (device, channel) or the offset differ.
pub(crate) fn same_output(a: &AudioConfig, b: &AudioConfig) -> bool {
    a.host == b.host && a.output == b.output && a.sample_rate == b.sample_rate && a.buffer_size == b.buffer_size
}

fn finish_interrupted_audio(engine: &Engine) {
    // Save the part of the take already captured and prevent a subsequent
    // switch from silently routing recording or monitoring to another mic.
    let _ = engine.stop();
    engine.set_transport(None, None, Some(false), Some(false));
}

/// A lost output waiting to be reopened.
struct Lost {
    at: Instant,
    why: String,
}

/// Everything the control thread keeps between requests.
struct Control<B: Backend, F: Fn(&AudioStatus)> {
    engine: Arc<Engine>,
    backend: B,
    changed: F,
    snapshot: Arc<Mutex<AudioStatus>>,
    cur: Option<B::Dev>,
    status: AudioStatus,
    cfg_now: AudioConfig,
    /// The microphone is opened only when it is needed (recording / monitoring): on
    /// Bluetooth headphones an open mic forces the low-quality "headset" profile. It opens
    /// and closes on its own, without restarting the output.
    want_input: bool,
    lost: Option<Lost>,
    /// Automatic reopens since the output last played for [`STABLE`].
    streak: u32,
    /// When the current output was opened.
    opened_at: Instant,
    restarts: u32,
    next_presence_check: Instant,
    /// Automatic reopening gave up: the next look at the device list, if any.
    gave_up: Option<Instant>,
}

impl<B: Backend, F: Fn(&AudioStatus)> Control<B, F> {
    fn new(engine: Arc<Engine>, backend: B, changed: F, snapshot: Arc<Mutex<AudioStatus>>) -> Self {
        let status = snapshot.lock().unwrap_or_else(|e| e.into_inner()).clone();
        Self {
            engine,
            backend,
            changed,
            snapshot,
            cur: None,
            status,
            cfg_now: AudioConfig::default(),
            want_input: false,
            lost: None,
            streak: 0,
            opened_at: Instant::now(),
            restarts: 0,
            next_presence_check: Instant::now(),
            gave_up: None,
        }
    }

    fn publish(&mut self) {
        if let Some(r) = self.cur.as_ref() {
            r.read_stats(&mut self.status);
        }
        *self.snapshot.lock().unwrap_or_else(|e| e.into_inner()) = self.status.clone();
    }

    /// Publishes the status and tells the app it changed.
    fn announce(&mut self) {
        self.publish();
        (self.changed)(&self.status);
    }

    /// The device was lost (or reopening failed): the next attempt, or giving up.
    fn schedule_reopen(&mut self, why: String) {
        if self.streak >= MAX_REOPENS {
            // nothing plays any more: keep the part of a take already captured, and do not
            // let a later device choice carry on recording or monitoring a different mic
            finish_interrupted_audio(&self.engine);
            self.want_input = false;
            drop(self.cur.take());
            self.lost = None;
            self.gave_up = Some(Instant::now() + REAPPEAR_POLL);
            self.status = AudioStatus {
                config: self.cfg_now.clone(),
                asio_compiled: asio_compiled(),
                restarts: self.restarts,
                unavailable_output: self.status.unavailable_output.take(),
                error: Some(format!(
                    "Audio stopped ({why}). Reopening the device failed {} times in a row; it reopens when it is connected again, or choose a device in Settings → Audio.",
                    self.streak
                )),
                ..Default::default()
            };
            return;
        }
        self.lost = Some(Lost { at: Instant::now() + reopen_delay(self.streak), why });
    }

    /// The periodic check (and the one before every request): a lost output, a lost input,
    /// an unplugged Focusrite.
    fn watch(&mut self, changing: bool) {
        let now = Instant::now();
        let why = self.cur.as_ref().and_then(Device::failure);
        let check_presence = now >= self.next_presence_check || changing || why.is_some();
        if check_presence {
            self.next_presence_check = now + WATCH;
        }
        let focusrite = self.cur.as_ref().is_some_and(|r| r.asio()) && is_focusrite_usb(&self.status.actual_output);
        if focusrite && check_presence && self.backend.focusrite_present() == Some(false) {
            finish_interrupted_audio(&self.engine);
            self.want_input = false;
            drop(self.cur.take());
            self.lost = None;
            self.status = AudioStatus { restarts: self.restarts, ..focusrite_unavailable(&self.cfg_now) };
            self.announce();
            return;
        }
        if changing {
            return;
        }
        if self.gave_up.is_some_and(|at| now >= at) {
            // given up: only a cheap look at the device list, and one reopen when it is back
            if self.backend.output_listed(&self.cfg_now) {
                self.gave_up = None;
                self.streak = 0;
                self.reopen("the device is connected again".into());
                self.announce();
            } else {
                self.gave_up = Some(now + REAPPEAR_POLL);
            }
            return;
        }
        if let (Some(why), None) = (why.as_ref(), self.lost.as_ref()) {
            // the first sign of a lost output: let the device settle before reopening (the
            // stream may still be playing, e.g. after a default-device change)
            if self.opened_at.elapsed() >= STABLE {
                self.streak = 0;
            }
            self.status.stopped = vec![];
            let hung = self.cur.as_ref().is_some_and(Device::hung);
            self.status.hung = hung;
            if hung {
                // what hangs is switched off before a new stream is made, or it would hang too
                self.status.stopped = self.engine.rescue();
            }
            self.schedule_reopen(why.clone());
            if let (true, Some(l)) = (hung, self.lost.as_mut()) {
                l.at = now; // the device is fine: nothing to wait for
            }
            if self.lost.is_some() {
                self.status.running = false;
                self.status.error = Some(format!("the device was lost ({why}); reopening…"));
            }
            self.announce();
            return;
        }
        if self.lost.as_ref().is_some_and(|l| now >= l.at) {
            let Lost { why, .. } = self.lost.take().expect("checked above");
            self.reopen(why);
            self.announce();
            return;
        }
        // a lost microphone: close it (the output keeps playing) and say so once
        if let Some(e) = self.cur.as_ref().and_then(Device::input_failure) {
            let name = self.status.actual_input.clone().unwrap_or_else(|| "the recording input".into());
            let cfg = self.cfg_now.clone();
            // a take would go on recording silence, and re-arming later must not resume it on
            // another microphone: punch out and stop monitoring (the song keeps playing)
            let t = self.engine.state().transport;
            if t.rec || t.monitor {
                self.engine.set_transport(None, None, Some(false), Some(false));
            }
            self.want_input = false;
            if let Some(r) = self.cur.as_mut() {
                r.set_input(false, &cfg, &mut self.status);
            }
            self.status.input_error = Some(format!("{name} stopped ({e})."));
            self.announce();
        }
    }

    fn reopen(&mut self, why: String) {
        drop(self.cur.take());
        self.streak += 1;
        let (hung, stopped) = (self.status.hung, std::mem::take(&mut self.status.stopped));
        let (run, st) = self.backend.open(&self.engine, &self.cfg_now, self.want_input, self.restarts);
        if let Some(run) = run {
            self.cur = Some(run);
            self.opened_at = Instant::now();
            self.restarts += 1;
            self.status =
                AudioStatus { note: Some(format!("Audio restarted by itself: {why}.")), restarts: self.restarts, hung, stopped, ..st };
        } else if st.unavailable_output.is_some() && self.cfg_now.host == "asio" {
            // an ASIO driver whose device is gone is not probed again: the user switches to
            // WASAPI or retries
            finish_interrupted_audio(&self.engine);
            self.want_input = false;
            self.status = st;
        } else {
            let failed = st.error.clone().unwrap_or_else(|| "unknown error".into());
            self.status = st;
            self.schedule_reopen(why.clone());
            if self.lost.is_some() {
                self.status.error = Some(format!("Audio stopped ({why}; reopening failed: {failed}). Retrying…"));
            }
        }
    }

    fn start(&mut self, cfg: AudioConfig) -> AudioStatus {
        let alive = self.lost.is_none() && self.status.running && self.status.unavailable_output.is_none();
        let reuse = alive && self.cur.as_ref().is_some_and(|r| r.failure().is_none() && same_output(&cfg, &self.cfg_now));
        // only the offset or the input changed: the output keeps playing and the engine is not
        // rebuilt (ASIO inputs live on the output's driver, so they need a full reopen)
        if reuse && (same_streams(&cfg, &self.cfg_now) || !self.cur.as_ref().is_some_and(|r| r.asio())) {
            let old = std::mem::replace(&mut self.cfg_now, cfg.clone());
            let r = self.cur.as_mut().expect("checked above");
            r.set_offset(cfg.rec_offset_ms.unwrap_or(0.0));
            // a lost input is opened again by choosing the devices again
            if !same_streams(&cfg, &old) || self.status.input_error.is_some() {
                r.set_input(false, &old, &mut self.status);
                self.status.input_error = None;
                if self.want_input {
                    r.set_input(true, &cfg, &mut self.status);
                }
            }
            self.status.config = cfg;
            self.announce();
            return self.status.clone();
        }
        self.cfg_now = cfg.clone();
        self.gave_up = None;
        self.lost = None; // the user chose (or re-chose) the devices: no automatic retries pending
        self.streak = 0;
        drop(self.cur.take()); // stop the old streams before opening new ones (ASIO is exclusive)
        let (cur, status) = self.backend.open(&self.engine, &cfg, self.want_input, self.restarts);
        self.cur = cur;
        self.status = status;
        self.opened_at = Instant::now();
        self.announce();
        self.status.clone()
    }

    fn input(&mut self, on: bool) -> AudioStatus {
        if self.cur.is_none() && self.cfg_now.host == "asio" && self.status.unavailable_output.is_some() {
            return self.status.clone();
        }
        self.want_input = on;
        let cfg = self.cfg_now.clone();
        if let Some(r) = self.cur.as_mut() {
            r.set_input(on, &cfg, &mut self.status);
            if on && r.input_open() && self.status.input_error.take().is_some() {
                // the input is back: the warning goes away wherever it is shown
                self.announce();
            } else {
                self.publish();
            }
            return self.status.clone();
        }
        // no device open (failed, given up, or a reopen pending): the wish is kept for the
        // next open; never an implicit device open here (Stop and the monitor button wait on
        // this answer, and a give-up must stay given up until the user chooses a device)
        self.status.clone()
    }

    fn handle(&mut self, req: Req) {
        if let Some(r) = self.cur.as_mut() {
            r.collect_garbage();
        }
        match req {
            Req::Start(cfg, reply) => {
                let st = self.start(cfg);
                let _ = reply.send(st);
            }
            Req::Input(on, reply) => {
                let st = self.input(on);
                let _ = reply.send(st);
            }
            Req::Stop(reply) => {
                drop(self.cur.take());
                self.lost = None;
                // stopped on purpose: a device plugged back in later does not restart audio
                self.gave_up = None;
                self.status.running = false;
                self.publish();
                let _ = reply.send(());
            }
            Req::Probe(job, reply) => {
                let res = match self.cur.as_mut() {
                    None => Err("Audio is not running.".to_string()),
                    Some(r) if !r.input_open() => Err("No recording input is open: choose an input in Settings.".to_string()),
                    Some(r) => r.start_probe(job),
                };
                let _ = reply.send(res);
            }
            Req::ProbeResult(id, reply) => {
                let got = self.cur.as_mut().and_then(|r| r.probe_result(id));
                let _ = reply.send(got);
            }
        }
    }
}

impl AudioIo {
    pub fn spawn(engine: Arc<Engine>) -> Self {
        Self::spawn_watched(engine, |_| {})
    }

    /// [`AudioIo::spawn`], calling `changed` (on the audio-io thread) whenever the status
    /// changes after a device request or by itself, for example after a disconnect.
    ///
    /// A device that disappears or a driver error (PipeWire/ALSA restarts, a USB interface
    /// unplugged) ends a cpal stream for good, and so does a panic in the output callback;
    /// without this the transport would freeze until the user changed the audio settings.
    pub fn spawn_watched(engine: Arc<Engine>, changed: impl Fn(&AudioStatus) + Send + 'static) -> Self {
        Self::spawn_with(engine, crate::Cpal, changed)
    }

    pub(crate) fn spawn_with<B: Backend>(engine: Arc<Engine>, backend: B, changed: impl Fn(&AudioStatus) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel::<Req>();
        let snapshot = Arc::new(Mutex::new(AudioStatus { asio_compiled: asio_compiled(), ..Default::default() }));
        let snap = snapshot.clone();
        thread::Builder::new()
            .name("wave-audio-io".into())
            .spawn(move || {
                let mut c = Control::new(engine, backend, changed, snap);
                loop {
                    // wake up for the next reopen on time, and at least every WATCH
                    let wait = c.lost.as_ref().map_or(WATCH, |l| l.at.saturating_duration_since(Instant::now()).min(WATCH));
                    let req = match rx.recv_timeout(wait) {
                        Ok(r) => Some(r),
                        Err(mpsc::RecvTimeoutError::Timeout) => None,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    c.watch(matches!(req, Some(Req::Start(..) | Req::Stop(..))));
                    match req {
                        Some(req) => c.handle(req),
                        // fresh dropout counters for the next status read
                        None => c.publish(),
                    }
                }
            })
            .expect("spawn audio thread");
        Self { tx, snapshot }
    }

    pub fn start(&self, cfg: AudioConfig) -> AudioStatus {
        let (tx, rx) = mpsc::channel();
        let _ = self.tx.send(Req::Start(cfg, tx));
        rx.recv().unwrap_or_default()
    }

    /// Opens or closes the input (microphone) without changing the device choice. The
    /// output keeps running: a punch-in while playing does not interrupt the song.
    pub fn set_input(&self, on: bool) -> AudioStatus {
        let (tx, rx) = mpsc::channel();
        let _ = self.tx.send(Req::Input(on, tx));
        rx.recv().unwrap_or_default()
    }

    pub fn stop(&self) {
        let (tx, rx) = mpsc::channel();
        let _ = self.tx.send(Req::Stop(tx));
        let _ = rx.recv();
    }

    /// The latest status, at once: it never waits for a device being opened or reopened
    /// (the dropout counters are at most [`WATCH`] old).
    pub fn status(&self) -> AudioStatus {
        self.snapshot.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Listens to the chosen input channel for `secs` while the output is silent; nothing is
    /// recorded into the song. The input must be open and the transport stopped. Blocks that long.
    pub fn listen(&self, secs: f64) -> Result<(Vec<f32>, u32), String> {
        let st = self.status();
        if !st.running {
            return Err(st.error.unwrap_or_else(|| "Audio is not running.".into()));
        }
        let rate = st.actual_rate.max(1);
        let p = self.run_probe(vec![0.0; (secs.clamp(1.0, 60.0) * f64::from(rate)) as usize], rate)?;
        Ok((p.cap, rate))
    }

    /// Intentionally capture the selected device/channel into memory for a short speech command.
    /// No audio is written to the project or substituted for the output. Stop at the next block.
    pub fn listen_command(&self, stop: Arc<AtomicU8>, still_valid: impl Fn() -> bool) -> Result<(Vec<f32>, u32), String> {
        self.listen_guarded(10.0, stop, still_valid)
    }

    /// Explicit voice fitting uses the same cancellable, non-playing capture as speech.
    /// Caller owns the exclusive microphone reservation and can cancel on transport or device change.
    pub fn listen_guarded(&self, secs: f64, stop: Arc<AtomicU8>, still_valid: impl Fn() -> bool) -> Result<(Vec<f32>, u32), String> {
        let st = self.status();
        if !st.running || st.actual_input.is_none() || !still_valid() {
            return Err("Stop playback and select a working microphone first.".into());
        }
        let rate = st.actual_rate.max(1);
        static NEXT_COMMAND: AtomicU64 = AtomicU64::new(1 << 63);
        let id = NEXT_COMMAND.fetch_add(1, Relaxed);
        let secs = if secs.is_finite() { secs.clamp(1.0, 60.0) } else { 20.0 };
        let mut p = Probe::new(id, vec![0.0; (f64::from(rate) * secs) as usize]);
        p.command = Some(stop.clone());
        let (tx, rx) = mpsc::channel();
        self.tx.send(Req::Probe(Box::new(p), tx)).map_err(|_| "Audio thread stopped.")?;
        rx.recv().map_err(|_| "Audio thread stopped.")??;
        let deadline = Instant::now() + Duration::from_secs_f64(secs + 3.0);
        loop {
            if !still_valid() {
                stop.store(2, Release);
            }
            let now = self.status();
            if now.actual_input != st.actual_input
                || now.actual_input_rate != st.actual_input_rate
                || now.actual_rate != st.actual_rate
                || now.actual_host != st.actual_host
                || now.config.input != st.config.input
                || now.config.input_channel != st.config.input_channel
                || now.input_error.is_some()
                || now.restarts != st.restarts
                || !now.running
            {
                stop.store(2, Release);
            }
            let (tx, rx) = mpsc::channel();
            self.tx.send(Req::ProbeResult(id, tx)).map_err(|_| "Audio thread stopped.")?;
            if let Ok(Some(mut p)) = rx.recv_timeout(Duration::from_millis(250)) {
                if stop.load(Acquire) == 2 || !still_valid() {
                    return Err("Speech capture cancelled.".into());
                }
                p.cap.truncate(p.pos.min(p.cap.len()));
                if p.cap.len() < rate as usize / 4 {
                    return Err("Speak a little longer.".into());
                }
                return Ok((p.cap, rate));
            }
            if Instant::now() >= deadline {
                stop.store(2, Release);
                return Err("Speech capture timed out.".into());
            }
            thread::sleep(Duration::from_millis(25));
        }
    }

    /// Measures the real round trip: plays a few clicks on the output (instead of the mix)
    /// while recording the input, then finds them by cross-correlation. The input must be
    /// open ([`AudioIo::set_input`]) and the transport stopped. Blocks for about 6 s; the
    /// analysis runs on the calling thread, never on the audio thread.
    pub fn measure_latency(&self) -> Result<LatencyReport, String> {
        let st = self.status();
        if !st.running {
            return Err(st.error.unwrap_or_else(|| "Audio is not running.".into()));
        }
        let rate = st.actual_rate.max(1);
        let plan = probe::click_plan(rate);
        probe::report(&plan, &self.run_probe(plan.signal.clone(), rate)?, rate)
    }

    /// Plays `signal` instead of the mix and returns what the input heard meanwhile.
    fn run_probe(&self, signal: Vec<f32>, rate: u32) -> Result<Probe, String> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Relaxed);
        let deadline = Instant::now() + Duration::from_secs_f64(signal.len() as f64 / f64::from(rate) + 3.0);
        let (tx, rx) = mpsc::channel();
        let _ = self.tx.send(Req::Probe(Box::new(Probe::new(id, signal)), tx));
        rx.recv().map_err(|_| "The audio thread is gone.".to_string())??;
        loop {
            thread::sleep(Duration::from_millis(50));
            let (tx, rx) = mpsc::channel();
            let _ = self.tx.send(Req::ProbeResult(id, tx));
            if let Ok(Some(p)) = rx.recv() {
                return Ok(*p);
            }
            if Instant::now() > deadline {
                return Err("The measurement did not finish (the audio device stopped or restarted).".into());
            }
        }
    }
}

#[cfg(test)]
#[path = "control_tests.rs"]
mod tests;
