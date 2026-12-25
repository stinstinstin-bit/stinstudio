//! The Win32 backend's keyboard routing against real windows and a real message loop: key
//! messages posted to a "plugin" child inside a plugin window are taken (swallowed, reported)
//! or left to the plugin exactly as `keys::takes` and the header's keyboard button say, and a
//! window losing the focus releases what it took.
#![cfg(windows)]

use std::cell::RefCell;
use std::ptr;
use std::rc::Rc;

use wave_plugin_windows::{keys_to_plugin, set_keys_to_plugin, set_typing_keyboard, KeyEvent, Label, Service, WindowOptions, WindowSize};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, GetAncestor, PeekMessageW, PostMessageW, SendMessageW, TranslateMessage, GA_ROOT, MSG, PM_REMOVE,
    WM_ACTIVATE, WM_CHAR, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WS_CHILD, WS_VISIBLE,
};

const WA_INACTIVE: usize = 0;

/// `lParam` of a key message: scancode, extended flag, previous-state and transition bits.
fn key_lparam(scan: u32, up: bool, repeat: bool) -> isize {
    let mut l = 1 | (scan << 16);
    if up {
        l |= 1 << 30 | 1 << 31;
    } else if repeat {
        l |= 1 << 30;
    }
    l as isize
}

/// Post a key to `hwnd` and pump the queue like tao's loop does; the messages that came out
/// of the queue (after the hook) and were dispatched.
fn send_key(hwnd: HWND, vk: usize, scan: u32, up: bool, repeat: bool) -> Vec<u32> {
    send_key_message(hwnd, if up { WM_KEYUP } else { WM_KEYDOWN }, vk, key_lparam(scan, up, repeat))
}

fn send_key_message(hwnd: HWND, message: u32, vk: usize, lparam: isize) -> Vec<u32> {
    // SAFETY: a window of this thread; the MSG is ours.
    unsafe {
        assert_ne!(PostMessageW(hwnd, message, vk, lparam), 0);
        let mut seen = Vec::new();
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.hwnd == hwnd {
                seen.push(msg.message);
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // WM_CHAR from TranslateMessage is posted: drain it too
        while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.hwnd == hwnd {
                seen.push(msg.message);
            }
            DispatchMessageW(&msg);
        }
        seen
    }
}

#[test]
fn keys_in_a_plugin_window_go_to_synkopa_or_the_plugin() {
    let service = Service::new();
    let got: Rc<RefCell<Vec<KeyEvent>>> = Rc::default();
    let g = Rc::clone(&got);
    service.set_key_handler(Rc::new(move |e: &KeyEvent| g.borrow_mut().push(e.clone())));
    let label = Label { title: "Keys test".into(), subtitle: "VST3 instrument".into(), tag: 3131 };
    let window = service.open_window(&WindowOptions::labelled(&label, WindowSize::new(320, 200))).expect("window");
    // the plugin's own editor: a child of the embed host, where its keys arrive
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    // SAFETY: the embed host is a live window of this thread.
    let plugin = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            ptr::null(),
            WS_CHILD | WS_VISIBLE,
            0,
            0,
            100,
            100,
            window.native_handle() as HWND,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        )
    };
    assert!(!plugin.is_null());
    let (z, a, space) = ((0x5A, 0x2C), (0x41, 0x1E), (0x20, 0x39));

    // typing keyboard off: letters reach the plugin, Space is StinStudio's
    set_typing_keyboard(false);
    assert_eq!(send_key(plugin, z.0, z.1, false, false), vec![WM_KEYDOWN, WM_CHAR], "the plugin types the letter");
    assert_eq!(send_key(plugin, z.0, z.1, true, false), vec![WM_KEYUP]);
    assert!(got.borrow().is_empty());
    assert!(!send_key(plugin, space.0, space.1, false, false).contains(&WM_KEYDOWN), "Space is swallowed");
    assert!(!send_key(plugin, space.0, space.1, true, false).contains(&WM_KEYUP));
    assert_eq!(
        got.borrow().iter().map(|e| (e.tag, e.code, e.down)).collect::<Vec<_>>(),
        vec![(3131, "Space", true), (3131, "Space", false)]
    );
    got.borrow_mut().clear();

    // typing keyboard on: Z plays (no WM_CHAR either), A is still the plugin's
    set_typing_keyboard(true);
    let seen = send_key(plugin, z.0, z.1, false, false);
    assert!(!seen.contains(&WM_KEYDOWN) && !seen.contains(&WM_CHAR), "{seen:?}");
    assert!(!send_key(plugin, z.0, z.1, false, true).contains(&WM_KEYDOWN), "auto-repeat is swallowed");
    assert_eq!(send_key(plugin, a.0, a.1, false, false), vec![WM_KEYDOWN, WM_CHAR]);
    send_key(plugin, a.0, a.1, true, false);
    send_key(plugin, z.0, z.1, true, false);
    assert_eq!(
        got.borrow().iter().map(|e| (e.code, e.down)).collect::<Vec<_>>(),
        vec![("KeyZ", true), ("KeyZ", false)],
        "one press, one release"
    );
    got.borrow_mut().clear();

    // the header's keyboard button on: everything goes to the plugin
    set_keys_to_plugin(3131, true);
    assert_eq!(send_key(plugin, z.0, z.1, false, false), vec![WM_KEYDOWN, WM_CHAR]);
    send_key(plugin, z.0, z.1, true, false);
    assert!(send_key(plugin, space.0, space.1, false, false).contains(&WM_KEYDOWN));
    send_key(plugin, space.0, space.1, true, false);
    assert!(got.borrow().is_empty());
    set_keys_to_plugin(3131, false);

    // a note held while the window loses the focus ends then
    send_key(plugin, z.0, z.1, false, false);
    // SAFETY: our window, this thread.
    unsafe { SendMessageW(GetAncestor(plugin, GA_ROOT), WM_ACTIVATE, WA_INACTIVE, 0) };
    assert_eq!(got.borrow().iter().map(|e| (e.code, e.down)).collect::<Vec<_>>(), vec![("KeyZ", true), ("KeyZ", false)]);
    assert_eq!(send_key(plugin, z.0, z.1, true, false), vec![WM_KEYUP], "the late release is the plugin's: no second note-off");

    // Pressing Alt while a note is held can turn its repeat and release into system keys.
    got.borrow_mut().clear();
    let alt = 1 << 29;
    send_key(plugin, z.0, z.1, false, false);
    assert!(!send_key_message(plugin, WM_SYSKEYDOWN, z.0, key_lparam(z.1, false, true) | alt).contains(&WM_SYSKEYDOWN));
    assert!(!send_key_message(plugin, WM_SYSKEYUP, z.0, key_lparam(z.1, true, false) | alt).contains(&WM_SYSKEYUP));
    assert_eq!(got.borrow().iter().map(|e| (e.code, e.down)).collect::<Vec<_>>(), vec![("KeyZ", true), ("KeyZ", false)]);
    assert!(send_key_message(plugin, WM_SYSKEYDOWN, z.0, key_lparam(z.1, false, false) | alt).contains(&WM_SYSKEYDOWN));
    assert!(send_key_message(plugin, WM_SYSKEYUP, z.0, key_lparam(z.1, true, false) | alt).contains(&WM_SYSKEYUP));

    got.borrow_mut().clear();
    send_key(plugin, z.0, z.1, false, false);
    set_keys_to_plugin(3131, true);
    set_typing_keyboard(false);
    drop(window);
    assert!(!keys_to_plugin(3131));
    assert_eq!(got.borrow().iter().map(|e| (e.code, e.down)).collect::<Vec<_>>(), vec![("KeyZ", true), ("KeyZ", false)]);
}
