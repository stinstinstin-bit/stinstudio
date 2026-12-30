//! Audio devices for StinStudio.
//!
//! One thread owns the cpal streams (they are not `Send` on every platform);
//! the app talks to it through [`AudioIo`]. The output callback owns the
//! engine's [`wave_engine::Rt`] outright — no locks on the audio thread. Input
//! (for recording and monitoring) arrives from a second stream through a
//! lock-free ring. The input opens and closes on its own (the output keeps playing), and
//! the round trip of every take is measured from the stream timestamps while it records;
//! `recOffsetMs` and [`AudioIo::measure_latency`] cover what the driver does not report.
//!
//! **ASIO**: compiled with the `asio` feature on Windows. Input and output are
//! opened on the same driver. An unavailable output is reported separately
//! from stream errors so the UI can offer a different device.

mod asio;
mod control;
mod jitter;
mod probe;
#[cfg(target_os = "macos")]
mod transport;
mod worker;

pub use control::AudioIo;
use control::{Backend, Device};

use std::sync::atomic::{
    AtomicBool, AtomicU32, AtomicU64,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::Arc;

use jitter::{CaptureFrame, Frame, IoStats, JitterBuf, Wide};
pub use probe::LatencyReport;
use probe::Probe;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::{Deserialize, Serialize};
use wave_engine::rt::{Inputs, INPUTS};
use wave_engine::Engine;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioConfig {
    /// Host id: "wasapi", "asio", "coreaudio", "alsa", "jack" … `""` = system default.
    #[serde(default)]
    pub host: String,
    pub output: Option<String>,
    pub input: Option<String>,
    pub sample_rate: Option<u32>,
    pub buffer_size: Option<u32>,
    /// Input channel recorded and monitored (0-based), as mono in both sides.
    /// `None` = the first one (where an interface's mic input 1 is).
    #[serde(default)]
    pub input_channel: Option<u16>,
    /// Recording calibration (ms, signed), added to the measured round trip: positive moves
    /// takes earlier. `None` when sent = keep the saved value (the app fills it in).
    #[serde(default)]
    pub rec_offset_ms: Option<f32>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioStatus {
    #[serde(flatten)]
    pub config: AudioConfig,
    pub running: bool,
    pub actual_host: String,
    pub actual_output: String,
    /// The open output is connected over Bluetooth, as the system reports it (None: not known).
    pub output_bluetooth: Option<bool>,
    pub actual_input: Option<String>,
    pub actual_input_rate: Option<u32>,
    pub actual_rate: u32,
    pub actual_buffer: u32,
    pub latency_ms: f32,
    pub input_channels: u16,
    /// The names the device gives its inputs (empty: it gives none).
    pub input_names: Vec<String>,
    pub error: Option<String>,
    pub note: Option<String>,
    /// The recording input stopped by itself (unplugged, driver error) and was closed; the
    /// output keeps playing. Cleared when an input opens again or the devices are chosen again.
    pub input_error: Option<String>,
    pub asio_compiled: bool,
    /// Output that could not be opened or a driver that blocks the configured output.
    pub unavailable_output: Option<String>,
    /// Input starvation and capture discontinuities reported since the input opened.
    pub input_underruns: u32,
    /// Times input piled up beyond the jitter buffer (the output stalled) and was skipped.
    pub input_overruns: u32,
    /// Clock difference of the input against the output in ppm, as followed by the jitter
    /// buffer (0 for one device; up to a few hundred for separate ones).
    pub input_drift_ppm: f32,
    /// Times the output was reopened by itself after the device or driver stopped it (or the
    /// audio callback crashed) since the app started. The last reason is in `note`.
    pub restarts: u32,
    /// The last restart was because the sound hung; its part was switched off.
    pub hung: bool,
    /// The instruments and effects switched off because the sound hung in them, at the last
    /// restart (empty: it was no hang, or in no single one).
    pub stopped: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct HostInfo {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DeviceList {
    pub outputs: Vec<String>,
    pub inputs: Vec<String>,
}

pub fn asio_compiled() -> bool {
    cfg!(all(windows, feature = "asio"))
}

fn dev_name(d: &cpal::Device) -> Option<String> {
    d.description().ok().map(|x| x.name().to_string())
}

/// Whether `d` is connected over Bluetooth, as the system reports it; None when it does not say.
fn is_bluetooth(d: &cpal::Device) -> Option<bool> {
    #[cfg(target_os = "macos")]
    return transport::bluetooth(d.id().ok()?.id());
    #[cfg(not(target_os = "macos"))]
    match d.description().ok()?.interface_type() {
        cpal::InterfaceType::Unknown => None,
        i => Some(i == cpal::InterfaceType::Bluetooth),
    }
}

/// The input device `name` (None = the system's default), its number of channels and their names,
/// without opening it.
#[derive(Clone, Debug, Default, Serialize)]
pub struct InputInfo {
    pub name: Option<String>,
    pub channels: u16,
    pub names: Vec<String>,
}

pub fn input_info(host: &str, name: Option<&str>) -> InputInfo {
    let (h, _) = pick_host(host);
    let d = match name {
        Some("") => None,
        Some(n) => find(h.input_devices(), n),
        None => h.default_input_device(),
    };
    let Some(d) = d else { return InputInfo::default() };
    let channels = d.default_input_config().map_or(0, |c| c.channels()).min(INPUTS as u16);
    InputInfo { name: dev_name(&d), channels, names: input_names(&d, channels) }
}

/// Changes when an audio device is plugged in or out (0 where the system is not asked).
pub fn devices_stamp() -> u64 {
    #[cfg(target_os = "macos")]
    return transport::device_ids().iter().fold(17, |h, id| h.wrapping_mul(1_000_003) ^ u64::from(*id));
    #[cfg(not(target_os = "macos"))]
    0
}

/// The names the maker gave the first [`INPUTS`] inputs of a device; empty ones it did not name.
fn input_names(d: &cpal::Device, channels: u16) -> Vec<String> {
    let n = usize::from(channels).min(INPUTS);
    #[cfg(target_os = "macos")]
    if let Ok(id) = d.id() {
        return (1..=n as u32).map(|c| transport::input_name(id.id(), c).unwrap_or_default()).collect();
    }
    let _ = d;
    vec![String::new(); n]
}

/// Turns the recording microphone (`name`, None = the system's default) up or down by `db`, with
/// the system's own input volume. The change made in dB; None when it has none that can be set.
pub fn nudge_mic(host: &str, name: Option<&str>, db: f32) -> Option<f32> {
    #[cfg(target_os = "macos")]
    {
        let (h, _) = pick_host(host);
        let d = match name {
            Some("") => None,
            Some(n) => find(h.input_devices(), n),
            None => h.default_input_device(),
        }?;
        transport::nudge_input(d.id().ok()?.id(), db)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (host, name, db);
        None
    }
}

fn host_key(id: cpal::HostId) -> String {
    id.name().to_ascii_lowercase()
}

pub fn hosts() -> Vec<HostInfo> {
    cpal::available_hosts().into_iter().map(|h| HostInfo { id: host_key(h), name: h.name().to_string() }).collect()
}

/// Hosts whose server owns the sample rate and period (JACK, PipeWire's JACK
/// library): a stream must use them as they are.
fn host_fixes_format(id: cpal::HostId) -> bool {
    id.name().eq_ignore_ascii_case("jack")
}

fn no_output(host: &cpal::Host) -> String {
    if host_fixes_format(host.id()) {
        "JACK is not running. Start JACK (or install PipeWire's JACK support), or choose ALSA.".into()
    } else {
        "no output device".into()
    }
}

fn pick_host(want: &str) -> (cpal::Host, Option<String>) {
    if !want.is_empty() {
        for id in cpal::available_hosts() {
            if host_key(id) == want {
                match cpal::host_from_id(id) {
                    Ok(h) => return (h, None),
                    Err(e) => {
                        return (
                            cpal::default_host(),
                            Some(format!("{want} is unavailable ({e}); using {} instead.", cpal::default_host().id().name())),
                        );
                    }
                }
            }
        }
        let note = if want == "asio" && !asio_compiled() {
            "This StinStudio build has no ASIO host. Using the system audio instead — install a release build with ASIO.".to_string()
        } else {
            format!("Audio host \"{want}\" is not available here; using {}.", cpal::default_host().id().name())
        };
        return (cpal::default_host(), Some(note));
    }
    (cpal::default_host(), None)
}

pub fn devices(host: &str) -> DeviceList {
    if host == "asio" && asio_compiled() {
        let names = asio::driver_names();
        // An ASIO selection is duplex. The channel counts are only known once
        // the selected driver has started.
        return DeviceList { inputs: Vec::new(), outputs: names };
    }
    if host == "asio" {
        return DeviceList::default();
    }
    let (h, _) = pick_host(host);
    let name = |d: cpal::Device| dev_name(&d);
    DeviceList {
        outputs: h.output_devices().map(|it| it.filter_map(name).collect()).unwrap_or_default(),
        inputs: h.input_devices().map(|it| it.filter_map(name).collect()).unwrap_or_default(),
    }
}

fn is_focusrite_usb(name: &str) -> bool {
    name.eq_ignore_ascii_case(asio::FOCUSRITE_USB)
}

fn focusrite_unavailable(cfg: &AudioConfig) -> AudioStatus {
    AudioStatus {
        config: cfg.clone(),
        asio_compiled: asio_compiled(),
        unavailable_output: Some(asio::FOCUSRITE_USB.into()),
        ..Default::default()
    }
}

fn check_asio_output(cfg: &AudioConfig, drivers: &[String], present: impl FnOnce() -> Option<bool>) -> Option<AudioStatus> {
    let wanted = cfg.output.as_deref().filter(|name| !name.is_empty());
    // CPAL's iterator initializes drivers before exposing their names. It may
    // probe Focusrite on the way to another ASIO driver. Block that path too
    // whenever we cannot confirm the USB interface is connected.
    if (wanted.is_some_and(is_focusrite_usb) || drivers.iter().any(|name| is_focusrite_usb(name))) && present() != Some(true) {
        return Some(focusrite_unavailable(cfg));
    }
    if wanted.map_or(drivers.is_empty(), |name| !drivers.iter().any(|d| d.eq_ignore_ascii_case(name))) {
        return Some(AudioStatus {
            config: cfg.clone(),
            asio_compiled: asio_compiled(),
            unavailable_output: Some(wanted.unwrap_or("ASIO").into()),
            ..Default::default()
        });
    }
    None
}

fn open_checked(engine: &Arc<Engine>, cfg: &AudioConfig, want_input: bool, restarts: u32) -> (Option<Running>, AudioStatus) {
    if cfg.host == "asio" && asio_compiled() {
        if let Some(st) = check_asio_output(cfg, &asio::driver_names(), asio::focusrite_usb_present) {
            return (None, AudioStatus { restarts, ..st });
        }
    }
    match open(engine, cfg, want_input) {
        Ok((run, st)) => (Some(run), AudioStatus { restarts, ..st }),
        Err(error) => {
            let (error, unavailable_output) = match error {
                OpenError::Failed(error) => (error, None),
                OpenError::OutputUnavailable(name, error) => (error, Some(name)),
            };
            (
                None,
                AudioStatus {
                    config: cfg.clone(),
                    error: Some(error),
                    asio_compiled: asio_compiled(),
                    unavailable_output,
                    restarts,
                    ..Default::default()
                },
            )
        }
    }
}

/// Field order is drop order: the output stops before the input it reads from.
struct Running {
    _out: cpal::Stream,
    inp: Option<cpal::Stream>,
    /// An input is feeding the output (an on-demand stream, or ASIO's own inputs).
    input_open: bool,
    asio: bool,
    host: cpal::Host,
    /// The output device, to tell a microphone on the same one.
    out_id: Option<cpal::DeviceId>,
    rate: u32,
    buffer: cpal::BufferSize,
    error: Arc<std::sync::Mutex<Option<String>>>,
    /// The input stream's error, kept apart so a lost microphone never hides (or fakes) a
    /// lost output.
    in_error: Arc<std::sync::Mutex<Option<String>>>,
    /// Hands a new input (or none) to the output callback.
    swap: rtrb::Producer<Option<InputSide>>,
    /// Inputs the output callback let go of, freed here and not on the audio thread.
    trash: rtrb::Consumer<InputSide>,
    probe_tx: rtrb::Producer<Box<Probe>>,
    probe_back: rtrb::Consumer<Box<Probe>>,
    /// `recOffsetMs` as f32 bits, read by the output callback.
    offset_ms: Arc<AtomicU32>,
    stats: Arc<IoStats>,
    /// How the thread that renders is doing: after a crash or a hang the output plays silence.
    health: worker::Health,
}

/// The real devices, through cpal.
struct Cpal;

impl Backend for Cpal {
    type Dev = Running;
    fn open(&mut self, engine: &Arc<Engine>, cfg: &AudioConfig, want_input: bool, restarts: u32) -> (Option<Running>, AudioStatus) {
        open_checked(engine, cfg, want_input, restarts)
    }
    fn focusrite_present(&self) -> Option<bool> {
        asio::focusrite_usb_present()
    }
    fn output_listed(&self, cfg: &AudioConfig) -> bool {
        output_listed(cfg)
    }
}

/// Whether the output `cfg` names is listed right now, without opening anything (ASIO: the
/// driver is registered and, for a Focusrite, its USB device is present).
fn output_listed(cfg: &AudioConfig) -> bool {
    if cfg.host == "asio" && asio_compiled() {
        return check_asio_output(cfg, &asio::driver_names(), asio::focusrite_usb_present).is_none();
    }
    let (host, _) = pick_host(&cfg.host);
    match cfg.output.as_deref().filter(|n| !n.is_empty()) {
        Some(name) => find(host.output_devices(), name).is_some(),
        None => host.default_output_device().is_some(),
    }
}

impl Device for Running {
    /// Why the output stream is gone for good, if it is: a stream error reported by the driver
    /// (cpal ends the stream after one) or a crash in the callback. Input errors are not
    /// fatal here: the output keeps playing without the microphone.
    fn failure(&self) -> Option<String> {
        let err = self.error.lock().ok().and_then(|g| g.clone());
        output_failure(&self.health, err.as_deref())
    }

    fn hung(&self) -> bool {
        self.health.hung()
    }

    fn input_failure(&self) -> Option<String> {
        // ASIO inputs share the output's driver: its failure is the output's
        if self.asio || self.inp.is_none() {
            return None;
        }
        self.in_error.lock().ok().and_then(|g| g.clone())
    }

    fn asio(&self) -> bool {
        self.asio
    }

    fn input_open(&self) -> bool {
        self.input_open
    }

    fn set_offset(&self, ms: f32) {
        self.offset_ms.store(ms.to_bits(), Relaxed);
    }

    fn start_probe(&mut self, job: Box<Probe>) -> Result<(), String> {
        self.probe_tx.push(job).map_err(|_| "A measurement is already running.".to_string())
    }

    fn probe_result(&mut self, id: u64) -> Option<Box<Probe>> {
        // results of an earlier, abandoned measurement are dropped here
        while let Ok(p) = self.probe_back.pop() {
            if p.id == id {
                return Some(p);
            }
        }
        None
    }

    fn read_stats(&self, st: &mut AudioStatus) {
        st.input_underruns = self.stats.underruns.load(Relaxed).saturating_add(self.stats.capture_xruns.load(Relaxed));
        st.input_overruns = self.stats.overruns.load(Relaxed);
        st.input_drift_ppm = f32::from_bits(self.stats.drift_ppm.load(Relaxed));
    }

    fn collect_garbage(&mut self) {
        while self.trash.pop().is_ok() {}
    }

    fn set_input(&mut self, on: bool, cfg: &AudioConfig, st: &mut AudioStatus) {
        if self.asio || on == self.inp.is_some() {
            return; // ASIO inputs live on the output's driver and are always open
        }
        // a dead input's error goes with it
        if let Ok(mut g) = self.in_error.lock() {
            *g = None;
        }
        if !on {
            let _ = self.swap.push(None);
            self.inp = None;
            self.input_open = false;
            st.actual_input = None;
            st.actual_input_rate = None;
            st.input_channels = 0;
            st.input_names.clear();
            return;
        }
        match open_input(
            &self.host,
            cfg.input.as_deref(),
            cfg,
            self.rate,
            self.buffer,
            self.in_error.clone(),
            self.stats.clone(),
            self.out_id.as_ref(),
        ) {
            Ok(Some(o)) => {
                if let Err(e) = o.stream.play() {
                    st.note = Some(format!("Recording input could not start ({e}). Playback works."));
                    return;
                }
                if self.swap.push(Some(o.side)).is_err() {
                    st.note = Some("Recording input could not start (the output is not running).".into());
                    return;
                }
                self.stats.reset();
                self.inp = Some(o.stream);
                self.input_open = true;
                st.actual_input = o.name;
                st.actual_input_rate = Some(o.rate);
                if st.note.as_deref().is_some_and(|n| n.starts_with("Recording input could not ")) {
                    st.note = None;
                }
                st.input_channels = o.channels;
                st.input_names = o.names;
            }
            Ok(None) => {}
            Err(e) => st.note = Some(format!("Recording input could not open ({e}). Playback works.")),
        }
    }
}

const MAX_CALLBACK: usize = 8192;

fn find(devs: Result<impl Iterator<Item = cpal::Device>, cpal::Error>, name: &str) -> Option<cpal::Device> {
    devs.ok()?.find(|d| dev_name(d).map(|n| n == name).unwrap_or(false))
}

struct OpenedInput {
    stream: cpal::Stream,
    side: InputSide,
    name: Option<String>,
    rate: u32,
    channels: u16,
    names: Vec<String>,
}

enum OpenError {
    Failed(String),
    OutputUnavailable(String, String),
}

impl From<String> for OpenError {
    fn from(error: String) -> Self {
        Self::Failed(error)
    }
}

#[allow(clippy::too_many_arguments)]
/// Builds (does not start) the input stream. `name`: `None` = the system default,
/// `Some("")` = no input.
fn open_input(
    host: &cpal::Host,
    name: Option<&str>,
    cfg: &AudioConfig,
    rate: u32,
    buffer: cpal::BufferSize,
    err: Arc<std::sync::Mutex<Option<String>>>,
    stats: Arc<IoStats>,
    out_id: Option<&cpal::DeviceId>,
) -> Result<Option<OpenedInput>, String> {
    let dev = match name {
        Some("") => return Ok(None),
        Some(n) => find(host.input_devices(), n),
        None => host.default_input_device(),
    };
    let Some(d) = dev else {
        return Err(match name {
            Some(n) => format!("Input device \"{n}\" is not available"),
            None => "No default input device is available".to_string(),
        });
    };
    build_device_input(&d, cfg, rate, buffer, err, stats, host.id().name(), out_id).map(Some)
}

fn capture_buffer_size(host: &str, buffer: cpal::BufferSize, rate: u32) -> cpal::BufferSize {
    if !host.eq_ignore_ascii_case("wasapi") {
        return buffer;
    }
    // In shared-mode WASAPI this is the endpoint queue capacity. Windows still
    // delivers packets at its device period. Allow several periods to accumulate
    // if the capture thread wakes late, before Windows has to discard frames.
    let min_frames = rate.div_ceil(20);
    let requested = match buffer {
        cpal::BufferSize::Default => 0,
        cpal::BufferSize::Fixed(frames) => frames,
    };
    cpal::BufferSize::Fixed(requested.max(min_frames))
}

/// Where device channel `ch` sits in a captured frame: its own place; the chosen channel of a
/// device with more than fit takes the last one.
fn slot_of(ch: usize) -> usize {
    ch.min(INPUTS - 1)
}

/// Separate CoreAudio devices (e.g. Continuity Camera 48 kHz + 44.1 kHz speakers)
/// keep their own native rate. Never retune the user's output or project to open a mic.
fn capture_rate(host: &str, same_device: bool, native_rate: u32, output_rate: u32) -> u32 {
    if host.eq_ignore_ascii_case("coreaudio") && !same_device {
        native_rate
    } else {
        output_rate
    }
}

#[allow(clippy::too_many_arguments)]
fn build_device_input(
    d: &cpal::Device,
    cfg: &AudioConfig,
    rate: u32,
    buffer: cpal::BufferSize,
    err: Arc<std::sync::Mutex<Option<String>>>,
    stats: Arc<IoStats>,
    host: &str,
    out_id: Option<&cpal::DeviceId>,
) -> Result<OpenedInput, String> {
    let ic = d.default_input_config().map_err(|e| e.to_string())?;
    let ich = ic.channels().max(1);
    let same_device = out_id.is_some_and(|o| d.id().is_ok_and(|i| i == *o));
    let input_rate = capture_rate(host, same_device, ic.sample_rate(), rate);
    // A different-rate CoreAudio endpoint owns its packet size; the jitter buffer measures
    // actual capture packets. The chosen output buffer applies only to the render device.
    let buffer = if input_rate != rate { cpal::BufferSize::Default } else { capture_buffer_size(host, buffer, rate) };
    let isc = cpal::StreamConfig { channels: ich, sample_rate: input_rate, buffer_size: buffer };
    let pick = cfg.input_channel.unwrap_or(0).min(ich - 1) as usize;
    let (tx, rx) = rtrb::RingBuffer::new(input_rate as usize);
    let clock = Arc::new(InClock::new(host));
    let capture = InputCapture::new(tx, clock.clone(), input_rate);
    let stream = build_input(d, &isc, ic.sample_format(), err, pick, capture, stats)?;
    let jb = match host.to_ascii_lowercase().as_str() {
        "asio" => JitterBuf::new(rate, 1),
        "coreaudio" => JitterBuf::core_audio_rates(input_rate, rate, same_device),
        _ => JitterBuf::new(rate, 2),
    };
    Ok(OpenedInput {
        stream,
        side: InputSide { ring: rx, clock, jb, channels: (ich as usize).min(INPUTS), pick: slot_of(pick) },
        name: dev_name(d),
        rate: input_rate,
        channels: ich,
        names: input_names(d, ich),
    })
}

fn open(engine: &Arc<Engine>, cfg: &AudioConfig, want_input: bool) -> Result<(Running, AudioStatus), OpenError> {
    let (host, mut note) = pick_host(&cfg.host);
    let is_asio = host.id().name().eq_ignore_ascii_case("asio");
    let mut unavailable_output = None;
    let wanted = cfg.output.as_deref().filter(|s| !s.is_empty());
    // The ASIO iterator keeps the last driver alive. Keep it until both
    // streams have acquired that driver, so opening duplex only initializes once.
    let (out_dev, _asio_driver) = if is_asio {
        let mut drivers = host.output_devices().map_err(|e| e.to_string())?;
        let device = match wanted {
            Some(name) => drivers.find(|d| dev_name(d).is_some_and(|n| n.eq_ignore_ascii_case(name))),
            None => drivers.next(),
        };
        let device = device.ok_or_else(|| {
            OpenError::OutputUnavailable(wanted.unwrap_or("ASIO").into(), format!("ASIO could not open {}.", wanted.unwrap_or("an output")))
        })?;
        (device, Some(drivers))
    } else {
        (
            match wanted {
                Some(n) => match find(host.output_devices(), n) {
                    Some(d) => d,
                    None => {
                        unavailable_output = Some(n.into());
                        note = Some(format!("Output \"{n}\" is gone; using the default device."));
                        host.default_output_device().ok_or_else(|| OpenError::OutputUnavailable(n.into(), no_output(&host)))?
                    }
                },
                None => host.default_output_device().ok_or_else(|| no_output(&host))?,
            },
            None,
        )
    };
    let out_name = dev_name(&out_dev).unwrap_or_default();
    let out_id = out_dev.id().ok();
    let def = out_dev.default_output_config().map_err(|e| format!("{out_name}: {e}"))?;
    let channels = def.channels().max(1);
    let fmt = def.sample_format();
    let server_fixed = host_fixes_format(host.id());
    let rate = if server_fixed { def.sample_rate() } else { cfg.sample_rate.unwrap_or(def.sample_rate()) };
    if server_fixed && (cfg.sample_rate.is_some_and(|r| r != rate) || cfg.buffer_size.is_some()) && note.is_none() {
        note = Some(format!("{} sets the sample rate and buffer size; change them in its own settings.", host.id().name()));
    }
    // a server's period is the one size its callbacks come in: ask for exactly that
    let want_buffer = if server_fixed { Some(0) } else { cfg.buffer_size };
    let buffer = match (want_buffer, def.buffer_size()) {
        (Some(b), cpal::SupportedBufferSize::Range { min, max }) => cpal::BufferSize::Fixed(b.clamp(*min, *max)),
        (Some(_), _) if server_fixed => cpal::BufferSize::Default,
        (Some(b), _) => cpal::BufferSize::Fixed(b),
        _ => cpal::BufferSize::Default,
    };
    let sc = cpal::StreamConfig { channels, sample_rate: rate, buffer_size: buffer };
    let nominal = match buffer {
        cpal::BufferSize::Fixed(b) => b,
        _ => 512,
    };
    let host_name = host.id().name().to_string();
    // input and output timestamps share the system clock here (QPC, mach time), so the
    // round trip is measured from them; elsewhere per-stream clocks are not comparable
    let shared_clock = ["wasapi", "coreaudio"].iter().any(|h| host_name.eq_ignore_ascii_case(h));

    let error = Arc::new(std::sync::Mutex::new(None::<String>));
    let in_error = Arc::new(std::sync::Mutex::new(None::<String>));
    let (mut swap_tx, swap_rx) = rtrb::RingBuffer::<Option<InputSide>>::new(16);
    let (trash_tx, trash_rx) = rtrb::RingBuffer::<InputSide>::new(16);
    let (probe_tx, probe_rx) = rtrb::RingBuffer::<Box<Probe>>::new(1);
    let (back_tx, back_rx) = rtrb::RingBuffer::<Box<Probe>>::new(4);
    let offset_ms = Arc::new(AtomicU32::new(cfg.rec_offset_ms.unwrap_or(0.0).to_bits()));
    let stats = Arc::new(IoStats::default());

    // ---- input (same host). ASIO inputs live on the same driver and cost nothing; elsewhere
    // the mic is opened on demand (and can be opened later without touching the output)
    let input = if is_asio {
        if out_dev.supports_input() {
            // ASIO delivers the input immediately before the matching output callback.
            // ... so an error of theirs is the driver's: it counts as the output's
            build_device_input(&out_dev, cfg, rate, buffer, error.clone(), stats.clone(), &host_name, None).map(Some)
        } else {
            Ok(None)
        }
    } else if want_input {
        open_input(&host, cfg.input.as_deref(), cfg, rate, buffer, in_error.clone(), stats.clone(), out_id.as_ref())
    } else {
        Ok(None)
    };
    let mut in_name = None;
    let mut in_rate = None;
    let mut in_ch = 0u16;
    let mut in_names = vec![];
    let mut inp = None;
    match input {
        Ok(Some(o)) => {
            in_name = o.name;
            in_rate = Some(o.rate);
            in_ch = o.channels;
            in_names = o.names;
            let _ = swap_tx.push(Some(o.side));
            inp = Some(o.stream);
        }
        Ok(None) => {}
        Err(e) => note = Some(format!("Recording input could not open ({e}). Playback works.")),
    }

    let workgroup = out_id.as_ref().and_then(|id| wave_engine::pool::AudioWorkgroup::from_device_uid(id.id()));
    let mut rt = engine.create_rt_with_workgroup(rate as f32, (nominal as usize).clamp(64, 2048), workgroup.clone());
    // after Play the music is heard at once, not after the plugin delay compensation
    rt.set_instant_start(Some(0.7));
    let health = worker::Health::new();
    let wires = OutWires {
        shared: engine.shared(),
        swap: swap_rx,
        trash: trash_tx,
        probe: probe_rx,
        back: back_tx,
        offset_ms: offset_ms.clone(),
        stats: stats.clone(),
        shared_clock,
        buffer: nominal,
        health: health.clone(),
    };
    let out = build_output(&out_dev, &sc, fmt, rt, error.clone(), wires, workgroup).map_err(|e| format!("{out_name}: {e}"))?;
    out.play().map_err(|e| format!("{out_name}: {e}"))?;
    if let Some(s) = &inp {
        if let Err(e) = s.play() {
            note = Some(format!("Recording input could not start ({e}). Playback works."));
            let _ = swap_tx.push(None);
            inp = None;
            in_name = None;
            in_rate = None;
            in_ch = 0;
            in_names.clear();
        }
    }
    let input_open = inp.is_some();
    let status = AudioStatus {
        config: cfg.clone(),
        running: true,
        actual_host: host_name,
        actual_output: out_name,
        output_bluetooth: is_bluetooth(&out_dev),
        actual_input: in_name,
        actual_input_rate: in_rate,
        actual_rate: rate,
        actual_buffer: nominal,
        latency_ms: nominal as f32 / rate as f32 * 1000.0,
        input_channels: in_ch,
        input_names: in_names,
        error: None,
        note,
        asio_compiled: asio_compiled(),
        unavailable_output,
        ..Default::default()
    };
    let run = Running {
        _out: out,
        inp,
        input_open,
        asio: is_asio,
        host,
        out_id,
        rate,
        buffer,
        error,
        in_error,
        swap: swap_tx,
        trash: trash_rx,
        probe_tx,
        probe_back: back_rx,
        offset_ms,
        stats,
        health,
    };
    Ok((run, status))
}

// ------------------------------------------------------------------ round trip

/// What an input callback publishes for the output callback (lock-free).
#[derive(Debug)]
struct InClock {
    /// Capture instant (ns on the stream clock, f64 bits) that input frame #0 of this stream
    /// would have had: the newest packet's capture instant minus its position in the input
    /// timeline, including any known missing frames. NaN until the first packet.
    origin: AtomicU64,
    /// Native capture rate; zero until the first packet.
    rate: AtomicU32,
    /// Capture → callback delay of the latest packet in frames (hosts without a shared clock).
    lat: AtomicU32,
    /// Frames in the latest packet (the ring must hold one whole packet plus a callback).
    packet: AtomicU32,
    /// The position after the last queued input frame, including known gaps.
    end: AtomicU64,
    /// WASAPI signalled a packet discontinuity. Other backends also report Xrun
    /// for device-wide overloads, which can leave capture data intact.
    wasapi: bool,
    discontinuity: AtomicBool,
}

impl InClock {
    fn new(host: &str) -> Self {
        Self {
            origin: AtomicU64::new(f64::NAN.to_bits()),
            rate: AtomicU32::new(0),
            lat: AtomicU32::new(0),
            packet: AtomicU32::new(0),
            end: AtomicU64::new(0),
            wasapi: host.eq_ignore_ascii_case("wasapi"),
            discontinuity: AtomicBool::new(false),
        }
    }

    fn capture_xrun(&self, stats: &IoStats) {
        if self.wasapi {
            self.discontinuity.store(true, Relaxed);
            stats.capture_xruns.fetch_add(1, Relaxed);
        }
    }

    /// Called by the input callback after pushing a packet whose first frame was captured
    /// at `capture_ns`, starting at logical input frame `start`.
    fn publish(&self, capture_ns: f64, start: u64, frames: u64, rate: u32) {
        self.rate.store(rate, Relaxed);
        self.packet.store(frames.min(u32::MAX as u64) as u32, Relaxed);
        self.origin.store((capture_ns - start as f64 * 1e9 / rate as f64).to_bits(), Relaxed);
        self.end.store(start + frames, Release);
    }
}

/// An input stream as the output callback sees it.
struct InputSide {
    ring: rtrb::Consumer<CaptureFrame<Wide>>,
    clock: Arc<InClock>,
    jb: JitterBuf<Wide>,
    /// Channels the device has (up to [`INPUTS`]), and the one chosen in the settings.
    channels: usize,
    pick: usize,
}

/// Round trip in frames for one output callback by the fallback rule: what the callback
/// renders now is heard `out` frames later, and the oldest input it consumes was captured
/// `backlog + input` frames ago. Hosts that report no timestamps get one buffer each way.
fn round_trip(out: u32, backlog: u32, input: u32, buffer: u32) -> u32 {
    let out = if out == 0 { buffer } else { out };
    let input = if input == 0 { buffer } else { input };
    out + backlog + input
}

fn frames_of(d: std::time::Duration, rate: u32) -> u32 {
    (d.as_secs_f64() * rate as f64).round().min(u32::MAX as f64) as u32
}

/// One output callback's measurement.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Measure {
    /// Smoothed round trip for display and as a take's provisional alignment.
    shown: u32,
    /// The round trip of the input consumed in this callback, when real input is flowing.
    take: Option<u32>,
}

/// Turns per-callback timing into round trips (frames, no calibration offset).
struct Estimator {
    rate: u32,
    smooth: f64,
    /// Real input has been measured since the input (re)started.
    live: bool,
}

impl Estimator {
    fn new(rate: u32) -> Self {
        Self { rate, smooth: -1.0, live: false }
    }

    /// A new input stream: what was measured before says nothing about it.
    fn restart(&mut self) {
        self.smooth = -1.0;
        self.live = false;
    }

    /// `out_lat`: callback → playback (0 = unknown); `now_ns`: the output callback instant on
    /// the clock the input shares (NaN = not comparable); `pos`: the input frame (fractional)
    /// the jitter buffer plays at this callback's first frame (`None` while it is not
    /// playing real input); `backlog`: frames buffered ahead of it.
    fn step(&mut self, out_lat: u32, frames: u32, now_ns: f64, clock: Option<&InClock>, pos: Option<f64>, backlog: u32) -> Measure {
        let out = if out_lat == 0 { frames } else { out_lat };
        let origin = clock.map_or(f64::NAN, |c| f64::from_bits(c.origin.load(Relaxed)));
        let input_rate = clock.map_or(self.rate, |c| match c.rate.load(Relaxed) {
            0 => self.rate,
            rate => rate,
        });
        let to_output = self.rate as f64 / input_rate as f64;
        let convert = |n: u32| (n as f64 * to_output).round().min(u32::MAX as f64) as u32;
        let in_lat = convert(clock.map_or(0, |c| c.lat.load(Relaxed)));
        let fallback = round_trip(out, convert(backlog), in_lat, frames);
        let take = match pos {
            None => None, // nothing captured yet, or the jitter buffer is refilling
            Some(_) if origin.is_nan() => None,
            Some(x) => {
                // age at this callback of the input frame played first in it
                let age = (now_ns - origin) * self.rate as f64 / 1e9 - x * to_output;
                let ok = age.is_finite() && age > -(self.rate as f64) * 0.002 && age < self.rate as f64;
                Some(if ok { out + age.max(0.0).round() as u32 } else { fallback })
            }
        };
        // the first real measurement replaces whatever was guessed before the input ran
        if take.is_some() && !self.live {
            self.live = true;
            self.smooth = -1.0;
        }
        if take.is_some() || !self.live {
            let raw = take.unwrap_or(fallback) as f64;
            self.smooth = if self.smooth < 0.0 { raw } else { self.smooth * 0.95 + raw * 0.05 };
        }
        Measure { shown: self.smooth.max(0.0).round() as u32, take }
    }
}

/// Round trip plus the calibration offset, never negative.
fn with_offset(frames: u32, offset_ms: f32, rate: u32) -> u32 {
    (frames as f64 + offset_ms as f64 * rate as f64 / 1000.0).round().max(0.0) as u32
}

/// A buffer under- or overrun the driver reported: the stream goes on (cpal recovers it).
fn is_xrun(e: &cpal::Error) -> bool {
    e.kind() == cpal::ErrorKind::Xrun
}

/// Whether the output stream is dead, and why: a crash in its callback, or one of its stream
/// errors (the input's are kept apart).
fn output_failure(health: &worker::Health, error: Option<&str>) -> Option<String> {
    if health.crashed() {
        return Some("the audio engine crashed in the output callback".into());
    }
    if health.hung() {
        return Some("the sound stopped answering".into());
    }
    error.map(str::to_string)
}

/// Scales the device output by the program volume (`target`, linear), moving `cur` towards it
/// with a one-pole step of `k` per frame. Allocation-free; a settled unity gain costs nothing.
fn program_volume(l: &mut [f32], r: &mut [f32], cur: &mut f32, target: f32, k: f32) {
    if *cur == target && target == 1.0 {
        return;
    }
    for (a, b) in l.iter_mut().zip(r.iter_mut()) {
        *cur += (target - *cur) * k;
        *a *= *cur;
        *b *= *cur;
    }
    // close enough: snap so the unity shortcut above applies again
    if (*cur - target).abs() < 1e-6 {
        *cur = target;
    }
}

/// Everything the output callback talks to besides the engine.
struct OutWires {
    shared: Arc<wave_engine::rt::Shared>,
    swap: rtrb::Consumer<Option<InputSide>>,
    trash: rtrb::Producer<InputSide>,
    probe: rtrb::Consumer<Box<Probe>>,
    back: rtrb::Producer<Box<Probe>>,
    offset_ms: Arc<AtomicU32>,
    stats: Arc<IoStats>,
    shared_clock: bool,
    buffer: u32,
    health: worker::Health,
}

fn build_output(
    dev: &cpal::Device,
    sc: &cpal::StreamConfig,
    fmt: cpal::SampleFormat,
    mut rt: wave_engine::Rt,
    err: Arc<std::sync::Mutex<Option<String>>>,
    mut w: OutWires,
    workgroup: Option<wave_engine::pool::AudioWorkgroup>,
) -> Result<cpal::Stream, String> {
    let ch = sc.channels as usize;
    let rate = sc.sample_rate;
    let mut est = Estimator::new(rate);
    let mut input: Option<InputSide> = None;
    let mut probe: Option<Box<Probe>> = None;
    // the program volume, smoothed (~10 ms) so a knob move does not zipper
    let mut prog = w.shared.program_gain();
    let prog_k = 1.0 - (-1.0 / (0.010 * rate as f32)).exp();
    let mut frames_in = vec![Wide::ZERO; MAX_CALLBACK];
    let mut lanes_in: Vec<Vec<f32>> = (0..INPUTS).map(|_| vec![0f32; MAX_CALLBACK]).collect();
    let shared_clock = w.shared_clock;
    let period_frames = w.buffer;
    let health = w.health.clone();
    let xruns = w.shared.clone();
    // on its own thread, `l` and `r` as long as the block (see `worker`)
    let render = move |(n, out_lat, now_ns): worker::Block, l: &mut [f32], r: &mut [f32]| {
        while let Ok(next) = w.swap.pop() {
            if let Some(old) = std::mem::replace(&mut input, next) {
                // freed by the control thread (if its trash were ever full, it drops here)
                let _ = w.trash.push(old);
            }
            est.restart();
        }
        if probe.is_none() {
            probe = w.probe.pop().ok();
        }
        let (pos, backlog) = input.as_ref().map_or((None, 0), |i| (i.jb.pos(), i.jb.fill(i.clock.end.load(Acquire)).max(0.0) as u32));
        let now = if shared_clock { now_ns } else { f64::NAN };
        let m = est.step(out_lat, n as u32, now, input.as_ref().map(|i| &*i.clock), pos, backlog);
        let off = f32::from_bits(w.offset_ms.load(Relaxed));
        w.shared.set_io_latency(with_offset(m.shown, off, rate));
        if let Some(raw) = m.take {
            w.shared.add_take_latency(with_offset(raw, off, rate));
            if let Some(p) = probe.as_mut() {
                p.reported_sum += raw as f64;
                p.reported_n += 1;
            }
        }
        // The jitter buffer bridges the input and output callback schedules.
        let (channels, pick) = match input.as_mut() {
            Some(inp) => {
                let end = inp.clock.end.load(Acquire);
                let packet = inp.clock.packet.load(Relaxed) as usize;
                inp.jb.pull(&mut inp.ring, &mut frames_in[..n], w.buffer as usize, packet, end, &w.stats);
                for (c, lane) in lanes_in.iter_mut().enumerate().take(inp.channels) {
                    for (o, f) in lane[..n].iter_mut().zip(&frames_in) {
                        *o = f[c];
                    }
                }
                (inp.channels, inp.pick.min(inp.channels - 1))
            }
            None => {
                lanes_in[0][..n].fill(0.0);
                (1, 0)
            }
        };
        rt.process_inputs(l, r, Some(Inputs::device(&lanes_in[..channels], n, pick)));
        program_volume(l, r, &mut prog, w.shared.program_gain(), prog_k);
        // a latency measurement plays its clicks instead of the mix and keeps the input
        if let Some(p) = probe.as_mut() {
            if p.command.is_some() {
                // Speech is a bounded input-only tap, not a latency probe:
                // it never mutes/overwrites the transport or feeds a take.
                p.capture_command(&lanes_in[pick][..n]);
            } else {
                for i in 0..n {
                    let s = p.signal.get(p.pos).copied().unwrap_or(0.0);
                    if let Some(c) = p.cap.get_mut(p.pos) {
                        *c = lanes_in[pick][i];
                    }
                    p.pos += 1;
                    l[i] = s;
                    r[i] = s;
                }
            }
        }
        if probe.as_ref().is_some_and(|p| p.done()) {
            if let Some(p) = probe.take() {
                let _ = w.back.push(p);
            }
        }
    };
    let mut renderer = worker::Renderer::start_with_workgroup(MAX_CALLBACK, health, worker::HUNG, period_frames, rate, workgroup, render)?;
    let on_err = move |e: cpal::Error| {
        // An xrun is a glitch, not a lost stream: cpal keeps it running (and may report it
        // from the audio thread), so it is only counted, lock-free, for the underrun meter.
        if is_xrun(&e) {
            xruns.add_underrun();
            return;
        }
        if let Ok(mut g) = err.lock() {
            *g = Some(e.to_string());
        }
    };
    macro_rules! stream {
        ($t:ty, $conv:expr) => {
            dev.build_output_stream(
                *sc,
                move |data: &mut [$t], info: &cpal::OutputCallbackInfo| {
                    // cpal leaves the WASAPI callback thread at normal priority
                    if cfg!(windows) && shared_clock {
                        wave_engine::pool::pro_audio_thread();
                    }
                    let frames = data.len() / ch;
                    let ts = info.timestamp();
                    let out_lat = frames_of(ts.playback.duration_since(ts.callback), rate);
                    let mut done = 0;
                    while done < frames {
                        let n = (frames - done).min(MAX_CALLBACK);
                        // after a crash or a hang: silence until the control thread opens a fresh
                        // stream with a fresh engine
                        let Some((l, r)) = renderer.block((n, out_lat, ts.callback.as_nanos() as f64)) else {
                            data[done * ch..].fill($conv(0.0));
                            return;
                        };
                        for (i, (&a, &b)) in l.iter().zip(r).enumerate() {
                            let base = (done + i) * ch;
                            data[base] = $conv(a);
                            if ch > 1 {
                                data[base + 1] = $conv(b);
                                for k in 2..ch {
                                    data[base + k] = $conv(0.0);
                                }
                            }
                        }
                        done += n;
                    }
                },
                on_err,
                None,
            )
        };
    }
    let s = match fmt {
        // Clipped at full scale like every fixed-point export: a float device would pass overs on to
        // the OS mixer, whose own limiter (WASAPI shared mode) hides distortion the bounce has.
        cpal::SampleFormat::F32 => stream!(f32, |x: f32| x.clamp(-1.0, 1.0)),
        cpal::SampleFormat::I16 => stream!(i16, |x: f32| (x.clamp(-1.0, 1.0) * 32767.0) as i16),
        cpal::SampleFormat::I32 => stream!(i32, |x: f32| (x.clamp(-1.0, 1.0) as f64 * 2147483647.0) as i32),
        cpal::SampleFormat::U16 => stream!(u16, |x: f32| ((x.clamp(-1.0, 1.0) * 32767.0) as i32 + 32768) as u16),
        f => return Err(format!("unsupported sample format {f:?}")),
    };
    s.map_err(|e| e.to_string())
}

struct InputCapture<S = Wide> {
    tx: rtrb::Producer<CaptureFrame<S>>,
    clock: Arc<InClock>,
    rate: u32,
    next: u64,
    expected_capture_ns: f64,
}

impl<S: Frame> InputCapture<S> {
    fn new(tx: rtrb::Producer<CaptureFrame<S>>, clock: Arc<InClock>, rate: u32) -> Self {
        Self { tx, clock, rate, next: 0, expected_capture_ns: f64::NAN }
    }

    fn push(&mut self, capture_ns: f64, samples: impl ExactSizeIterator<Item = S>) {
        let count = samples.len();
        if count == 0 {
            return;
        }
        if self.clock.wasapi {
            let ns_per_frame = 1e9 / f64::from(self.rate);
            if self.clock.discontinuity.swap(false, Relaxed) {
                // CPAL forwards WASAPI's discontinuity flag and QPC timestamp,
                // but not the device frame counter. Require a plausible forward
                // timestamp gap and ignore differences within clock rounding.
                let missing = ((capture_ns - self.expected_capture_ns) / ns_per_frame).round();
                if (2.0..=f64::from(self.rate)).contains(&missing) {
                    self.next += missing as u64;
                }
            }
            self.expected_capture_ns = capture_ns + count as f64 * ns_per_frame;
        }

        let start = self.next;
        let frames = count.min(self.tx.slots()) as u64;
        for (index, sample) in (start..start + frames).zip(samples) {
            let _ = self.tx.push(CaptureFrame { index, sample });
        }
        // WASAPI tracks capture positions even if the application ring was full.
        self.next += if self.clock.wasapi { count as u64 } else { frames };
        if frames > 0 {
            self.clock.publish(capture_ns, start, frames, self.rate);
        }
    }
}

fn build_input(
    dev: &cpal::Device,
    sc: &cpal::StreamConfig,
    fmt: cpal::SampleFormat,
    err: Arc<std::sync::Mutex<Option<String>>>,
    pick: usize,
    mut capture: InputCapture,
    stats: Arc<IoStats>,
) -> Result<cpal::Stream, String> {
    let ch = sc.channels as usize;
    let pick = pick.min(ch - 1);
    let rate = sc.sample_rate;
    let clock = capture.clock.clone();
    let on_err = move |e: cpal::Error| {
        if is_xrun(&e) {
            clock.capture_xrun(&stats);
            return;
        }
        if let Ok(mut g) = err.lock() {
            *g = Some(e.to_string());
        }
    };
    macro_rules! stream {
        ($t:ty, $conv:expr) => {
            dev.build_input_stream(
                *sc,
                move |data: &[$t], info: &cpal::InputCallbackInfo| {
                    if capture.clock.wasapi {
                        wave_engine::pool::pro_audio_thread();
                    }
                    let ts = info.timestamp();
                    capture.clock.lat.store(frames_of(ts.callback.duration_since(ts.capture), rate), Relaxed);
                    let ns = ts.capture.as_nanos();
                    let capture_ns = if capture.clock.wasapi && (ns == 0 || ns > ts.callback.as_nanos()) { f64::NAN } else { ns as f64 };
                    capture.push(
                        capture_ns,
                        data.chunks_exact(ch).map(|f| {
                            let mut w = Wide::ZERO;
                            for (o, x) in w.iter_mut().zip(f) {
                                *o = $conv(*x);
                            }
                            w[slot_of(pick)] = $conv(f[pick]);
                            w
                        }),
                    );
                },
                on_err,
                None,
            )
        };
    }
    let s = match fmt {
        cpal::SampleFormat::F32 => stream!(f32, |x: f32| x),
        cpal::SampleFormat::I16 => stream!(i16, |x: i16| x as f32 / 32768.0),
        cpal::SampleFormat::I32 => stream!(i32, |x: i32| x as f32 / 2147483648.0),
        cpal::SampleFormat::U16 => stream!(u16, |x: u16| (x as f32 - 32768.0) / 32768.0),
        f => return Err(format!("unsupported sample format {f:?}")),
    };
    s.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{retry_delay, same_streams};

    #[test]
    fn the_program_volume_glides_to_its_level_and_leaves_unity_untouched() {
        let k = 1.0 - (-1.0f32 / (0.010 * 48000.0)).exp();
        // unity, settled: the samples pass through bit-exact
        let (mut l, mut r) = (vec![0.5f32; 256], vec![-0.25f32; 256]);
        let mut cur = 1.0;
        program_volume(&mut l, &mut r, &mut cur, 1.0, k);
        assert!(l.iter().all(|&x| x == 0.5) && r.iter().all(|&x| x == -0.25));
        // turned down to silence: no jump at the first frame, silent after ~100 ms
        let mut first = None;
        for _ in 0..20 {
            let (mut l, mut r) = (vec![1f32; 256], vec![1f32; 256]);
            program_volume(&mut l, &mut r, &mut cur, 0.0, k);
            first.get_or_insert(l[0]);
        }
        assert!(first.unwrap() > 0.99, "the first frame does not click: {first:?}");
        let (mut l, mut r) = (vec![1f32; 256], vec![1f32; 256]);
        program_volume(&mut l, &mut r, &mut cur, 0.0, k);
        assert!(l.iter().chain(r.iter()).all(|&x| x.abs() < 1e-4), "silent: {}", l[255]);
    }

    #[test]
    fn auto_coreaudio_keeps_each_independent_devices_native_rate() {
        assert_eq!(capture_rate("CoreAudio", false, 48_000, 44_100), 48_000);
        assert_eq!(capture_rate("CoreAudio", false, 44_100, 48_000), 44_100);
        assert_eq!(capture_rate("CoreAudio", true, 48_000, 44_100), 44_100);
        assert_eq!(capture_rate("WASAPI", false, 48_000, 44_100), 44_100);
        assert_eq!(capture_rate("ASIO", false, 48_000, 44_100), 44_100);
    }

    #[test]
    fn mixed_rate_input_latency_uses_output_frame_units() {
        let clock = InClock::new("CoreAudio");
        let origin = 1.0e12;
        clock.publish(origin, 0, 480, 48_000);
        clock.lat.store(480, Relaxed);
        let mut est = Estimator::new(44_100);
        // At 20ms the input position 480 is 10ms old: exactly 441 output frames.
        let m = est.step(441, 512, origin + 20_000_000.0, Some(&clock), Some(480.0), 480);
        assert_eq!(m.take, Some(882));
        est.restart();
        let m = est.step(441, 512, f64::NAN, Some(&clock), Some(480.0), 480);
        assert_eq!(m.take, Some(1323), "fallback converts arrival delay AND jitter backlog");
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "read-only hardware enumeration, needs current physical CoreAudio devices"]
    fn coreaudio_auto_detects_native_default_rates_without_opening_mic() {
        let host = cpal::default_host();
        let input = host.default_input_device().expect("connected default input");
        let output = host.default_output_device().expect("connected default output");
        let native = input.default_input_config().unwrap().sample_rate();
        let out = output.default_output_config().unwrap().sample_rate();
        let same = input.id().ok().is_some_and(|i| output.id().ok() == Some(i));
        let chosen = capture_rate(host.id().name(), same, native, out);
        println!("Auto input {chosen} Hz; native input {native} Hz, output {out} Hz, same device: {same}");
        if !same {
            assert_eq!(chosen, native);
        }
        assert!(input.supported_input_configs().unwrap().any(|r| r.min_sample_rate() <= chosen && r.max_sample_rate() >= chosen));
    }

    /// The same constructor used when an owner enables a physical mic, but DO NOT PLAY:
    /// CoreAudio initializes a paused unit, so zero capture frames may arrive.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "physical input must be connected; initializes paused stream, does not record"]
    fn coreaudio_auto_constructs_paused_native_input_without_capture() {
        let host = cpal::default_host();
        let input = host.default_input_device().expect("connected default input");
        let output = host.default_output_device().expect("connected default output");
        let native = input.default_input_config().unwrap().sample_rate();
        let out = output.default_output_config().unwrap().sample_rate();
        let out_id = output.id().ok();
        let opened = build_device_input(
            &input,
            &AudioConfig::default(),
            out,
            cpal::BufferSize::Default,
            Arc::new(std::sync::Mutex::new(None)),
            Arc::new(IoStats::default()),
            host.id().name(),
            out_id.as_ref(),
        )
        .expect("Auto should construct the actual hardware input at its own supported rate");
        assert_eq!(opened.rate, native);
        assert!(opened.channels > 0);
        std::thread::sleep(std::time::Duration::from_millis(100));
        let frames = opened.side.clock.end.load(Acquire);
        assert_eq!(frames, 0, "paused stream must never deliver capture frames");
        println!(
            "Paused input constructor succeeded at {} Hz -> {} Hz output, {} channels, {} captured frames",
            opened.rate, out, opened.channels, frames
        );
        drop(opened);
    }

    #[test]
    fn round_trip_adds_both_directions_and_the_backlog() {
        // 10 ms out + 256 frames waiting + 5 ms in at 48 kHz
        assert_eq!(round_trip(480, 256, 240, 512), 976);
        // a host without timestamps: one buffer each way
        assert_eq!(round_trip(0, 0, 0, 512), 1024);
        assert_eq!(frames_of(std::time::Duration::from_millis(10), 48000), 480);
    }

    /// A duplex device in continuous time: the output calls back every `out_period` frames
    /// and is heard `out_lat` frames after each callback; the input (its own clock, `ppm`
    /// off) captures packets of `in_packet` frames and delivers each `in_delay_ms` (+ up to
    /// `jitter_ms` at random, in order) after its last frame, from `in_start_s` on (negative
    /// = already running). The input plays `signal(frame)`, or, with `signal` = None, a click
    /// exactly when output frame `click` is heard.
    #[derive(Clone)]
    struct Sim {
        out_period: usize,
        out_lat: u32,
        in_packet: usize,
        in_delay_ms: f64,
        jitter_ms: f64,
        in_start_s: f64,
        ppm: f64,
        click: usize,
        secs: f64,
        signal: Option<fn(f64) -> f32>,
        /// Packets discarded by the driver, which flags the next packet.
        dropped_packets: std::ops::Range<usize>,
        /// The jitter buffer CoreAudio gets, else the one of WASAPI.
        core_audio: bool,
    }

    impl Default for Sim {
        fn default() -> Self {
            Self {
                out_period: 512,
                out_lat: 1100,
                in_packet: 480,
                in_delay_ms: 1.0,
                jitter_ms: 0.0,
                in_start_s: -2.0,
                ppm: 0.0,
                click: 48000,
                secs: 3.0,
                signal: None,
                dropped_packets: 0..0,
                core_audio: false,
            }
        }
    }

    struct Run {
        /// Round trips the estimator reported for real input.
        takes: Vec<u32>,
        /// The one reported in the callback that consumed the click, and the true one.
        at_click: Option<u32>,
        truth: Option<u32>,
        /// Everything the output consumed from the input (what a take records).
        input: Vec<f32>,
        stats: IoStats,
    }

    const RATE: u32 = 48000;
    const MS1: f64 = RATE as f64 / 1000.0;

    fn simulate(s: &Sim) -> Run {
        let base = 1.0e12; // a QPC-like instant, far from zero
        let rate = RATE as f64;
        let in_rate = rate * (1.0 + s.ppm * 1e-6);
        let t_out = |j: usize| base + (j * s.out_period) as f64 * 1e9 / rate;
        let in_start = base + s.in_start_s * 1e9;
        // when the click (output frame `click`) is heard, and which input frame captures it
        let jc = s.click / s.out_period;
        let heard = t_out(jc) + (s.out_lat as f64 + (s.click - jc * s.out_period) as f64) * 1e9 / rate;
        let q_click = ((heard - in_start) * in_rate / 1e9).round() as i64;
        let (tx, rx) = rtrb::RingBuffer::new(RATE as usize);
        let jb = if s.core_audio { JitterBuf::core_audio(RATE, s.ppm == 0.0) } else { JitterBuf::new(RATE, 2) };
        let mut side = InputSide { ring: rx, clock: Arc::new(InClock::new("wasapi")), jb, channels: 1, pick: 0 };
        let mut capture = InputCapture::new(tx, side.clock.clone(), RATE);
        let mut est = Estimator::new(RATE);
        let stats = IoStats::default();
        // a running input: the stream holds only what arrives after the output starts
        let mut packet = if s.in_start_s < 0.0 { ((base - in_start) * in_rate / 1e9) as usize / s.in_packet } else { 0 };
        let mut seed = 0x1234_5678u32;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f64 / u32::MAX as f64
        };
        let mut last_delivery = 0.0f64;
        let mut next_delivery = f64::NAN;
        let mut il = vec![0f32; s.out_period];
        let mut wide = vec![Wide::ZERO; s.out_period];
        let mut run = Run { takes: vec![], at_click: None, truth: None, input: vec![], stats: IoStats::default() };
        for j in 0..(s.secs * rate) as usize / s.out_period {
            let now = t_out(j);
            // deliver every packet whose input callback came before this output callback
            loop {
                let cap = in_start + (packet * s.in_packet) as f64 * 1e9 / in_rate;
                if next_delivery.is_nan() {
                    let d = cap + s.in_packet as f64 * 1e9 / in_rate + s.in_delay_ms * 1e6 + s.jitter_ms * 1e6 * rnd();
                    next_delivery = d.max(last_delivery);
                }
                if next_delivery > now {
                    break;
                }
                last_delivery = next_delivery;
                next_delivery = f64::NAN;
                if !s.dropped_packets.contains(&packet) {
                    if !s.dropped_packets.is_empty() && packet == s.dropped_packets.end {
                        capture.clock.capture_xrun(&stats);
                    }
                    // the signal on one channel of a wide frame, its opposite on another
                    let samples = (packet * s.in_packet..(packet + 1) * s.in_packet).map(|q| {
                        let v = match s.signal {
                            Some(f) => f(q as f64 / in_rate),
                            None if q as i64 == q_click => 1.0,
                            None => 0.0,
                        };
                        let mut w = Wide::ZERO;
                        (w[0], w[7]) = (v, -v);
                        w
                    });
                    capture.push(cap, samples);
                }
                packet += 1;
            }
            let end = side.clock.end.load(Acquire);
            let (pos, backlog) = (side.jb.pos(), side.jb.fill(end) as u32);
            let m = est.step(s.out_lat, s.out_period as u32, now, Some(&side.clock), pos, backlog);
            if let Some(t) = m.take {
                run.takes.push(t);
            }
            side.jb.pull(&mut side.ring, &mut wide, s.out_period, s.in_packet, end, &stats);
            assert!(wide.iter().all(|w| w[7] == -w[0] && w[3] == 0.0), "every channel stays in step and to itself");
            il.iter_mut().zip(&wide).for_each(|(o, w)| *o = w[0]);
            if s.signal.is_none() {
                if let Some((i, v)) = il.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())) {
                    if v.abs() > 0.5 {
                        run.truth = Some((j * s.out_period + i - s.click) as u32);
                        run.at_click = m.take;
                    }
                }
            }
            run.input.extend_from_slice(&il);
        }
        run.stats = stats;
        run
    }

    fn mean(v: &[u32]) -> f64 {
        v.iter().map(|x| *x as f64).sum::<f64>() / v.len() as f64
    }

    fn assert_aligned(r: &Run, what: &str) {
        let (at, truth) = (r.at_click.expect("a round trip was measured"), r.truth.expect("the click came back"));
        assert!((at as f64 - truth as f64).abs() <= MS1, "{what}: measured {at}, true {truth}");
    }

    #[test]
    fn round_trip_of_a_running_input_matches_where_the_click_comes_back() {
        let r = simulate(&Sim::default());
        assert_aligned(&r, "running");
        let truth = r.truth.unwrap() as f64;
        assert!((mean(&r.takes) - truth).abs() <= MS1, "take mean {} vs {truth}", mean(&r.takes));
    }

    #[test]
    fn an_input_opened_at_the_take_start_measures_right_from_its_first_frame() {
        // the output runs; the input opens 0.4 s later (punch-in / arming with monitoring
        // off). Only real input is measured, so nothing from before it ran skews the take.
        let r = simulate(&Sim { in_start_s: 0.4, click: 40000, ..Sim::default() });
        assert_aligned(&r, "opened late");
        let truth = r.truth.unwrap() as f64;
        let worst = r.takes.iter().map(|t| (*t as f64 - truth).abs()).fold(0.0, f64::max);
        assert!(worst <= MS1, "a sample is {worst} frames off");
    }

    #[test]
    fn different_input_and_output_devices_are_measured_per_callback() {
        // a separate input device: its own clock (+-200 ppm), other packets, its own delay
        for (ppm, packet) in [(200.0, 128), (-200.0, 441), (0.0, 1024)] {
            let r = simulate(&Sim {
                out_lat: 2400,
                in_packet: packet,
                in_delay_ms: 4.0,
                jitter_ms: 2.0,
                in_start_s: -1.0,
                ppm,
                click: 100_000,
                ..Sim::default()
            });
            assert_aligned(&r, &format!("ppm {ppm} packet {packet}"));
        }
    }

    fn sine(t: f64) -> f32 {
        (0.5 * (std::f64::consts::TAU * 440.0 * t).sin()) as f32
    }

    /// Longest run of exact zeros and largest sample-to-sample jump after the jitter
    /// buffer first started playing.
    fn damage(x: &[f32]) -> (usize, f32) {
        let start = x.iter().position(|v| *v != 0.0).unwrap_or(x.len());
        let x = &x[start..];
        let (mut run, mut longest) = (0, 0);
        for v in x {
            run = if *v == 0.0 { run + 1 } else { 0 };
            longest = longest.max(run);
        }
        let jump = x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        (longest, jump)
    }

    /// 0.5 * 2 pi * 440 / 48000: the largest step of the clean sine.
    const CLEAN_STEP: f32 = 0.0288;

    #[test]
    fn late_480_frame_input_periods_against_512_frame_callbacks_leave_no_zeros_in_the_take() {
        // the owner's take: WASAPI input periods of 480 frames arriving irregularly (up to
        // 6 ms late) against 512-frame output callbacks used to put ~477 zeros into the take
        // several times a second
        let r = simulate(&Sim { jitter_ms: 6.0, secs: 8.0, signal: Some(sine), ..Sim::default() });
        let (zeros, jump) = damage(&r.input);
        assert!(zeros < 2, "a run of {zeros} zeros in the take");
        assert!(jump <= CLEAN_STEP * 1.02, "a jump of {jump} (clean sine: {CLEAN_STEP})");
        assert_eq!(r.stats.underruns.load(Relaxed), 0);
        assert_eq!(r.stats.overruns.load(Relaxed), 0);
    }

    #[test]
    fn wasapi_capture_has_room_for_multiple_device_periods() {
        use cpal::BufferSize::{Default, Fixed};
        assert_eq!(capture_buffer_size("WASAPI", Default, 48000), Fixed(2400));
        assert_eq!(capture_buffer_size("WASAPI", Fixed(128), 44100), Fixed(2205));
        assert_eq!(capture_buffer_size("WASAPI", Fixed(4096), 48000), Fixed(4096));
        assert_eq!(capture_buffer_size("CoreAudio", Fixed(128), 48000), Fixed(128));
    }

    fn record_simulated_input(s: &Sim, input: &[f32]) -> Vec<f32> {
        use wave_engine::{sources::Audio, ClipKind, NoPlugins, Project};

        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(Project::empty(), Arc::new(NoPlugins));
        engine.save(&dir.path().join("dropout.wave")).unwrap();
        let mut rt = engine.create_rt(RATE as f32, s.out_period);
        engine.set_transport(None, Some(false), Some(true), None);
        engine.play(0.0);
        let (mut l, mut r_out) = (vec![0.0; s.out_period], vec![0.0; s.out_period]);
        for block in input.chunks_exact(s.out_period) {
            rt.process(&mut l, &mut r_out, Some((block, block)));
        }
        engine.stop().unwrap();

        let project = engine.project();
        let take = project.clips.iter().find(|clip| clip.kind == ClipKind::Audio).expect("recorded take");
        let source = project.sources.iter().find(|source| source.id == take.source).unwrap();
        let wav = Audio::load(std::path::Path::new(&source.path)).unwrap();
        wav.content().as_chunks::<2>().0.iter().map(|frame| frame[0]).collect()
    }

    #[test]
    fn a_driver_dropout_is_counted_and_declicked_even_when_the_input_ring_never_runs_dry() {
        let s = Sim { dropped_packets: 251..252, signal: Some(sine), ..Sim::default() };
        let r = simulate(&s);
        let recorded = record_simulated_input(&s, &r.input);
        let (zeros, jump) = damage(&recorded);
        assert!((280..=300).contains(&zeros), "the gap between the two fades is {zeros} frames");
        assert!(jump <= CLEAN_STEP + 1.0 / 96.0, "a hard jump of {jump}");
        assert_eq!(r.stats.underruns.load(Relaxed), 0, "the jitter buffer still had samples");
        assert_eq!(r.stats.overruns.load(Relaxed), 0);
        assert_eq!(r.stats.capture_xruns.load(Relaxed), 1);
    }

    #[test]
    fn missing_wasapi_packets_preserve_the_timing_of_the_rest_of_the_wav() {
        fn markers(t: f64) -> f32 {
            let frame = (t * f64::from(RATE)).round() as usize;
            if (105_600..105_608).contains(&frame) || (153_600..153_608).contains(&frame) {
                0.9
            } else {
                0.0
            }
        }
        let distance = |s: &Sim, r: &Run| {
            let recorded = record_simulated_input(s, &r.input);
            let first = recorded.iter().position(|&sample| sample > 0.45).unwrap();
            let second = (first + RATE as usize / 2..recorded.len()).find(|&i| recorded[i] > 0.45).unwrap();
            second - first
        };
        let s = Sim { signal: Some(markers), ..Sim::default() };
        let clean = distance(&s, &simulate(&s));
        // One packet fits within the jitter buffer; ten force an underrun. Silence
        // already rendered during that underrun must not be inserted a second time.
        for (last, underrun) in [(252, false), (261, true)] {
            let s = Sim { dropped_packets: 251..last, ..s };
            let r = simulate(&s);
            let actual = distance(&s, &r);
            assert!(actual.abs_diff(clean) <= 4, "{} dropped packets: marker distance {actual}, expected {clean}", last - 251);
            assert_eq!(r.stats.capture_xruns.load(Relaxed), 1);
            assert_eq!(r.stats.underruns.load(Relaxed) > 0, underrun);
        }
    }

    #[test]
    fn an_overload_without_a_wasapi_timestamp_gap_leaves_input_bit_exact() {
        let stats = IoStats::default();
        for (host, second_ns, counted) in [
            ("CoreAudio", 1_020_000_000.0, 0),
            ("ASIO", 1_020_000_000.0, 0),
            ("WASAPI", 1_010_000_000.0, 1),
            ("WASAPI", f64::NAN, 1),
            ("WASAPI", 999_000_000.0, 1),
            ("WASAPI", 3_000_000_000.0, 1),
        ] {
            let clock = Arc::new(InClock::new(host));
            let (tx, mut rx) = rtrb::RingBuffer::new(960);
            let mut capture = InputCapture::new(tx, clock.clone(), RATE);
            let samples: Vec<f32> = (0..960).map(|i| sine(i as f64 / f64::from(RATE))).collect();
            capture.push(1_000_000_000.0, samples[..480].iter().copied());
            stats.reset();
            clock.capture_xrun(&stats);
            capture.push(second_ns, samples[480..].iter().copied());
            for (index, sample) in samples.into_iter().enumerate() {
                let frame = rx.pop().unwrap();
                assert_eq!(frame.index, index as u64, "{host} {second_ns}");
                assert_eq!(frame.sample.to_bits(), sample.to_bits(), "{host} {second_ns} {index}");
            }
            assert_eq!(stats.capture_xruns.load(Relaxed), counted);
        }
    }

    #[test]
    fn a_separate_input_clock_200_ppm_off_is_followed_without_discontinuities() {
        for ppm in [200.0, -200.0] {
            let r = simulate(&Sim { jitter_ms: 4.0, ppm, secs: 40.0, signal: Some(sine), ..Sim::default() });
            let (zeros, jump) = damage(&r.input);
            assert!(zeros < 2, "ppm {ppm}: a run of {zeros} zeros");
            assert!(jump <= CLEAN_STEP * 1.02, "ppm {ppm}: a jump of {jump} (clean sine: {CLEAN_STEP})");
            assert_eq!(r.stats.underruns.load(Relaxed), 0, "ppm {ppm}: underruns");
            assert_eq!(r.stats.overruns.load(Relaxed), 0, "ppm {ppm}: overruns");
            let seen = f32::from_bits(r.stats.drift_ppm.load(Relaxed)) as f64;
            assert!((seen - ppm).abs() < 40.0, "drift measured {seen} ppm, really {ppm}");
        }
    }

    /// CoreAudio at the buffers one records with: the sound of the microphone waits as short as it
    /// can, on one device or two (each on its own clock), and never runs dry.
    #[test]
    fn core_audio_keeps_the_microphone_close_behind_without_dropouts() {
        for (buffer, most_ms) in [(64, 8.0), (128, 14.0), (256, 26.0)] {
            for (ppm, jitter_ms) in [(0.0, 0.1), (100.0, 0.3), (-100.0, 0.3), (0.0, 0.4)] {
                let base = Sim {
                    out_period: buffer,
                    in_packet: buffer,
                    out_lat: buffer as u32,
                    in_delay_ms: 0.05,
                    jitter_ms,
                    ppm,
                    click: 400_000,
                    secs: 12.0,
                    core_audio: true,
                    ..Sim::default()
                };
                let new = simulate(&base);
                let old = simulate(&Sim { core_audio: false, ..base.clone() });
                let ms = |r: &Run| r.truth.unwrap() as f64 / MS1;
                println!(
                    "buffer {buffer}, {ppm:+} ppm, {jitter_ms} ms late: {:.1} ms from microphone to output (was {:.1})",
                    ms(&new),
                    ms(&old)
                );
                assert!(ms(&new) <= most_ms && ms(&new) <= ms(&old), "buffer {buffer}: {} ms", ms(&new));
                let r = simulate(&Sim { signal: Some(sine), secs: 60.0, ..base });
                let (zeros, jump) = damage(&r.input);
                assert_eq!(r.stats.underruns.load(Relaxed), 0, "buffer {buffer} ppm {ppm} late {jitter_ms}");
                assert!(zeros < 2 && jump <= CLEAN_STEP * 1.02, "buffer {buffer} ppm {ppm}: {zeros} zeros, jump {jump}");
            }
        }
    }

    #[test]
    fn an_input_that_stalls_fades_out_and_back_in_and_is_counted() {
        // packets stop for 100 ms: a counted gap, faded, never a hard jump
        let mut s = Sim { secs: 3.0, signal: Some(sine), ..Sim::default() };
        s.jitter_ms = 0.0;
        let (mut tx, rx) = rtrb::RingBuffer::new(RATE as usize);
        let mut jb = JitterBuf::new(RATE, 2);
        let stats = IoStats::default();
        let mut ring = rx;
        let (mut out, mut o, mut q, mut queued) = (vec![], vec![0f32; 512], 0usize, 0);
        for j in 0..250 {
            let due = (j + 1) * 512 + 1000;
            let stalled = (100..110).contains(&j);
            while !stalled && q + 480 <= due {
                for i in 0..480 {
                    let v = sine((q + i) as f64 / RATE as f64);
                    tx.push(CaptureFrame { index: queued, sample: v }).unwrap();
                    queued += 1;
                }
                q += 480;
            }
            if stalled {
                q = due; // the frames captured meanwhile never arrive
            }
            jb.pull(&mut ring, &mut o, 512, 480, queued, &stats);
            out.extend_from_slice(&o);
        }
        assert!(stats.underruns.load(Relaxed) >= 1, "the stall is counted");
        let start = out.iter().position(|v| *v != 0.0).unwrap();
        let jump = out[start..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        // fades are 2 ms (96 frames): at most 0.5/96 per sample on top of the sine
        assert!(jump <= CLEAN_STEP + 0.5 / 96.0 + 1e-3, "a hard jump of {jump}");
        let _ = s;
    }

    #[test]
    fn the_offset_moves_the_alignment_and_never_goes_negative() {
        assert_eq!(with_offset(1000, 2.5, 48000), 1120);
        assert_eq!(with_offset(1000, -2.5, 48000), 880);
        assert_eq!(with_offset(100, -50.0, 48000), 0);
    }

    #[test]
    fn only_the_offset_changing_does_not_restart_the_streams() {
        let a = AudioConfig { output: Some("Speakers".into()), ..Default::default() };
        let b = AudioConfig { rec_offset_ms: Some(3.0), ..a.clone() };
        assert!(same_streams(&a, &b));
        assert!(!same_streams(&a, &AudioConfig { buffer_size: Some(256), ..b }));
    }

    #[test]
    fn settings_saved_before_input_channels_still_load() {
        let c: AudioConfig = serde_json::from_str(r#"{"host":"","output":null,"input":null,"sampleRate":null,"bufferSize":null}"#).unwrap();
        assert_eq!(c.input_channel, None);
        assert_eq!(c.rec_offset_ms, None);
    }

    #[test]
    fn absent_focusrite_blocks_any_asio_open_that_could_probe_it() {
        let drivers = vec!["Other ASIO".into(), asio::FOCUSRITE_USB.into()];
        let cfg = AudioConfig { host: "asio".into(), output: Some(asio::FOCUSRITE_USB.into()), ..Default::default() };
        for present in [Some(false), None] {
            let status = check_asio_output(&cfg, &drivers, || present).unwrap();
            assert_eq!(status.config, cfg);
            assert_eq!(status.unavailable_output.as_deref(), Some(asio::FOCUSRITE_USB));
            assert!(!status.running);
        }
        assert!(check_asio_output(&cfg, &drivers, || Some(true)).is_none());
        let default = AudioConfig { output: None, ..cfg.clone() };
        assert!(check_asio_output(&default, &drivers, || Some(false)).is_some());
        let other = AudioConfig { output: Some("Other ASIO".into()), ..cfg };
        assert!(check_asio_output(&other, &drivers, || Some(false)).is_some());
        assert!(check_asio_output(&other, &["Other ASIO".into()], || unreachable!()).is_none());
    }

    #[test]
    fn missing_registered_driver_is_reported_with_its_name() {
        let cfg = AudioConfig { host: "asio".into(), output: Some("Removed ASIO".into()), ..Default::default() };
        let status = check_asio_output(&cfg, &["Other ASIO".into()], || unreachable!()).unwrap();
        assert_eq!(serde_json::to_value(status).unwrap()["unavailableOutput"], "Removed ASIO");
    }

    #[cfg(all(windows, feature = "asio"))]
    #[test]
    fn disconnected_focusrite_stays_selected_without_opening_an_asio_stream() {
        // The CI runner has no Focusrite. On a machine with one attached this
        // test must never start or stop that real driver.
        if asio::focusrite_usb_present() == Some(true) {
            return;
        }
        let engine = Engine::new(wave_engine::Project::empty(), Arc::new(wave_engine::NoPlugins));
        use crate::control::WATCH;
        let (tx, rx) = std::sync::mpsc::channel();
        let audio = AudioIo::spawn_watched(engine, move |status| tx.send(status.clone()).unwrap());
        let cfg = AudioConfig { host: "asio".into(), output: Some(asio::FOCUSRITE_USB.into()), ..Default::default() };
        let status = audio.start(cfg.clone());
        assert_eq!(status.config, cfg);
        assert!(!status.running);
        assert_eq!(status.unavailable_output.as_deref(), Some(asio::FOCUSRITE_USB));
        assert!(rx.try_recv().is_ok());
        assert_eq!(devices("asio").outputs, asio::driver_names());
        assert_eq!(audio.set_input(true).unavailable_output, status.unavailable_output);
        assert!(rx.recv_timeout(WATCH + WATCH).is_err());
        assert_eq!(audio.status().restarts, 0);
    }

    #[test]
    fn only_output_errors_and_crashes_kill_the_output() {
        let health = worker::Health::new();
        assert_eq!(output_failure(&health, None), None);
        assert_eq!(
            output_failure(&health, Some("The requested device is no longer available")).as_deref(),
            Some("The requested device is no longer available")
        );
    }

    #[test]
    fn an_xrun_is_counted_not_a_lost_stream() {
        // the driver's xrun goes to the underrun meter; it must not reopen the device
        assert!(is_xrun(&cpal::Error::from(cpal::ErrorKind::Xrun)));
        assert!(!is_xrun(&cpal::Error::from(cpal::ErrorKind::DeviceNotAvailable)));
        assert!(!is_xrun(&cpal::Error::from(cpal::ErrorKind::BackendError)));
    }

    #[test]
    fn reopening_backs_off_up_to_30_s() {
        let d: Vec<u64> = (0..8).map(|n| retry_delay(n).as_secs()).collect();
        assert_eq!(d, vec![1, 2, 4, 8, 16, 30, 30, 30]);
    }

    #[test]
    fn restarts_are_reported_in_camel_case() {
        let v = serde_json::to_value(AudioStatus { restarts: 2, ..Default::default() }).unwrap();
        assert_eq!(v["restarts"], 2);
        // not known until an output is open
        assert_eq!(v["outputBluetooth"], serde_json::Value::Null);
    }
}
