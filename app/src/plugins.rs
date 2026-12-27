//! Plugin hosting glue: the engine's `PluginFactory` for every hosted format (VST3
//! everywhere, LV2 on Linux), per-effect and per-instrument-channel handles (by id: effect
//! and channel ids never collide), scanning, editors.
//!
//! Threading: VST3 instantiate/params/state block on a UI-thread job, so they are only
//! ever reached from async commands or worker threads â€” never from the UI thread itself.
//! LV2 work runs on the calling thread.

use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine as _;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::Manager;
use wave_engine::{Id, Instrument, PluginFactory, PluginRef, Processor};

/// A live hosted effect's non-real-time side.
#[derive(Clone)]
enum Handle {
    Vst3(wave_vst3::Vst3Handle),
    Clap(wave_clap::ClapHandle),
    Lv2(wave_lv2::Lv2Handle),
    /// Any format, running in a plugin host process of its own ("Run in a separate process").
    Isolated(wave_plugin_sandbox::Host),
}

impl Handle {
    fn params(&self) -> Result<Vec<ParamInfo>, String> {
        Ok(match self {
            Handle::Vst3(h) => h.params().into_iter().map(ParamInfo::Vst3).collect(),
            Handle::Clap(h) => h.params().into_iter().map(ParamInfo::Clap).collect(),
            Handle::Lv2(h) => h.params().into_iter().map(ParamInfo::Lv2).collect(),
            Handle::Isolated(h) => match h.params()? {
                serde_json::Value::Array(list) => list.into_iter().filter_map(IsolatedParam::of).map(ParamInfo::Isolated).collect(),
                _ => Vec::new(),
            },
        })
    }
    fn set_param(&self, id: u32, v: f64) -> Result<(), String> {
        match self {
            Handle::Vst3(h) => h.set_param(id, v).map_err(|e| e.to_string()),
            Handle::Clap(h) => h.set_param(id, v).map_err(|e| e.to_string()),
            Handle::Lv2(h) => h.set_param(id, v),
            Handle::Isolated(h) => h.set_param(id, v),
        }
    }
    fn state(&self) -> Result<Vec<u8>, String> {
        match self {
            Handle::Vst3(h) => h.get_state().map_err(|e| e.to_string()),
            Handle::Clap(h) => h.get_state().map_err(|e| e.to_string()),
            Handle::Lv2(h) => h.get_state(),
            Handle::Isolated(h) => h.state(),
        }
    }
    fn latency(&self) -> usize {
        match self {
            Handle::Vst3(h) => h.latency(),
            Handle::Clap(h) => h.latency(),
            Handle::Lv2(h) => h.latency(),
            Handle::Isolated(h) => h.latency(),
        }
    }
}

/// A parameter of a plugin in its own process: the format host's JSON as it came over the
/// control channel (the same shape `plugin_params` shows for that format in-process).
#[derive(Debug, Clone)]
pub struct IsolatedParam {
    pub id: u32,
    pub name: String,
    json: serde_json::Value,
}

impl IsolatedParam {
    fn of(json: serde_json::Value) -> Option<Self> {
        let id = u32::try_from(json.get("id")?.as_u64()?).ok()?;
        let name = json.get("name").and_then(|n| n.as_str()).unwrap_or_default().to_owned();
        Some(Self { id, name, json })
    }
}

impl Serialize for IsolatedParam {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.json.serialize(s)
    }
}

/// The prefix of the error a slot shows when its plugin's own process stopped (crashed, or
/// hung and was stopped): the UI offers **Reload plugin** on it.
pub const PLUGIN_STOPPED: &str = "PLUGIN_STOPPED: ";

/// One parameter of a hosted plugin as `plugin_params` reports it: `{id, name, value,
/// display, def}` for every format (values normalized 0..1); LV2 adds the port's real
/// range and kind (`symbol, real, min, max, unit, steps, toggle, integer, log, options`).
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum ParamInfo {
    Vst3(wave_vst3::ParamInfo),
    Clap(wave_clap::ParamInfo),
    Lv2(wave_lv2::ParamInfo),
    Isolated(IsolatedParam),
}

impl ParamInfo {
    pub fn id(&self) -> u32 {
        match self {
            ParamInfo::Vst3(p) => p.id,
            ParamInfo::Clap(p) => p.id,
            ParamInfo::Lv2(p) => p.id,
            ParamInfo::Isolated(p) => p.id,
        }
    }
    pub fn name(&self) -> &str {
        match self {
            ParamInfo::Vst3(p) => &p.name,
            ParamInfo::Clap(p) => &p.name,
            ParamInfo::Lv2(p) => &p.name,
            ParamInfo::Isolated(p) => &p.name,
        }
    }
}

/// One installed effect, as `plugin_scan` lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanEntry {
    /// `vst3` or `lv2`.
    pub format: String,
    pub path: String,
    /// VST3 class id, LV2 plugin URI.
    pub cid: String,
    pub name: String,
    pub vendor: String,
    pub category: String,
    /// Why it cannot be used here (LV2: a host feature it needs); absent when it can.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unsupported: Option<String>,
}

/// What `plugin_scan` returns: the effects, the instruments, and per format why it is
/// unavailable here.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub plugins: Vec<ScanEntry>,
    /// Plugin instruments for the Channel Rack (VST3).
    pub instruments: Vec<ScanEntry>,
    /// Format â†’ the sentence explaining why it is not available (LV2 without liblilv).
    pub unavailable: HashMap<String, String>,
    pub problems: Vec<wave_plugin_scan::ScanProblem>,
}

#[derive(Debug, Deserialize)]
pub struct ScanRetry {
    pub format: String,
    pub path: std::path::PathBuf,
}

/// Tells the VST3 scan where the plugins that ship with StinStudio are (`plugins/` among the app's
/// resources: StinStudio Demo Synth). `resource_dir`: the app's, when a Tauri app runs; otherwise
/// (the CLI on a file) next to the executable, or the Linux packages' `/usr/lib/StinStudio`.
pub fn register_bundled(resource_dir: Option<std::path::PathBuf>) {
    let dirs: Vec<std::path::PathBuf> = match resource_dir {
        Some(dir) => vec![dir],
        None => std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
            .map(|dir| vec![dir.clone(), dir.join("..").join("lib").join("StinStudio")])
            .unwrap_or_default(),
    };
    for dir in dirs {
        let plugins = dir.join("plugins");
        point_bundled_data(&plugins);
        wave_vst3::add_bundled_dir(plugins);
    }
}

/// Bundled plugins whose factory sounds sit beside them in `plugins/`, and the variable each
/// reads to find them (scripts/bundled-plugins.json `data`). Surge XT otherwise looks only in
/// /Library/Application Support/Surge XT, which the app never installs: without this it opens
/// with no patches or wavetables. A folder the person set themselves is kept.
const BUNDLED_DATA: &[(&str, &str)] = &[("Surge XT Data", "SURGE_DATA_HOME")];

fn point_bundled_data(plugins: &std::path::Path) {
    for (folder, var) in BUNDLED_DATA {
        let data = plugins.join(folder);
        if data.is_dir() && std::env::var_os(var).is_none() {
            // before any plugin loads; plugin hosts started later inherit it
            std::env::set_var(var, &data);
        }
    }
}

/// The error of a plugin that has no window of its own (StinStudio Demo Synth): the UI matches its
/// prefix (`wave_engine::errors::ERR_NO_EDITOR`, pinned by `src/ui_prefixes_tests.rs`).
pub const NO_EDITOR: &str = "NO_EDITOR: this plugin has no window of its own; its parameters are listed below";

/// A question about a plugin's window in another process: answered at once by a healthy host.
pub const WINDOW_CALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);
/// Opening it: the plugin builds its interface, which can take a while the first time.
pub const WINDOW_OPEN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

pub(crate) fn vst3_editor_error(e: wave_vst3::Vst3Error) -> String {
    match e {
        // the UI recognises this one: it turns the button into a note instead of an error
        wave_vst3::Vst3Error::NoEditor => NO_EDITOR.to_string(),
        e => e.to_string(),
    }
}

pub(crate) fn clap_editor_error(e: wave_clap::ClapError) -> String {
    match e {
        wave_clap::ClapError::NoEditor => NO_EDITOR.to_string(),
        e => e.to_string(),
    }
}

pub struct Plugins {
    handles: Mutex<HashMap<Id, Handle>>,
    /// Plugins that hung on the audio thread: not made again until the user switches them on.
    abandoned: Mutex<std::collections::HashSet<Id>>,
    known: Mutex<Option<ScanResult>>,
    /// This session's live plugins, mirrored into the marker file (`live_loaded`).
    live: Mutex<HashMap<Id, CrashSuspect>>,
    /// Plugins still live when the last session ended: the suspects of a crash (a session
    /// that exits normally leaves the marker file empty).
    crash_suspects: Mutex<Vec<CrashSuspect>>,
    /// The safety check every plugin passes before it is first loaded into StinStudio.
    safety: Arc<crate::plugin_probe::Safety>,
    /// Where the live marker file is (`None`: nowhere â€” a machine without StinStudio's data
    /// folder, and every test).
    marker: Option<std::path::PathBuf>,
    /// Which plugins run in a process of their own.
    isolation: crate::plugin_isolation::Isolation,
    /// How such a process is started.
    spawn: wave_plugin_sandbox::Spawn,
    /// The most recent state read from each live instance (base64): what a slot whose plugin
    /// stopped is reloaded from.
    states: Mutex<HashMap<Id, String>>,
    /// Which instance each live slot has (a number per instance made): a state read that
    /// finishes after its instance was replaced is not kept for the new one.
    instances: Mutex<HashMap<Id, u64>>,
    /// Slots whose stopped plugin was already reported (cleared when the slot is made again).
    reported: Mutex<std::collections::HashSet<Id>>,
}

/// A plugin to ask the user about: it was loaded when StinStudio last died without exiting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashSuspect {
    pub format: String,
    /// VST3 class id, LV2 plugin URI.
    pub cid: String,
    pub name: String,
    /// The module (bundle) path, as the scan block list knows it.
    pub path: String,
    /// Where the crash happened, when the crash record points at this plugin (it comes first then).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<CrashCause>,
}

/// What the last session's crash record says about one suspect.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashCause {
    /// The crashing instruction was in this plugin's code; false: the plugin was only seen on
    /// the crashing thread's stack (it called what crashed, most likely).
    pub certain: bool,
    /// How it crashed ("segmentation fault", "access violation", "EXC_BAD_ACCESS (SIGSEGV)").
    pub what: String,
    /// The crashing thread's name, when it had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
}

/// The last session's crash record (`crash_record::install` at start), for `Plugins::new`.
static LAST_CRASH: std::sync::OnceLock<Option<wave_crash_record::Record>> = std::sync::OnceLock::new();

/// The last session's crash record, when it recorded one (for the crash report).
pub fn last_crash() -> Option<&'static wave_crash_record::Record> {
    LAST_CRASH.get().and_then(Option::as_ref)
}

/// Start recording where this session crashes, keeping what the last one recorded. The GUI
/// process only: CLI commands and worker processes leave the record alone.
pub fn record_crashes() {
    let last = wave_plugin_scan::data_file("crash-record.txt").and_then(|f| wave_crash_record::install(&f));
    if let Some(r) = last.as_ref().filter(|r| r.crashed()) {
        log::warn!("the last session crashed: {:?} in {:?} (thread {:?})", r.what, r.site, r.thread);
    }
    let _ = LAST_CRASH.set(last);
}

/// Whether the module `module` (a library a crash record names) belongs to the plugin at
/// `plugin` (its bundle, or its module file).
fn module_of_plugin(module: &str, plugin: &str) -> bool {
    let norm = |s: &str| {
        let s = s.replace('\\', "/");
        let s = s.trim_end_matches('/').to_owned();
        if cfg!(windows) {
            s.to_lowercase()
        } else {
            s
        }
    };
    let (m, p) = (norm(module), norm(plugin));
    !p.is_empty() && (m == p || m.strip_prefix(&p).is_some_and(|rest| rest.starts_with('/')))
}

/// Puts the suspect the crash record points at first, with its cause: the plugin the crashing
/// instruction was in, else the nearest one seen on the crashing thread's stack.
fn blame(record: &wave_crash_record::Record, suspects: &mut [CrashSuspect]) {
    let Some(what) = record.what.clone() else { return };
    let real = |p: &str| std::fs::canonicalize(p).ok().and_then(|p| p.to_str().map(str::to_owned));
    let owns =
        |module: &str, s: &CrashSuspect| module_of_plugin(module, &s.path) || real(&s.path).is_some_and(|r| module_of_plugin(module, &r));
    // a module several loaded plugins share (a WaveShell, a bundle of several classes) does not
    // say which of them crashed: the first is put first, but not named as certain
    let site = record.site.as_deref().and_then(|m| {
        let i = suspects.iter().position(|s| owns(m, s))?;
        Some((i, suspects.iter().filter(|s| owns(m, s)).count() == 1))
    });
    let found = site.or_else(|| record.stack.iter().find_map(|m| suspects.iter().position(|s| owns(m, s))).map(|i| (i, false)));
    if let Some((i, certain)) = found {
        suspects[i].cause = Some(CrashCause { certain, what, thread: record.thread.clone() });
        suspects[..=i].rotate_right(1);
    }
}

/// A plugin whose own code took StinStudio down runs in a process of its own from now on: the
/// next time only its slot goes silent. The user can undo it in the plugin's window.
fn separate_after_crash(isolation: &crate::plugin_isolation::Isolation, suspects: &[CrashSuspect]) {
    for s in suspects.iter().filter(|s| s.cause.as_ref().is_some_and(|c| c.certain)) {
        match isolation.set(&s.format, &s.cid, &s.path, true) {
            Ok(()) => log::warn!("{} crashed StinStudio; it runs in a separate process from now on", s.name),
            Err(e) => log::warn!("{}: {e}", s.name),
        }
    }
}

/// The file naming every live plugin; its absence or emptiness means a normal exit.
fn live_marker() -> Option<std::path::PathBuf> {
    wave_plugin_scan::data_file("live-plugins.json")
}

fn read_marker_at(path: &std::path::Path) -> Vec<CrashSuspect> {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write_marker_at(path: &std::path::Path, live: &[CrashSuspect]) {
    if let Ok(t) = serde_json::to_string(live) {
        let _ = std::fs::write(path, t);
    }
}

struct Factory(Arc<Plugins>);

impl PluginFactory for Factory {
    fn create(&self, fx_id: Id, p: &PluginRef, sr: f32, max_block: usize, live: bool) -> Result<Box<dyn Processor>, String> {
        self.0.not_abandoned(fx_id, p)?;
        if let Some(isolated) = self.0.open_isolated(fx_id, p, false, sr, max_block, live) {
            return match isolated? {
                wave_plugin_sandbox::IsolatedAudio::Effect(e) => Ok(Box::new(e)),
                wave_plugin_sandbox::IsolatedAudio::Instrument(_) => Err(format!("{}: loaded as an instrument", p.name)),
            };
        }
        let state = p.state.as_deref().and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok());
        let path = self.0.safe(fx_id, p, false).map_err(|e| format!("{}: {e}", p.name))?;
        let (proc, handle) = match p.format.as_str() {
            PluginRef::LV2 => {
                let (proc, h) =
                    wave_lv2::instantiate(&p.cid, state.as_deref(), sr, max_block).map_err(|e| format!("{} (LV2): {e}", p.name))?;
                (proc, Handle::Lv2(h))
            }
            PluginRef::VST3 => {
                let (proc, h) =
                    wave_vst3::instantiate(&path, &p.cid, state.as_deref(), sr, max_block).map_err(|e| format!("{}: {e}", p.name))?;
                (proc, Handle::Vst3(h))
            }
            PluginRef::CLAP => {
                let (proc, h) = wave_clap::instantiate(&path, &p.cid, state.as_deref(), sr, max_block)
                    .map_err(|e| format!("{} (CLAP): {e}", p.name))?;
                (proc, Handle::Clap(h))
            }
            other => return Err(format!("{}: StinStudio does not host `{other}` plugins", p.name)),
        };
        if live {
            self.0.handles.lock().insert(fx_id, handle);
            self.0.made_live(fx_id, p);
            self.0.live_loaded(fx_id, p);
        }
        Ok(proc)
    }
    fn create_instrument(&self, chan_id: Id, p: &PluginRef, sr: f32, max_block: usize, live: bool) -> Result<Box<dyn Instrument>, String> {
        self.0.not_abandoned(chan_id, p)?;
        if let Some(isolated) = self.0.open_isolated(chan_id, p, true, sr, max_block, live) {
            return match isolated? {
                wave_plugin_sandbox::IsolatedAudio::Instrument(i) => Ok(Box::new(i)),
                wave_plugin_sandbox::IsolatedAudio::Effect(_) => Err(format!("{}: loaded as an effect", p.name)),
            };
        }
        let state = p.state.as_deref().and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok());
        let (inst, handle) = match p.format.as_str() {
            PluginRef::VST3 => {
                let path = self.0.safe(chan_id, p, true).map_err(|e| format!("{}: {e}", p.name))?;
                let (inst, h) = wave_vst3::instantiate_instrument(&path, &p.cid, state.as_deref(), sr, max_block, !live)
                    .map_err(|e| format!("{}: {e}", p.name))?;
                (inst, Handle::Vst3(h))
            }
            PluginRef::CLAP => {
                let path = self.0.safe(chan_id, p, true).map_err(|e| format!("{}: {e}", p.name))?;
                let (inst, h) = wave_clap::instantiate_instrument(&path, &p.cid, state.as_deref(), sr, max_block)
                    .map_err(|e| format!("{} (CLAP): {e}", p.name))?;
                (inst, Handle::Clap(h))
            }
            _ => return Err(format!("{}: {} instruments are not supported (VST3 and CLAP only)", p.name, p.format_label())),
        };
        if live {
            self.0.handles.lock().insert(chan_id, handle);
            self.0.made_live(chan_id, p);
            self.0.live_loaded(chan_id, p);
        }
        Ok(inst)
    }
    fn vet(&self, plugins: &[(Id, &PluginRef, bool)]) {
        // first-time safety checks, a few at once (a project opening with ten new plugins)
        let mut seen = std::collections::HashSet::new();
        let todo: Vec<crate::plugin_probe::Request> = plugins
            .iter()
            // a plugin that runs in a process of its own needs no in-process safety check
            .filter(|(_, p, _)| !self.0.is_isolated(p))
            .filter_map(|(id, p, inst)| {
                let request = self.0.request(p, *inst);
                (!self.0.safety.is_held(*id, &request)).then_some(request)
            })
            .filter(|r| self.0.safety.verdict(r).is_none() && seen.insert(r.clone()))
            .collect();
        std::thread::scope(|s| {
            for chunk in todo.chunks(todo.len().div_ceil(4).max(1)) {
                s.spawn(move || {
                    for r in chunk {
                        let _ = self.0.safety.check(r);
                    }
                });
            }
        });
    }
    fn release(&self, fx_id: Id) {
        self.0.handles.lock().remove(&fx_id);
        self.0.instances.lock().remove(&fx_id);
        self.0.states.lock().remove(&fx_id);
        self.0.reported.lock().remove(&fx_id);
        self.0.live_released(fx_id);
    }
    fn state(&self, fx_id: Id) -> Option<String> {
        let instance = self.0.instances.lock().get(&fx_id).copied();
        let h = self.0.handles.lock().get(&fx_id).cloned()?;
        match h.state() {
            Ok(b) => {
                let st = base64::engine::general_purpose::STANDARD.encode(b);
                self.0.keep_state(fx_id, instance, &st).then_some(st)
            }
            Err(e) => {
                log::warn!("plugin {fx_id}: its state could not be saved ({e}); the last saved state is kept");
                None
            }
        }
    }
    fn has_plugin_param(&self, fx_id: Id, param_id: u32) -> bool {
        self.0.params(fx_id).ok().is_some_and(|ps| ps.iter().any(|p| p.id() == param_id))
    }
    fn latency(&self, fx_id: Id) -> Option<usize> {
        let h = self.0.handles.lock().get(&fx_id).cloned()?;
        Some(h.latency())
    }
    fn failures(&self) -> Vec<(Id, String)> {
        let stopped: Vec<(Id, String)> = self
            .0
            .handles
            .lock()
            .iter()
            .filter_map(|(id, h)| match h {
                Handle::Isolated(h) => h.failure().map(|why| (*id, format!("{}: {PLUGIN_STOPPED}{why}", h.name()))),
                _ => None,
            })
            .collect();
        let mut reported = self.0.reported.lock();
        stopped
            .into_iter()
            .filter(|(id, _)| reported.insert(*id))
            .map(|(id, msg)| {
                log::warn!("plugin {id} stopped: {msg}");
                (id, format!("{msg} in its separate process. StinStudio kept running; the slot is silent until you reload the plugin."))
            })
            .collect()
    }
    fn last_state(&self, fx_id: Id) -> Option<String> {
        self.0.states.lock().get(&fx_id).cloned()
    }
    fn abandon(&self, fx_id: Id) {
        // never dropped: closing the instance would wait for the call that does not return
        let handle = self.0.handles.lock().remove(&fx_id);
        if handle.is_some() {
            self.0.abandoned.lock().insert(fx_id);
        }
        std::mem::forget(handle);
    }
    fn allow(&self, fx_id: Id) {
        self.0.abandoned.lock().remove(&fx_id);
    }
}

impl Plugins {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::open(live_marker(), crate::plugin_probe::Safety::load()))
    }

    /// For the CLI: no crash marker. The marker belongs to the GUI, which may be running
    /// meanwhile; a CLI command reading it would take the GUI's live plugins for crash
    /// suspects, and one that exits without a clean exit would leave its own there.
    pub fn headless() -> Arc<Self> {
        Arc::new(Self::open(None, crate::plugin_probe::Safety::load()))
    }

    /// With a given safety check (tests: one without a worker process or a file).
    pub fn with_safety(safety: crate::plugin_probe::Safety) -> Arc<Self> {
        Arc::new(Self::open(None, safety))
    }

    /// For tests: no marker, no files, plugin host processes started by `spawn`.
    #[cfg(test)]
    pub fn for_tests(spawn: wave_plugin_sandbox::Spawn) -> Arc<Self> {
        let mut p = Self::open(None, crate::plugin_probe::Safety::with(None, wave_plugin_scan::WorkerSpawn::InProcess));
        p.isolation = crate::plugin_isolation::Isolation::with(None);
        p.spawn = spawn;
        Arc::new(p)
    }

    /// Whatever the last session left in the marker file names its crash suspects; this
    /// session starts clean (entries come back as plugins load).
    fn open(marker: Option<std::path::PathBuf>, safety: crate::plugin_probe::Safety) -> Self {
        let mut crash_suspects = marker.as_ref().map(|p| read_marker_at(p)).unwrap_or_default();
        if let Some(Some(record)) = marker.as_ref().and(LAST_CRASH.get()) {
            blame(record, &mut crash_suspects);
        }
        if let Some(p) = &marker {
            write_marker_at(p, &[]);
        }
        // before anything (the last project, reopened at start) loads them again
        for s in &crash_suspects {
            safety.distrust_after_crash(&s.format, &s.cid, &s.path);
        }
        let isolation = crate::plugin_isolation::Isolation::load();
        separate_after_crash(&isolation, &crash_suspects);
        Plugins {
            handles: Mutex::new(HashMap::new()),
            abandoned: Default::default(),
            known: Mutex::new(None),
            live: Mutex::new(HashMap::new()),
            crash_suspects: Mutex::new(crash_suspects),
            marker,
            safety: Arc::new(safety),
            isolation,
            spawn: wave_plugin_sandbox::Spawn::Auto,
            states: Mutex::new(HashMap::new()),
            instances: Mutex::new(HashMap::new()),
            reported: Mutex::new(Default::default()),
        }
    }

    /// Whether `p` runs in a process of its own (the user's choice for it on this machine).
    pub fn is_isolated(&self, p: &PluginRef) -> bool {
        self.isolation.is_isolated(&p.format, &p.cid, &self.identity_path(p))
    }

    /// Run `p` in a process of its own from now on, or not. Slots already loaded keep their
    /// instance until they are reloaded (`Engine::reload_plugin`).
    pub fn set_isolated(&self, p: &PluginRef, isolated: bool) -> Result<(), String> {
        self.isolation.set(&p.format, &p.cid, &self.identity_path(p), isolated)
    }

    /// Whether `a` and `b` are the same plugin as "Run in a separate process" counts it (one
    /// may name the bundle and the other the module inside it).
    pub fn same_plugin(&self, a: &PluginRef, b: &PluginRef) -> bool {
        crate::plugin_isolation::key(&a.format, &a.cid, &self.identity_path(a))
            == crate::plugin_isolation::key(&b.format, &b.cid, &self.identity_path(b))
    }

    /// The path a plugin's "Run in a separate process" identity is keyed with: the resolved
    /// VST3/CLAP module; none for LV2, whose URI alone names the plugin (and loads it), so a
    /// request by URI without the bundle path finds the same choice.
    fn identity_path(&self, p: &PluginRef) -> String {
        match p.format.as_str() {
            PluginRef::LV2 => String::new(),
            _ => self.module_path(p),
        }
    }

    /// The module a plugin host loads: the resolved VST3/CLAP module, the LV2 bundle.
    fn module_path(&self, p: &PluginRef) -> String {
        match p.format.as_str() {
            PluginRef::VST3 | PluginRef::CLAP => self.resolved_path(p),
            _ => p.path.clone(),
        }
    }

    /// Keep `st`, read from slot `id`'s instance `instance`, as its most recent state, unless
    /// the slot has another instance by now: a slow read (a separate process) may end after a
    /// reload or another project replaced it, and its state is not the new instance's.
    fn keep_state(&self, id: Id, instance: Option<u64>, st: &str) -> bool {
        let instances = self.instances.lock();
        if instance.is_none() || instances.get(&id).copied() != instance {
            return false;
        }
        self.states.lock().insert(id, st.to_owned());
        true
    }

    /// A slot was made from `p`: what it started from is its most recent known state, and a
    /// stop of the new instance is news again.
    fn made_live(&self, id: Id, p: &PluginRef) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.instances.lock().insert(id, NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        match &p.state {
            Some(st) => self.states.lock().insert(id, st.clone()),
            None => self.states.lock().remove(&id),
        };
        self.reported.lock().remove(&id);
    }

    /// `None` when `p` runs in-process; otherwise loads it in a plugin host process of its own
    /// (an instrument when `instrument`). No in-process safety check is needed (a crash there
    /// cannot close StinStudio), and a plugin that cannot start there is an error for its slot,
    /// never a quiet fallback to loading it in-process.
    fn open_isolated(
        &self,
        id: Id,
        p: &PluginRef,
        instrument: bool,
        sr: f32,
        max_block: usize,
        live: bool,
    ) -> Option<Result<wave_plugin_sandbox::IsolatedAudio, String>> {
        if !self.is_isolated(p) {
            return None;
        }
        if instrument && !matches!(p.format.as_str(), PluginRef::VST3 | PluginRef::CLAP) {
            return Some(Err(format!("{}: {} instruments are not supported (VST3 and CLAP only)", p.name, p.format_label())));
        }
        // "Open without plugins" holds it like any other plugin: no process starts
        if let Err(e) = self.safety.check_hold(id, &self.request(p, instrument)) {
            return Some(Err(format!("{}: {e}", p.name)));
        }
        let spec = wave_plugin_sandbox::OpenSpec {
            format: p.format.clone(),
            path: self.module_path(p),
            cid: p.cid.clone(),
            name: p.name.clone(),
            instrument,
            offline: !live,
            state: p.state.clone(),
            sample_rate: sr,
            max_block: max_block as u32,
        };
        Some(wave_plugin_sandbox::Host::open(&self.spawn, spec).map(|(host, audio)| {
            if live {
                self.handles.lock().insert(id, Handle::Isolated(host));
                self.made_live(id, p);
            } else {
                // an offline instance that stops would leave silence in a file: the render fails
                let (life, name) = (host.life(), p.name.clone());
                wave_engine::processor::watch_offline_failure(move || {
                    life.why().map(|why| format!("{name} stopped during the render: {why} in its separate process. Nothing was written."))
                });
            }
            audio
        }))
    }

    /// A plugin loaded for real: it goes into the live marker, so a crash while it is
    /// loaded points here the next time StinStudio starts.
    fn live_loaded(&self, id: Id, p: &PluginRef) {
        let path = match p.format.as_str() {
            PluginRef::VST3 | PluginRef::CLAP => self.resolved_path(p),
            _ => p.path.clone(),
        };
        let suspect = CrashSuspect { format: p.format.clone(), cid: p.cid.clone(), name: p.name.clone(), path, cause: None };
        let mut live = self.live.lock();
        live.insert(id, suspect);
        self.write_live(&live);
    }

    /// A plugin's instance went away: out of the live marker with it.
    fn not_abandoned(&self, id: Id, p: &PluginRef) -> Result<(), String> {
        if self.abandoned.lock().contains(&id) {
            return Err(format!("{} stopped answering and was switched off. Switch it on or reload it to try again.", p.name));
        }
        Ok(())
    }

    fn live_released(&self, id: Id) {
        let mut live = self.live.lock();
        if live.remove(&id).is_some() {
            self.write_live(&live);
        }
    }

    /// The marker file follows the live set.
    fn write_live(&self, live: &HashMap<Id, CrashSuspect>) {
        if let Some(path) = &self.marker {
            let mut all: Vec<CrashSuspect> = live.values().cloned().collect();
            all.sort_by(|a, b| a.cid.cmp(&b.cid).then_with(|| a.path.cmp(&b.path)));
            write_marker_at(path, &all);
        }
    }

    /// The plugins that were live when the last session ended without exiting.
    pub fn crash_suspects(&self) -> Vec<CrashSuspect> {
        self.crash_suspects.lock().clone()
    }

    /// A clean exit: nothing is suspected any more.
    pub fn clear_crash_suspects(&self) {
        self.crash_suspects.lock().clear();
    }

    /// StinStudio is exiting normally: the live marker is emptied (the plugins still loaded are not
    /// crash suspects at the next start), and a plugin loaded anyway that StinStudio survived is
    /// trusted for good even when its trial had not run out.
    pub fn clean_exit(&self) {
        self.clear_crash_suspects();
        let mut live = self.live.lock();
        live.clear();
        self.write_live(&live);
        self.safety.survived_all();
    }

    /// Keep a plugin's module out of future scans (the user asked, after a crash).
    pub fn block(&self, format: &str, path: &str) -> Result<(), String> {
        let path = std::path::Path::new(path);
        match format {
            PluginRef::VST3 => wave_vst3::block_module(path),
            PluginRef::CLAP => wave_clap::block_module(path),
            PluginRef::LV2 => {
                let file = wave_plugin_scan::data_file("lv2-blocklist.txt").ok_or("StinStudio has no data folder for the block list")?;
                wave_plugin_scan::BlockList::with_file(file).block(path);
            }
            _ => return Err("Unknown plugin format.".into()),
        }
        *self.known.lock() = None;
        Ok(())
    }

    pub fn factory(self: &Arc<Self>) -> Arc<dyn PluginFactory> {
        Arc::new(Factory(self.clone()))
    }

    /// The safety check for `p` (cached; the first time, the plugin is tried in a worker
    /// process): `Err` when loading it would likely bring StinStudio down, or `Ok(resolved_path)`
    /// so the caller instantiates the exact module path that passed the check.
    fn safe(&self, id: Id, p: &PluginRef, instrument: bool) -> Result<String, String> {
        let req = self.request(p, instrument);
        self.safety.check_slot(id, &req)?;
        Ok(req.path)
    }

    fn request(&self, p: &PluginRef, instrument: bool) -> crate::plugin_probe::Request {
        let path = if p.format == PluginRef::VST3 || p.format == PluginRef::CLAP { self.resolved_path(p) } else { p.path.clone() };
        crate::plugin_probe::Request::of(p, path, instrument)
    }

    /// Slot `id` is no longer held by "Open without plugins", and its plugin is trusted no
    /// more than before (see [`crate::plugin_probe::Safety::release_hold`]).
    pub fn release_hold(&self, id: Id) -> bool {
        self.safety.release_hold(id)
    }

    /// Load `p` from now on although the safety check refused it.
    pub fn trust(&self, id: Id, p: &PluginRef, instrument: bool) {
        self.safety.trust(id, &self.request(p, instrument));
    }

    /// The next project opens without its plugins (`true`: every plugin refused until it is
    /// open, see [`Self::hold_project`]) or as usual. Returns the hold before, for
    /// [`Self::restore_hold`] when the open fails.
    pub fn begin_open(&self, without_plugins: bool) -> crate::plugin_probe::Hold {
        self.safety.set_hold(crate::plugin_probe::Hold { all: without_plugins, slots: Default::default() })
    }

    /// An open failed: the project still open keeps the hold it had.
    pub fn restore_hold(&self, hold: crate::plugin_probe::Hold) {
        self.safety.set_hold(hold);
    }

    /// A project opened without plugins is open: its own plugins stay held until each is
    /// loaded anyway; plugins the user adds now load as usual.
    pub fn hold_project(&self, p: &wave_engine::Project) {
        let mut slots = std::collections::HashMap::new();
        for c in &p.channels {
            if let Some(pl) = c.plugin() {
                slots.insert(c.id, self.request(pl, true));
            }
        }
        for f in p.all_fx() {
            if let Some(pl) = &f.plugin {
                slots.insert(f.id, self.request(pl, false));
            }
        }
        self.safety.set_hold(crate::plugin_probe::Hold { all: false, slots });
    }

    /// Every installed effect of every format this platform hosts (VST3; LV2 on Linux).
    /// A cold `rescan` is slow: call it from a worker thread.
    pub fn scan(&self, rescan: bool) -> ScanResult {
        self.scan_inventory(rescan, None).expect("a scan without a retry cannot fail")
    }

    pub fn scan_inventory(&self, rescan: bool, retry: Option<&ScanRetry>) -> Result<ScanResult, String> {
        if retry.is_some_and(|request| !matches!(request.format.as_str(), PluginRef::VST3 | PluginRef::CLAP)) {
            return Err("Only VST3 and CLAP scan problems can be retried.".into());
        }
        let retry_path = |format| retry.filter(|request| request.format == format).map(|request| request.path.as_path());
        let rescan = rescan && retry.is_none();
        let vst3 = |p: wave_vst3::PluginInfo| ScanEntry {
            format: PluginRef::VST3.into(),
            path: p.path,
            cid: p.cid,
            name: p.name,
            vendor: p.vendor,
            category: p.category,
            unsupported: None,
        };
        let mut unavailable = HashMap::new();
        let folders = crate::plugin_folders::custom().unwrap_or_else(|e| {
            unavailable.insert(PluginRef::VST3.to_owned(), format!("Could not read custom VST3 folders: {e}"));
            Vec::new()
        });
        let (effects, instruments, mut problems) = wave_vst3::scan_inventory(rescan, &folders, retry_path(PluginRef::VST3))?;
        let mut plugins: Vec<ScanEntry> = effects.into_iter().map(vst3).collect();
        let mut instruments: Vec<ScanEntry> = instruments.into_iter().map(vst3).collect();
        let clap = |p: wave_clap::PluginInfo| ScanEntry {
            format: PluginRef::CLAP.into(),
            path: p.path,
            cid: p.cid,
            name: p.name,
            vendor: p.vendor,
            category: p.category,
            unsupported: None,
        };
        let (clap_fx, clap_inst, clap_problems) = wave_clap::scan_inventory(rescan, &[], retry_path(PluginRef::CLAP))?;
        problems.extend(clap_problems);
        plugins.extend(clap_fx.into_iter().map(clap));
        instruments.extend(clap_inst.into_iter().map(clap));
        if cfg!(target_os = "linux") {
            match wave_lv2::scan(rescan) {
                Ok(list) => plugins.extend(list.into_iter().map(|p| ScanEntry {
                    format: PluginRef::LV2.into(),
                    path: p.path,
                    cid: p.cid,
                    name: p.name,
                    vendor: p.vendor,
                    category: p.category,
                    unsupported: p.unsupported,
                })),
                Err(e) => {
                    unavailable.insert(PluginRef::LV2.to_owned(), e);
                }
            }
        }
        let r = ScanResult { plugins, instruments, unavailable, problems };
        *self.known.lock() = Some(r.clone());
        Ok(r)
    }

    pub fn thumbnail(&self, path: &str, cid: &str) -> Option<String> {
        let listed =
            self.known.lock().as_ref().is_some_and(|s| {
                s.plugins.iter().chain(&s.instruments).any(|p| p.format == PluginRef::VST3 && p.path == path && p.cid == cid)
            });
        if !listed {
            return None;
        }
        crate::plugin_snapshot::thumbnail(std::path::Path::new(path), cid)
    }

    /// A scanned effect: from the last scan, else a scan that opens nothing new.
    pub fn info(&self, format: &str, path: &str, cid: &str) -> Option<ScanEntry> {
        self.find(format, path, cid, |r| &r.plugins)
    }

    /// A scanned instrument (VST3): from the last scan, else a scan that opens nothing new.
    pub fn instrument(&self, path: &str, cid: &str) -> Option<ScanEntry> {
        self.find(PluginRef::VST3, path, cid, |r| &r.instruments)
    }

    fn find(&self, format: &str, path: &str, cid: &str, list: fn(&ScanResult) -> &Vec<ScanEntry>) -> Option<ScanEntry> {
        let find = |r: &ScanResult| {
            list(r)
                .iter()
                .find(|p| {
                    p.format == format
                        && match format {
                            PluginRef::LV2 => p.cid == cid,
                            _ => p.path == path && p.cid.eq_ignore_ascii_case(cid),
                        }
                })
                .cloned()
        };
        if let Some(x) = self.known.lock().as_ref().and_then(find) {
            return Some(x);
        }
        find(&self.scan(false))
    }

    /// Where to load a project's VST3 or CLAP plugin from: its saved path, or, when nothing is
    /// there any more, the installed plugin with the same class/plugin id.
    fn resolved_path(&self, p: &PluginRef) -> String {
        if std::path::Path::new(&p.path).exists() {
            return p.path.clone();
        }
        let find = |r: &ScanResult| {
            r.instruments
                .iter()
                .chain(&r.plugins)
                .find(|e| e.format == p.format && e.cid.eq_ignore_ascii_case(&p.cid) && std::path::Path::new(&e.path).exists())
                .map(|e| e.path.clone())
        };
        let known = self.known.lock().as_ref().map(find);
        known.unwrap_or_else(|| find(&self.scan(false))).unwrap_or_else(|| p.path.clone())
    }

    fn handle(&self, fx: Id) -> Result<Handle, String> {
        self.handles.lock().get(&fx).cloned().ok_or_else(|| format!("{fx} is not a loaded plugin effect or instrument"))
    }

    pub fn params(&self, fx: Id) -> Result<Vec<ParamInfo>, String> {
        self.handle(fx)?.params()
    }

    /// A live plugin's current state (base64, as a project stores it): what a copy of the
    /// effect or instrument channel needs to sound the same before the project is saved.
    pub fn state(&self, fx: Id) -> Result<String, String> {
        let b = self.handle(fx)?.state()?;
        Ok(base64::engine::general_purpose::STANDARD.encode(b))
    }

    pub fn set_param(&self, fx: Id, id: u32, v: f64) -> Result<(), String> {
        if !(0.0..=1.0).contains(&v) {
            return Err("plugin parameter values are normalised 0..1".into());
        }
        self.handle(fx)?.set_param(id, v)
    }

    /// Whether the plugin's own window is open (the user may have closed it with its X).
    pub fn editor_open(&self, fx: Id) -> Result<bool, String> {
        Ok(match self.handle(fx)? {
            Handle::Vst3(h) => h.is_editor_open(),
            Handle::Clap(h) => h.is_editor_open(),
            Handle::Lv2(h) => h.is_editor_open(),
            Handle::Isolated(h) => {
                h.ui(serde_json::json!({ "op": "isOpen" }), WINDOW_CALL_TIMEOUT).ok().and_then(|v| v.as_bool()) == Some(true)
            }
        })
    }

    /// The host of the plugin of `fx` when it runs in a separate process: its window is
    /// there, so the header calls go to it.
    pub fn isolated_host(&self, fx: Id) -> Option<wave_plugin_sandbox::Host> {
        match self.handles.lock().get(&fx)? {
            Handle::Isolated(h) => Some(h.clone()),
            _ => None,
        }
    }

    /// Every plugin host running (the typing keyboard's state goes to each).
    pub fn isolated_hosts(&self) -> Vec<wave_plugin_sandbox::Host> {
        self.handles.lock().values().filter_map(|h| if let Handle::Isolated(h) = h { Some(h.clone()) } else { None }).collect()
    }

    /// The plugin's window in its own process: opened or closed there, its header's clicks
    /// brought back as the same events an in-process window sends. Never on the UI thread:
    /// a stuck host must not hold up StinStudio's window.
    fn isolated_editor(
        host: &wave_plugin_sandbox::Host,
        app: &tauri::AppHandle,
        fx: Id,
        open: bool,
        label: wave_plugin_windows::Label,
        pinned: bool,
        keys_to_plugin: bool,
    ) -> Result<(), String> {
        if !open {
            return host.ui(serde_json::json!({ "op": "close", "tag": fx }), WINDOW_CALL_TIMEOUT).map(|_| ());
        }
        host.set_event_handler(crate::plugin_header::host_events(app.clone()));
        // the host's window may come to the front (Windows keeps it with the clicked process)
        wave_plugin_windows::host_process::allow_foreground(Some(host.pid()));
        let owner = app.try_state::<wave_plugin_windows::Service>().map(|w| w.owner_window()).filter(|o| *o != 0);
        let call = serde_json::json!({
            "op": "open", "tag": fx, "title": label.title, "subtitle": label.subtitle, "pinned": pinned,
            "keysToPlugin": keys_to_plugin,
            "typing": wave_plugin_windows::keys::typing_keyboard(), "scale": wave_plugin_windows::keys::scale_layout(),
            "straight": wave_plugin_windows::keys::straight_layout(),
            // X11 keeps it above StinStudio's window without tying the processes together; on
            // Windows an owner in another process would (see `host_process`)
            "owner": if cfg!(target_os = "linux") { owner } else { None },
        });
        // a plugin may take a while to build its window the first time
        host.ui(call, crate::plugins::WINDOW_OPEN_TIMEOUT).map(|_| ())
    }

    /// Open (or bring forward) or close the plugin's own window, under StinStudio's header showing
    /// `label`, pinned on top of the app when `pinned`. On Windows and macOS, `keys_to_plugin` sets
    /// keyboard priority for a new editor. This waits for the UI thread to handle the window.
    pub fn editor(
        &self,
        app: &tauri::AppHandle,
        fx: Id,
        open: bool,
        label: wave_plugin_windows::Label,
        pinned: bool,
        keys_to_plugin: bool,
    ) -> Result<(), String> {
        let h = self.handle(fx)?;
        if let Handle::Isolated(host) = &h {
            return Self::isolated_editor(host, app, fx, open, label, pinned, keys_to_plugin);
        }
        if open {
            let has = match &h {
                Handle::Vst3(h) => h.has_editor(),
                Handle::Clap(h) => h.has_editor(),
                Handle::Lv2(h) => h.has_editor(),
                Handle::Isolated(_) => unreachable!("answered above"),
            };
            if !has {
                return Err(NO_EDITOR.into());
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let a = app.clone();
        app.run_on_main_thread(move || {
            let w = a.state::<wave_plugin_windows::Service>();
            let opening = cfg!(any(windows, target_os = "macos"))
                && open
                && !match &h {
                    Handle::Vst3(h) => h.is_editor_open(),
                    Handle::Clap(h) => h.is_editor_open(),
                    Handle::Lv2(h) => h.is_editor_open(),
                    Handle::Isolated(_) => false,
                };
            if opening {
                wave_plugin_windows::set_keys_to_plugin(fx, keys_to_plugin);
            }
            let r = match (&h, open) {
                (Handle::Vst3(h), true) => h.open_editor(&w, &label).map_err(vst3_editor_error),
                (Handle::Vst3(h), false) => h.close_editor().map_err(vst3_editor_error),
                (Handle::Clap(h), true) => h.open_editor(&w, &label).map_err(clap_editor_error),
                (Handle::Clap(h), false) => h.close_editor().map_err(clap_editor_error),
                (Handle::Lv2(h), true) => h.open_editor(&w, &label),
                (Handle::Lv2(h), false) => h.close_editor(),
                (Handle::Isolated(_), _) => Ok(()),
            };
            if opening && r.is_err() {
                wave_plugin_windows::set_keys_to_plugin(fx, false);
            }
            if open && r.is_ok() {
                match &h {
                    Handle::Vst3(h) => {
                        let _ = h.set_editor_pinned(pinned);
                    }
                    Handle::Clap(h) => h.set_editor_pinned(pinned),
                    Handle::Lv2(h) => h.set_editor_pinned(pinned),
                    Handle::Isolated(_) => {}
                }
            }
            let _ = tx.send(r);
        })
        .map_err(|e| e.to_string())?;
        rx.recv().map_err(|e| e.to_string())?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires WAVE_VST3_TEST_INSTRUMENT and its WAVE_VST3_TEST_CID"]
    fn recovery_allows_a_fresh_instance_of_a_held_instrument() {
        use wave_engine::{Channel, ChannelSrc, Engine, Op, Project};

        let plugin = PluginRef {
            format: PluginRef::VST3.into(),
            path: std::env::var("WAVE_VST3_TEST_INSTRUMENT").unwrap(),
            cid: std::env::var("WAVE_VST3_TEST_CID").unwrap(),
            name: "Recovery test instrument".into(),
            vendor: String::new(),
            state: None,
        };
        let channel = |id| Channel::new(id, "Instrument", "#ffffff", ChannelSrc::Plugin { plugin: plugin.clone() });
        let plugins = Plugins::with_safety(crate::plugin_probe::Safety::with(None, wave_plugin_scan::WorkerSpawn::InProcess));
        let mut project = Project::empty();
        let saved = project.next_id;
        project.channels.push(channel(saved));
        project.next_id += 1;
        plugins.begin_open(true);
        let engine = Engine::new(project, plugins.factory());
        let _rt = engine.create_rt(48000.0, 256);
        plugins.hold_project(&engine.project());
        let fresh = engine.project().next_id;
        engine.apply(&[Op::PutChannel { channel: channel(fresh), index: None }], false, None).unwrap();
        let errors = engine.state().fx_errors;
        assert!(errors[&saved].contains("opened without plugins"));
        assert!(!errors.contains_key(&fresh), "{errors:?}");
        assert!(plugins.handle(fresh).is_ok());
    }

    /// "Open without plugins" holds isolated plugins too: no host process starts for a held
    /// effect or instrument, while the project opens or once it is open; "Load anyway" lifts it.
    #[test]
    fn open_without_plugins_starts_no_host_for_isolated_slots() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let started = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&started);
        let spawn = wave_plugin_sandbox::Spawn::Command(Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
            std::process::Command::new("wave-no-such-host-binary")
        }));
        let plugins = Plugins::for_tests(spawn);
        let plugin = |format: &str| PluginRef {
            format: format.into(),
            path: "/plugins/Held.bundle".into(),
            cid: "0123456789ABCDEF0123456789ABCDEF".into(),
            name: "Held".into(),
            vendor: String::new(),
            state: None,
        };
        let (fx, inst) = (plugin(PluginRef::LV2), plugin(PluginRef::CLAP));
        plugins.set_isolated(&fx, true).unwrap();
        plugins.set_isolated(&inst, true).unwrap();
        let held = |r: Option<Result<wave_plugin_sandbox::IsolatedAudio, String>>| match r {
            Some(Err(e)) => assert!(e.contains("opened without plugins"), "{e}"),
            Some(Ok(_)) => panic!("a held plugin loaded"),
            None => panic!("an isolated plugin was not routed to its process"),
        };
        // while the project opens
        plugins.begin_open(true);
        held(plugins.open_isolated(1, &fx, false, 48_000.0, 256, true));
        held(plugins.open_isolated(2, &inst, true, 48_000.0, 256, true));
        // once it is open: its own slots stay held
        let mut project = wave_engine::Project::empty();
        project.channels.push(wave_engine::Channel::new(2, "Held", "#ffffff", wave_engine::ChannelSrc::Plugin { plugin: inst.clone() }));
        project.channels.push(wave_engine::Channel::new(
            3,
            "Held too",
            "#ffffff",
            wave_engine::ChannelSrc::Plugin { plugin: inst.clone() },
        ));
        plugins.hold_project(&project);
        held(plugins.open_isolated(2, &inst, true, 48_000.0, 256, true));
        held(plugins.open_isolated(3, &inst, true, 48_000.0, 256, true));
        assert_eq!(started.load(Ordering::SeqCst), 0, "a host process was started for a held plugin");
        // "Separate process instead" lifts the hold of its own slot only, trusting nothing:
        // the host is started (and fails to, here)
        assert!(plugins.release_hold(3));
        assert!(
            matches!(plugins.open_isolated(3, &inst, true, 48_000.0, 256, true), Some(Err(e)) if !e.contains("opened without plugins"))
        );
        assert_eq!(started.load(Ordering::SeqCst), 1);
        held(plugins.open_isolated(2, &inst, true, 48_000.0, 256, true));
        assert!(plugins.safety.verdict(&plugins.request(&inst, true)).is_none(), "not trusted to load in StinStudio");
        // "Load anyway" lifts the hold too
        plugins.trust(2, &inst, true);
        assert!(matches!(plugins.open_isolated(2, &inst, true, 48_000.0, 256, true), Some(Err(_))));
        assert_eq!(started.load(Ordering::SeqCst), 2);
    }

    /// An LV2 plugin is named by its URI alone: `plugin-isolate --format lv2 --cid URI`
    /// without the bundle path changes the choice for the slots that have the path.
    #[test]
    fn an_lv2_isolation_choice_by_uri_matches_the_loaded_bundle() {
        let plugins = Plugins::for_tests(wave_plugin_sandbox::Spawn::Command(Arc::new(|| std::process::Command::new("unused"))));
        let lv2 = |path: &str| PluginRef {
            format: PluginRef::LV2.into(),
            path: path.into(),
            cid: "urn:test:lv2-isolated".into(),
            name: "Amp".into(),
            vendor: String::new(),
            state: None,
        };
        let (named, slot) = (lv2(""), lv2("/usr/lib/lv2/amp.lv2"));
        plugins.set_isolated(&named, true).unwrap();
        assert!(plugins.is_isolated(&slot));
        assert!(plugins.same_plugin(&named, &slot));
        let other = PluginRef { cid: "urn:test:other".into(), ..slot.clone() };
        assert!(!plugins.is_isolated(&other) && !plugins.same_plugin(&other, &slot));
    }

    /// A state read that ends after its slot got a new instance (a reload, a project opened
    /// meanwhile that reuses the id) is not kept as the new instance's state.
    #[test]
    fn a_state_read_from_a_replaced_instance_is_not_kept() {
        let plugins = Plugins::for_tests(wave_plugin_sandbox::Spawn::Command(Arc::new(|| std::process::Command::new("unused"))));
        let p = |state: &str| PluginRef {
            format: PluginRef::VST3.into(),
            path: "/vst3/X.vst3".into(),
            cid: "0123456789ABCDEF0123456789ABCDEF".into(),
            name: "X".into(),
            vendor: String::new(),
            state: Some(state.into()),
        };
        plugins.made_live(7, &p("A"));
        let old = plugins.instances.lock().get(&7).copied();
        assert!(plugins.keep_state(7, old, "A2"), "the same instance keeps its newer state");
        // the read of the old instance is still running when a new one takes the slot
        plugins.made_live(7, &p("B"));
        assert!(!plugins.keep_state(7, old, "A3"));
        assert_eq!(plugins.states.lock().get(&7).map(String::as_str), Some("B"));
        // and after the slot is released nothing is kept for it
        let now = plugins.instances.lock().get(&7).copied();
        Factory(Arc::clone(&plugins)).release(7);
        assert!(!plugins.keep_state(7, now, "B2"));
        assert!(plugins.states.lock().get(&7).is_none());
    }

    /// A CLI command neither reads nor rewrites the GUI's marker: the GUI may be running.
    #[test]
    fn the_cli_leaves_the_gui_crash_marker_alone() {
        let plugins = Plugins::headless();
        assert!(plugins.marker.is_none());
        assert!(plugins.crash_suspects().is_empty());
    }

    /// The plugins that were live when the last session died are the next session's crash
    /// suspects; a clean exit names none, and a released plugin leaves the marker.
    #[test]
    fn crash_suspects_come_from_the_marker_a_crashed_session_left_behind() {
        let dir = std::env::temp_dir().join(format!("wave-suspects-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("live-plugins.json");
        let vitalium = CrashSuspect {
            format: PluginRef::VST3.into(),
            cid: "Vitalium".repeat(8)[..32].to_owned(),
            name: "Vitalium".into(),
            path: "/vst3/Vitalium.vst3".into(),
            cause: None,
        };
        // the "crashed" session left Vitalium in the marker
        write_marker_at(&marker, std::slice::from_ref(&vitalium));
        let plugins =
            Plugins::open(Some(marker.clone()), crate::plugin_probe::Safety::with(None, wave_plugin_scan::WorkerSpawn::InProcess));
        assert_eq!(plugins.crash_suspects(), vec![vitalium.clone()]);
        // this session starts clean: the marker no longer names anybody
        assert_eq!(read_marker_at(&marker), vec![]);
        plugins.clear_crash_suspects();
        assert!(plugins.crash_suspects().is_empty());
        // a live load lands in the marker, and its release takes it out again
        let p = PluginRef {
            format: PluginRef::VST3.into(),
            path: "/vst3/Vitalium.vst3".into(),
            cid: vitalium.cid.clone(),
            name: "Vitalium".into(),
            vendor: String::new(),
            state: None,
        };
        plugins.live_loaded(7, &p);
        assert_eq!(read_marker_at(&marker), vec![vitalium.clone()]);
        plugins.live_released(7);
        assert_eq!(read_marker_at(&marker), vec![]);
        // a normal exit with a plugin still loaded leaves no suspect for the next start
        plugins.live_loaded(8, &p);
        plugins.clean_exit();
        assert_eq!(read_marker_at(&marker), vec![]);
        // a refused load (the factory's error path) never entered the marker
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The plugin a crash record points at comes first with its cause: the one the crashing
    /// instruction was in, else the nearest on the crashing thread's stack; none for a crash
    /// in StinStudio's own code.
    #[test]
    fn the_crash_record_names_the_plugin_that_crashed() {
        let suspect = |name: &str, path: &str| CrashSuspect {
            format: PluginRef::VST3.into(),
            cid: name.into(),
            name: name.into(),
            path: path.into(),
            cause: None,
        };
        let loaded = vec![
            suspect("SINE Player", "/Library/Audio/Plug-Ins/VST3/SINE Player.vst3"),
            suspect("BBC Symphony Orchestra", "/Library/Audio/Plug-Ins/VST3/BBC Symphony Orchestra.vst3"),
            // a name that only starts like another's is a different plugin
            suspect("BBC", "/Library/Audio/Plug-Ins/VST3/BBC"),
        ];
        let bbc = "/Library/Audio/Plug-Ins/VST3/BBC Symphony Orchestra.vst3/Contents/MacOS/BBC Symphony Orchestra";
        let record = |site: Option<&str>, stack: &[&str]| wave_crash_record::Record {
            pid: 1,
            what: Some("EXC_BAD_ACCESS (SIGSEGV)".into()),
            thread: Some("Work Thread 5".into()),
            site: site.map(str::to_owned),
            stack: stack.iter().map(|s| s.to_string()).collect(),
        };

        let mut s = loaded.clone();
        blame(&record(Some(bbc), &[]), &mut s);
        assert_eq!(s[0].name, "BBC Symphony Orchestra");
        let cause = s[0].cause.clone().unwrap();
        assert!(cause.certain);
        // and it alone runs apart from now on
        let apart = crate::plugin_isolation::Isolation::with(None);
        separate_after_crash(&apart, &s);
        let on = |x: &CrashSuspect| apart.is_isolated(&x.format, &x.cid, &x.path);
        assert!(on(&s[0]) && !on(&s[1]) && !on(&s[2]));
        assert_eq!((cause.what.as_str(), cause.thread.as_deref()), ("EXC_BAD_ACCESS (SIGSEGV)", Some("Work Thread 5")));
        assert_eq!(s[1..].iter().map(|s| (s.name.as_str(), s.cause.is_none())).collect::<Vec<_>>(), [("SINE Player", true), ("BBC", true)]);

        // crashed in the system's code, called from the plugin: likely, not certain
        let mut s = loaded.clone();
        blame(&record(Some("/usr/lib/system/libsystem_malloc.dylib"), &["/usr/lib/libc++.1.dylib", bbc]), &mut s);
        assert_eq!((s[0].name.as_str(), s[0].cause.as_ref().map(|c| c.certain)), ("BBC Symphony Orchestra", Some(false)));

        // in StinStudio's own code, or no crash recorded: nobody is blamed
        for r in [
            record(Some("/Applications/StinStudio.app/Contents/MacOS/wave-app"), &[]),
            wave_crash_record::Record { what: None, ..record(Some(bbc), &[]) },
        ] {
            let mut s = loaded.clone();
            blame(&r, &mut s);
            assert_eq!(s, loaded);
        }
        // Windows paths compare without case and either slash
        if cfg!(windows) {
            assert!(module_of_plugin(
                "C:\\program files\\common files\\vst3\\x.vst3\\Contents\\x86_64-win\\x.vst3",
                "C:/Program Files/Common Files/VST3/X.vst3"
            ));
        }
        assert!(module_of_plugin("/u/.clap/Surge XT.clap", "/u/.clap/Surge XT.clap"));
        assert!(!module_of_plugin("/u/.clap/Surge XT.clap", ""));
    }

    #[test]
    fn block_writes_the_formats_block_list_for_future_scans() {
        let dir = std::env::temp_dir().join(format!("wave-block-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("vst3-blocklist.txt");
        let module = std::path::Path::new("/vst3/BadActor.vst3");
        wave_plugin_scan::BlockList::with_file(&file).block(module);
        let list = wave_plugin_scan::BlockList::with_file(&file);
        assert!(list.contains(module));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn scan_entries_and_params_serialise_in_the_shapes_the_ui_expects() {
        let e = ScanEntry {
            format: "lv2".into(),
            path: "/usr/lib/lv2/amp.lv2".into(),
            cid: "http://example.org/amp".into(),
            name: "Amp".into(),
            vendor: "Ex".into(),
            category: "Amplifier".into(),
            unsupported: None,
        };
        let j = serde_json::to_value(&e).unwrap();
        assert_eq!(j["format"], "lv2");
        assert!(j.get("unsupported").is_none());
        let v = ParamInfo::Vst3(wave_vst3::ParamInfo {
            id: 3,
            name: "Gain".into(),
            value: 0.5,
            display: "-6 dB".into(),
            def: 1.0,
            group: None,
            steps: None,
            toggle: false,
        });
        assert_eq!(
            serde_json::to_value(&v).unwrap(),
            serde_json::json!({"id": 3, "name": "Gain", "value": 0.5, "display": "-6 dB", "def": 1.0})
        );
        let spec = wave_lv2::ParamSpec::new(-24.0, 12.0, 0.0, false, false, false, false, vec![], "dB".into());
        let l = ParamInfo::Lv2(wave_lv2::ParamInfo::new(4, "gain", "Gain".into(), &spec, -6.0));
        let j = serde_json::to_value(&l).unwrap();
        assert_eq!((j["id"].as_u64(), j["unit"].as_str(), j["min"].as_f64()), (Some(4), Some("dB"), Some(-24.0)));
        assert_eq!(l.id(), 4);
        assert_eq!(l.name(), "Gain");
    }

    /// The whole path with a real LV2 plugin (Linux, liblilv and `swh-lv2` installed; CI
    /// sets `WAVE_REQUIRE_LV2=1`): scan â†’ slot â†’ live instance â†’ parameter â†’ offline render
    /// at the set gain â†’ save â†’ reopen in a fresh engine â†’ the same sound; and plugin
    /// delay compensation from a plugin that reports latency.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_lv2_effect_renders_saves_and_reopens_with_its_settings() {
        use wave_engine::{Engine, Op, Project};
        const AMP: &str = "http://plugin.org.uk/swh-plugins/amp";
        let required = std::env::var_os("WAVE_REQUIRE_LV2").is_some_and(|v| v == "1");
        let plugins = Plugins::new();
        let scan = plugins.scan(false);
        let Some(amp) = scan.plugins.iter().find(|p| p.cid == AMP).cloned() else {
            assert!(!required, "WAVE_REQUIRE_LV2=1 but {AMP} is not available: {:?}", scan.unavailable);
            eprintln!("skipping: {AMP} not installed ({:?})", scan.unavailable);
            return;
        };
        let dir = std::env::temp_dir().join(format!("wave-lv2-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project::routed();
        for m in p.inserts.iter_mut() {
            m.fx.clear();
        }
        let e = Engine::new(p, plugins.factory());
        e.save(&dir.join("song.wave")).unwrap();
        let wav = dir.join("sine.wav");
        let sine: Vec<f32> = (0..48_000).map(|i| 0.25 * (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin()).collect();
        wave_engine::sources::write_wav(&wav, &sine, 48_000).unwrap();
        e.import_audio(&[wav], Some((0, 0.0))).unwrap();
        let rms = |x: &[f32]| (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
        let dry = rms(&e.render(0.0, 1.0, 0.0, 48_000).unwrap());
        assert!(dry > 0.05, "the clip plays ({dry})");

        let ins = e.project().tracks[0].insert;
        let fx = wave_engine::catalog::new_fx(7000, wave_engine::FxKind::Plugin, 120.0);
        let fx = wave_engine::Fx {
            plugin: Some(PluginRef {
                format: amp.format.clone(),
                path: amp.path.clone(),
                cid: amp.cid.clone(),
                name: amp.name.clone(),
                vendor: amp.vendor.clone(),
                state: None,
            }),
            ..fx
        };
        e.apply(&[Op::PutFx { insert_id: ins, fx, index: None }], false, None).unwrap();
        let _rt = e.create_rt(48_000.0, 256);
        assert!(e.state().fx_errors.is_empty(), "{:?}", e.state().fx_errors);
        let gain = match plugins.params(7000).unwrap().into_iter().find(|p| p.name().to_lowercase().contains("gain")) {
            Some(ParamInfo::Lv2(p)) => p,
            other => panic!("no LV2 gain parameter: {other:?}"),
        };
        plugins.set_param(7000, gain.id, (-6.0 - gain.min) / (gain.max - gain.min)).unwrap();
        let want = 10f64.powf(-6.0 / 20.0);
        let wet = rms(&e.render(0.0, 1.0, 0.0, 48_000).unwrap());
        assert!((wet / dry - want).abs() < 0.01, "rendered gain {} want {want}", wet / dry);

        // the setting lives in the project file
        let saved = dir.join("saved.wave");
        e.save(&saved).unwrap();
        let st = e.project().find_fx(7000).unwrap().1.plugin.clone().unwrap().state;
        assert!(st.is_some_and(|s| !s.is_empty()), "no state saved");
        let plugins2 = Plugins::new();
        let e2 = Engine::new(Project::empty(), plugins2.factory());
        e2.open(&saved).unwrap();
        let again = rms(&e2.render(0.0, 1.0, 0.0, 48_000).unwrap());
        assert!((again / dry - want).abs() < 0.01, "reopened gain {} want {want}", again / dry);

        // a plugin that reports latency is compensated (x42 dpl has look-ahead)
        if let Some(dpl) = scan.plugins.iter().find(|p| p.cid.starts_with("http://gareus.org/oss/lv2/dpl#stereo")) {
            let ins1 = e.project().tracks[1].insert;
            let fx = wave_engine::Fx {
                plugin: Some(PluginRef {
                    format: dpl.format.clone(),
                    path: dpl.path.clone(),
                    cid: dpl.cid.clone(),
                    name: dpl.name.clone(),
                    vendor: dpl.vendor.clone(),
                    state: None,
                }),
                ..wave_engine::catalog::new_fx(7001, wave_engine::FxKind::Plugin, 120.0)
            };
            e.apply(&[Op::PutFx { insert_id: ins1, fx, index: None }], false, None).unwrap();
            let lat = Factory(plugins.clone()).latency(7001).unwrap();
            eprintln!("x42 dpl reports {lat} samples");
            assert!(lat > 0, "dpl should report its look-ahead");
            assert_eq!(e.playback_latency(), lat, "the compensation follows the plugin");
        } else {
            assert!(!required, "WAVE_REQUIRE_LV2=1 but x42 dpl is not installed");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "Run in a separate process" end to end with a real LV2 plugin hosted by StinStudio's own
    /// executable: the slot sounds as it does in-process (live parameter, offline render), a
    /// host that dies is reported on its slot once and leaves StinStudio running, and a reload
    /// brings the slot back with the settings it had.
    #[cfg(all(target_os = "linux", not(miri)))]
    #[test]
    fn an_isolated_effect_renders_like_in_process_survives_its_host_crashing_and_reloads() {
        use wave_engine::{Engine, Op, Project};
        const AMP: &str = "http://plugin.org.uk/swh-plugins/amp";
        let required = std::env::var_os("WAVE_REQUIRE_LV2").is_some_and(|v| v == "1");
        // target/<profile>/deps/<this test> → target/<profile>/wave-app (built for the
        // package's integration tests)
        let exe = std::env::current_exe().unwrap();
        let bin = exe.parent().and_then(|d| d.parent()).unwrap().join(format!("wave-app{}", std::env::consts::EXE_SUFFIX));
        if !bin.exists() {
            eprintln!("skipping: {} is not built (run `cargo test -p wave-app`)", bin.display());
            return;
        }
        let spawn = wave_plugin_sandbox::Spawn::Command(Arc::new(move || {
            let mut c = std::process::Command::new(&bin);
            c.env(wave_plugin_scan::worker::FORMAT_ENV, wave_plugin_sandbox::FORMAT).env(wave_plugin_scan::worker::MODULE_ENV, "-");
            c
        }));
        let amp = PluginRef {
            format: PluginRef::LV2.into(),
            path: String::new(),
            cid: AMP.into(),
            name: "Amp".into(),
            vendor: String::new(),
            state: None,
        };
        if let Err(e) = wave_lv2::instantiate(AMP, None, 48_000.0, 256) {
            assert!(!required, "WAVE_REQUIRE_LV2=1 but {AMP} does not load: {e}");
            eprintln!("skipping: {AMP} not available ({e})");
            return;
        }
        let plugins = Plugins::for_tests(spawn);
        plugins.set_isolated(&amp, true).unwrap();
        assert!(plugins.is_isolated(&amp));

        let mut p = Project::routed();
        for m in p.inserts.iter_mut() {
            m.fx.clear();
        }
        let e = Engine::new(p, plugins.factory());
        let dir = std::env::temp_dir().join(format!("wave-isolated-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("sine.wav");
        let sine: Vec<f32> = (0..48_000).map(|i| 0.25 * (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin()).collect();
        wave_engine::sources::write_wav(&wav, &sine, 48_000).unwrap();
        e.import_audio(&[wav], Some((0, 0.0))).unwrap();
        let rms = |x: &[f32]| (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
        let dry = rms(&e.render(0.0, 1.0, 0.0, 48_000).unwrap());

        let ins = e.project().tracks[0].insert;
        let fx = wave_engine::Fx { plugin: Some(amp.clone()), ..wave_engine::catalog::new_fx(7000, wave_engine::FxKind::Plugin, 120.0) };
        e.apply(&[Op::PutFx { insert_id: ins, fx, index: None }], false, None).unwrap();
        let _rt = e.create_rt(48_000.0, 256);
        assert!(e.state().fx_errors.is_empty(), "{:?}", e.state().fx_errors);
        let pid = match plugins.handle(7000).unwrap() {
            Handle::Isolated(h) => h.pid(),
            _ => panic!("the slot runs in-process"),
        };
        assert_ne!(pid, std::process::id());

        // parameters cross the process boundary in the shape the UI reads
        let gain = plugins.params(7000).unwrap().into_iter().find(|p| p.name().to_lowercase().contains("gain")).expect("a gain control");
        let j = serde_json::to_value(&gain).unwrap();
        let (min, max) = (j["min"].as_f64().unwrap(), j["max"].as_f64().unwrap());
        assert_eq!(j["symbol"], "gain", "the format host's own fields come through: {j}");
        plugins.set_param(7000, gain.id(), (-6.0 - min) / (max - min)).unwrap();
        let want = 10f64.powf(-6.0 / 20.0);
        let wet = rms(&e.render(0.0, 1.0, 0.0, 48_000).unwrap());
        assert!((wet / dry - want).abs() < 0.01, "rendered gain {} want {want}", wet / dry);
        assert!(!e.poll_plugin_failures(), "nothing has stopped");

        // the host dies as a crashing plugin would (a signal sent with kill: std's SIGSEGV handler
        // only lets a real fault through; real faults are covered in wave-plugin-sandbox)
        // SAFETY: a signal to the child process this test started
        assert_eq!(unsafe { libc::kill(pid as i32, libc::SIGABRT) }, 0);
        let t = std::time::Instant::now();
        // the engine's housekeeping polls too: whichever poll sees it first puts it on the slot
        while !e.state().fx_errors.contains_key(&7000) {
            e.poll_plugin_failures();
            assert!(t.elapsed() < std::time::Duration::from_secs(5), "the stop was never reported");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let err = e.state().fx_errors[&7000].clone();
        assert!(err.contains(PLUGIN_STOPPED) && err.contains("crashed"), "{err}");
        assert!(!e.poll_plugin_failures(), "reported once");

        // reload: a new host, with the gain the old one had
        e.reload_plugin(7000).unwrap();
        assert!(e.state().fx_errors.is_empty(), "{:?}", e.state().fx_errors);
        let again = match plugins.handle(7000).unwrap() {
            Handle::Isolated(h) => {
                assert!(h.failure().is_none());
                h.pid()
            }
            _ => panic!("the reloaded slot runs in-process"),
        };
        assert_ne!(again, pid, "a new process");
        let back = rms(&e.render(0.0, 1.0, 0.0, 48_000).unwrap());
        assert!((back / dry - want).abs() < 0.01, "reloaded gain {} want {want}", back / dry);

        // a render whose own plugin process stops fails instead of writing silence
        let pids = |plugins: &Plugins| -> std::collections::HashSet<u32> {
            let _ = plugins; // the render's hosts are children of this process
            let out = std::process::Command::new("pgrep").args(["-P", &std::process::id().to_string()]).output().unwrap();
            String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.trim().parse().ok()).collect()
        };
        let before = pids(&plugins);
        let killer = std::thread::spawn({
            let plugins = plugins.clone();
            move || {
                let t = std::time::Instant::now();
                while t.elapsed() < std::time::Duration::from_secs(10) {
                    if let Some(&render_host) = pids(&plugins).difference(&before).next() {
                        // once it has loaded the plugin and the render is under way
                        std::thread::sleep(std::time::Duration::from_millis(150));
                        // SAFETY: a signal to the render's own plugin host, a child of this process
                        unsafe { libc::kill(render_host as i32, libc::SIGABRT) };
                        return true;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                false
            }
        });
        // the plugin keeps processing through the silent part of a long render
        e.set_silence_skip(false);
        let t = std::time::Instant::now();
        let long = e.render(0.0, 400.0, 0.0, 48_000);
        assert!(t.elapsed() < std::time::Duration::from_secs(20), "the render stopped early, not after a timeout ({:?})", t.elapsed());
        assert!(killer.join().unwrap(), "the render's host was never seen");
        let Err(err) = long.map(|v| v.len()) else { panic!("a render with a stopped plugin is an error") };
        let err = err.to_string();
        assert!(err.contains("Amp stopped during the render") && err.contains("crashed"), "{err}");
        assert!(e.state().fx_errors.is_empty(), "the live slot is fine: {:?}", e.state().fx_errors);
        e.set_silence_skip(true);

        // the choice changes back and forth with the settings made since (no save in between):
        // into StinStudio with the gain the separate process had, and out again with a new one
        let level = |e: &Engine| rms(&e.render(0.0, 1.0, 0.0, 48_000).unwrap()) / dry;
        plugins.set_isolated(&amp, false).unwrap();
        e.reload_plugin(7000).unwrap();
        assert!(!matches!(plugins.handle(7000).unwrap(), Handle::Isolated(_)), "back in-process");
        assert!((level(&e) - want).abs() < 0.01, "in-process gain {} want {want}", level(&e));
        plugins.set_param(7000, gain.id(), (-12.0 - min) / (max - min)).unwrap();
        plugins.set_isolated(&amp, true).unwrap();
        e.reload_plugin(7000).unwrap();
        assert!(matches!(plugins.handle(7000).unwrap(), Handle::Isolated(_)), "separate again");
        let want = 10f64.powf(-12.0 / 20.0);
        assert!((level(&e) - want).abs() < 0.01, "isolated gain {} want {want}", level(&e));
        assert!(e.state().fx_errors.is_empty(), "{:?}", e.state().fx_errors);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_plugin_of_an_unknown_format_is_a_load_error_not_a_panic() {
        let f = Plugins::new().factory();
        let p = PluginRef { format: "au".into(), path: "x".into(), cid: "y".into(), name: "Z".into(), vendor: String::new(), state: None };
        let err = f.create(1, &p, 48_000.0, 256, true).err().unwrap();
        assert!(err.contains("does not host `au`"), "{err}");
        // and an LV2 that is not installed (or a platform without LV2) is a sentence too
        let p = PluginRef {
            format: "lv2".into(),
            path: String::new(),
            cid: "urn:wave:not-installed".into(),
            name: "Gone".into(),
            vendor: String::new(),
            state: None,
        };
        let err = f.create(2, &p, 48_000.0, 256, true).err().unwrap();
        assert!(err.starts_with("Gone (LV2): "), "{err}");
        assert!(f.latency(2).is_none() && f.state(2).is_none());
    }
}
