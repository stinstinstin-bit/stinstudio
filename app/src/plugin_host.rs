//! The plugin host process's side of "Run in a separate process": StinStudio's executable,
//! started with `WAVE_SCAN_WORKER=plugin-host`, loads one VST3, CLAP or LV2 plugin with the
//! same format hosts StinStudio uses in-process and serves it to the parent
//! (`wave_plugin_sandbox::serve_if_requested`).

use std::sync::Once;

use wave_engine::PluginRef;
use wave_plugin_sandbox::{Audio, Control, Loaded, OpenSpec};

/// **Call first in `main`.** In a plugin host process this serves the parent and exits.
pub fn run_if_requested() {
    if !wave_plugin_sandbox::requested() {
        return;
    }
    // the plugin's window is made and pumped here, on the main thread, before any plugin loads:
    // a plugin asks for the run loop (VST3 `IRunLoop`, CLAP's timers) when it is created
    wave_plugin_windows::host_process::prepare();
    #[cfg(target_os = "linux")]
    LOOP.with(|lp| wave_plugin_windows::event_loop::install(lp.clone()));
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX};
        // SAFETY: a process-wide flag. A crashing plugin ends the process at once (StinStudio
        // reports it) instead of leaving it, and its window, behind Windows' error dialog.
        unsafe {
            SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        }
    }
    wave_plugin_sandbox::serve_if_requested(open, idle);
}

#[cfg(target_os = "linux")]
thread_local! {
    /// The host's UI loop: reads the X connection, runs the plugin's timers and descriptors.
    static LOOP: std::rc::Rc<wave_plugin_windows::event_loop::PollLoop> = wave_plugin_windows::event_loop::PollLoop::new();
}

thread_local! {
    /// The plugin's window lives here, made on first use (main thread).
    static WINDOWS: std::cell::OnceCell<wave_plugin_windows::Service> = const { std::cell::OnceCell::new() };
}

/// The host's window service, with its header's clicks sent to the parent as events
/// (`crate::plugins::Plugins::editor` turns them into the UI's events).
fn with_windows<T>(f: impl FnOnce(&wave_plugin_windows::Service) -> T) -> T {
    WINDOWS.with(|cell| {
        let w = cell.get_or_init(|| {
            use serde_json::json;
            use wave_plugin_sandbox::send_event;
            use wave_plugin_windows::host_process::allow_foreground;
            let w = wave_plugin_windows::Service::new();
            w.set_settings_handler(std::rc::Rc::new(|id| {
                // StinStudio brings its own window forward for the settings
                allow_foreground(None);
                send_event(json!({ "kind": "settings", "id": id }));
            }));
            w.set_pinned_handler(std::rc::Rc::new(|id, pinned| {
                send_event(json!({ "kind": "pin", "id": id, "pinned": pinned }));
            }));
            w.set_key_handler(std::rc::Rc::new(|k: &wave_plugin_windows::KeyEvent| {
                let m = k.mods;
                send_event(json!({ "kind": "key", "id": k.tag, "code": k.code, "key": k.key, "down": k.down,
                                   "shift": m.shift, "ctrl": m.ctrl, "alt": m.alt }));
            }));
            w.set_keys_to_plugin_handler(std::rc::Rc::new(|id, on| {
                send_event(json!({ "kind": "keys", "id": id, "toPlugin": on }));
            }));
            w.set_channel_handler(std::rc::Rc::new(|id, e: &wave_plugin_windows::ChanEvent| {
                let mut ev = json!({ "kind": "chan", "payload": crate::plugin_header::chan_payload(id, e, None, None) });
                if let wave_plugin_windows::ChanEvent::InsertMenu { at } = e {
                    // the list opens in StinStudio's window, which places it from these
                    allow_foreground(None);
                    ev["at"] = json!(at);
                    ev["window"] = json!(WINDOWS.with(|c| c.get().and_then(|w| w.window_rect(id))));
                }
                send_event(ev);
            }));
            w
        });
        f(w)
    })
}

/// Plugin UI-thread work (VST3, CLAP) runs on this process's main thread, where `open` runs:
/// what a plugin posts from its audio thread is queued there, never run on the audio thread.
fn install_executors() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        wave_vst3::set_main_thread_executor(|job| {
            wave_plugin_sandbox::post_to_main(job);
        });
        wave_clap::set_main_thread_executor(|job| {
            wave_plugin_sandbox::post_to_main(job);
        });
    });
}

fn open(spec: &OpenSpec, state: Option<&[u8]>) -> Result<Loaded, String> {
    install_executors();
    let (sr, max_block) = (spec.sample_rate, spec.max_block.max(1) as usize);
    let named = |e: String| format!("{}: {e}", spec.name);
    match (spec.format.as_str(), spec.instrument) {
        (PluginRef::VST3, false) => {
            let (p, h) = wave_vst3::instantiate(&spec.path, &spec.cid, state, sr, max_block).map_err(|e| named(e.to_string()))?;
            Ok(Loaded { audio: Audio::Effect(p), control: Box::new(Vst3(h)) })
        }
        (PluginRef::VST3, true) => {
            let (i, h) = wave_vst3::instantiate_instrument(&spec.path, &spec.cid, state, sr, max_block, spec.offline)
                .map_err(|e| named(e.to_string()))?;
            Ok(Loaded { audio: Audio::Instrument(i), control: Box::new(Vst3(h)) })
        }
        (PluginRef::CLAP, false) => {
            let (p, h) = wave_clap::instantiate(&spec.path, &spec.cid, state, sr, max_block).map_err(|e| named(e.to_string()))?;
            Ok(Loaded { audio: Audio::Effect(p), control: Box::new(Clap(h)) })
        }
        (PluginRef::CLAP, true) => {
            let (i, h) =
                wave_clap::instantiate_instrument(&spec.path, &spec.cid, state, sr, max_block).map_err(|e| named(e.to_string()))?;
            Ok(Loaded { audio: Audio::Instrument(i), control: Box::new(Clap(h)) })
        }
        (PluginRef::LV2, false) => {
            let (p, h) = wave_lv2::instantiate(&spec.cid, state, sr, max_block).map_err(named)?;
            Ok(Loaded { audio: Audio::Effect(p), control: Box::new(Lv2(h)) })
        }
        (f, inst) => Err(named(format!("StinStudio does not host `{f}` {}", if inst { "instruments" } else { "plugins" }))),
    }
}

/// Between messages: what the platform's UI loop needs to keep a plugin's own timers and
/// queued main-thread work going (JUCE posts to the main run loop on macOS), and the plugin's
/// window. Asks to come back sooner while a window is open, so it follows the mouse.
fn idle() -> std::time::Duration {
    #[cfg(target_os = "linux")]
    LOOP.with(|lp| lp.run_once(std::time::Duration::ZERO));
    wave_plugin_windows::host_process::pump();
    let open = WINDOWS.with(|c| c.get().is_some_and(|w| w.open_count() > 0));
    #[cfg(target_os = "macos")]
    {
        #[link(name = "CoreFoundation", kind = "framework")]
        extern "C" {
            static kCFRunLoopDefaultMode: *const std::ffi::c_void;
            fn CFRunLoopRunInMode(mode: *const std::ffi::c_void, seconds: f64, return_after_source_handled: u8) -> i32;
        }
        // SAFETY: runs the calling (main) thread's own run loop once, without waiting
        unsafe {
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.0, 0);
        }
    }
    std::time::Duration::from_millis(if open { 4 } else { 10 })
}

/// The format host's editor calls, the same for the three formats.
trait Editor {
    fn has_editor(&self) -> bool;
    fn is_editor_open(&self) -> bool;
    fn open_editor(&self, w: &wave_plugin_windows::Service, label: &wave_plugin_windows::Label) -> Result<(), String>;
    fn close_editor(&self) -> Result<(), String>;
    fn set_editor_pinned(&self, pinned: bool);
}

impl Editor for wave_vst3::Vst3Handle {
    fn has_editor(&self) -> bool {
        wave_vst3::Vst3Handle::has_editor(self)
    }
    fn is_editor_open(&self) -> bool {
        wave_vst3::Vst3Handle::is_editor_open(self)
    }
    fn open_editor(&self, w: &wave_plugin_windows::Service, label: &wave_plugin_windows::Label) -> Result<(), String> {
        wave_vst3::Vst3Handle::open_editor(self, w, label).map_err(crate::plugins::vst3_editor_error)
    }
    fn close_editor(&self) -> Result<(), String> {
        wave_vst3::Vst3Handle::close_editor(self).map_err(crate::plugins::vst3_editor_error)
    }
    fn set_editor_pinned(&self, pinned: bool) {
        let _ = wave_vst3::Vst3Handle::set_editor_pinned(self, pinned);
    }
}

impl Editor for wave_clap::ClapHandle {
    fn has_editor(&self) -> bool {
        wave_clap::ClapHandle::has_editor(self)
    }
    fn is_editor_open(&self) -> bool {
        wave_clap::ClapHandle::is_editor_open(self)
    }
    fn open_editor(&self, w: &wave_plugin_windows::Service, label: &wave_plugin_windows::Label) -> Result<(), String> {
        wave_clap::ClapHandle::open_editor(self, w, label).map_err(crate::plugins::clap_editor_error)
    }
    fn close_editor(&self) -> Result<(), String> {
        wave_clap::ClapHandle::close_editor(self).map_err(crate::plugins::clap_editor_error)
    }
    fn set_editor_pinned(&self, pinned: bool) {
        wave_clap::ClapHandle::set_editor_pinned(self, pinned);
    }
}

impl Editor for wave_lv2::Lv2Handle {
    fn has_editor(&self) -> bool {
        wave_lv2::Lv2Handle::has_editor(self)
    }
    fn is_editor_open(&self) -> bool {
        wave_lv2::Lv2Handle::is_editor_open(self)
    }
    fn open_editor(&self, w: &wave_plugin_windows::Service, label: &wave_plugin_windows::Label) -> Result<(), String> {
        wave_lv2::Lv2Handle::open_editor(self, w, label)
    }
    fn close_editor(&self) -> Result<(), String> {
        wave_lv2::Lv2Handle::close_editor(self)
    }
    fn set_editor_pinned(&self, pinned: bool) {
        wave_lv2::Lv2Handle::set_editor_pinned(self, pinned);
    }
}

/// What the parent asks about the plugin's window (`crate::plugins::Plugins::editor` and the
/// header commands): one JSON object with an `op`.
fn ui(ed: &dyn Editor, call: serde_json::Value) -> Result<serde_json::Value, String> {
    use serde_json::Value;
    let tag = call["tag"].as_u64().unwrap_or(0);
    let flag = |k: &str| call[k].as_bool().unwrap_or(false);
    // the typing keyboard is StinStudio's: every call that opens a window brings its state
    let keys = || {
        wave_plugin_windows::set_typing_keyboard(flag("typing"));
        wave_plugin_windows::set_scale_layout(flag("scale"));
        wave_plugin_windows::set_straight_layout(flag("straight"));
    };
    match call["op"].as_str().unwrap_or("") {
        "open" => {
            keys();
            if !ed.has_editor() {
                return Err(crate::plugins::NO_EDITOR.into());
            }
            let opening = cfg!(any(windows, target_os = "macos")) && !ed.is_editor_open();
            if opening {
                wave_plugin_windows::set_keys_to_plugin(tag, flag("keysToPlugin"));
            }
            let label = wave_plugin_windows::Label {
                title: call["title"].as_str().unwrap_or_default().to_owned(),
                subtitle: call["subtitle"].as_str().unwrap_or_default().to_owned(),
                tag,
            };
            let r = with_windows(|w| {
                if let Some(owner) = call["owner"].as_i64() {
                    w.set_owner_window(owner as isize);
                }
                ed.open_editor(w, &label)
            });
            if opening && r.is_err() {
                wave_plugin_windows::set_keys_to_plugin(tag, false);
            }
            r?;
            ed.set_editor_pinned(flag("pinned"));
            Ok(Value::Null)
        }
        "close" => ed.close_editor().map(|_| Value::Null),
        "isOpen" => Ok(Value::Bool(ed.is_editor_open())),
        "keys" => {
            keys();
            Ok(Value::Null)
        }
        "rect" => Ok(serde_json::json!(WINDOWS.with(|c| c.get().and_then(|w| w.window_rect(tag))))),
        "show" => {
            let at = call["at"].as_array().and_then(|a| Some((a.first()?.as_i64()? as i32, a.get(1)?.as_i64()? as i32)));
            match WINDOWS.with(|c| c.get().map(|w| w.set_visible(tag, flag("visible"), at))) {
                Some(r) => r.map(Value::Bool).map_err(|e| e.to_string()),
                None => Ok(Value::Bool(false)),
            }
        }
        "strip" => {
            let strip: Option<crate::plugin_header::StripDto> = serde_json::from_value(call["strip"].clone()).map_err(|e| e.to_string())?;
            match WINDOWS.with(|c| c.get().map(|w| w.set_strip(tag, strip.map(crate::plugin_header::StripDto::into_strip)))) {
                Some(r) => r.map(|_| Value::Null).map_err(|e| e.to_string()),
                None => Ok(Value::Null),
            }
        }
        op => Err(format!("unknown window call `{op}`")),
    }
}

fn to_json<T: serde::Serialize>(v: T) -> Result<serde_json::Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

struct Vst3(wave_vst3::Vst3Handle);
struct Clap(wave_clap::ClapHandle);
struct Lv2(wave_lv2::Lv2Handle);

// the editor is detached from its window before the plugin goes (as `Service::close_all`
// does in StinStudio at exit)
impl Drop for Vst3 {
    fn drop(&mut self) {
        if self.0.is_editor_open() {
            let _ = self.0.close_editor();
        }
    }
}
impl Drop for Clap {
    fn drop(&mut self) {
        if self.0.is_editor_open() {
            let _ = self.0.close_editor();
        }
    }
}
impl Drop for Lv2 {
    fn drop(&mut self) {
        if self.0.is_editor_open() {
            let _ = self.0.close_editor();
        }
    }
}

impl Control for Vst3 {
    fn ui(&self, call: serde_json::Value) -> Result<serde_json::Value, String> {
        ui(&self.0, call)
    }
    fn state(&self) -> Result<Vec<u8>, String> {
        self.0.get_state().map_err(|e| e.to_string())
    }
    fn params(&self) -> Result<serde_json::Value, String> {
        to_json(self.0.params())
    }
    fn set_param(&self, id: u32, value: f64) -> Result<(), String> {
        self.0.set_param(id, value).map_err(|e| e.to_string())
    }
    fn latency(&self) -> usize {
        self.0.latency()
    }
    fn take_state_changed(&self) -> bool {
        self.0.take_state_changed()
    }
}

impl Control for Clap {
    fn ui(&self, call: serde_json::Value) -> Result<serde_json::Value, String> {
        ui(&self.0, call)
    }
    fn state(&self) -> Result<Vec<u8>, String> {
        self.0.get_state().map_err(|e| e.to_string())
    }
    fn params(&self) -> Result<serde_json::Value, String> {
        to_json(self.0.params())
    }
    fn set_param(&self, id: u32, value: f64) -> Result<(), String> {
        self.0.set_param(id, value).map_err(|e| e.to_string())
    }
    fn latency(&self) -> usize {
        self.0.latency()
    }
    fn take_state_changed(&self) -> bool {
        self.0.take_state_changed()
    }
}

impl Control for Lv2 {
    fn ui(&self, call: serde_json::Value) -> Result<serde_json::Value, String> {
        ui(&self.0, call)
    }
    fn state(&self) -> Result<Vec<u8>, String> {
        self.0.get_state()
    }
    fn params(&self) -> Result<serde_json::Value, String> {
        to_json(self.0.params())
    }
    fn set_param(&self, id: u32, value: f64) -> Result<(), String> {
        self.0.set_param(id, value)
    }
    fn latency(&self) -> usize {
        self.0.latency()
    }
    fn take_state_changed(&self) -> bool {
        self.0.take_state_changed()
    }
}
