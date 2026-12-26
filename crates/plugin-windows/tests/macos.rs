//! The macOS backend against real AppKit windows: opened through the service, pumped by a real
//! `NSApplication` loop, clicked and typed into through the window's own `sendEvent:` (as AppKit
//! delivers what the user does), and a native child view embedded the way a VST3 editor does.
//!
//! AppKit windows exist only on the main thread, which the test harness does not run tests on,
//! so this file is its own `main` (`harness = false` in Cargo.toml). `WAVE_SCREENSHOT_DIR`: also
//! save a picture of the window there.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    mac::run();
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use objc2::MainThreadMarker;
    use objc2_app_kit::NSView;
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use wave_plugin_windows::header::{self, Part};
    use wave_plugin_windows::probe::{self, Mouse};
    use wave_plugin_windows::{
        set_typing_keyboard, ChanEvent, InsertView, KeyEvent, Service, Strip, WindowEvent, WindowOptions, WindowSize,
    };

    const TAG: u64 = 0x5eed;

    /// Where the header part `part` is in a `width`-point window: its centre.
    fn part_x(width: u32, part: Part) -> f64 {
        let y = (probe::header_height() / 2.0) as i32;
        let xs: Vec<i32> = (0..width as i32).filter(|x| header::hit(width, *x, y, 1.0, header::KEYS_BUTTON) == Some(part)).collect();
        assert!(!xs.is_empty(), "the header has {part:?}");
        f64::from(xs[0] + xs[xs.len() - 1]) / 2.0
    }

    fn click(x: f64, y: f64) {
        assert!(probe::mouse(TAG, Mouse::Down, x, y));
        assert!(probe::mouse(TAG, Mouse::Up, x, y));
        probe::pump(Duration::from_millis(30));
    }

    pub fn run() {
        probe::prepare().expect("an NSApplication on the main thread");
        let windows = Service::new();
        let settings = Rc::new(RefCell::new(Vec::new()));
        let pins = Rc::new(RefCell::new(Vec::new()));
        let keys: Rc<RefCell<Vec<KeyEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let (s, p, k) = (Rc::clone(&settings), Rc::clone(&pins), Rc::clone(&keys));
        windows.set_settings_handler(Rc::new(move |tag| s.borrow_mut().push(tag)));
        windows.set_pinned_handler(Rc::new(move |tag, on| p.borrow_mut().push((tag, on))));
        windows.set_key_handler(Rc::new(move |e: &KeyEvent| k.borrow_mut().push(e.clone())));
        assert!(wave_plugin_windows::available().is_ok());

        // opened hidden, at the plugin's size below the header
        let size = WindowSize::new(400, 250);
        let window = windows.open_window(&WindowOptions::new("Vitalium", size).subtitle("VST3 instrument").tag(TAG)).expect("a window");
        assert!(!probe::is_visible(TAG), "hidden until the plugin is in");
        assert_eq!(window.client_size().unwrap(), size);
        assert_eq!(window.dpi().unwrap(), 96, "points: plugins read the Retina scale themselves");
        assert_ne!(window.native_handle(), 0);

        // a plugin's view, attached the way a VST3 editor attaches to kPlatformTypeNSView
        let mtm = MainThreadMarker::new().unwrap();
        // SAFETY: the handle is the live embed view the service hands out, on the main thread.
        let parent: &NSView = unsafe { &*(window.native_handle() as *const NSView) };
        assert!(!window.has_child_window().unwrap());
        let plugin = NSView::initWithFrame(mtm.alloc(), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(400.0, 250.0)));
        parent.addSubview(&plugin);
        assert!(window.has_child_window().unwrap());
        assert_eq!(window.embedded_size().unwrap(), Some(size));
        assert!(parent.isFlipped(), "the plugin's (0, 0) is under the header, top-left");

        window.show().unwrap();
        probe::pump(Duration::from_millis(400));
        assert!(probe::is_visible(TAG));
        // the tick runs from the app's loop; a CI runner's background app gets its timers
        // coalesced, so wait for the ticks rather than count them in a fixed slice
        let started = std::time::Instant::now();
        while window.pump_ticks() < 5 && started.elapsed() < Duration::from_secs(3) {
            probe::pump(Duration::from_millis(50));
        }
        println!("ticks: {} in {:?} after the first 400 ms", window.pump_ticks(), started.elapsed());
        assert!(window.pump_ticks() >= 5, "the tick runs from the app's loop ({} ticks)", window.pump_ticks());
        assert_eq!(probe::hides_with_app(TAG), Some(true), "unpinned: floats over StinStudio only while it is active");
        let (x, y, w, h) = windows.window_rect(TAG).expect("on screen");
        let scale = f64::from(w) / 400.0;
        assert!(scale >= 1.0, "physical width {w}");
        assert_eq!(f64::from(h), ((250.0 + probe::header_height()) * scale).round(), "the plugin plus the header, no frame");
        let _ = window.drain_events();

        // the plugin asks for another size: the top-left corner stays
        window.set_client_size(WindowSize::new(500, 320)).unwrap();
        probe::pump(Duration::from_millis(50));
        assert_eq!(window.client_size().unwrap(), WindowSize::new(500, 320));
        let (x2, y2, ..) = windows.window_rect(TAG).unwrap();
        assert_eq!((x2, y2), (x, y), "resizing keeps the top-left corner");
        assert!(window.drain_events().contains(&WindowEvent::Resized(WindowSize::new(500, 320))));

        // moved where the app says (Tauri's physical coordinates), and reported there
        assert!(windows.set_visible(TAG, true, Some((x + 40, y + 30))).unwrap());
        probe::pump(Duration::from_millis(30));
        let (x3, y3, ..) = windows.window_rect(TAG).unwrap();
        assert!((x3 - x - 40).abs() <= 1 && (y3 - y - 30).abs() <= 1, "moved to {x3},{y3}");

        if let Some(dir) = std::env::var_os("WAVE_SCREENSHOT_DIR") {
            let path = std::path::Path::new(&dir).join("plugin-window-macos.png");
            match probe::screenshot(TAG, &path) {
                Ok(()) => println!("screenshot: {}", path.display()),
                Err(e) => println!("no screenshot: {e}"),
            }
        }

        let hy = probe::header_height() / 2.0;

        // the mixer box: a click opens the insert list under it, in screen pixels like the
        // window's position, whatever the Retina scale
        let menus = Rc::new(RefCell::new(Vec::new()));
        let mm = Rc::clone(&menus);
        windows.set_channel_handler(Rc::new(move |_, e: &ChanEvent| {
            if let ChanEvent::InsertMenu { at } = e {
                mm.borrow_mut().push(*at);
            }
        }));
        let strip = Strip { led: Some(true), knobs: Vec::new(), insert: Some(InsertView { label: "3".into(), auto: false }) };
        windows.set_strip(TAG, Some(strip.clone())).unwrap();
        let header =
            header::Header { title: "Vitalium".into(), keys_button: header::KEYS_BUTTON, strip: Some(strip), ..Default::default() };
        let (bx0, bx1) = header.layout(500, 1.0).span(Part::Insert).expect("the header has the mixer box");
        let bx = f64::from(bx0 + bx1) / 2.0;
        click(bx, hy);
        let (wx, wy, ..) = windows.window_rect(TAG).unwrap();
        let at = menus.borrow().first().copied().expect("the insert list asked for");
        let (cx, cy) = (f64::from(wx) + bx * scale, f64::from(wy) + hy * scale);
        assert!(
            f64::from(at[0]) <= cx
                && cx <= f64::from(at[2])
                && f64::from(at[1]) <= cy + 2.0 * scale
                && f64::from(at[3]) >= cy - 2.0 * scale,
            "the list is placed at the box: {at:?} around the click at ({cx}, {cy})"
        );
        windows.set_strip(TAG, None).unwrap();
        // the gear: StinStudio's settings for this plugin
        click(part_x(500, Part::Settings), hy);
        assert_eq!(*settings.borrow(), vec![TAG]);
        // the pin: stays visible when another app is active, and the app hears it
        click(part_x(500, Part::Pin), hy);
        assert_eq!(*pins.borrow(), vec![(TAG, true)]);
        assert_eq!(probe::hides_with_app(TAG), Some(false));
        window.set_pinned(false).unwrap();
        assert_eq!(probe::hides_with_app(TAG), Some(true));

        // keys: with the typing keyboard on, Z plays in StinStudio; 8 is the plugin's
        set_typing_keyboard(true);
        assert!(probe::key(TAG, 0x06, "z", true) && probe::key(TAG, 0x06, "z", false));
        assert!(probe::key(TAG, 0x1C, "8", true) && probe::key(TAG, 0x1C, "8", false));
        let seen: Vec<(&str, bool)> = keys.borrow().iter().map(|e| (e.code, e.down)).collect();
        assert_eq!(seen, vec![("KeyZ", true), ("KeyZ", false)], "only the piano key is StinStudio's");
        assert!(keys.borrow().iter().all(|e| e.tag == TAG));
        set_typing_keyboard(false);

        // the close button reports; the owner closes
        let _ = window.drain_events();
        click(part_x(500, Part::Close), hy);
        assert!(window.drain_events().contains(&WindowEvent::Closed));
        assert!(probe::is_visible(TAG), "still open: the editor must be detached first");

        plugin.removeFromSuperview();
        window.close().unwrap();
        probe::pump(Duration::from_millis(30));
        assert!(!probe::is_visible(TAG));
        assert_eq!(windows.open_count(), 0);

        // close_all asks the owner first, then destroys what is left
        let other = windows.open_window(&WindowOptions::new("Second", WindowSize::new(300, 200)).resizable(true).tag(TAG + 1)).unwrap();
        other.show().unwrap();
        let asked = Rc::new(std::cell::Cell::new(false));
        let a = Rc::clone(&asked);
        other.set_tick_handler(Some(Rc::new(move || a.set(true)))).unwrap();
        assert_eq!(windows.close_all(), 1);
        assert!(asked.get(), "the owner's tick ran before the window went");
        assert!(!other.is_open());
        println!("macOS plugin windows: ok");
    }
}
