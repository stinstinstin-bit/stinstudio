//! Ready-made controller setups: opens the ports of the known controllers whose setup is on, plays
//! their note pads, reports everything else to the UI and shows the UI's lights.
//!
//! The UI decides what a press means and answers with a [`Frame`]; pads that play notes go straight
//! to the engine. The tables are `wave_midi_in::surface`. All port work happens on the watcher
//! thread or a command's thread, never on the audio thread.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};
use std::time::Duration;

use parking_lot::Mutex;
use serde::Serialize;
use tauri::State;
use wave_midi_in::surface::{self, Decoder, Frame, Heard, Input, Model, PadNote, Port};
use wave_midi_in::{Backend, Connection, MidiDevice};
use wave_midi_out::{OutBackend, OutPort};

/// A known controller that is plugged in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    /// The port of its pads and buttons.
    pub id: String,
    pub name: String,
    pub model: Model,
    /// The port its keys play on, for a controller with keys.
    pub keyboard: Option<MidiDevice>,
    pub on: bool,
    /// The setup is on and running.
    pub ready: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Event {
    pub id: String,
    pub input: Input,
}

#[allow(clippy::type_complexity)] // plain callbacks, each used once
pub struct Hooks {
    /// Plays a note (`vel` 0 lets it go).
    pub note: Box<dyn Fn(PadNote, u8) + Send + Sync>,
    pub event: Box<dyn Fn(Event) + Send + Sync>,
    pub changed: Box<dyn Fn(&[Info]) + Send + Sync>,
    /// The input ports the MIDI keyboard or the transport input uses: a setup listens there through
    /// [`Controllers::tap`] instead of opening the port a second time (Windows refuses that).
    pub taken: Box<dyn Fn() -> Vec<String> + Send + Sync>,
    /// This controller number belongs to a link the user made, or one is being learned.
    pub claimed: Box<dyn Fn(u8) -> bool + Send + Sync>,
}

/// What the MIDI input thread needs of one controller.
struct Ear {
    id: String,
    decoder: Decoder,
    notes: Vec<Option<PadNote>>,
    cols: u8,
    drum: Option<u64>,
    /// What each held pad started, so its release ends that note whatever the pads mean by then.
    held: HashMap<u8, PadNote>,
    /// Where the controller's knobs stand, as it told us or we told it.
    knobs: [Option<u8>; 8],
}

/// The slot of a held [`Input::Key`] pad, after the 64 grid pads.
const KEY_SLOT: u8 = 128;

impl Ear {
    fn new(id: &str, model: Model) -> Self {
        Self {
            id: id.into(),
            decoder: Decoder::new(model),
            notes: vec![],
            cols: model.grid().1,
            drum: None,
            held: HashMap::new(),
            knobs: [None; 8],
        }
    }

    /// Presses or releases pad `slot`; true when a note starts or ends with it.
    fn strike(&mut self, slot: u8, note: Option<PadNote>, vel: u8, out: &mut Vec<(PadNote, u8)>) -> bool {
        let before = self.held.remove(&slot);
        if let Some(n) = before {
            out.push((n, 0));
        }
        if let (Some(n), true) = (note, vel > 0) {
            out.push((n, vel));
            self.held.insert(slot, n);
            return true;
        }
        before.is_some()
    }
}

struct Device {
    model: Model,
    ear: Arc<Mutex<Ear>>,
    /// Our own connection; `None` while the port is the keyboard's (then the tap feeds the ear).
    input: Option<Connection>,
    output: Option<Box<dyn OutPort>>,
    /// The lights as last sent, by [`surface::Led::id`].
    sent: HashMap<u16, Vec<[u8; 3]>>,
    frame: Frame,
    error: Option<String>,
}

#[derive(Default)]
struct Inner {
    on: Vec<Model>,
    devices: HashMap<String, Device>,
    infos: Vec<Info>,
    closed: bool,
}

pub struct Controllers {
    inputs: Arc<dyn Backend>,
    outputs: Arc<dyn OutBackend>,
    hooks: Arc<Hooks>,
    inner: Mutex<Inner>,
    /// The ears by port, apart from `inner`: the MIDI thread must not wait for ports being opened.
    ears: Mutex<HashMap<String, Arc<Mutex<Ear>>>>,
}

/// Handles one raw message; true when the setup takes it.
fn hear(ear: &Mutex<Ear>, hooks: &Hooks, raw: &[u8]) -> bool {
    let mut notes = Vec::new();
    let event = {
        let mut e = ear.lock();
        let input = match e.decoder.decode(raw) {
            Heard::Other => return false,
            Heard::Quiet => return true,
            Heard::Input(i) => i,
        };
        let report = match input {
            Input::Pad { row, col, vel } => {
                let slot = row * e.cols + col;
                let note = e.notes.get(slot as usize).copied().flatten();
                !e.strike(slot, note, vel, &mut notes) && vel > 0
            }
            Input::Key { key, vel } => {
                let note = e.drum.map(|ch| PadNote { ch, key });
                if !e.strike(KEY_SLOT | key, note, vel, &mut notes) {
                    return false; // no drums to play: an ordinary key
                }
                false
            }
            Input::Knob { index, value } => {
                if let Some(k) = e.knobs.get_mut(index as usize) {
                    *k = Some(value);
                }
                true
            }
            _ => true,
        };
        report.then(|| Event { id: e.id.clone(), input })
    };
    for (n, vel) in notes {
        (hooks.note)(n, vel);
    }
    if let Some(e) = event {
        (hooks.event)(e);
    }
    true
}

impl Device {
    fn release(&self, hooks: &Hooks) {
        let held: Vec<PadNote> = self.ear.lock().held.drain().map(|(_, n)| n).collect();
        for n in held {
            (hooks.note)(n, 0);
        }
    }

    fn send(&mut self, msgs: &[Vec<u8>]) {
        for m in msgs {
            let Some(out) = self.output.as_mut() else { return };
            if let Err(e) = out.send(m) {
                self.output = None; // the watcher opens it again and sends everything
                self.error = Some(e);
            }
        }
    }

    /// Sends the lights that changed since the last time.
    fn paint(&mut self) {
        let mut msgs: Vec<Vec<u8>> = Vec::new();
        for led in surface::lights(self.model, &self.frame) {
            if self.sent.get(&led.id) != Some(&led.msgs) {
                msgs.extend(led.msgs.iter().map(|m| m.to_vec()));
                self.sent.insert(led.id, led.msgs);
            }
        }
        {
            let mut e = self.ear.lock();
            for (i, v) in self.frame.knobs.iter().take(8).enumerate() {
                if e.knobs[i] != Some(*v) {
                    if let Some(m) = surface::knob_position(self.model, i as u8, *v) {
                        msgs.push(m.to_vec());
                        e.knobs[i] = Some(*v);
                    }
                }
            }
        }
        self.send(&msgs);
    }

    fn greet(&mut self, out: Box<dyn OutPort>) {
        self.output = Some(out);
        self.error = None;
        self.sent.clear();
        self.ear.lock().knobs = [None; 8];
        self.send(&surface::enter(self.model));
        self.paint();
    }
}

impl Controllers {
    /// The manager and its watcher, which opens and closes ports as controllers come and go.
    pub fn start(inputs: Arc<dyn Backend>, outputs: Arc<dyn OutBackend>, hooks: Hooks) -> Arc<Self> {
        let c = Self::new(inputs, outputs, hooks);
        let weak: Weak<Self> = Arc::downgrade(&c);
        std::thread::Builder::new()
            .name("controllers-watch".into())
            .spawn(move || loop {
                std::thread::sleep(Duration::from_millis(1000));
                let Some(c) = weak.upgrade() else { break };
                c.reconcile();
            })
            .expect("spawn controllers watcher");
        c
    }

    fn new(inputs: Arc<dyn Backend>, outputs: Arc<dyn OutBackend>, hooks: Hooks) -> Arc<Self> {
        Arc::new(Self { inputs, outputs, hooks: Arc::new(hooks), inner: Default::default(), ears: Default::default() })
    }

    /// Which setups are on. Blocking (driver calls).
    pub fn set_on(&self, on: Vec<Model>) -> Vec<Info> {
        self.inner.lock().on = on;
        self.reconcile()
    }

    /// What controller `id` shows and plays from now on.
    pub fn show(&self, id: &str, frame: Frame) {
        let mut g = self.inner.lock();
        let Some(d) = g.devices.get_mut(id) else { return };
        {
            let mut e = d.ear.lock();
            e.notes = frame.notes.clone();
            e.drum = frame.drum;
        }
        d.frame = frame;
        d.paint();
    }

    /// A message on a port the keyboard or the transport input has open; true when a setup takes it.
    pub fn tap(&self, port: &str, raw: &[u8]) -> bool {
        let Some(ear) = self.ears.lock().get(port).cloned() else { return false };
        if let &[st, cc, _] = raw {
            if st & 0xF0 == 0xB0 && (self.hooks.claimed)(cc) {
                return false; // the user's own link wins
            }
        }
        hear(&ear, &self.hooks, raw)
    }

    /// Every light off and the controllers back in their own mode. Nothing opens afterwards.
    pub fn close(&self) {
        let mut g = self.inner.lock();
        g.closed = true;
        self.ears.lock().clear();
        for (_, d) in g.devices.drain() {
            self.dismiss(d);
        }
    }

    fn dismiss(&self, mut d: Device) {
        d.input = None; // no press after the last release
        d.release(&self.hooks);
        d.send(&surface::leave(d.model));
    }

    /// Matches the open ports to what is plugged in and switched on.
    pub fn reconcile(&self) -> Vec<Info> {
        let known = |list: Vec<(String, String)>| -> Vec<(String, String, Model, Port)> {
            list.into_iter()
                .filter_map(|(id, name)| surface::identify(&name, cfg!(windows)).map(|(model, port)| (id, name, model, port)))
                .collect()
        };
        let ins = known(self.inputs.list().into_iter().map(|d| (d.id, d.name)).collect());
        let taken: HashSet<String> = (self.hooks.taken)().into_iter().collect();
        let mut g = self.inner.lock();
        if g.closed {
            return vec![];
        }
        let g = &mut *g;
        // asking for the output ports costs a driver call: only when a setup is on
        let outs = if g.on.is_empty() { vec![] } else { known(self.outputs.list().into_iter().map(|d| (d.id, d.name)).collect()) };
        let gone: Vec<String> = g
            .devices
            .iter()
            .filter(|(id, d)| !ins.iter().any(|p| p.0 == **id) || !g.on.contains(&d.model))
            .map(|(id, _)| id.clone())
            .collect();
        for id in gone {
            self.ears.lock().remove(&id);
            if let Some(d) = g.devices.remove(&id) {
                self.dismiss(d);
            }
        }
        let mut seen: HashMap<Model, usize> = HashMap::new();
        let mut infos = Vec::new();
        for (id, name, model, _) in ins.iter().filter(|p| p.3 == Port::Surface) {
            // two controllers of one model: their ports are listed in the same order both ways
            let nth = {
                let n = seen.entry(*model).or_default();
                *n += 1;
                *n - 1
            };
            let of_model = |p: &&(String, String, Model, Port), port: Port| p.2 == *model && p.3 == port;
            let keyboard = if model.plays_keys() {
                Some(MidiDevice { id: id.clone(), name: name.clone() })
            } else {
                ins.iter().filter(|p| of_model(p, Port::Keys)).nth(nth).map(|p| MidiDevice { id: p.0.clone(), name: p.1.clone() })
            };
            let on = g.on.contains(model);
            let (mut ready, mut error) = (false, None);
            if on {
                let d = g.devices.entry(id.clone()).or_insert_with(|| {
                    let ear = Arc::new(Mutex::new(Ear::new(id, *model)));
                    self.ears.lock().insert(id.clone(), ear.clone());
                    Device { model: *model, ear, input: None, output: None, sent: HashMap::new(), frame: Frame::default(), error: None }
                });
                let shared = taken.contains(id);
                let mut heard = shared;
                if shared {
                    d.input = None;
                } else if d.input.is_some() {
                    heard = true;
                } else {
                    let (ear, hooks) = (d.ear.clone(), self.hooks.clone());
                    match self.inputs.connect(
                        id,
                        Box::new(move |raw| {
                            hear(&ear, &hooks, raw);
                        }),
                    ) {
                        Ok(c) => {
                            d.input = Some(c);
                            heard = true;
                        }
                        Err(e) => error = Some(e),
                    }
                }
                if d.output.is_none() {
                    // no lights without the port, but the pads still work
                    match outs.iter().filter(|p| of_model(p, Port::Surface)).nth(nth).map(|p| self.outputs.connect(&p.0)) {
                        Some(Ok(out)) => d.greet(out),
                        Some(Err(e)) => d.error = Some(e),
                        None => {}
                    }
                }
                ready = heard;
                error = error.or_else(|| d.error.clone());
            }
            infos.push(Info { id: id.clone(), name: name.clone(), model: *model, keyboard, on, ready, error });
        }
        if g.infos != infos {
            g.infos = infos.clone();
            (self.hooks.changed)(&infos);
        }
        infos
    }
}

// ---------------------------------------------------------------- commands

type St<'a> = State<'a, Arc<crate::App>>;

/// The known controllers that are plugged in.
#[tauri::command]
pub async fn controllers_list(app: St<'_>) -> Result<Vec<Info>, String> {
    let a = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || a.controllers.reconcile()).await.map_err(|e| e.to_string())
}

/// Switches the setup of every controller of `model` on or off; saved for the next start.
#[tauri::command]
pub async fn controllers_set(app: St<'_>, model: Model, on: bool) -> Result<Vec<Info>, String> {
    let a = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let list = {
            let mut s = a.settings.lock();
            let mut next = s.clone();
            next.controllers.retain(|m| *m != model);
            if on {
                next.controllers.push(model);
            }
            next.try_save().map_err(|e| e.to_string())?;
            *s = next;
            s.controllers.clone()
        };
        Ok(a.controllers.set_on(list))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// What a controller's lights show and its pads play.
#[tauri::command]
pub async fn controllers_show(app: St<'_>, id: String, frame: Frame) -> Result<(), String> {
    let a = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || a.controllers.show(&id, frame)).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use surface::Light;
    use wave_midi_in::RawSink;

    type Log = Arc<Mutex<Vec<Vec<u8>>>>;

    #[derive(Default)]
    struct Rig {
        ins: Mutex<Vec<(String, String)>>,
        outs: Mutex<Vec<(String, String)>>,
        sinks: Arc<Mutex<HashMap<String, RawSink>>>,
        log: Log,
        opened: Mutex<Vec<String>>,
    }
    struct Ins(Arc<Rig>);
    struct Outs(Arc<Rig>);
    struct Guard(Arc<Mutex<HashMap<String, RawSink>>>, String);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.lock().remove(&self.1);
        }
    }
    impl Backend for Ins {
        fn list(&self) -> Vec<MidiDevice> {
            self.0.ins.lock().iter().map(|(id, name)| MidiDevice { id: id.clone(), name: name.clone() }).collect()
        }
        fn connect(&self, id: &str, sink: RawSink) -> Result<Connection, String> {
            self.0.opened.lock().push(id.into());
            self.0.sinks.lock().insert(id.into(), sink);
            Ok(Box::new(Guard(self.0.sinks.clone(), id.into())))
        }
    }
    struct Wire(Log);
    impl OutPort for Wire {
        fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
            self.0.lock().push(bytes.to_vec());
            Ok(())
        }
    }
    impl OutBackend for Outs {
        fn list(&self) -> Vec<wave_midi_out::MidiDevice> {
            self.0.outs.lock().iter().map(|(id, name)| wave_midi_out::MidiDevice { id: id.clone(), name: name.clone() }).collect()
        }
        fn connect(&self, _id: &str) -> Result<Box<dyn OutPort>, String> {
            Ok(Box::new(Wire(self.0.log.clone())))
        }
    }

    struct Bench {
        rig: Arc<Rig>,
        c: Arc<Controllers>,
        notes: Arc<Mutex<Vec<(u64, u8, u8)>>>,
        events: Arc<Mutex<Vec<Input>>>,
        taken: Arc<Mutex<Vec<String>>>,
    }

    /// One controller, whose ports have the same name both ways.
    fn bench(name: &str) -> Bench {
        let rig = Arc::new(Rig::default());
        *rig.ins.lock() = vec![("in".into(), name.into())];
        *rig.outs.lock() = vec![("out".into(), name.into())];
        let (notes, events, taken) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
        let (n, e, t) = (notes.clone(), events.clone(), taken.clone());
        let c = Controllers::new(
            Arc::new(Ins(rig.clone())),
            Arc::new(Outs(rig.clone())),
            Hooks {
                note: Box::new(move |p: PadNote, vel| n.lock().push((p.ch, p.key, vel))),
                event: Box::new(move |ev: Event| e.lock().push(ev.input)),
                changed: Box::new(|_| {}),
                taken: Box::new(move || t.lock().clone()),
                claimed: Box::new(|cc| cc == 71),
            },
        );
        Bench { rig, c, notes, events, taken }
    }

    impl Bench {
        fn press(&self, raw: &[u8]) {
            (self.rig.sinks.lock().get_mut("in").expect("port open"))(raw);
        }
        fn sent(&self) -> Vec<Vec<u8>> {
            std::mem::take(&mut *self.rig.log.lock())
        }
    }

    const APC: &str = "APC MINI";

    #[test]
    fn a_setup_opens_only_when_it_is_on_and_clears_its_lights_when_it_goes_off() {
        let b = bench(APC);
        let row = &b.c.reconcile()[0];
        assert!(!row.on && !row.ready);
        assert!(b.rig.opened.lock().is_empty(), "nothing opens by itself");
        let row = &b.c.set_on(vec![Model::ApcMini1])[0];
        assert!(row.on && row.ready);
        b.sent();
        b.c.show("in", Frame { pads: vec![Light::Playing], ..Default::default() });
        assert_eq!(b.sent(), [[0x90, 56, 1]], "only what changed is sent");
        b.c.show("in", Frame { pads: vec![Light::Playing], ..Default::default() });
        assert!(b.sent().is_empty());
        b.press(&[0x90, 56, 127]);
        assert_eq!(*b.events.lock(), [Input::Pad { row: 0, col: 0, vel: 127 }]);
        b.c.set_on(vec![]);
        assert!(b.sent().contains(&vec![0x90, 56, 0]));
        assert!(b.rig.sinks.lock().is_empty(), "the port is closed");
    }

    #[test]
    fn a_controller_plugged_in_again_gets_its_mode_and_lights_back() {
        let b = bench(if cfg!(windows) { "MIDIIN2 (LPX MIDI)" } else { "LPX MIDI" });
        b.c.set_on(vec![Model::LaunchpadX]);
        let (ins, outs) = (std::mem::take(&mut *b.rig.ins.lock()), std::mem::take(&mut *b.rig.outs.lock()));
        assert!(b.c.reconcile().is_empty());
        b.sent();
        *b.rig.ins.lock() = ins;
        *b.rig.outs.lock() = outs;
        assert!(b.c.reconcile()[0].ready);
        let sent = b.sent();
        assert_eq!(sent[0], surface::enter(Model::LaunchpadX)[0]);
        assert!(sent.len() > 64, "every light is set again");
        b.c.close();
        assert_eq!(b.sent().last(), surface::leave(Model::LaunchpadX).last());
        assert!(b.c.reconcile().is_empty(), "nothing opens after the app closed");
    }

    #[test]
    fn a_pad_with_a_note_plays_it_and_ends_the_note_it_started() {
        let b = bench(APC);
        b.c.set_on(vec![Model::ApcMini1]);
        let note = |key| Frame { notes: vec![Some(PadNote { ch: 5, key })], ..Default::default() };
        b.c.show("in", note(60));
        b.press(&[0x90, 56, 100]);
        b.c.show("in", note(72));
        b.press(&[0x90, 56, 0]);
        assert_eq!(*b.notes.lock(), [(5, 60, 100), (5, 60, 0)]);
        assert!(b.events.lock().is_empty());
        b.press(&[0x90, 56, 100]);
        b.c.set_on(vec![]);
        assert_eq!(b.notes.lock().last(), Some(&(5, 72, 0)), "nothing keeps sounding");
    }

    #[test]
    fn on_the_keyboard_s_port_the_user_s_links_win_and_the_port_opens_once() {
        let b = bench("MPK mini 3");
        b.taken.lock().push("in".into());
        let row = &b.c.set_on(vec![Model::MpkMini3])[0];
        assert!(row.ready);
        assert_eq!(row.keyboard.as_ref().unwrap().id, "in");
        assert!(b.rig.opened.lock().is_empty());
        assert!(b.c.tap("in", &[0xB0, 70, 9]));
        assert!(!b.c.tap("in", &[0xB0, 71, 9]), "linked by the user");
        assert!(!b.c.tap("in", &[0x90, 60, 9]), "a key");
        assert!(!b.c.tap("in", &[0x99, 36, 9]), "no drums: the pad is a key too");
        assert!(!b.c.tap("else", &[0xB0, 70, 9]));
        b.c.show("in", Frame { drum: Some(4), ..Default::default() });
        assert!(b.c.tap("in", &[0x99, 36, 9]));
        assert!(b.c.tap("in", &[0x89, 36, 0]));
        assert_eq!(*b.notes.lock(), [(4, 36, 9), (4, 36, 0)]);
        assert_eq!(*b.events.lock(), [Input::Knob { index: 0, value: 9 }]);
        // the keyboard lets the port go: the setup opens it
        b.taken.lock().clear();
        b.c.reconcile();
        assert_eq!(*b.rig.opened.lock(), ["in"]);
    }

    #[test]
    fn knobs_are_moved_on_the_controller_but_never_echoed() {
        let b = bench("APC40 mkII");
        b.c.set_on(vec![Model::Apc40Mk2]);
        b.sent();
        let knobs = |v| Frame { knobs: vec![v], ..Default::default() };
        b.c.show("in", knobs(10));
        assert_eq!(b.sent(), [[0xB0, 0x10, 10]]);
        b.press(&[0xB0, 0x10, 20]);
        b.c.show("in", knobs(20));
        assert!(b.sent().is_empty());
    }
}
