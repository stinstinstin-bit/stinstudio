//! Embedding a CLAP plugin's GUI (`clap.gui`) in a native StinStudio window.
//!
//! Runs exclusively on the UI thread, using `wave-plugin-windows` (`HWND` on
//! Windows, `X11` window ID on Linux, `NSView` on macOS).

use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use wave_plugin_windows::{Label, Service, Window, WindowEvent, WindowOptions, WindowSize};

use crate::error::ClapError;
use crate::sys::{clap_plugin, clap_plugin_gui, clap_window, clap_window_handle};

const FALLBACK_SIZE: WindowSize = WindowSize { width: 600, height: 400 };
#[cfg(not(target_os = "macos"))]
const REFERENCE_DPI: u32 = 96;

#[cfg(windows)]
const PLATFORM_API: (&[u8], &str) = (crate::sys::CLAP_WINDOW_API_WIN32, "win32");
#[cfg(target_os = "macos")]
const PLATFORM_API: (&[u8], &str) = (crate::sys::CLAP_WINDOW_API_COCOA, "cocoa");
#[cfg(not(any(windows, target_os = "macos")))]
const PLATFORM_API: (&[u8], &str) = (crate::sys::CLAP_WINDOW_API_X11, "x11");

/// Requests from the plugin's `clap_host_gui` callbacks, drained on the window tick.
#[derive(Default)]
pub(crate) struct GuiRequests {
    /// Packed `(width << 32) | height`, 0 when no resize pending.
    pending_resize: AtomicU64,
    closed: AtomicBool,
}

impl GuiRequests {
    pub(crate) fn clear(&self) {
        self.pending_resize.store(0, Ordering::Relaxed);
        self.closed.store(false, Ordering::Relaxed);
    }

    pub(crate) fn request_resize(&self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            let packed = ((width as u64) << 32) | (height as u64);
            self.pending_resize.store(packed, Ordering::Release);
        }
    }

    pub(crate) fn take_resize(&self) -> Option<WindowSize> {
        let packed = self.pending_resize.swap(0, Ordering::AcqRel);
        if packed == 0 {
            return None;
        }
        Some(WindowSize::new((packed >> 32) as u32, (packed & 0xffff_ffff) as u32))
    }

    pub(crate) fn mark_closed(&self) {
        self.closed.store(true, Ordering::Release);
    }

    pub(crate) fn was_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}

pub(crate) struct EditorSession {
    plugin: *const clap_plugin,
    gui: *const clap_plugin_gui,
    window: Rc<Window>,
    requests: Arc<GuiRequests>,
    open_flag: Arc<AtomicBool>,
    destroyed: bool,
}

impl EditorSession {
    /// Open the plugin's GUI inside a new native StinStudio window. UI thread only.
    pub(crate) unsafe fn open(
        plugin: *const clap_plugin,
        gui: *const clap_plugin_gui,
        windows: &Service,
        label: &Label,
        requests: Arc<GuiRequests>,
        open_flag: Arc<AtomicBool>,
        on_close: impl FnOnce() + 'static,
    ) -> Result<Self, ClapError> {
        if !windows.on_owner_thread() {
            return Err(ClapError::WrongThread);
        }
        let g = unsafe { &*gui };
        let api_ptr = PLATFORM_API.0.as_ptr().cast();
        let supported = g.is_api_supported.is_some_and(|f| unsafe { f(plugin, api_ptr, false) });
        if !supported {
            return Err(ClapError::UnsupportedEditorApi { api: PLATFORM_API.1 });
        }
        requests.clear();
        let created = g.create.is_some_and(|f| unsafe { f(plugin, api_ptr, false) });
        if !created {
            return Err(ClapError::PluginCall { id: String::new(), step: "gui.create" });
        }

        let can_resize = g.can_resize.is_some_and(|f| unsafe { f(plugin) });
        let mut w = 0u32;
        let mut h = 0u32;
        let initial = if g.get_size.is_some_and(|f| unsafe { f(plugin, &mut w, &mut h) }) && w > 0 && h > 0 {
            WindowSize::new(w, h)
        } else {
            FALLBACK_SIZE
        };

        let window = match windows.open_window(&WindowOptions::labelled(label, initial).resizable(can_resize)) {
            Ok(win) => Rc::new(win),
            Err(e) => {
                if let Some(destroy) = g.destroy {
                    unsafe { destroy(plugin) };
                }
                return Err(ClapError::Window(e));
            }
        };

        // On Windows/Linux apply DPI scale before attaching.
        #[cfg(not(target_os = "macos"))]
        if let Some(set_scale) = g.set_scale {
            if let Ok(dpi) = window.dpi() {
                if dpi > 0 {
                    unsafe { set_scale(plugin, dpi as f64 / REFERENCE_DPI as f64) };
                }
            }
        }

        let handle = window.native_handle();
        let clap_win = make_clap_window(api_ptr, handle);
        let parented = g.set_parent.is_some_and(|f| unsafe { f(plugin, &clap_win) });
        if !parented {
            if let Some(destroy) = g.destroy {
                unsafe { destroy(plugin) };
            }
            return Err(ClapError::PluginCall { id: String::new(), step: "gui.set_parent" });
        }

        if let Some(get_size) = g.get_size {
            let (mut sw, mut sh) = (0u32, 0u32);
            if unsafe { get_size(plugin, &mut sw, &mut sh) } && sw > 0 && sh > 0 {
                let _ = window.set_client_size(WindowSize::new(sw, sh));
            }
        }

        let shown = g.show.is_none_or(|f| unsafe { f(plugin) });
        if !shown {
            if let Some(destroy) = g.destroy {
                unsafe { destroy(plugin) };
            }
            let _ = window.close();
            return Err(ClapError::PluginCall { id: String::new(), step: "gui.show" });
        }
        if let Err(e) = window.show() {
            if let Some(hide) = g.hide {
                unsafe { hide(plugin) };
            }
            if let Some(destroy) = g.destroy {
                unsafe { destroy(plugin) };
            }
            let _ = window.close();
            return Err(ClapError::Window(e));
        }
        open_flag.store(true, Ordering::Release);

        let win_weak = Rc::downgrade(&window);
        let req_tick = Arc::clone(&requests);
        let flag_tick = Arc::clone(&open_flag);
        let plugin_addr = plugin as usize;
        let gui_addr = gui as usize;
        let on_close = std::cell::RefCell::new(Some(on_close));
        let _ = window.set_tick_handler(Some(Rc::new(move || {
            let Some(win) = win_weak.upgrade() else {
                return;
            };
            let plugin = plugin_addr as *const clap_plugin;
            let gui = unsafe { &*(gui_addr as *const clap_plugin_gui) };
            let mut should_close = req_tick.was_closed();
            for ev in win.drain_events() {
                match ev {
                    WindowEvent::Closed => should_close = true,
                    WindowEvent::Resized(mut sz) if can_resize => {
                        if let Some(adj) = gui.adjust_size {
                            unsafe { adj(plugin, &mut sz.width, &mut sz.height) };
                        }
                        if let Some(set_sz) = gui.set_size {
                            unsafe { set_sz(plugin, sz.width, sz.height) };
                        }
                    }
                    WindowEvent::DpiChanged { dpi: _dpi } =>
                    {
                        #[cfg(not(target_os = "macos"))]
                        if let Some(set_scale) = gui.set_scale {
                            if _dpi > 0 {
                                unsafe { set_scale(plugin, _dpi as f64 / REFERENCE_DPI as f64) };
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let Some(req_sz) = req_tick.take_resize() {
                let _ = win.set_client_size(req_sz);
                if let Some(set_sz) = gui.set_size {
                    unsafe { set_sz(plugin, req_sz.width, req_sz.height) };
                }
            }
            if should_close {
                flag_tick.store(false, Ordering::Release);
                if let Some(cb) = on_close.borrow_mut().take() {
                    cb();
                }
            }
        })));

        Ok(Self { plugin, gui, window, requests, open_flag, destroyed: false })
    }

    pub(crate) fn show(&self) {
        let _ = self.window.show();
    }

    pub(crate) fn set_pinned(&self, pinned: bool) {
        let _ = self.window.set_pinned(pinned);
    }

    pub(crate) fn close(&mut self) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;
        self.open_flag.store(false, Ordering::Release);
        let _ = self.window.set_tick_handler(None);
        let g = unsafe { &*self.gui };
        if let Some(hide) = g.hide {
            unsafe { hide(self.plugin) };
        }
        if let Some(destroy) = g.destroy {
            unsafe { destroy(self.plugin) };
        }
        let _ = self.window.close();
        self.requests.clear();
    }
}

impl Drop for EditorSession {
    fn drop(&mut self) {
        self.close();
    }
}

fn make_clap_window(api: *const std::ffi::c_char, raw_handle: isize) -> clap_window {
    #[cfg(windows)]
    let specific = clap_window_handle { win32: raw_handle as *mut std::ffi::c_void };
    #[cfg(target_os = "macos")]
    let specific = clap_window_handle { cocoa: raw_handle as *mut std::ffi::c_void };
    #[cfg(not(any(windows, target_os = "macos")))]
    let specific = clap_window_handle { x11: raw_handle as u64 };
    clap_window { api, specific }
}
