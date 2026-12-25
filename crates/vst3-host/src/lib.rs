//! `wave-vst3` -- VST3 plugins for the StinStudio engine: stereo insert effects and Channel Rack
//! instruments.
//!
//! A hosted VST3 plugin is split in two:
//!
//! - a [`Vst3Effect`] (returned as `Box<dyn wave_engine::Processor>`), which
//!   the engine puts in a mixer insert's FX chain and the audio thread runs --
//!   real-time safe, no locks, no allocation;
//! - a [`Vst3Handle`] (`Send + Sync`, cheap clone) the app keeps per effect for
//!   everything else: parameters, state, the editor window.
//!
//! # The whole API
//!
//! ```ignore
//! // discovery (crash-proof: unknown modules are opened in child processes)
//! pub fn default_search_paths() -> Vec<PathBuf>;
//! pub fn scan(rescan: bool) -> Vec<PluginInfo>;      // effects only; cached
//! pub fn scan_instruments(rescan: bool) -> Vec<PluginInfo>; // instruments; same cache
//! pub fn run_scan_worker_if_requested() -> bool;     // first thing in main()
//!
//! // hosting
//! pub fn set_main_thread_executor(post: impl Fn(MainThreadJob) + Send + Sync + 'static) -> bool;
//! pub fn instantiate(path: &str, cid: &str, state: Option<&[u8]>, sample_rate: f32, max_block: usize)
//!     -> Result<(Box<dyn wave_engine::Processor>, Vst3Handle), Vst3Error>;
//! pub fn instantiate_instrument(path: &str, cid: &str, state: Option<&[u8]>, sample_rate: f32, max_block: usize, offline: bool)
//!     -> Result<(Box<dyn wave_engine::Instrument>, Vst3Handle), Vst3Error>;
//!
//! impl Vst3Handle {
//!     pub fn info(&self) -> &PluginInfo;
//!     pub fn params(&self) -> Vec<ParamInfo>;                       // {id, name, value, display, def}
//!     pub fn set_param(&self, id: u32, value: f64) -> Result<(), Vst3Error>;   // normalized 0..=1
//!     pub fn get_state(&self) -> Result<Vec<u8>, Vst3Error>;
//!     pub fn take_state_changed(&self) -> bool;
//!     pub fn has_editor(&self) -> bool;
//!     pub fn is_editor_open(&self) -> bool;
//!     pub fn open_editor(&self, windows: &wave_plugin_windows::Service) -> Result<(), Vst3Error>; // UI thread
//!     pub fn close_editor(&self) -> Result<(), Vst3Error>;                                        // UI thread
//! }
//! ```
//!
//! [`PluginInfo`] and [`ParamInfo`] serialise to the camelCase shapes of the
//! `plugin_scan` / `plugin_params` commands in `docs/architecture.md` (the older
//! `vst3_scan` / `vst3_params` session and CLI verb names serve the same shapes).
//!
//! # How the app wires it (Tauri)
//!
//! **1. `main()`, before anything else** -- the app binary is its own scan
//! worker:
//!
//! ```ignore
//! fn main() {
//!     if wave_vst3::run_scan_worker_if_requested() { return; } // a worker exits inside
//!     tauri::Builder::default() /* ... */
//! }
//! ```
//!
//! **2. `setup` (runs on the main thread)** -- route plugin work to the UI
//! thread, and create the window service there:
//!
//! ```ignore
//! .setup(|app| {
//!     let handle = app.handle().clone();
//!     wave_vst3::set_main_thread_executor(move |job| { let _ = handle.run_on_main_thread(job); });
//!     app.manage(wave_plugin_windows::Service::new());
//!     Ok(())
//! })
//! ```
//!
//! **3. Commands.**
//! - `plugin_scan {rescan}` -> [`scan`]. Slow on a cold rescan: use an `async`
//!   command (a worker thread), never the UI thread.
//! - Building an insert chain (`putFx` with a `vst3` effect, project open) ->
//!   [`instantiate`] off the audio thread and off the UI thread (it blocks
//!   while the UI thread runs the plugin's setup); hand the processor to the
//!   engine like any built-in effect, keep the [`Vst3Handle`] by fx id. Store
//!   [`Vst3Handle::get_state`] in the project's `plugin.state` on save (and
//!   whenever [`Vst3Handle::take_state_changed`] says so).
//! - `plugin_params {fxId}` -> [`Vst3Handle::params`]; `plugin_set_param` ->
//!   [`Vst3Handle::set_param`] (never blocks). From an `async` command.
//! - `plugin_editor {fxId, open, title?, subtitle?}` -> must run on the UI thread:
//!
//!   ```ignore
//!   let app2 = app.clone();
//!   app.run_on_main_thread(move || {
//!       let windows = app2.state::<wave_plugin_windows::Service>();
//!       let result = if open { handle.open_editor(&windows, &label) } else { handle.close_editor() };
//!       // report `result` back through a channel if the command should await it
//!   })?;
//!   ```
//!   An open editor services itself (resize, DPI, the close button) from its
//!   window's timer; there is no per-frame call. [`Vst3Handle::is_editor_open`]
//!   tells the UI when the user closed it.
//!
//! **4. Shutdown (`RunEvent::Exit`, main thread)**, in this order:
//! `windows.close_all()` (editors detach before their windows die), stop the
//! audio stream and drop the engine graph (the [`Vst3Effect`]s), drop the
//! handles. The plugin instances are then torn down right there, on the UI
//! thread.
//!
//! # Threading rules in one place
//!
//! | what | thread |
//! | --- | --- |
//! | `Processor::process` | audio thread (RT-safe) |
//! | `Processor::prepare` | engine, off the audio thread; re-activates on the UI thread (blocking) if the rate or block grows |
//! | dropping a `Vst3Effect` | any thread but the audio thread |
//! | `instantiate`, `params`, `get_state` | any non-RT thread; block on a UI-thread job. Never call them while holding a lock the UI thread may wait on |
//! | `set_param`, `take_state_changed`, `is_editor_open`, `info` | any thread, non-blocking |
//! | `open_editor`, `close_editor`, `wave_plugin_windows::Service` | the UI thread only |
//! | `scan` | a worker thread |
//!
//! Without an executor (tests, a headless tool) plugin work simply runs on the
//! calling thread.
//!
//! # Crash isolation, and what it does not cover
//!
//! Scanning runs third-party code in child processes (see [`scan`]): a module
//! that crashes or hangs (a licence dialog) is block-listed, persisted, and
//! never opened again until its line is removed from the block list file. A
//! scan of an unchanged machine opens nothing. *Hosting* necessarily loads the
//! plugin into StinStudio's process; a plugin that crashes while processing takes the
//! app with it, as in every DAW without per-plugin sandboxing.
//!
//! # Platforms
//!
//! Windows and Linux support native editors. macOS loads native VST3 bundles
//! with Core Foundation and uses the host parameter controls.

mod editor;
mod effect;
mod error;
mod host;
mod main_thread;
mod message;
mod module;
mod run_loop;
mod scan;
mod state;

pub use effect::{instantiate, instantiate_instrument, ParamInfo, Vst3Effect, Vst3Handle, Vst3Instrument};
pub use error::Vst3Error;
pub use host::MAX_STATE_BYTES;
pub use main_thread::{on_main_thread, set_main_thread_executor, MainThreadJob};
pub use scan::{
    add_bundled_dir, block_module, default_search_paths, run_scan_worker_if_requested, scan, scan_both, scan_instruments, scan_inventory,
    search_folders, worker_handler, PluginInfo, SCAN_WORKER_BIN,
};

/// Path to fingerprint when caching a scan or an instantiation verdict.
/// If a bundle is incomplete, watch its directory until it can be resolved.
pub fn fingerprint_path(module: &std::path::Path) -> std::path::PathBuf {
    module::resolve_binary(module).unwrap_or_else(|_| module.to_path_buf())
}

/// Test seams. Not part of the API; used by this crate's integration tests.
#[doc(hidden)]
pub mod testing {
    use std::path::{Path, PathBuf};

    use wave_plugin_scan::{ModuleScan, WorkerSpawn};

    use crate::scan::ScannedClass;

    /// One scan pass over `roots` with an in-memory cache and block list,
    /// opening modules with `worker` (or in this process when `None`).
    /// Returns the effects found, the child processes started and the
    /// modules block-listed by this pass.
    pub fn scan_roots(roots: &[PathBuf], worker: Option<&Path>) -> (Vec<crate::PluginInfo>, usize, Vec<PathBuf>) {
        let spawn = worker.map_or(WorkerSpawn::InProcess, |path| WorkerSpawn::Program(path.to_path_buf()));
        let scanner = ModuleScan::<ScannedClass>::in_memory().with_spawn(spawn);
        let modules = crate::scan::module_paths(roots);
        let pass = scanner.scan_all(&modules);
        let effects = crate::scan::scan_with(&scanner, roots, false);
        (effects, pass.children, pass.newly_blocked)
    }

    /// The instruments a scan of `roots` lists (in-memory cache, modules opened by `worker`).
    pub fn scan_instrument_roots(roots: &[PathBuf], worker: Option<&Path>) -> Vec<crate::PluginInfo> {
        let spawn = worker.map_or(WorkerSpawn::InProcess, |path| WorkerSpawn::Program(path.to_path_buf()));
        let scanner = ModuleScan::<ScannedClass>::in_memory().with_spawn(spawn);
        crate::scan::scan_with_filter(&scanner, roots, true, ScannedClass::is_instrument)
    }

    /// The modules under `roots` that do not open in this process, with why (a missing shared
    /// library, a refused `InitDll`, no factory). Opens each library: call it only for modules
    /// a scan worker already opened without crashing.
    pub fn unopenable_modules(roots: &[PathBuf]) -> Vec<(PathBuf, String)> {
        crate::scan::module_paths(roots)
            .into_iter()
            .filter_map(|path| crate::module::Module::shared(&path).err().map(|e| (path, e.to_string())))
            .collect()
    }

    /// [`instantiate`](crate::instantiate) returning the concrete effect.
    pub fn instantiate_effect(
        path: &str,
        cid: &str,
        state: Option<&[u8]>,
        sample_rate: f32,
        max_block: usize,
    ) -> Result<(crate::Vst3Effect, crate::Vst3Handle), crate::Vst3Error> {
        crate::effect::instantiate_effect(path, cid, state, sample_rate, max_block)
    }
}
