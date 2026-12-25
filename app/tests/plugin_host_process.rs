//! StinStudio's own executable as a plugin host (`WAVE_SCAN_WORKER=plugin-host`): the dispatch in
//! `main` and the format hosts behind it, with real plugins, against the same plugins loaded
//! in this process. Isolation must not change a single sample.

use std::process::Command;
use std::sync::Arc;

use wave_engine::{InstEvent, InstMsg, Instrument, ProcessCtx};
use wave_plugin_sandbox::{Host, IsolatedAudio, OpenSpec, Spawn};

fn spawn() -> Spawn {
    Spawn::Command(Arc::new(|| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_wave-app"));
        c.env(wave_plugin_scan::worker::FORMAT_ENV, wave_plugin_sandbox::FORMAT).env(wave_plugin_scan::worker::MODULE_ENV, "-");
        c
    }))
}

fn spec(format: &str, path: &str, cid: &str, instrument: bool, max_block: u32) -> OpenSpec {
    OpenSpec {
        format: format.into(),
        path: path.into(),
        cid: cid.into(),
        name: "Test plugin".into(),
        instrument,
        offline: false,
        state: None,
        sample_rate: 48_000.0,
        max_block,
    }
}

fn ctx(beat: f64) -> ProcessCtx {
    ProcessCtx { sample_rate: 48_000.0, bpm: 120.0, beat, playing: true }
}

#[test]
fn synkopa_answers_as_a_plugin_host_and_reports_a_plugin_it_cannot_load() {
    let err = Host::open(&spawn(), spec("vst3", "/nowhere/Missing.vst3", "00000000000000000000000000000000", false, 256)).err().unwrap();
    assert!(err.starts_with("Test plugin: "), "the format host's own error comes back: {err}");
    let err = Host::open(&spawn(), spec("au", "", "x", false, 256)).err().unwrap();
    assert!(err.contains("does not host `au`"), "{err}");
}

/// Block sizes a session produces, odd ones included.
const SIZES: [usize; 8] = [512, 1, 64, 333, 128, 512, 7, 256];

#[test]
fn the_demo_synth_plays_the_same_samples_in_its_own_process() {
    let Some(bundle) = std::env::var_os("WAVE_VST3_TEST_INSTRUMENT") else {
        eprintln!("skipped: WAVE_VST3_TEST_INSTRUMENT is not set (no VST3 instrument to host)");
        return;
    };
    let bundle = std::path::PathBuf::from(bundle);
    let root = bundle.parent().unwrap().to_path_buf();
    let list = wave_vst3::testing::scan_instrument_roots(&[root], None);
    let info = list.iter().find(|i| std::path::Path::new(&i.path) == bundle).expect("the bundle lists an instrument");

    let (mut local, _h) = wave_vst3::instantiate_instrument(&info.path, &info.cid, None, 48_000.0, 512, false).unwrap();
    let (host, IsolatedAudio::Instrument(mut remote)) = Host::open(&spawn(), spec("vst3", &info.path, &info.cid, true, 512)).unwrap()
    else {
        panic!("an instrument was asked for")
    };
    let mut beat = 0.0;
    let mut heard = 0f32;
    for round in 0..6 {
        for (k, &n) in SIZES.iter().enumerate() {
            let key = 48 + (round * 7 + k) as u8 % 36;
            let events = [
                InstEvent { offset: 0, msg: InstMsg::NoteOn { key, vel: 0.8, id: k as i32, tuning: 0.0 } },
                InstEvent {
                    offset: (n / 2) as u32,
                    msg: InstMsg::NoteOff { key: 48 + ((round * 7 + k + 35) % 36) as u8, id: k as i32 - 1 },
                },
            ];
            let ev = if n > 1 { &events[..] } else { &events[..1] };
            let (mut l1, mut r1) = (vec![0f32; n], vec![0f32; n]);
            let (mut l2, mut r2) = (vec![1f32; n], vec![1f32; n]);
            local.process(ev, &mut l1, &mut r1, &ctx(beat));
            remote.process(ev, &mut l2, &mut r2, &ctx(beat));
            assert_eq!(l1, l2, "left differs at round {round}, block {k} ({n} frames)");
            assert_eq!(r1, r2, "right differs at round {round}, block {k} ({n} frames)");
            heard = l1.iter().fold(heard, |m, v| m.max(v.abs()));
            beat += n as f64 / 48_000.0 * 2.0;
        }
    }
    assert!(heard > 1e-3, "the comparison compared sound, not silence ({heard})");
    assert_eq!(host.failure(), None);
    assert!(!host.state().unwrap().is_empty(), "its state comes back from the other process");
}

#[cfg(target_os = "linux")]
#[test]
fn an_lv2_effect_sounds_the_same_in_its_own_process() {
    const AMP: &str = "http://plugin.org.uk/swh-plugins/amp";
    let required = std::env::var_os("WAVE_REQUIRE_LV2").is_some_and(|v| v == "1");
    let (mut local, lh) = match wave_lv2::instantiate(AMP, None, 48_000.0, 512) {
        Ok(x) => x,
        Err(e) => {
            assert!(!required, "WAVE_REQUIRE_LV2=1 but {AMP} does not load: {e}");
            eprintln!("skipping: {AMP} not available ({e})");
            return;
        }
    };
    let (host, IsolatedAudio::Effect(mut remote)) = Host::open(&spawn(), spec("lv2", "", AMP, false, 512)).unwrap() else {
        panic!("an effect was asked for")
    };
    // the same gain through each side's own control path
    let gain = lh.params().into_iter().find(|p| p.name.to_lowercase().contains("gain")).expect("a gain control");
    let v = (-6.0 - gain.min) / (gain.max - gain.min);
    lh.set_param(gain.id, v).unwrap();
    host.set_param(gain.id, v).unwrap();
    let params = host.params().unwrap();
    assert!(params.as_array().is_some_and(|a| a.iter().any(|p| p["id"] == gain.id)), "{params}");
    let mut t = 0usize;
    for &n in SIZES.iter().cycle().take(40) {
        let x: Vec<f32> = (0..n).map(|i| ((t + i) as f32 * 0.031).sin() * 0.5).collect();
        let (mut l1, mut r1) = (x.clone(), x.clone());
        let (mut l2, mut r2) = (x.clone(), x.clone());
        wave_engine::Processor::process(&mut *local, &mut l1, &mut r1, &ctx(0.0));
        wave_engine::Processor::process(&mut remote, &mut l2, &mut r2, &ctx(0.0));
        assert_eq!(l1, l2, "at {n} frames");
        assert_eq!(r1, r2, "at {n} frames");
        t += n;
    }
    assert_eq!(lh.get_state().unwrap(), host.state().unwrap(), "the same settings, the same state");
}

/// CLAP asks for its main thread from the main thread of the host process itself; posting that
/// work to its own queue hung every CLAP plugin on load.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_clap_effect_loads_and_plays_in_its_own_process() {
    let dir = tempfile::tempdir().unwrap();
    let (src, out) = (dir.path().join("test_plugin.c"), dir.path().join("test_plugin.clap"));
    std::fs::write(&src, include_str!("../../crates/clap-host/tests/test_plugin.c")).unwrap();
    let link_mode = if cfg!(target_os = "macos") { "-dynamiclib" } else { "-shared" };
    let status = Command::new("cc").args([link_mode, "-fPIC", "-O2", "-o"]).arg(&out).arg(&src).arg("-lm").status().unwrap();
    assert!(status.success(), "cc failed compiling the test CLAP plugin");
    let path = out.to_str().unwrap();

    let (mut local, lh) = wave_clap::instantiate(path, "org.synkopa.test.gain", None, 48_000.0, 512).unwrap();
    let (host, IsolatedAudio::Effect(mut remote)) = Host::open(&spawn(), spec("clap", path, "org.synkopa.test.gain", false, 512)).unwrap()
    else {
        panic!("an effect was asked for")
    };
    // away from the default gain of 1, so that audio passed through untouched fails: 0.25 of
    // the 0..2 range halves it
    lh.set_param(1, 0.25).unwrap();
    host.set_param(1, 0.25).unwrap();
    for &n in &SIZES {
        let x: Vec<f32> = (0..n).map(|i| (i as f32 * 0.031).sin() * 0.5).collect();
        let (mut l1, mut r1) = (x.clone(), x.clone());
        let (mut l2, mut r2) = (x.clone(), x.clone());
        wave_engine::Processor::process(&mut *local, &mut l1, &mut r1, &ctx(0.0));
        wave_engine::Processor::process(&mut remote, &mut l2, &mut r2, &ctx(0.0));
        let halved: Vec<f32> = x.iter().map(|v| v * 0.5).collect();
        assert_eq!(l2, halved, "at {n} frames");
        assert_eq!(r2, halved, "at {n} frames");
        assert_eq!((l1, r1), (l2, r2), "at {n} frames");
    }
    assert_eq!(host.failure(), None);
    assert!(host.params().unwrap().as_array().is_some_and(|p| p.len() == 1));
    assert!(!host.state().unwrap().is_empty());
}

/// The plugin's own window in its host process, under a real X server (CI: Xvfb): DISTRHO's
/// Nekobi (`dpf-plugins-vst3`, as `crates/vst3-host/tests/editor_gui.rs`). The window belongs to
/// the host, its header's gear reaches the parent, the header calls go there, and the window
/// goes with the host. Skips without a display or the plugin unless `WAVE_REQUIRE_PLUGIN_GUI=1`.
#[cfg(target_os = "linux")]
#[test]
fn the_plugins_own_window_opens_in_its_process_and_reports_back() {
    use serde_json::json;
    use std::time::{Duration, Instant};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, MapState};
    use x11rb::protocol::xtest::ConnectionExt as _;

    let required = std::env::var_os("WAVE_REQUIRE_PLUGIN_GUI").is_some_and(|v| v == "1");
    let path = std::env::var("WAVE_VST3_GUI_PLUGIN").unwrap_or_else(|_| "/usr/lib/vst3/Nekobi.vst3".into());
    let why = match (wave_plugin_windows::available(), std::path::Path::new(&path).exists()) {
        (Err(e), _) => Some(e.to_string()),
        (_, false) => Some(format!("{path} is not installed")),
        _ => None,
    };
    if let Some(why) = why {
        assert!(!required, "WAVE_REQUIRE_PLUGIN_GUI=1 but {why}");
        eprintln!("skipping: {why}");
        return;
    }
    let root_dir = std::env::temp_dir().join(format!("wave-host-gui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root_dir);
    std::fs::create_dir_all(&root_dir).unwrap();
    std::os::unix::fs::symlink(&path, root_dir.join(std::path::Path::new(&path).file_name().unwrap())).unwrap();
    let list = wave_vst3::testing::scan_instrument_roots(std::slice::from_ref(&root_dir), None);
    let info = list.first().expect("Nekobi is an instrument");
    let (host, _audio) = Host::open(&spawn(), spec("vst3", &info.path, &info.cid, true, 512)).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    host.set_event_handler(Arc::new(move |e| {
        let _ = tx.lock().unwrap().send(e);
    }));
    let t = Duration::from_secs(10);
    let tag = 4711;
    let open = json!({ "op": "open", "tag": tag, "title": "Nekobi", "subtitle": "VST3 instrument", "pinned": false });
    host.ui(open.clone(), Duration::from_secs(30)).expect("the window opens in the host");
    assert_eq!(host.ui(json!({ "op": "isOpen" }), t).unwrap(), true);

    // on the screen, made by the host process (not this one)
    let (x, screen) = x11rb::connect(None).unwrap();
    let root = x.setup().roots[screen].root;
    let pid_atom = x.intern_atom(false, b"_NET_WM_PID").unwrap().reply().unwrap().atom;
    let frames = || -> Vec<(u32, u32, bool)> {
        x.query_tree(root)
            .unwrap()
            .reply()
            .unwrap()
            .children
            .into_iter()
            .filter(|w| {
                x.get_property(false, *w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 64)
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .is_some_and(|r| r.value.starts_with(b"wave-plugin"))
            })
            .map(|w| {
                let pid = x.get_property(false, w, pid_atom, AtomEnum::CARDINAL, 0, 1).unwrap().reply().unwrap();
                let mapped = x.get_window_attributes(w).unwrap().reply().unwrap().map_state == MapState::VIEWABLE;
                (w, pid.value32().and_then(|mut v| v.next()).unwrap_or(0), mapped)
            })
            .collect()
    };
    let until = |what: &str, f: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(5);
        while !f() {
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    until("the window is on the screen", &|| frames().iter().any(|f| f.1 == host.pid() && f.2));
    let frame = frames().into_iter().find(|f| f.1 == host.pid()).unwrap().0;
    let g = x.get_geometry(frame).unwrap().reply().unwrap();
    assert!(g.height > wave_plugin_windows::header::HEIGHT as u16, "the plugin's area is below StinStudio's header");
    // the plugin's interface is embedded in it (a window of the plugin's, under StinStudio's)
    let depth = |w: u32| -> usize {
        let kids = |w: u32| x.query_tree(w).unwrap().reply().unwrap().children;
        kids(w).into_iter().map(|c| 1 + kids(c).len().min(1)).max().unwrap_or(0)
    };
    until("the plugin embedded its interface", &|| depth(frame) >= 2);

    // where it is, in screen pixels, for the gear's flip to StinStudio's window
    let rect: [i32; 4] = serde_json::from_value(host.ui(json!({ "op": "rect", "tag": tag }), t).unwrap()).unwrap();
    assert_eq!((rect[2], rect[3]), (i32::from(g.width), i32::from(g.height)));

    // a user clicks the gear: the parent hears it
    let at = x.translate_coordinates(frame, root, 0, 0).unwrap().reply().unwrap();
    let (gx, gy) = (at.dst_x + g.width as i16 - 45, at.dst_y + 14);
    x.xtest_fake_input(6, 0, 0, root, gx, gy, 0).unwrap();
    x.xtest_fake_input(4, 1, 0, root, 0, 0, 0).unwrap();
    x.xtest_fake_input(5, 1, 0, root, 0, 0, 0).unwrap();
    x.flush().unwrap();
    let e = rx.recv_timeout(Duration::from_secs(5)).expect("the gear's click comes back");
    assert_eq!((e["kind"].as_str(), e["id"].as_u64()), (Some("settings"), Some(tag)));

    // the strip the UI pushes, hiding and showing (the gear's flip)
    host.ui(json!({ "op": "strip", "tag": tag, "strip": { "led": true, "knobs": [{ "ctl": "vol", "label": "VOL", "pos": 0.8, "text": "0 dB" }] } }), t)
        .unwrap();
    assert_eq!(host.ui(json!({ "op": "show", "tag": tag, "visible": false }), t).unwrap(), true);
    until("hidden", &|| frames().iter().any(|f| f.0 == frame && !f.2));
    assert_eq!(host.ui(json!({ "op": "show", "tag": tag, "visible": true, "at": [40, 30] }), t).unwrap(), true);
    until("shown again", &|| frames().iter().any(|f| f.0 == frame && f.2));
    assert!(host.ui(json!({ "op": "teleport" }), t).unwrap_err().contains("unknown window call"));

    // closed by the parent, opened again, then its process dies: so does the window
    host.ui(json!({ "op": "close", "tag": tag }), t).unwrap();
    assert_eq!(host.ui(json!({ "op": "isOpen" }), t).unwrap(), false);
    until("closed", &|| !frames().iter().any(|f| f.1 == host.pid() && f.2));
    host.ui(open, Duration::from_secs(30)).unwrap();
    until("open again", &|| frames().iter().any(|f| f.1 == host.pid() && f.2));
    // SAFETY: a plain signal to the child this test started
    unsafe { libc::kill(host.pid() as i32, libc::SIGKILL) };
    until("the window went with its process", &|| !frames().iter().any(|f| f.1 == host.pid()));
    assert!(host.ui(json!({ "op": "isOpen" }), t).is_err(), "a dead host answers nothing");
    let _ = std::fs::remove_dir_all(&root_dir);
}
