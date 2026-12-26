//! Plugin windows in a process of their own (StinStudio's plugin host, "Run in a separate
//! process"): no Tauri loop runs there, so the host turns the platform's loop itself.
//!
//! [`prepare`] once on the main thread before any window exists, then [`pump`] often (every
//! few milliseconds while a window is open). Windows made in such a process are not owned by
//! StinStudio's main window: a window in another process would tie the two processes' input
//! together on Windows, so a stuck plugin could freeze StinStudio. Unpinned, such a window can
//! therefore go behind StinStudio's; pinned, it stays on top of every app.

use std::sync::atomic::{AtomicBool, Ordering};

static DETACHED: AtomicBool = AtomicBool::new(false);

/// Whether this process hosts plugin windows apart from StinStudio's ([`prepare`] ran).
pub fn detached() -> bool {
    DETACHED.load(Ordering::Relaxed)
}

/// Make this process able to show plugin windows on its own. Main thread, before any window.
/// Windows: per-monitor DPI awareness, as Tauri sets it for StinStudio. macOS: an `NSApplication`
/// that shows no Dock icon or menu bar but whose windows take the keyboard when clicked.
pub fn prepare() {
    DETACHED.store(true, Ordering::Relaxed);
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
        // SAFETY: a process-wide flag; fails harmlessly when the manifest already set it
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
    }
    #[cfg(target_os = "macos")]
    crate::macos::host::prepare();
}

/// Deliver what the window system queued for this thread's windows, without waiting.
/// Linux: nothing; the installed [`crate::event_loop`] reads the X connection.
pub fn pump() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE};
        // SAFETY: a plain message pump on this thread
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            let mut n = 0;
            while n < 256 && PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                n += 1;
            }
        }
    }
    #[cfg(target_os = "macos")]
    crate::macos::host::pump();
}

/// Let the process that will be told about a click bring its own window forward (Windows
/// keeps the foreground with the process the user clicked). Elsewhere nothing.
pub fn allow_foreground(pid: Option<u32>) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
        // SAFETY: plain call
        unsafe {
            AllowSetForegroundWindow(pid.unwrap_or(ASFW_ANY));
        }
    }
    #[cfg(not(windows))]
    let _ = pid;
}
