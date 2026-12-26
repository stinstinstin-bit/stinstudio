//! Linux: GTK's glib main loop, lent to plugin windows and plugins.
//!
//! Tauri runs GTK's main loop on the main thread. Installed as
//! `wave_plugin_windows::event_loop` there, it reads StinStudio's X11 connection for the plugin
//! windows and serves the file descriptors and timers VST3 plugins register through
//! `Linux::IRunLoop` (JUCE- and DPF-built plugins depend on it). Every callback runs on the
//! main thread, where VST3 wants all non-audio plugin work.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::rc::Rc;
use std::time::Duration;

use glib::ControlFlow;
use wave_plugin_windows::event_loop::{EventLoop, SourceKey};

#[derive(Default)]
struct GlibLoop {
    next: std::cell::Cell<u64>,
    sources: RefCell<HashMap<u64, glib::SourceId>>,
}

impl GlibLoop {
    fn key(&self) -> u64 {
        let k = self.next.get() + 1;
        self.next.set(k);
        k
    }
}

impl EventLoop for GlibLoop {
    fn watch_fd(&self, fd: i32, mut callback: Box<dyn FnMut()>) -> Option<SourceKey> {
        let key = self.key();
        let condition = glib::IOCondition::IN | glib::IOCondition::HUP | glib::IOCondition::ERR;
        let id = glib::source::unix_fd_add_local(fd, condition, move |_, _| {
            callback();
            ControlFlow::Continue
        });
        self.sources.borrow_mut().insert(key, id);
        Some(SourceKey(key))
    }

    fn add_timer(&self, period: Duration, mut callback: Box<dyn FnMut()>) -> SourceKey {
        let key = self.key();
        let id = glib::source::timeout_add_local(period.max(Duration::from_millis(1)), move || {
            callback();
            ControlFlow::Continue
        });
        self.sources.borrow_mut().insert(key, id);
        SourceKey(key)
    }

    fn remove(&self, key: SourceKey) {
        // removing a source from inside its own callback is fine in glib: the closure is
        // dropped after the dispatch returns
        if let Some(id) = self.sources.borrow_mut().remove(&key.0) {
            id.remove();
        }
    }
}

/// Install the loop. Call on the main thread (Tauri's `setup`).
pub fn install() {
    wave_plugin_windows::event_loop::install(Rc::new(GlibLoop::default()));
}

/// Whether StinStudio should run its GTK window through XWayland. Plugin interfaces on Linux are X11
/// windows (VST3 `X11EmbedWindowID`, LV2 `X11UI`), and an X11 window can only stay above the
/// app's window (`WM_TRANSIENT_FOR`) when that window is an X11 window too: under a native
/// Wayland window every click on StinStudio sends the plugin windows behind it. Bitwig, REAPER and
/// Ardour run as X11 clients for the same reason. `WAVE_WAYLAND=1`, or a `GDK_BACKEND` the
/// user set, keeps their choice.
pub fn wants_x11(gdk_backend: Option<&str>, wave_wayland: Option<&str>, wayland_display: Option<&str>, display: Option<&str>) -> bool {
    let set = |v: Option<&str>| v.is_some_and(|v| !v.trim().is_empty());
    !set(gdk_backend) && wave_wayland.map(str::trim) != Some("1") && set(wayland_display) && set(display)
}

/// Apply [`wants_x11`] to this process. Call first thing, before GTK starts and before any
/// other thread exists (it sets an environment variable).
pub fn prefer_x11() {
    let var = |k: &str| std::env::var(k).ok();
    if wants_x11(
        var("GDK_BACKEND").as_deref(),
        var("WAVE_WAYLAND").as_deref(),
        var("WAYLAND_DISPLAY").as_deref(),
        var("DISPLAY").as_deref(),
    ) {
        std::env::set_var("GDK_BACKEND", "x11");
    }
}

const DISABLE_DMABUF: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
const FORCE_SHM: &str = "WEBKIT_DMABUF_RENDERER_FORCE_SHM";
/// Read only by Ubuntu's and Debian's `disable-nvidia-dmabuf.patch`, where it skips the NVIDIA
/// check. In the 22.04 build of WebKitGTK 2.50.4 that the AppImage bundles, the check runs
/// before shared-memory transport is enabled, so on NVIDIA it turns compositing off even with
/// [`FORCE_SHM`] set: the web process paints on the CPU (no ThreadedCompositor) and its main
/// thread pegs a core. Later revisions (24.04's 2.52.6-0ubuntu0.24.04.2) check only after
/// enabling shared memory. With [`FORCE_SHM`] set WebKit never uses hardware buffers, which is
/// all the check guards against, so bypassing it is safe; see [`AUTO_SHM_VARS`].
const FORCE_DMABUF: &str = "WEBKIT_FORCE_DMABUF_RENDERER";
const DISABLE_COMPOSITING: &str = "WEBKIT_DISABLE_COMPOSITING_MODE";
const AUTO_SHM: &str = "SYNKOPA_AUTO_WEBKIT_SHM";
const RENDERER_OVERRIDES: [&str; 4] = [DISABLE_DMABUF, FORCE_SHM, FORCE_DMABUF, DISABLE_COMPOSITING];
/// What StinStudio sets for shared-memory transport: always as a pair, so NVIDIA keeps compositing
/// on every WebKitGTK build (see [`FORCE_DMABUF`]).
const AUTO_SHM_VARS: [&str; 2] = [FORCE_SHM, FORCE_DMABUF];

/// The oldest WebKitGTK that gets shared-memory transport. 2.50 is the WebKitGTK of Ubuntu 22.04,
/// the base the AppImage is built on and bundles: with a higher bar every AppImage user fell back
/// to `DISABLE_DMABUF`, which turns accelerated compositing off and paints the whole window on
/// the CPU (laggy where the system's own newer WebKitGTK, the `.deb`, was fine).
const SHM_SINCE: (u32, u32) = (2, 50);

/// Keep compositing with shared-memory transport on WebKitGTK [`SHM_SINCE`] and later. This mode
/// also needs synchronous overflow scrolling: otherwise the Playlist can show its new scroll
/// position before its canvases catch up (#136, #160, #228). Compositing needs the system's
/// OpenGL ES library (`gles`): without it WebKit aborts at start (libepoxy), while CPU painting
/// still works, so a system without it keeps the fallback.
fn webkit_renderer_default(version: Option<&str>, has_override: bool, gles: bool) -> Option<&'static str> {
    if has_override {
        return None;
    }
    if !gles {
        return Some(DISABLE_DMABUF);
    }
    let mut parts = version.unwrap_or_default().split('.');
    let major = parts.next().and_then(|part| part.parse::<u32>().ok());
    let minor = parts.next().and_then(|part| part.parse::<u32>().ok());
    let supports_shm = major.zip(minor).is_some_and(|version| version >= SHM_SINCE);
    Some(if supports_shm { FORCE_SHM } else { DISABLE_DMABUF })
}

fn renderer_restart_policy(inherited_auto_shm: bool, is_set: impl Fn(&str) -> bool) -> (bool, bool) {
    let has_override = RENDERER_OVERRIDES.iter().any(|&name| is_set(name) && !(inherited_auto_shm && AUTO_SHM_VARS.contains(&name)));
    (has_override, inherited_auto_shm && !has_override)
}

/// Whether explicit WebKit settings still composite with shared-memory transport (for example
/// `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1` with `WEBKIT_FORCE_DMABUF_RENDERER=1`): that mode needs
/// synchronous overflow scrolling whoever chose it. WebKit treats a variable as on when it is
/// set to anything but `0`.
fn explicit_shm(get: impl Fn(&str) -> Option<String>) -> bool {
    let on = |name: &str| get(name).is_some_and(|value| value != "0");
    on(FORCE_SHM) && !on(DISABLE_DMABUF) && !on(DISABLE_COMPOSITING)
}

/// Whether the OpenGL ES library WebKit composites with can be loaded. The AppImage does not
/// bundle it, and some distributions package it separately (Fedora `libglvnd-gles`, openSUSE
/// `libGLESv2-2`).
fn gles_available() -> bool {
    // SAFETY: loading libGLESv2 (libglvnd's dispatcher or Mesa's) runs no initialisation that
    // needs anything from us; it is unloaded again when the handle drops.
    unsafe { libloading::Library::new("libGLESv2.so.2") }.is_ok()
}

/// Pick a transport before GTK or any other thread starts. On Linux Tauri queries the linked
/// WebKitGTK library for its version without creating a webview. Returns whether to configure
/// synchronous overflow scrolling on the main webview when it is created.
pub fn webkit_renderer() -> bool {
    let var = |name: &str| std::env::var(name).ok();
    let inherited_auto_shm = var(AUTO_SHM).as_deref() == Some("1") && var(FORCE_SHM).as_deref() == Some("1");
    let (has_override, resume_auto_shm) = renderer_restart_policy(inherited_auto_shm, |name| std::env::var_os(name).is_some());
    if has_override {
        return explicit_shm(var);
    }
    if resume_auto_shm {
        // Set the pair again in case the restarted process came from an older build.
        AUTO_SHM_VARS.iter().for_each(|name| std::env::set_var(name, "1"));
        return true;
    }
    let version = tauri::webview_version().ok();
    match webkit_renderer_default(version.as_deref(), false, gles_available()) {
        Some(FORCE_SHM) => {
            AUTO_SHM_VARS.iter().for_each(|name| std::env::set_var(name, "1"));
            // Tauri restarts inherit our environment. Keep the overflow policy paired with SHM.
            std::env::set_var(AUTO_SHM, "1");
            true
        }
        Some(name) => {
            std::env::set_var(name, "1");
            false
        }
        None => false,
    }
}

type SetFeature = unsafe extern "C" fn(*mut c_void, *mut c_void, c_int);

/// WebKitGTK's feature API was added after the minimum library version used by Tauri. Resolve it
/// at runtime so an app built against a newer WebKitGTK still launches on older distributions.
fn with_async_overflow(apply: impl FnOnce(SetFeature, *mut c_void)) -> Option<()> {
    let lib = libloading::os::unix::Library::this();
    // These signatures match WebKitFeature.h and WebKitSettings.h. A feature and its identifier
    // are borrowed from the list, which stays alive until after the synchronous callback.
    unsafe {
        let all = lib.get::<unsafe extern "C" fn() -> *mut c_void>(b"webkit_settings_get_all_features\0").ok()?;
        let len = lib.get::<unsafe extern "C" fn(*mut c_void) -> usize>(b"webkit_feature_list_get_length\0").ok()?;
        let get = lib.get::<unsafe extern "C" fn(*mut c_void, usize) -> *mut c_void>(b"webkit_feature_list_get\0").ok()?;
        let identifier = lib.get::<unsafe extern "C" fn(*mut c_void) -> *const c_char>(b"webkit_feature_get_identifier\0").ok()?;
        let unref = lib.get::<unsafe extern "C" fn(*mut c_void)>(b"webkit_feature_list_unref\0").ok()?;
        let set = lib.get::<SetFeature>(b"webkit_settings_set_feature_enabled\0").ok()?;
        let list = all();
        let feature =
            (0..len(list)).map(|index| get(list, index)).find(|&feature| CStr::from_ptr(identifier(feature)) == c"AsyncOverflowScrolling");
        let result = feature.map(|feature| apply(*set, feature));
        unref(list);
        result
    }
}

pub fn sync_webkit_overflow(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    use glib::object::ObjectType;
    use webkit2gtk::WebViewExt;
    window.with_webview(|webview| {
        if let Some(settings) = webview.inner().settings() {
            // `settings` is the WebKitSettings owned by this webview, on the GTK thread.
            with_async_overflow(|set, feature| unsafe { set(settings.as_ptr().cast(), feature, 0) });
        }
    })
}

/// The X11 id of the app's main window when GTK runs on X11 (plugin windows are then
/// kept above it); `None` under Wayland, where an X11 window cannot belong to it.
pub fn owner_xid(window: &tauri::WebviewWindow) -> Option<u64> {
    use glib::object::Cast;
    use gtk::prelude::WidgetExt;
    let gdk_window = window.gtk_window().ok()?.window()?;
    let x11 = gdk_window.downcast::<gdkx11::X11Window>().ok()?;
    Some(x11.xid())
}

#[cfg(test)]
mod tests {
    use super::{
        explicit_shm, renderer_restart_policy, wants_x11, webkit_renderer_default, DISABLE_COMPOSITING, DISABLE_DMABUF, FORCE_DMABUF,
        FORCE_SHM,
    };

    #[test]
    fn automatic_shm_survives_restart_without_overriding_explicit_settings() {
        assert_eq!(renderer_restart_policy(true, |name| name == FORCE_SHM), (false, true));
        assert_eq!(renderer_restart_policy(true, |name| name == FORCE_SHM || name == FORCE_DMABUF), (false, true), "both are ours");
        assert_eq!(renderer_restart_policy(false, |name| name == FORCE_DMABUF), (true, false), "the user's NVIDIA bypass");
        assert_eq!(renderer_restart_policy(false, |name| name == FORCE_SHM), (true, false));
        assert_eq!(renderer_restart_policy(true, |name| name == FORCE_SHM || name == DISABLE_DMABUF), (true, false));
        assert_eq!(renderer_restart_policy(false, |_| false), (false, false));
    }

    #[test]
    fn new_webkit_uses_shared_memory_and_old_webkit_keeps_the_fallback() {
        // 2.50.4 is what the AppImage bundles (Ubuntu 22.04); 2.52.6 is Ubuntu 24.04's
        for version in ["2.50.0", "2.50.4", "2.52.6", "2.54.1", "3.0.0"] {
            assert_eq!(webkit_renderer_default(Some(version), false, true), Some(FORCE_SHM), "{version}");
        }
        for version in [Some("2.48.7"), Some("2.44.0"), Some("unknown"), None] {
            assert_eq!(webkit_renderer_default(version, false, true), Some(DISABLE_DMABUF));
        }
    }

    #[test]
    fn without_opengl_es_webkit_paints_on_the_cpu_instead_of_aborting() {
        for version in [Some("2.50.4"), Some("2.52.6"), None] {
            assert_eq!(webkit_renderer_default(version, false, false), Some(DISABLE_DMABUF));
        }
        assert_eq!(webkit_renderer_default(Some("2.50.4"), true, false), None, "explicit settings still win");
    }

    /// CI runs this on the system the AppImage is built on (`SYNKOPA_BUNDLED_WEBKIT` from
    /// `pkg-config --modversion webkit2gtk-4.1`): the WebKitGTK the AppImage ships must get the
    /// shared-memory renderer, or every AppImage user is back on CPU painting.
    #[test]
    fn the_bundled_webkit_gets_shared_memory() {
        let Ok(version) = std::env::var("SYNKOPA_BUNDLED_WEBKIT") else { return };
        assert_eq!(
            webkit_renderer_default(Some(version.trim()), false, true),
            Some(FORCE_SHM),
            "WebKitGTK {version} on the AppImage's build system would paint on the CPU"
        );
    }

    /// The workaround users found for the bundled WebKit on NVIDIA keeps the Playlist's
    /// synchronous overflow scrolling; settings that turn compositing off do not need it.
    #[test]
    fn explicit_shared_memory_settings_keep_synchronous_overflow_scrolling() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| pairs.iter().find(|(key, _)| *key == name).map(|(_, value)| value.to_string())
        };
        assert!(explicit_shm(env(&[(FORCE_SHM, "1"), (FORCE_DMABUF, "1")])));
        assert!(explicit_shm(env(&[(FORCE_SHM, "1")])));
        assert!(explicit_shm(env(&[(FORCE_SHM, "1"), (DISABLE_DMABUF, "0")])));
        assert!(!explicit_shm(env(&[(FORCE_SHM, "0"), (FORCE_DMABUF, "1")])));
        assert!(!explicit_shm(env(&[(FORCE_DMABUF, "1")])), "hardware buffers: WebKit's default overflow");
        assert!(!explicit_shm(env(&[(FORCE_SHM, "1"), (DISABLE_DMABUF, "1")])));
        assert!(!explicit_shm(env(&[(FORCE_SHM, "1"), (DISABLE_COMPOSITING, "1")])));
    }

    #[test]
    fn explicit_renderer_settings_take_precedence_at_every_version() {
        for version in [Some("2.52.6"), Some("2.50.4"), Some("2.48.7"), None] {
            assert_eq!(webkit_renderer_default(version, true, true), None);
        }
    }

    #[test]
    fn a_wayland_session_with_xwayland_runs_the_window_on_x11() {
        assert!(wants_x11(None, None, Some("wayland-0"), Some(":0")));
        assert!(!wants_x11(Some("wayland"), None, Some("wayland-0"), Some(":0")), "the user's GDK_BACKEND wins");
        assert!(!wants_x11(None, Some("1"), Some("wayland-0"), Some(":0")), "WAVE_WAYLAND=1 keeps native Wayland");
        assert!(!wants_x11(None, None, Some("wayland-0"), None), "no XWayland: nothing to switch to");
        assert!(!wants_x11(None, None, None, Some(":0")), "already an X11 session");
        assert!(!wants_x11(Some(""), None, None, Some(":0")));
    }
}
