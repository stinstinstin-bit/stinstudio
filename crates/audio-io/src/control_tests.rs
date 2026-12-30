//! The control thread against a fake device whose opening is slow and whose streams die on
//! demand: reading the status never waits for an open, a lost device is reopened once per
//! burst and a bounded number of times, a lost microphone leaves the output alone.

use super::*;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use wave_engine::{NoPlugins, Project};

/// What the test controls and observes, shared with every fake device.
#[derive(Default)]
struct Rig {
    opens: AtomicU32,
    /// Opening takes this long (ms), like WASAPI while an interface is being unplugged.
    open_ms: AtomicU32,
    /// Every device opened from now on reports its output lost.
    dying: AtomicBool,
    /// The open input reports an error.
    input_dies: AtomicBool,
    input_opens: AtomicU32,
    /// Looks at the device list.
    listed: AtomicU32,
    /// The output is unplugged: it is not listed and cannot be opened.
    absent: AtomicBool,
    /// Opens fall back to the default output (the named one is missing).
    fallback: AtomicBool,
    /// The input device each input open used.
    last_input: Mutex<Option<String>>,
}

struct FakeDev {
    rig: Arc<Rig>,
    input: bool,
}

impl Device for FakeDev {
    fn failure(&self) -> Option<String> {
        self.rig.dying.load(SeqCst).then(|| "The requested device is no longer available".into())
    }
    fn input_failure(&self) -> Option<String> {
        (self.input && self.rig.input_dies.load(SeqCst)).then(|| "device unplugged".into())
    }
    fn asio(&self) -> bool {
        false
    }
    fn input_open(&self) -> bool {
        self.input
    }
    fn read_stats(&self, _: &mut AudioStatus) {}
    fn collect_garbage(&mut self) {}
    fn set_input(&mut self, on: bool, cfg: &AudioConfig, st: &mut AudioStatus) {
        if on == self.input {
            return;
        }
        self.input = on;
        if on {
            self.rig.input_opens.fetch_add(1, SeqCst);
            *self.rig.last_input.lock().unwrap() = cfg.input.clone();
            st.actual_input = Some(cfg.input.clone().unwrap_or_else(|| "Mic".into()));
        } else {
            self.rig.input_dies.store(false, SeqCst);
            st.actual_input = None;
        }
    }
    fn set_offset(&self, _: f32) {}
    fn start_probe(&mut self, _: Box<Probe>) -> Result<(), String> {
        Ok(())
    }
    fn probe_result(&mut self, _: u64) -> Option<Box<Probe>> {
        None
    }
}

struct Fake(Arc<Rig>);

impl Backend for Fake {
    type Dev = FakeDev;
    fn open(&mut self, _: &Arc<Engine>, cfg: &AudioConfig, want_input: bool, restarts: u32) -> (Option<FakeDev>, AudioStatus) {
        self.0.opens.fetch_add(1, SeqCst);
        thread::sleep(Duration::from_millis(self.0.open_ms.load(SeqCst).into()));
        if self.0.absent.load(SeqCst) {
            let error = Some("no output device".into());
            return (None, AudioStatus { config: cfg.clone(), error, restarts, ..Default::default() });
        }
        let mut st = AudioStatus { config: cfg.clone(), running: true, actual_output: "Speakers".into(), restarts, ..Default::default() };
        if self.0.fallback.load(SeqCst) {
            st.unavailable_output = cfg.output.clone();
        }
        let mut dev = FakeDev { rig: self.0.clone(), input: false };
        if want_input {
            dev.set_input(true, cfg, &mut st);
        }
        (Some(dev), st)
    }
    fn focusrite_present(&self) -> Option<bool> {
        None
    }
    fn output_listed(&self, _: &AudioConfig) -> bool {
        self.0.listed.fetch_add(1, SeqCst);
        !self.0.absent.load(SeqCst)
    }
}

fn rig() -> (Arc<Rig>, AudioIo, mpsc::Receiver<AudioStatus>) {
    let (rig, io, rx, _) = rig_with_engine();
    (rig, io, rx)
}

fn rig_with_engine() -> (Arc<Rig>, AudioIo, mpsc::Receiver<AudioStatus>, Arc<Engine>) {
    let rig = Arc::new(Rig::default());
    let engine = Engine::new(Project::empty(), Arc::new(NoPlugins));
    let (tx, rx) = mpsc::channel();
    let io = AudioIo::spawn_with(engine.clone(), Fake(rig.clone()), move |s| {
        let _ = tx.send(s.clone());
    });
    (rig, io, rx, engine)
}

fn wasapi() -> AudioConfig {
    AudioConfig { host: "wasapi".into(), output: Some("Speakers".into()), ..Default::default() }
}

#[test]
fn reading_the_status_never_waits_for_a_device_being_opened() {
    let (rig, io, _rx) = rig();
    assert!(io.start(wasapi()).running);
    rig.open_ms.store(1500, SeqCst);
    let switching = io.clone();
    let switch = thread::spawn(move || switching.start(AudioConfig { buffer_size: Some(256), ..wasapi() }));
    thread::sleep(Duration::from_millis(100)); // the switch is inside the slow open now
    let t = Instant::now();
    let st = io.status();
    let took = t.elapsed();
    assert!(took < Duration::from_millis(50), "status() waited {took:?} for the open");
    assert!(st.running, "the last published status: {st:?}");
    assert_eq!(switch.join().unwrap().config.buffer_size, Some(256));
    assert_eq!(io.status().config.buffer_size, Some(256), "the finished switch is published");
}

#[test]
fn a_burst_of_failures_reopens_the_device_once_after_it_settles() {
    let (rig, io, rx) = rig();
    io.start(wasapi());
    rig.dying.store(true, SeqCst);
    // the device stays "lost" for a while (Windows tearing an interface down); the next check
    // (within WATCH) sees it, the reopen waits SETTLE after that
    thread::sleep(WATCH + Duration::from_millis(200));
    assert_eq!(rig.opens.load(SeqCst), 1, "no reopen before the device settled");
    let lost = io.status();
    assert!(!lost.running);
    assert!(lost.error.as_deref().is_some_and(|e| e.contains("reopening")), "{lost:?}");
    rig.dying.store(false, SeqCst); // the replacement device works
    thread::sleep(SETTLE + WATCH * 2);
    assert_eq!(rig.opens.load(SeqCst), 2, "exactly one reopen");
    let st = io.status();
    assert!(st.running && st.error.is_none(), "{st:?}");
    assert_eq!(st.restarts, 1);
    assert!(st.note.as_deref().is_some_and(|n| n.contains("restarted by itself")));
    let seen: Vec<_> = rx.try_iter().collect();
    assert_eq!(seen.iter().filter(|s| s.restarts == 1).count(), 1, "one restart announced: {seen:?}");
}

#[test]
fn a_device_that_keeps_dying_is_reopened_with_backoff_not_every_check() {
    let (rig, io, _rx) = rig();
    io.start(wasapi());
    rig.dying.store(true, SeqCst);
    // every reopened stream dies at once; checking every WATCH used to reopen ~7 times here
    thread::sleep(Duration::from_millis(3500));
    let reopens = rig.opens.load(SeqCst) - 1;
    assert!((1..=2).contains(&reopens), "{reopens} reopens in 3.5 s");
}

/// A control loop driven by hand (no thread), for schedules too long to wait for.
fn control(rig: &Arc<Rig>, engine: Arc<Engine>) -> Control<Fake, impl Fn(&AudioStatus)> {
    let mut c = Control::new(engine, Fake(rig.clone()), |_: &AudioStatus| {}, Arc::new(Mutex::new(AudioStatus::default())));
    c.cfg_now = wasapi();
    c
}

/// Runs the automatic reopens of a lost device until the loop gives up; returns the waits.
fn give_up(c: &mut Control<Fake, impl Fn(&AudioStatus)>) -> Duration {
    let mut waited = Duration::ZERO;
    c.schedule_reopen("unplugged".into());
    while let Some(l) = c.lost.take() {
        waited += l.at.saturating_duration_since(Instant::now());
        c.reopen(l.why);
        // a reopened stream dies before it is STABLE
        if c.lost.is_none() && c.cur.is_some() {
            c.schedule_reopen("unplugged".into());
        }
    }
    waited
}

#[test]
fn reopening_gives_up_after_a_bounded_number_of_attempts() {
    // the delays add up to a couple of minutes, so the schedule is checked directly
    let engine = Engine::new(Project::empty(), Arc::new(NoPlugins));
    let rig = Arc::new(Rig::default());
    engine.set_transport(None, None, None, Some(true)); // monitoring the mic
    let mut c = control(&rig, engine.clone());
    c.want_input = true;
    rig.dying.store(true, SeqCst);
    let waited = give_up(&mut c);
    assert_eq!(rig.opens.load(SeqCst), MAX_REOPENS);
    assert!(c.cur.is_none() && !c.status.running);
    let e = c.status.error.clone().unwrap();
    assert!(e.contains("Settings → Audio") && e.contains(&MAX_REOPENS.to_string()), "{e}");
    assert!(waited > Duration::from_secs(60) && waited < Duration::from_secs(200), "{waited:?}");
    // with no device left, monitoring stops and a later device choice does not reopen the mic
    assert!(!engine.state().transport.monitor);
    assert!(!c.want_input);
}

#[test]
fn after_giving_up_the_input_requests_never_open_the_device() {
    let rig = Arc::new(Rig::default());
    let mut c = control(&rig, Engine::new(Project::empty(), Arc::new(NoPlugins)));
    rig.absent.store(true, SeqCst);
    give_up(&mut c);
    let opens = rig.opens.load(SeqCst);
    let error = c.status.error.clone();
    assert!(error.is_some());
    // transport Stop closes the input, arming / monitoring opens it, the latency dialog too:
    // none may block on a device open or undo the give-up
    for on in [false, true, false] {
        let st = c.input(on);
        assert_eq!(st.error, error);
    }
    assert_eq!(rig.opens.load(SeqCst), opens, "no implicit open");
    assert!(c.gave_up.is_some(), "still given up");
}

#[test]
fn a_device_connected_again_after_giving_up_is_reopened_once() {
    let rig = Arc::new(Rig::default());
    let mut c = control(&rig, Engine::new(Project::empty(), Arc::new(NoPlugins)));
    rig.absent.store(true, SeqCst);
    give_up(&mut c);
    let opens = rig.opens.load(SeqCst);
    // not listed yet: only the device list is looked at, once per REAPPEAR_POLL
    c.watch(false);
    assert_eq!(rig.listed.load(SeqCst), 0, "not before REAPPEAR_POLL");
    c.gave_up = Some(Instant::now());
    c.watch(false);
    c.watch(false);
    assert_eq!(rig.listed.load(SeqCst), 1);
    assert_eq!(rig.opens.load(SeqCst), opens, "no open while it is absent");
    // plugged in again
    rig.absent.store(false, SeqCst);
    c.gave_up = Some(Instant::now());
    c.watch(false);
    assert_eq!(rig.opens.load(SeqCst), opens + 1, "exactly one reopen");
    assert!(c.status.running && c.status.error.is_none(), "{:?}", c.status);
    assert!(c.status.note.as_deref().is_some_and(|n| n.contains("connected again")));
    assert!(c.gave_up.is_none());
    for _ in 0..3 {
        c.watch(false);
    }
    assert_eq!(rig.opens.load(SeqCst), opens + 1);
}

#[test]
fn a_lost_microphone_is_closed_and_reported_while_the_output_plays_on() {
    let (rig, io, rx) = rig();
    io.start(wasapi());
    assert_eq!(io.set_input(true).actual_input.as_deref(), Some("Mic"));
    rx.try_iter().count();
    rig.input_dies.store(true, SeqCst);
    thread::sleep(WATCH * 2 + WATCH / 2);
    let st = io.status();
    assert!(st.running && st.error.is_none(), "the output plays on: {st:?}");
    assert_eq!(st.actual_input, None, "the dead input is closed");
    assert!(st.input_error.as_deref().is_some_and(|e| e.contains("Mic") && e.contains("unplugged")), "{st:?}");
    assert_eq!(rig.opens.load(SeqCst), 1, "the output was not reopened");
    assert_eq!(rx.try_iter().filter(|s| s.input_error.is_some()).count(), 1, "reported once");
    // recording again opens it again and clears the report, also in the UI (announced)
    let st = io.set_input(true);
    assert_eq!(st.actual_input.as_deref(), Some("Mic"));
    assert_eq!(st.input_error, None);
    assert!(rx.try_iter().any(|s| s.input_error.is_none() && s.actual_input.is_some()), "the recovery is announced");
}

#[test]
fn losing_the_microphone_while_monitoring_punches_out() {
    let (rig, io, _rx, engine) = rig_with_engine();
    io.start(wasapi());
    engine.set_transport(None, None, None, Some(true));
    io.set_input(true);
    rig.input_dies.store(true, SeqCst);
    thread::sleep(WATCH * 2 + WATCH / 2);
    assert!(io.status().input_error.is_some());
    assert!(!engine.state().transport.monitor, "monitoring stops with its input");
}

#[test]
fn choosing_the_same_devices_again_clears_a_lost_input() {
    let (rig, io, _rx) = rig();
    io.start(wasapi());
    io.set_input(true);
    rig.input_dies.store(true, SeqCst);
    thread::sleep(WATCH * 2 + WATCH / 2);
    assert!(io.status().input_error.is_some());
    let st = io.start(wasapi());
    assert_eq!(st.input_error, None);
    assert_eq!(rig.opens.load(SeqCst), 1, "the output keeps playing");
}

#[test]
fn choosing_another_input_does_not_reopen_the_output() {
    let (rig, io, _rx) = rig();
    io.start(wasapi());
    io.set_input(true);
    let st = io.start(AudioConfig { input: Some("Focusrite In".into()), input_channel: Some(1), ..wasapi() });
    assert_eq!(rig.opens.load(SeqCst), 1, "the output (and the engine) were not rebuilt");
    assert_eq!(rig.input_opens.load(SeqCst), 2);
    assert_eq!(rig.last_input.lock().unwrap().as_deref(), Some("Focusrite In"));
    assert_eq!(st.actual_input.as_deref(), Some("Focusrite In"));
    assert_eq!(st.config.input_channel, Some(1));
    // the output side changing still reopens
    io.start(AudioConfig { output: Some("Headphones".into()), ..st.config });
    assert_eq!(rig.opens.load(SeqCst), 2);
}

#[test]
fn choosing_the_same_devices_again_retries_a_fallback_and_nothing_else() {
    let (rig, io, _rx) = rig();
    io.start(wasapi());
    io.start(wasapi());
    assert_eq!(rig.opens.load(SeqCst), 1, "the same devices again: nothing to do");
    // the named output was missing and the default device plays instead
    rig.fallback.store(true, SeqCst);
    io.start(AudioConfig { output: Some("Focusrite".into()), ..wasapi() });
    assert_eq!(rig.opens.load(SeqCst), 2);
    rig.fallback.store(false, SeqCst);
    let st = io.start(AudioConfig { output: Some("Focusrite".into()), ..wasapi() });
    assert_eq!(rig.opens.load(SeqCst), 3, "choosing it again tries the named output again");
    assert_eq!(st.unavailable_output, None);
}

#[test]
fn stopping_audio_after_giving_up_keeps_it_stopped_when_the_device_returns() {
    let rig = Arc::new(Rig::default());
    let mut c = control(&rig, Engine::new(Project::empty(), Arc::new(NoPlugins)));
    rig.absent.store(true, SeqCst);
    give_up(&mut c);
    let opens = rig.opens.load(SeqCst);
    c.gave_up = Some(Instant::now()); // the next look at the device list is due
                                      // the app shuts down (or the user stops audio)
    let (tx, _rx) = mpsc::channel();
    c.handle(Req::Stop(tx));
    rig.absent.store(false, SeqCst);
    for _ in 0..3 {
        c.watch(false);
    }
    assert_eq!(rig.opens.load(SeqCst), opens, "a stopped engine is not reopened");
    assert!(c.gave_up.is_none());
}

// ------------------------------------------------------------------ a sound that hangs

/// An instrument that plays a steady level; "Stuck" never returns once a note reaches it.
struct Toy {
    stuck: bool,
    on: bool,
}

impl wave_engine::Instrument for Toy {
    fn prepare(&mut self, _: f32, _: usize) {}
    fn process(&mut self, events: &[wave_engine::InstEvent], l: &mut [f32], r: &mut [f32], _: &wave_engine::ProcessCtx) {
        self.on |= events.iter().any(|e| matches!(e.msg, wave_engine::InstMsg::NoteOn { .. }));
        if self.stuck && self.on {
            // Deliberately hang exactly as a stuck plugin would; this test fixture never returns.
            loop {
                std::hint::spin_loop();
            }
        }
        let v = if self.on { 0.25 } else { 0.0 };
        l.fill(v);
        r.fill(v);
    }
}

/// A host whose hung plugin never answers either, as a real one waiting for its own lock.
#[derive(Default)]
struct Toys {
    abandoned: Mutex<Vec<wave_engine::Id>>,
}

impl wave_engine::PluginFactory for Toys {
    fn create(
        &self,
        _: wave_engine::Id,
        _: &wave_engine::PluginRef,
        _: f32,
        _: usize,
        _: bool,
    ) -> Result<Box<dyn wave_engine::Processor>, String> {
        Err("no effects".into())
    }
    fn create_instrument(
        &self,
        id: wave_engine::Id,
        p: &wave_engine::PluginRef,
        _: f32,
        _: usize,
        _: bool,
    ) -> Result<Box<dyn wave_engine::Instrument>, String> {
        if self.abandoned.lock().unwrap().contains(&id) {
            return Err("switched off".into());
        }
        Ok(Box::new(Toy { stuck: p.name == "Stuck", on: false }))
    }
    fn abandon(&self, id: wave_engine::Id) {
        self.abandoned.lock().unwrap().push(id);
    }
    fn allow(&self, id: wave_engine::Id) {
        self.abandoned.lock().unwrap().retain(|x| *x != id);
    }
}

/// A device whose callbacks come from one thread for all its streams, as on macOS: a callback
/// that did not return would hold up closing the stream and opening the next one for ever.
struct SimDev {
    health: crate::worker::Health,
    quit: Arc<AtomicBool>,
    io: Option<thread::JoinHandle<()>>,
}

impl Drop for SimDev {
    fn drop(&mut self) {
        self.quit.store(true, SeqCst);
        let _ = self.io.take().expect("once").join();
    }
}

impl Device for SimDev {
    fn failure(&self) -> Option<String> {
        crate::output_failure(&self.health, None)
    }
    fn hung(&self) -> bool {
        self.health.hung()
    }
    fn input_failure(&self) -> Option<String> {
        None
    }
    fn asio(&self) -> bool {
        false
    }
    fn input_open(&self) -> bool {
        false
    }
    fn read_stats(&self, _: &mut AudioStatus) {}
    fn collect_garbage(&mut self) {}
    fn set_input(&mut self, _: bool, _: &AudioConfig, _: &mut AudioStatus) {}
    fn set_offset(&self, _: f32) {}
    fn start_probe(&mut self, _: Box<Probe>) -> Result<(), String> {
        Ok(())
    }
    fn probe_result(&mut self, _: u64) -> Option<Box<Probe>> {
        None
    }
}

/// The loudest sample since it was last read (f32 bits).
struct Sim(Arc<AtomicU32>);

impl Backend for Sim {
    type Dev = SimDev;
    fn open(&mut self, engine: &Arc<Engine>, cfg: &AudioConfig, _: bool, restarts: u32) -> (Option<SimDev>, AudioStatus) {
        let mut rt = engine.create_rt(48000.0, 256);
        let health = crate::worker::Health::new();
        let mut renderer =
            crate::worker::Renderer::start(256, health.clone(), crate::worker::HUNG, move |_, l, r| rt.process(l, r, None)).unwrap();
        let quit = Arc::new(AtomicBool::new(false));
        let (q, peak) = (quit.clone(), self.0.clone());
        let io = thread::spawn(move || {
            while !q.load(SeqCst) {
                if let Some((l, _)) = renderer.block((256, 0, 0.0)) {
                    let p = l.iter().fold(0f32, |a, x| a.max(x.abs()));
                    peak.fetch_max(p.to_bits(), SeqCst);
                }
                thread::sleep(Duration::from_millis(3));
            }
        });
        let st = AudioStatus { config: cfg.clone(), running: true, restarts, ..Default::default() };
        (Some(SimDev { health, quit, io: Some(io) }), st)
    }
    fn focusrite_present(&self) -> Option<bool> {
        None
    }
    fn output_listed(&self, _: &AudioConfig) -> bool {
        true
    }
}

#[test]
fn a_hung_instrument_is_switched_off_and_the_rest_plays_again() {
    use wave_engine::midi::MidiMsg;
    let mut p = Project::empty();
    p.inserts[0].fx.clear();
    let mut chan = |name: &str| {
        let id = p.alloc_id();
        let plugin = wave_engine::PluginRef {
            format: "vst3".into(),
            path: "/x.vst3".into(),
            cid: name.into(),
            name: name.into(),
            vendor: "Test".into(),
            state: Some("c2F2ZWQ=".into()),
        };
        p.channels.push(wave_engine::Channel::new(id, name, "#e0a3da", wave_engine::ChannelSrc::Plugin { plugin }));
        id
    };
    let (stuck, fine) = (chan("Stuck"), chan("Fine"));
    let engine = Engine::new(p, Arc::new(Toys::default()));
    let (tx, rx) = mpsc::channel();
    let peak = Arc::new(AtomicU32::new(0));
    let io = AudioIo::spawn_with(engine.clone(), Sim(peak.clone()), move |s| {
        let _ = tx.send(s.clone());
    });
    assert!(io.start(wasapi()).running);
    let _ = rx.recv();
    let play = |id| {
        engine.midi_configure(Some(id), true);
        engine.midi_event(MidiMsg::NoteOn { ch: 0, key: 60, vel: 127 });
    };
    play(stuck);
    thread::sleep(Duration::from_millis(600));
    // while it hangs, before anything noticed: the song can be saved, and quickly
    let copy = std::env::temp_dir().join(format!("wave-hung-{}.stinstudio", std::process::id()));
    let t = Instant::now();
    engine.save_copy(&copy).unwrap();
    assert!(t.elapsed() < Duration::from_secs(1) && std::fs::metadata(&copy).unwrap().len() > 100);
    let _ = std::fs::remove_file(&copy);

    let lost = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(!lost.running && lost.hung && lost.stopped == ["Stuck"], "{lost:?}");
    let back = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(back.running && back.hung && back.stopped == ["Stuck"] && back.restarts == 1, "{back:?}");
    assert!(engine.project().channel(stuck).unwrap().mute, "it shows as switched off");
    assert!(!engine.project().channel(fine).unwrap().mute);

    // everything else plays; the switched off one stays silent and hangs nothing
    peak.store(0, SeqCst);
    play(stuck);
    thread::sleep(Duration::from_millis(300));
    assert_eq!(peak.load(SeqCst), 0);
    play(fine);
    thread::sleep(Duration::from_millis(300));
    assert!(f32::from_bits(peak.load(SeqCst)) > 0.01, "the other instrument sounds");
    assert!(io.status().running);
}
