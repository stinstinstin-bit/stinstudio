//! Explicit local assistant speech: a disposable mono tap of the selected input.
//! Never recognizes while transport is active; no project edit or cloud fallback.
use crate::App;
use parking_lot::Mutex;
use std::sync::{
    atomic::{AtomicU8, Ordering},
    Arc,
};

struct Capture {
    id: u32,
    stop: Arc<AtomicU8>,
    started: bool,
}
static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);
static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
pub fn active() -> bool {
    CAPTURE.lock().is_some()
}
pub fn end(id: u32, cancel: bool) {
    let mut guard = CAPTURE.lock();
    if let Some(c) = guard.as_ref().filter(|c| c.id == id) {
        if cancel {
            c.stop.store(2, Ordering::Release);
        } else {
            let _ = c.stop.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire);
        }
        // The reservation exists before the UI displays a microphone state.
        // If cancelled before listen arrives, never open that microphone.
        if !c.started {
            *guard = None;
        }
    }
}
pub fn interrupt() {
    let mut guard = CAPTURE.lock();
    if let Some(c) = guard.as_ref() {
        c.stop.store(2, Ordering::Release);
        if !c.started {
            *guard = None;
        }
    }
}
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn ss_local_speech_status(locale: *const std::ffi::c_char) -> i32;
    fn ss_local_speech_authorize(locale: *const std::ffi::c_char) -> i32;
    fn ss_local_speech_transcribe(
        pcm: *const f32,
        frames: usize,
        rate: f64,
        locale: *const std::ffi::c_char,
        transcript: *mut *mut std::ffi::c_char,
        cancelled: extern "C" fn(*mut std::ffi::c_void) -> i32,
        context: *mut std::ffi::c_void,
    ) -> i32;
    fn ss_local_speech_free(text: *mut std::ffi::c_char);
}
pub fn status() -> i32 {
    #[cfg(target_os = "macos")]
    {
        unsafe { ss_local_speech_status(std::ptr::null()) }
    }
    #[cfg(not(target_os = "macos"))]
    {
        1
    }
}
pub fn authorize() -> i32 {
    #[cfg(target_os = "macos")]
    {
        unsafe { ss_local_speech_authorize(std::ptr::null()) }
    }
    #[cfg(not(target_os = "macos"))]
    {
        1
    }
}
#[cfg(target_os = "macos")]
fn transcribe(pcm: &[f32], rate: u32, stop: &AtomicU8) -> Result<String, String> {
    extern "C" fn cancelled(context: *mut std::ffi::c_void) -> i32 {
        // The synchronous C recognizer never retains this pointer.
        i32::from(unsafe { &*context.cast::<AtomicU8>() }.load(Ordering::Acquire) == 2)
    }
    let mut out = std::ptr::null_mut();
    let code = unsafe {
        ss_local_speech_transcribe(
            pcm.as_ptr(),
            pcm.len(),
            f64::from(rate),
            std::ptr::null(),
            &mut out,
            cancelled,
            std::ptr::from_ref(stop).cast_mut().cast(),
        )
    };
    let text = if out.is_null() {
        String::new()
    } else {
        let t = unsafe { std::ffi::CStr::from_ptr(out) }.to_string_lossy().into_owned();
        unsafe { ss_local_speech_free(out) };
        t
    };
    match code {
        0 if !text.trim().is_empty() => Ok(text),
        1 => Err("Offline speech is unavailable for this language. Type your command instead.".into()),
        2 => Err("Speech recognition permission is off.".into()),
        5 => Err("Speech recognition timed out.".into()),
        7 => Err("Speech cancelled.".into()),
        _ => Err("No clear spoken command recognized. Try again or type it.".into()),
    }
}
#[cfg(not(target_os = "macos"))]
fn transcribe(_: &[f32], _: u32, _: &AtomicU8) -> Result<String, String> {
    Err("Offline speech is not yet available on this platform. Type your command instead.".into())
}
fn idle(a: &App) -> bool {
    let t = a.engine.state().transport;
    !t.playing && !t.rec && !t.monitor
}
pub(crate) struct Lease(u32);
impl Drop for Lease {
    fn drop(&mut self) {
        let mut g = CAPTURE.lock();
        if g.as_ref().is_some_and(|c| c.id == self.0) {
            *g = None;
        }
    }
}
/// A deliberate fit and a spoken command share a single microphone reservation. A
/// transport/device interrupt cancels either, and the lease is released on every return.
pub(crate) fn reserve_fit(a: &App) -> Result<(Lease, Arc<AtomicU8>), String> {
    if !idle(a) {
        return Err("Stop playback, recording and monitoring before fitting a voice.".into());
    }
    reserve_fit_capture()
}
fn reserve_fit_capture() -> Result<(Lease, Arc<AtomicU8>), String> {
    let mut g = CAPTURE.lock();
    if g.is_some() {
        return Err("A microphone measurement or spoken command is already running.".into());
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let stop = Arc::new(AtomicU8::new(0));
    *g = Some(Capture { id, stop: stop.clone(), started: true });
    Ok((Lease(id), stop))
}
pub fn begin(a: &App) -> Result<u32, String> {
    if status() != 0 {
        return Err("Enable local speech recognition first.".into());
    }
    if !idle(a) {
        return Err("Stop playback, recording and monitoring before speaking to the engineer.".into());
    }
    let mut g = CAPTURE.lock();
    if g.is_some() {
        return Err("A spoken command is already running.".into());
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    *g = Some(Capture { id, stop: Arc::new(AtomicU8::new(0)), started: false });
    Ok(id)
}
pub fn listen(a: &App, id: u32) -> Result<String, String> {
    let stop = {
        let mut g = CAPTURE.lock();
        let c = g.as_mut().filter(|c| c.id == id && !c.started).ok_or("Speech cancelled or already started.")?;
        c.started = true;
        c.stop.clone()
    };
    let _lease = Lease(id);
    if status() != 0 || !idle(a) || stop.load(Ordering::Acquire) != 0 {
        return Err("Speech cancelled.".into());
    }
    let st = a.audio.set_input(true);
    *a.status.lock() = st.clone();
    let heard = if st.actual_input.is_none() || !st.running {
        Err(st.input_error.unwrap_or_else(|| "No working microphone selected.".into()))
    } else {
        a.audio.listen_command(stop.clone(), || idle(a))
    };
    let t = a.engine.state().transport;
    if !t.rec && !t.monitor {
        *a.status.lock() = a.audio.set_input(false);
    }
    let (pcm, rate) = heard?;
    if stop.load(Ordering::Acquire) == 2 || !idle(a) {
        return Err("Speech cancelled.".into());
    }
    let result = transcribe(&pcm, rate, &stop);
    if stop.load(Ordering::Acquire) == 2 || !idle(a) {
        return Err("Speech cancelled.".into());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_or_stale_commands_cannot_reopen_or_redirect_capture() {
        let stop = Arc::new(AtomicU8::new(0));
        *CAPTURE.lock() = Some(Capture { id: 11, stop: stop.clone(), started: true });
        let _lease = Lease(11);
        end(12, true);
        assert_eq!(stop.load(Ordering::Acquire), 0);
        end(11, false);
        assert_eq!(stop.load(Ordering::Acquire), 1);
        end(11, true);
        assert_eq!(stop.load(Ordering::Acquire), 2);
        end(11, false);
        assert_eq!(stop.load(Ordering::Acquire), 2);
        *CAPTURE.lock() = Some(Capture { id: 13, stop: Arc::new(AtomicU8::new(0)), started: false });
        end(13, true);
        assert!(!active());
        // A fit occupies the exact same reservation and is cancelled on interrupt.
        let (fit, stop) = reserve_fit_capture().unwrap();
        assert!(active());
        assert!(reserve_fit_capture().is_err());
        interrupt();
        assert_eq!(stop.load(Ordering::Acquire), 2);
        assert!(active());
        drop(fit);
        assert!(!active());
    }
}
