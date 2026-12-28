use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

use super::*;
use std::collections::BTreeMap;
type Callbacks = Arc<Mutex<BTreeMap<String, RawSink>>>;

fn dev(id: &str, name: &str) -> MidiDevice {
    MidiDevice { id: id.into(), name: name.into() }
}

#[derive(Default)]
struct Fake {
    ports: Mutex<Vec<MidiDevice>>,
    cb: Callbacks,
    fail: AtomicBool,
    opens: AtomicUsize,
    closes: Arc<AtomicUsize>,
}

struct Guard(Arc<AtomicUsize>, Callbacks, String);
impl Drop for Guard {
    fn drop(&mut self) {
        self.0.fetch_add(1, SeqCst);
        self.1.lock().remove(&self.2);
    }
}

impl Backend for Fake {
    fn list(&self) -> Vec<MidiDevice> {
        self.ports.lock().clone()
    }
    fn connect(&self, id: &str, on_msg: RawSink) -> Result<Connection, String> {
        if self.fail.load(SeqCst) {
            return Err("busy".into());
        }
        if !self.ports.lock().iter().any(|p| p.id == id) {
            return Err("the port is gone".into());
        }
        let mut cb = self.cb.lock();
        if cb.contains_key(id) {
            return Err("port is already open".into());
        }
        self.opens.fetch_add(1, SeqCst);
        cb.insert(id.into(), on_msg);
        Ok(Box::new(Guard(self.closes.clone(), self.cb.clone(), id.into())))
    }
}

impl Fake {
    fn send_on(&self, port: &str, bytes: &[u8]) {
        self.cb.lock().get_mut(port).expect("port open")(bytes);
    }
    fn send(&self, bytes: &[u8]) {
        let mut g = self.cb.lock();
        if let Some(cb) = g.values_mut().next() {
            cb(bytes);
        }
    }
}

struct Rig {
    fake: Arc<Fake>,
    input: Arc<MidiInput>,
    msgs: Arc<Mutex<Vec<MidiMsg>>>,
    statuses: Arc<AtomicUsize>,
    live: Arc<AtomicBool>,
    events: Arc<Mutex<Vec<transport::Event>>>,
}

fn rig() -> Rig {
    let fake = Arc::new(Fake::default());
    let msgs = Arc::new(Mutex::new(vec![]));
    let statuses = Arc::new(AtomicUsize::new(0));
    let live = Arc::new(AtomicBool::new(false));
    let (m, s, l) = (msgs.clone(), statuses.clone(), live.clone());
    let events = Arc::new(Mutex::new(vec![]));
    let captured = events.clone();
    let hooks = Hooks {
        transport: Arc::new(move |event| captured.lock().push(event)),
        message: Arc::new(move |x| m.lock().push(x)),
        status: Arc::new(move |st| {
            s.fetch_add(1, SeqCst);
            l.store(st.connected.is_some(), SeqCst);
        }),
        note: Arc::new(|_| {}),
        // a controller setup on port "pads" takes key 99
        tap: Arc::new(|id, raw| id == "pads" && raw.get(1) == Some(&99)),
    };
    // the watcher is exercised by calling `reconcile` directly: no timing in tests
    let input = MidiInput::start_with(fake.clone(), hooks, Duration::from_secs(3600));
    Rig { fake, input, msgs, statuses, live, events }
}

#[test]
fn plan_covers_every_case() {
    let k = dev("a", "Keys");
    let ports = vec![k.clone()];
    assert_eq!(plan(None, None, &ports).0, Plan::Nothing);
    assert!(matches!(plan(None, Some(&k), &ports).0, Plan::Close(_)));
    assert_eq!(plan(Some(&k), None, &ports).0, Plan::Open("a".into()));
    assert_eq!(plan(Some(&k), Some(&k), &ports).0, Plan::Nothing);
    assert!(matches!(plan(Some(&k), Some(&k), &[]).0, Plan::Close(m) if m.contains("disconnected")));
    assert_eq!(plan(Some(&k), None, &[]).0, Plan::Absent);
    // the same device back on another slot: found by name
    let moved = vec![dev("b", "Keys")];
    assert_eq!(plan(Some(&k), None, &moved).0, Plan::Open("b".into()));
}

#[test]
fn lists_devices() {
    let r = rig();
    assert!(r.input.list().is_empty());
    *r.fake.ports.lock() = vec![dev("a", "Keys"), dev("b", "Pads")];
    assert_eq!(r.input.list().len(), 2);
}

#[test]
fn select_opens_and_forwards_decoded_messages() {
    let r = rig();
    *r.fake.ports.lock() = vec![dev("a", "Keys")];
    let st = r.input.select(Some("a"), None);
    assert_eq!(st.connected, Some(dev("a", "Keys")));
    assert_eq!(st.selected, Some(dev("a", "Keys")));
    assert_eq!(st.error, None);
    assert!(r.live.load(SeqCst));
    r.fake.send(&[0x90, 60, 100]);
    r.fake.send(&[0x90, 60, 0]);
    r.fake.send(&[0xB0, 64, 127]);
    r.fake.send(&[0xF8]); // clock: ignored
    assert_eq!(
        *r.msgs.lock(),
        vec![MidiMsg::NoteOn { ch: 0, key: 60, vel: 100 }, MidiMsg::NoteOff { ch: 0, key: 60 }, MidiMsg::Sustain { ch: 0, down: true }]
    );
}

#[test]
fn status_reports_the_last_note_and_a_running_count() {
    let r = rig();
    *r.fake.ports.lock() = vec![dev("a", "Keys")];
    assert_eq!(r.input.status().last_note, None);
    r.input.select(Some("a"), None);
    r.fake.send(&[0x90, 64, 90]);
    let st = r.input.status();
    assert_eq!(st.note_count, 1);
    assert_eq!(st.last_note, Some(LastNote { key: 64, velocity: 90, in_velocity: 90, on: true }));
    r.fake.send(&[0x80, 64, 0]);
    r.fake.send(&[0xB0, 64, 127]); // not a key event: no activity
    let st = r.input.status();
    assert_eq!(st.note_count, 2);
    assert_eq!(st.last_note, Some(LastNote { key: 64, velocity: 0, in_velocity: 0, on: false }));
}

#[test]
fn unplugging_closes_without_panic_and_replugging_reopens() {
    let r = rig();
    *r.fake.ports.lock() = vec![dev("a", "Keys")];
    r.input.select(Some("a"), None);
    assert!(r.live.load(SeqCst));
    // pulled out
    r.fake.ports.lock().clear();
    let st = r.input.reconcile();
    assert_eq!(st.connected, None);
    assert_eq!(st.selected, Some(dev("a", "Keys")), "the choice is remembered");
    assert!(st.error.as_deref().unwrap().contains("disconnected"));
    assert!(!r.live.load(SeqCst));
    assert_eq!(r.fake.closes.load(SeqCst), 1);
    // still gone on the next tick: nothing churns
    let n = r.statuses.load(SeqCst);
    r.input.reconcile();
    assert_eq!(r.statuses.load(SeqCst), n);
    // plugged in again
    *r.fake.ports.lock() = vec![dev("a", "Keys")];
    let st = r.input.reconcile();
    assert_eq!(st.connected, Some(dev("a", "Keys")));
    assert_eq!(st.error, None);
    assert!(r.live.load(SeqCst));
    assert_eq!(r.fake.opens.load(SeqCst), 2);
}

#[test]
fn the_first_keyboard_plugged_in_is_played_without_being_chosen() {
    let r = rig();
    // nobody asked for it: nothing opens
    *r.fake.ports.lock() = vec![dev("i", "IAC Driver Bus 1"), dev("a", "MiniLab3 MIDI")];
    assert_eq!(r.input.reconcile().connected, None);
    r.input.set_auto(true);
    // not the Mac's own bus between programs
    assert_eq!(r.input.reconcile().connected, Some(dev("a", "MiniLab3 MIDI")));
    // another one takes over when it goes, and a keyboard chosen by hand is left alone
    *r.fake.ports.lock() = vec![dev("i", "IAC Driver Bus 1"), dev("b", "Keystation 49")];
    r.input.reconcile();
    assert_eq!(r.input.reconcile().connected, Some(dev("b", "Keystation 49")));
    *r.fake.ports.lock() = vec![dev("a", "MiniLab3 MIDI"), dev("b", "Keystation 49")];
    assert_eq!(r.input.reconcile().connected, Some(dev("b", "Keystation 49")));
    // a grid of pads has no keys, the Launchkey's keys are on its other port
    *r.fake.ports.lock() =
        vec![dev("l", "Launchpad X LPX MIDI Out"), dev("d", "Launchkey MK4 37 DAW Out"), dev("k", "Launchkey MK4 37 MIDI Out")];
    r.input.reconcile();
    assert_eq!(r.input.reconcile().connected, Some(dev("k", "Launchkey MK4 37 MIDI Out")));
    r.fake.ports.lock().clear();
    assert_eq!(r.input.reconcile().connected, None);
}

#[test]
fn a_saved_device_that_is_not_plugged_in_reports_it_and_opens_later() {
    let r = rig();
    let st = r.input.select(Some("a"), Some("Keys"));
    assert_eq!(st.connected, None);
    assert_eq!(st.selected, Some(dev("a", "Keys")));
    assert!(st.error.as_deref().unwrap().contains("Keys"));
    *r.fake.ports.lock() = vec![dev("a", "Keys")];
    assert_eq!(r.input.reconcile().connected, Some(dev("a", "Keys")));
}

#[test]
fn the_same_device_on_another_port_id_is_found_by_name() {
    let r = rig();
    *r.fake.ports.lock() = vec![dev("a", "Keys")];
    r.input.select(Some("a"), None);
    r.fake.ports.lock().clear();
    r.input.reconcile();
    *r.fake.ports.lock() = vec![dev("z", "Keys")];
    let st = r.input.reconcile();
    assert_eq!(st.connected, Some(dev("z", "Keys")));
    assert_eq!(st.selected, Some(dev("z", "Keys")));
}

#[test]
fn selecting_none_closes_the_device() {
    let r = rig();
    *r.fake.ports.lock() = vec![dev("a", "Keys")];
    r.input.select(Some("a"), None);
    let st = r.input.select(None, None);
    assert_eq!(st.connected, None);
    assert_eq!(st.selected, None);
    assert_eq!(st.error, None);
    assert!(!r.live.load(SeqCst));
    assert_eq!(r.fake.closes.load(SeqCst), 1);
}

#[test]
fn switching_devices_closes_the_old_one() {
    let r = rig();
    *r.fake.ports.lock() = vec![dev("a", "Keys"), dev("b", "Pads")];
    r.input.select(Some("a"), None);
    let st = r.input.select(Some("b"), None);
    assert_eq!(st.connected, Some(dev("b", "Pads")));
    assert_eq!(r.fake.closes.load(SeqCst), 1);
    assert_eq!(r.fake.opens.load(SeqCst), 2);
}

#[test]
fn an_open_failure_is_reported_not_fatal() {
    let r = rig();
    *r.fake.ports.lock() = vec![dev("a", "Keys")];
    r.fake.fail.store(true, SeqCst);
    let st = r.input.select(Some("a"), None);
    assert_eq!(st.connected, None);
    assert!(st.error.as_deref().unwrap().contains("busy"));
    r.fake.fail.store(false, SeqCst);
    assert_eq!(r.input.reconcile().connected, Some(dev("a", "Keys")));
}

#[test]
fn target_is_part_of_the_status() {
    let r = rig();
    assert_eq!(r.input.status().target, None);
    assert_eq!(r.input.set_target(Some(1003)).target, Some(1003));
    assert_eq!(r.input.target(), Some(1003));
}

#[test]
fn last_note_packing_round_trips() {
    for (count, n) in [
        (1u64, LastNote { key: 0, velocity: 0, in_velocity: 0, on: false }),
        (4_000_000_000, LastNote { key: 127, velocity: 127, in_velocity: 127, on: true }),
        (7, LastNote { key: 60, velocity: 110, in_velocity: 40, on: true }),
    ] {
        assert_eq!(unpack(pack(count, n)), (count, Some(n)));
    }
    assert_eq!(unpack(0), (0, None));
}

#[test]
fn a_fixed_velocity_replaces_the_keyboards_on_every_note_on() {
    let r = rig();
    *r.fake.ports.lock() = vec![dev("a", "Keys")];
    r.input.select(Some("a"), None);
    assert_eq!(r.input.status().fixed_velocity, None);
    assert_eq!(r.input.set_fixed_velocity(Some(100)).fixed_velocity, Some(100));
    r.fake.send(&[0x90, 60, 12]);
    r.fake.send(&[0x90, 62, 127]);
    r.fake.send(&[0x90, 60, 0]); // a note-on at 0 is still a release
    r.fake.send(&[0x80, 62, 40]);
    assert_eq!(
        *r.msgs.lock(),
        vec![
            MidiMsg::NoteOn { ch: 0, key: 60, vel: 100 },
            MidiMsg::NoteOn { ch: 0, key: 62, vel: 100 },
            MidiMsg::NoteOff { ch: 0, key: 60 },
            MidiMsg::NoteOff { ch: 0, key: 62 },
        ]
    );
    // the activity readout shows what was played
    r.fake.send(&[0x90, 64, 5]);
    assert_eq!(r.input.status().last_note, Some(LastNote { key: 64, velocity: 100, in_velocity: 5, on: true }));
    // back to the keyboard's own; out-of-range values are clamped
    assert_eq!(r.input.set_fixed_velocity(None).fixed_velocity, None);
    r.fake.send(&[0x90, 65, 33]);
    assert_eq!(r.msgs.lock().last(), Some(&MidiMsg::NoteOn { ch: 0, key: 65, vel: 33 }));
    assert_eq!(r.input.set_fixed_velocity(Some(0)).fixed_velocity, Some(1));
    assert_eq!(r.input.set_fixed_velocity(Some(200)).fixed_velocity, Some(127));
}

/// Reference points of the curve, shared with the UI's preview (`ui/src/lib/velocityCurve.test.ts`).
const CURVE_FIXTURE: &[(i8, u8, u8, [u8; 6])] = &[
    // curve, min, max, outputs for inputs 1, 20, 40, 64, 100, 127
    (0, 1, 127, [1, 20, 40, 64, 100, 127]),
    (50, 1, 127, [1, 50, 71, 90, 113, 127]),
    (100, 1, 127, [1, 80, 95, 107, 120, 127]),
    (-50, 1, 127, [1, 4, 13, 33, 79, 127]),
    (-100, 1, 127, [1, 1, 2, 9, 49, 127]),
    (0, 40, 110, [40, 51, 62, 75, 95, 110]),
    (30, 64, 127, [64, 82, 93, 104, 118, 127]),
];

#[test]
fn the_velocity_curve_matches_its_reference_points() {
    for &(curve, min, max, want) in CURVE_FIXTURE {
        let c = VelocityCurve { curve, min, max };
        let got: Vec<u8> = [1, 20, 40, 64, 100, 127].iter().map(|v| c.map(*v)).collect();
        assert_eq!(got, want, "curve {curve} range {min}..{max}");
    }
}

#[test]
fn the_velocity_curve_is_monotonic_in_range_and_identity_by_default() {
    for curve in [-100i8, -37, 0, 1, 64, 100] {
        for (min, max) in [(1u8, 127u8), (30, 90), (100, 100)] {
            let c = VelocityCurve { curve, min, max };
            let mut prev = 0;
            for v in 1..=127u8 {
                let o = c.map(v);
                assert!((min..=max).contains(&o), "{c:?} {v} -> {o}");
                assert!(o >= prev, "{c:?} not monotonic at {v}");
                prev = o;
            }
            assert_eq!(c.map(127), max);
            assert_eq!(c.map(1), min);
        }
    }
    let id = VelocityCurve::default();
    assert!(id.is_identity());
    assert!((1..=127u8).all(|v| id.map(v) == v));
    // a soft curve makes every touch at least as loud, a hard one at most as loud
    let (soft, hard) = (VelocityCurve { curve: 60, ..id }, VelocityCurve { curve: -60, ..id });
    assert!((1..=127u8).all(|v| soft.map(v) >= v && hard.map(v) <= v));
}

#[test]
fn a_velocity_curve_is_sanitized_and_packs_losslessly() {
    let c = VelocityCurve { curve: 127, min: 0, max: 200 }.sanitized();
    assert_eq!(c, VelocityCurve { curve: 100, min: 1, max: 127 });
    assert_eq!(VelocityCurve { curve: -128, min: 90, max: 20 }.sanitized(), VelocityCurve { curve: -100, min: 20, max: 90 });
    for c in [VelocityCurve::default(), VelocityCurve { curve: -100, min: 5, max: 6 }, VelocityCurve { curve: 73, min: 64, max: 127 }] {
        assert_eq!(VelocityCurve::unpack(c.pack()), c);
    }
    // a settings file from before the curve, or a partial one, reads as the default
    let partial: VelocityCurve = serde_json::from_str(r#"{"curve":40}"#).unwrap();
    assert_eq!(partial, VelocityCurve { curve: 40, min: 1, max: 127 });
}

#[test]
fn the_velocity_curve_shapes_live_note_ons_and_a_fixed_velocity_wins() {
    let r = rig();
    *r.fake.ports.lock() = vec![dev("a", "Keys")];
    r.input.select(Some("a"), None);
    assert_eq!(r.input.status().velocity_curve, VelocityCurve::default());
    let soft = VelocityCurve { curve: 50, min: 1, max: 127 };
    assert_eq!(r.input.set_velocity_curve(soft).velocity_curve, soft);
    r.fake.send(&[0x90, 60, 40]);
    r.fake.send(&[0x90, 60, 0]); // a release: untouched
    assert_eq!(*r.msgs.lock(), vec![MidiMsg::NoteOn { ch: 0, key: 60, vel: 71 }, MidiMsg::NoteOff { ch: 0, key: 60 }]);
    r.fake.send(&[0x90, 62, 64]);
    // the readout keeps both what was struck and what plays
    assert_eq!(r.input.status().last_note, Some(LastNote { key: 62, velocity: 90, in_velocity: 64, on: true }));
    // a fixed velocity overrides the curve; clearing it brings the curve back
    r.input.set_fixed_velocity(Some(100));
    r.fake.send(&[0x90, 62, 64]);
    assert_eq!(r.msgs.lock().last(), Some(&MidiMsg::NoteOn { ch: 0, key: 62, vel: 100 }));
    r.input.set_fixed_velocity(None);
    r.fake.send(&[0x90, 62, 64]);
    assert_eq!(r.msgs.lock().last(), Some(&MidiMsg::NoteOn { ch: 0, key: 62, vel: 90 }));
    // the stored curve is the sanitized one
    let st = r.input.set_velocity_curve(VelocityCurve { curve: 120, min: 110, max: 40 });
    assert_eq!(st.velocity_curve, VelocityCurve { curve: 100, min: 40, max: 110 });
}

fn note_transport(input: Option<MidiDevice>, device: MidiDevice) -> transport::Config {
    transport::Config {
        input,
        bindings: vec![transport::Binding {
            action: transport::Action::PlayPause,
            device,
            button: transport::Button { kind: transport::Kind::Note, channel: 0, number: 60 },
        }],
    }
}

#[test]
fn separate_port_keeps_performance_and_controls_independent_and_reuses_same_port() {
    let r = rig();
    let k = dev("a", "MPK MIDI");
    let c = dev("b", "MPK Software Control");
    *r.fake.ports.lock() = vec![k.clone(), c.clone()];
    r.input.select(Some(&k.id), None);
    r.input.set_transport_config(note_transport(Some(c.clone()), c.clone()));
    assert_eq!(r.input.status().transport.connected, Some(c.clone()));
    assert_eq!(r.fake.opens.load(SeqCst), 2);
    r.fake.send_on(&k.id, &[0x90, 60, 100]);
    // Synthetic pitches, documented button behaviours: press-only, Note Off,
    // and the standard velocity-zero Note On form of Note Off.
    for raw in [[0x90, 60, 127], [0x90, 60, 127], [0x80, 60, 0], [0x90, 60, 0], [0x91, 60, 127], [0x90, 60, 127]] {
        r.fake.send_on(&c.id, &raw);
    }
    assert_eq!(r.events.lock().iter().filter(|e| e.action == Some(transport::Action::PlayPause)).count(), 3);
    assert_eq!(r.msgs.lock().len(), 1, "control-port notes never reach the performance path");

    // Change the keyboard to the port already being used for controls, then back.
    r.input.select(Some(&c.id), None);
    assert!(r.input.status().transport.shared);
    assert_eq!(r.input.status().connected, Some(c.clone()));
    r.input.select(Some(&k.id), None);
    assert!(!r.input.status().transport.shared);
    assert_eq!(r.input.status().transport.connected, Some(c.clone()));

    *r.fake.ports.lock() = vec![k.clone()];
    assert_eq!(r.input.reconcile().transport.connected, None);
    assert_eq!(r.input.status().connected, Some(k.clone()));
    let moved = dev("c", &c.name);
    *r.fake.ports.lock() = vec![k, moved.clone()];
    assert_eq!(r.input.reconcile().transport.connected, Some(moved.clone()));
    r.fake.send_on(&moved.id, &[0x90, 60, 127]);
    assert_eq!(r.events.lock().len(), 4, "unambiguous name fallback also reconnects the binding");
    *r.fake.ports.lock() = vec![dev("c", &c.name), dev("d", &c.name)];
    assert!(r.input.reconcile().transport.connected.is_none(), "never guess between two same-name ports");
}

#[test]
fn shared_note_releases_follow_the_press_even_after_rebinding() {
    let r = rig();
    let k = dev("a", "Keyboard");
    *r.fake.ports.lock() = vec![k.clone()];
    r.input.select(Some(&k.id), None);
    r.fake.send(&[0x90, 60, 100]); // musical press
    r.input.set_transport_config(note_transport(None, k));
    r.fake.send(&[0x80, 60, 0]); // must end the musical note even though it is mapped now
    r.fake.send(&[0x90, 60, 100]); // mapped press
    r.input.set_transport_config(Default::default());
    r.fake.send(&[0x90, 60, 0]); // must not leak the mapped release
    assert_eq!(r.events.lock().len(), 1);
    assert_eq!(*r.msgs.lock(), vec![MidiMsg::NoteOn { ch: 0, key: 60, vel: 100 }, MidiMsg::NoteOff { ch: 0, key: 60 }]);
}

#[test]
fn learn_does_not_dispatch_and_cc_learns_only_on_a_rising_edge() {
    use transport::{Action, Binding, Button, Config, Kind};
    let r = rig();
    let k = dev("a", "Keyboard");
    *r.fake.ports.lock() = vec![k.clone()];
    r.input.select(Some(&k.id), None);
    let button = Button { kind: Kind::Cc, channel: 2, number: 40 };
    r.input.set_transport_config(Config { input: None, bindings: vec![Binding { action: Action::Undo, device: k, button }] });
    r.input.transport_learn(Some(29));
    for raw in [[0xB2, 64, 127], [0xB2, 40, 63], [0xB2, 40, 64], [0xB2, 40, 127], [0xB2, 40, 0], [0xB2, 40, 127]] {
        r.fake.send(&raw);
    }
    let events = r.events.lock();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].token, Some(29));
    assert_eq!(events[0].action, None);
    assert_eq!(events[0].button, button);
    assert_eq!(events[1].action, Some(Action::Undo));
    assert_eq!(r.msgs.lock().len(), 6, "shared CC remains available to the parameter path");
}

#[test]
fn a_controller_setup_takes_its_messages_after_learned_transport_buttons() {
    let r = rig();
    let pads = dev("pads", "Pads");
    *r.fake.ports.lock() = vec![pads.clone()];
    r.input.select(Some("pads"), None);
    r.fake.send(&[0x90, 99, 100]);
    r.fake.send(&[0x90, 60, 100]);
    assert_eq!(*r.msgs.lock(), [MidiMsg::NoteOn { ch: 0, key: 60, vel: 100 }], "the setup's key never sounds");
    r.fake.send(&[0x90, 99, 0]);
    // a transport button learned on the same key still wins
    r.input.set_transport_config(transport::Config {
        input: None,
        bindings: vec![transport::Binding {
            action: transport::Action::Record,
            device: pads,
            button: transport::Button { kind: transport::Kind::Note, channel: 0, number: 99 },
        }],
    });
    r.fake.send(&[0x90, 99, 100]);
    assert_eq!(r.events.lock().len(), 1);
}
