//! Real VST3 editors on macOS, end to end: each plugin's `NSView` editor attached under StinStudio's
//! header in a native window, pumped by a real `NSApplication` loop, drawn (checked in a
//! screenshot of the window), and a user's mouse turning one of its knobs until a parameter
//! reaches the plugin. CI runs it with JUCE's Dexed and DISTRHO's Nekobi (two GUI toolkits).
//!
//! `WAVE_VST3_GUI_PLUGINS`: the `.vst3` bundles, a path list. `WAVE_REQUIRE_PLUGIN_GUI=1`: fail
//! instead of skipping without them. `WAVE_SCREENSHOT_DIR`: keep the screenshots there.
//! `WAVE_NO_GPU=1`: the machine cannot render OpenGL, so an OpenGL editor's picture is not checked.
//!
//! AppKit windows exist only on the main thread, which libtest does not run tests on: this file
//! is its own `main` (`harness = false`).

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    mac::run();
}

#[cfg(target_os = "macos")]
mod mac {
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use wave_plugin_windows::probe::{self, Mouse};
    use wave_plugin_windows::{Label, Service};

    fn plugins() -> Vec<PathBuf> {
        let required = std::env::var_os("WAVE_REQUIRE_PLUGIN_GUI").is_some_and(|v| v == "1");
        let list: Vec<PathBuf> = std::env::var_os("WAVE_VST3_GUI_PLUGINS").map(|v| std::env::split_paths(&v).collect()).unwrap_or_default();
        let missing: Vec<&PathBuf> = list.iter().filter(|p| !p.exists()).collect();
        assert!(!required || (!list.is_empty() && missing.is_empty()), "WAVE_REQUIRE_PLUGIN_GUI=1 but plugins are missing: {list:?}");
        if list.is_empty() {
            eprintln!("skipping: WAVE_VST3_GUI_PLUGINS is not set");
        }
        list.into_iter().filter(|p| p.exists()).collect()
    }

    /// A BMP's pixels as (width, height, top-down rows of 0xRRGGBB).
    fn read_bmp(bytes: &[u8]) -> Option<(usize, usize, Vec<u32>)> {
        let u32_at = |o: usize| bytes.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let offset = u32_at(10)? as usize;
        let width = u32_at(18)? as i32;
        let height = u32_at(22)? as i32;
        let bpp = u16::from_le_bytes([*bytes.get(28)?, *bytes.get(29)?]) as usize;
        if width <= 0 || height == 0 || !(bpp == 24 || bpp == 32) {
            return None;
        }
        let (w, h) = (width as usize, height.unsigned_abs() as usize);
        let row = (w * bpp / 8).div_ceil(4) * 4;
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            let src = if height > 0 { h - 1 - y } else { y };
            for x in 0..w {
                let o = offset + src * row + x * bpp / 8;
                let b = bytes.get(o..o + 3)?;
                px.push(u32::from(b[2]) << 16 | u32::from(b[1]) << 8 | u32::from(b[0]));
            }
        }
        Some((w, h, px))
    }

    /// How many colours the plugin's area (below the header) of the window shows: an editor that
    /// drew nothing leaves the window's black.
    fn colours_below_header(tag: u64, png: &Path) -> Option<usize> {
        let bmp = png.with_extension("bmp");
        let ok = std::process::Command::new("sips")
            .args(["-s", "format", "bmp"])
            .arg(png)
            .arg("--out")
            .arg(&bmp)
            .output()
            .ok()?
            .status
            .success();
        let (w, h, px) = read_bmp(&std::fs::read(&bmp).ok().filter(|_| ok)?)?;
        let header = (probe::header_height() * probe::backing_scale(tag)?).ceil() as usize;
        let mut seen = std::collections::HashSet::new();
        for y in header.min(h)..h {
            for x in 0..w {
                seen.insert(px[y * w + x]);
            }
        }
        Some(seen.len())
    }

    pub fn run() {
        let list = plugins();
        if list.is_empty() {
            return;
        }
        probe::prepare().expect("an NSApplication on the main thread");
        let windows = Service::new();
        let shots = std::env::var_os("WAVE_SCREENSHOT_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let _ = std::fs::create_dir_all(&shots);
        for (i, path) in list.iter().enumerate() {
            let tag = 100 + i as u64;
            let scan_root = std::env::temp_dir().join(format!("wave-vst3-gui-mac-{}-{i}", std::process::id()));
            let _ = std::fs::remove_dir_all(&scan_root);
            std::fs::create_dir_all(&scan_root).unwrap();
            std::os::unix::fs::symlink(path, scan_root.join(path.file_name().unwrap())).unwrap();
            let instruments = wave_vst3::testing::scan_instrument_roots(std::slice::from_ref(&scan_root), None);
            let (effects, ..) = wave_vst3::testing::scan_roots(std::slice::from_ref(&scan_root), None);
            let handle = match (instruments.first(), effects.first()) {
                (Some(p), _) => wave_vst3::instantiate_instrument(&p.path, &p.cid, None, 48_000.0, 512, false).map(|x| x.1),
                (None, Some(p)) => wave_vst3::instantiate(&p.path, &p.cid, None, 48_000.0, 512).map(|x| x.1),
                _ => panic!("{} lists no class", path.display()),
            }
            .expect("instantiate");
            let name = instruments.first().or(effects.first()).unwrap().name.clone();
            assert!(handle.has_editor(), "{name} has an editor");
            handle.open_editor(&windows, &Label { title: name.clone(), subtitle: "VST3".into(), tag }).expect("the editor opens");
            assert!(handle.is_editor_open());
            probe::pump(Duration::from_millis(1500));
            assert!(probe::is_visible(tag), "{name}: the window is on screen");
            let (_, _, w, h) = windows.window_rect(tag).expect("the window");
            let scale = probe::backing_scale(tag).unwrap();
            assert!(f64::from(h) > (probe::header_height() + 50.0) * scale, "{name}: the editor is below the header ({w}x{h})");
            println!("{name}: {}x{} points", f64::from(w) / scale, f64::from(h) / scale);
            print!(
                "{name}'s views:
{}",
                probe::views(tag)
            );

            let png = shots.join(format!("vst3-editor-{}.png", name.replace(|c: char| !c.is_ascii_alphanumeric(), "-")));
            match probe::screenshot(tag, &png) {
                Ok(()) => {
                    let colours = colours_below_header(tag, &png).expect("the screenshot decodes");
                    println!("{name}: screenshot {} ({colours} colours in the plugin's area)", png.display());
                    // GitHub's macOS VMs have no GPU: an OpenGL editor (DPF's pugl) renders black
                    // there. `WAVE_NO_GPU=1` says so; its input and lifecycle are still checked.
                    let gl = probe::views(tag).contains("OpenGL");
                    if gl && std::env::var_os("WAVE_NO_GPU").is_some_and(|v| v == "1") {
                        println!("{name}: an OpenGL view on a machine without a GPU, not checking what it drew");
                    } else {
                        assert!(colours >= 16, "{name} drew its interface into the window ({colours} colours)");
                    }
                }
                // a runner without screen-recording rights: the rest still proves the editor is in
                Err(e) => println!("{name}: no screenshot ({e})"),
            }

            // a user dragging a knob up: wherever one is, a parameter moves
            let before = handle.params();
            let (pw, ph) = (f64::from(w) / scale, f64::from(h) / scale - probe::header_height());
            let mut moved = false;
            'grid: for gy in (1..).map(|n| f64::from(n) * 36.0).take_while(|y| *y < ph - 10.0) {
                for gx in (1..).map(|n| f64::from(n) * 36.0).take_while(|x| *x < pw - 10.0) {
                    let (x, y) = (gx, probe::header_height() + gy);
                    probe::mouse(tag, Mouse::Down, x, y);
                    for dy in [6.0, 18.0, 36.0, 60.0] {
                        probe::mouse(tag, Mouse::Drag, x, y - dy);
                        probe::pump(Duration::from_millis(4));
                    }
                    probe::mouse(tag, Mouse::Up, x, y - 60.0);
                    probe::pump(Duration::from_millis(15));
                    let after = handle.params();
                    if before.iter().zip(&after).any(|(a, b)| (a.value - b.value).abs() > 1e-6) {
                        println!("{name}: a drag at ({x}, {y}) turned a parameter");
                        moved = true;
                        break 'grid;
                    }
                }
            }
            assert!(moved, "{name}: dragging a knob in the plugin's own window changed its parameter");

            handle.close_editor().unwrap();
            assert!(!handle.is_editor_open());
            probe::pump(Duration::from_millis(100));
            assert!(!probe::is_visible(tag), "{name}: the window is gone");
            assert_eq!(windows.open_count(), 0);
            drop(handle);
            let _ = std::fs::remove_dir_all(&scan_root);
        }
        println!("macOS VST3 editors: ok");
    }
}
