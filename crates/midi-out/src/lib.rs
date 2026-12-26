//! MIDI out (issue #477): the device layer behind StinStudio's MIDI output. The engine's
//! audio thread only pushes timestamped bytes into a ring and its drain thread paces them;
//! this crate receives one message at a time already due, routes it to the right port, and
//! owns every port it opens (one watcher thread, never the audio thread).
//!
//! Routing is two orthogonal things, like every serious DAW ships it: a *route* (a StinStudio
//! channel id → a port by its exact name; a similarly named device never inherits a route)
//! carries the channel's notes, and a per-port *clock* switch carries the transport
//! (`FA`/`FB`/`F8`/`F2`). A stop flush (`FC` + all-notes-off) reaches every open port.

use parking_lot::Mutex;
use std::sync::Arc;
use std::time::Duration;

/// The `chan` of a message that reaches every open port (transport start/stop/position and
/// the stop flush). Anything else is a StinStudio channel id routed by name.
pub const ALL_PORTS: u64 = u64::MAX;

/// One detected output port.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct MidiDevice {
    pub id: String,
    pub name: String,
}

/// The device layer, so tests can drive the manager without hardware (`wave-midi-in`'s
/// `Backend`, on the output side).
pub trait OutBackend: Send + Sync {
    fn list(&self) -> Vec<MidiDevice>;
    /// Opens the port by id. The connection dies with the returned box.
    fn connect(&self, id: &str) -> Result<Box<dyn OutPort>, String>;
}

/// One open output port.
pub trait OutPort: Send {
    fn send(&mut self, bytes: &[u8]) -> Result<(), String>;
}

/// A message already due: where it goes (a StinStudio channel id or [`ALL_PORTS`]) and the
/// bytes to speak.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutMsg {
    pub chan: u64,
    pub bytes: [u8; 3],
}

struct Live {
    /// The port's exact name (the route's identity, not the id, which the system re-invents).
    name: String,
    port: Box<dyn OutPort>,
    /// Whether transport sync goes out here.
    clock: bool,
    /// Notes this port heard on and has not heard off, by StinStudio channel: released by the
    /// stop flush, when the channel's route moves, and on reconnect (CC 123 + sustain off
    /// go out first anyway).
    owned: Vec<(u64, u8, u8)>,
    /// A send failed (unplugged, closed by the system): the watcher reconnects by exact name.
    dead: bool,
}

/// The manager the app holds. Clone-free shared state behind one mutex; the watcher thread
/// reconciles open ports with what the routes and the clock switches want.
pub struct MidiOutManager {
    backend: Arc<dyn OutBackend>,
    inner: Mutex<Inner>,
    routes: Mutex<Vec<(u64, String)>>,
    clock: Mutex<Vec<String>>,
}

struct Inner {
    ports: Vec<Live>,
}

impl MidiOutManager {
    pub fn new(backend: Arc<dyn OutBackend>) -> Arc<Self> {
        Arc::new(Self { backend, inner: Mutex::new(Inner { ports: vec![] }), routes: Mutex::new(vec![]), clock: Mutex::new(vec![]) })
    }

    /// The output ports the system offers right now.
    pub fn list(&self) -> Vec<MidiDevice> {
        self.backend.list()
    }

    /// The project's channel routes (chan id → port name, exact). The app re-pushes on
    /// every state change. A channel whose route moved releases what it still holds on the
    /// OLD port first — its note-off will now arrive somewhere else, and the old port must
    /// not keep the note hanging behind it.
    pub fn set_routes(&self, routes: Vec<(u64, String)>) {
        let old = std::mem::replace(&mut *self.routes.lock(), routes.clone());
        let mut inner = self.inner.lock();
        for (chan, old_dev) in &old {
            let moved = routes.iter().find(|(id, _)| id == chan).map(|(_, d)| d.as_str()) != Some(old_dev.as_str());
            if !moved {
                continue;
            }
            let Some(live) = inner.ports.iter_mut().find(|l| &l.name == old_dev) else { continue };
            let Live { port, owned, .. } = live;
            let mut keep = Vec::new();
            for (sc, mch, key) in owned.drain(..) {
                if sc == *chan {
                    let _ = port.send(&[0x80 | mch, key, 0]);
                } else {
                    keep.push((sc, mch, key));
                }
            }
            *owned = keep;
        }
    }

    /// The ports transport sync goes out on (by exact name).
    pub fn set_clock_ports(&self, names: Vec<String>) {
        *self.clock.lock() = names;
    }

    /// One already-due message from the engine's drain thread. Send errors park the port
    /// (the watcher reconnects it); a full write never blocks the caller for long.
    pub fn sink(&self, msg: OutMsg) {
        let mut inner = self.inner.lock();
        match msg.chan {
            ALL_PORTS => {
                // Only clock-enabled ports follow transport. Every routed port still releases
                // notes and sustain when playback stops.
                let flush = msg.bytes[0] & 0xF0 == 0xB0;
                for live in inner.ports.iter_mut() {
                    if flush || live.clock {
                        Self::deliver(live, &msg.bytes);
                    }
                }
                // the stop flush also releases what the gear still holds
                if msg.bytes[0] == 0xFC {
                    for live in inner.ports.iter_mut() {
                        live.owned.clear();
                    }
                }
            }
            chan => {
                let name = self.routes.lock().iter().find(|(id, _)| *id == chan).map(|(_, n)| n.clone());
                let Some(name) = name else { return };
                if let Some(live) = inner.ports.iter_mut().find(|l| l.name == name) {
                    // the book: note-ons the port holds (by StinStudio channel), dropped by
                    // their note-offs
                    if msg.bytes[0] & 0xF0 == 0x90 {
                        live.owned.push((msg.chan, msg.bytes[0] & 0x0F, msg.bytes[1]));
                    } else if msg.bytes[0] & 0xF0 == 0x80 {
                        live.owned.retain(|(_, n, k)| !(*n == msg.bytes[0] & 0x0F && *k == msg.bytes[1]));
                    }
                    Self::deliver(live, &msg.bytes);
                }
            }
        }
    }

    /// Sends and books; one send error parks the port for the watcher.
    fn deliver(live: &mut Live, bytes: &[u8]) {
        if live.port.send(bytes).is_err() {
            // the port is gone (unplugged, or the system closed it): the watcher reconnects
            // by exact name; nothing is dropped into the void here
            live.dead = true;
        }
    }

    /// The watcher: opens what the routes and the clock switches want, reconnects what died,
    /// closes what nothing wants anymore. One exact-name scan a second — hot plugs appear
    /// within that, never automatically under a lookalike name.
    pub fn start(self: &Arc<Self>) {
        let me = Arc::clone(self);
        std::thread::Builder::new()
            .name("wave-midi-out-ports".into())
            .spawn(move || loop {
                me.reconcile();
                std::thread::sleep(Duration::from_millis(1000));
            })
            .expect("spawn midi-out port watcher");
    }

    /// One reconcile pass: the wanted set (clock ports + routed names) against the open
    /// ports, by exact name. A name the system offers twice is ambiguous: nothing opens for
    /// it, and an open port under that name closes (which endpoint would it even be?).
    pub fn reconcile(&self) {
        let want_clock = self.clock.lock().clone();
        let routes = self.routes.lock().clone();
        let mut want: Vec<(String, bool)> = want_clock.iter().map(|n| (n.clone(), true)).collect();
        for (_, name) in routes {
            if !want.iter().any(|(n, _)| *n == name) {
                want.push((name, false));
            }
        }
        let listed = self.backend.list();
        let mut inner = self.inner.lock();
        want.retain(|(name, _)| listed.iter().filter(|d| &d.name == name).count() == 1);
        // a port nothing wants anymore closes — after its held notes leave through it
        let mut i = 0;
        while i < inner.ports.len() {
            let wanted = want.iter().any(|(n, _)| n == &inner.ports[i].name);
            if wanted {
                i += 1;
                continue;
            }
            let live = &mut inner.ports[i];
            for (_, mch, key) in &live.owned {
                let _ = live.port.send(&[0x80 | mch, *key, 0]);
            }
            inner.ports.remove(i);
        }
        // a dead port reconnects only under its own exact name; before anything new leaves,
        // the gear is flushed (CC 123 + sustain off on all 16 channels — Nota's hygiene)
        for (name, clock) in want.iter_mut() {
            let live = inner.ports.iter_mut().find(|l| &l.name == name);
            match live {
                Some(live) => {
                    live.clock = *clock;
                    if live.dead {
                        if let Some(dev) = listed.iter().find(|d| &d.name == name) {
                            if let Ok(mut port) = self.backend.connect(&dev.id) {
                                for n in 0u8..16 {
                                    let _ = port.send(&[0xB0 | n, 123, 0]);
                                    let _ = port.send(&[0xB0 | n, 64, 0]);
                                }
                                *live = Live { name: name.clone(), port, clock: *clock, owned: Vec::new(), dead: false };
                            }
                        }
                    }
                }
                None => {
                    if let Some(dev) = listed.iter().find(|d| &d.name == name) {
                        if let Ok(mut port) = self.backend.connect(&dev.id) {
                            // a device seen for the first time (or back after vanishing) is in
                            // an unknown state: the same reset as a reconnect, and one whose
                            // reset fails stays out — the next pass retries it
                            let mut ok = true;
                            for n in 0u8..16 {
                                ok &= port.send(&[0xB0 | n, 123, 0]).is_ok();
                                ok &= port.send(&[0xB0 | n, 64, 0]).is_ok();
                            }
                            if ok {
                                inner.ports.push(Live { name: name.clone(), port, clock: *clock, owned: Vec::new(), dead: false });
                            }
                        }
                    }
                }
            }
        }
    }

    /// What the watcher holds open right now (tests, and the status line's say).
    pub fn open_ports(&self) -> Vec<String> {
        self.inner.lock().ports.iter().map(|l| l.name.clone()).collect()
    }

    /// Notes a port holds per the book (tests; a future status readout).
    pub fn held_notes(&self, name: &str) -> Vec<(u64, u8, u8)> {
        self.inner.lock().ports.iter().find(|l| l.name == name).map(|l| l.owned.clone()).unwrap_or_default()
    }
}

/// The real device layer: midir's `MidiOutput`, one throwaway instance per scan (like
/// `wave-midi-in`'s list) and one connection per open port.
pub struct MidirOutBackend;

impl OutBackend for MidirOutBackend {
    fn list(&self) -> Vec<MidiDevice> {
        let Ok(out) = midir::MidiOutput::new("wave-out-list") else { return vec![] };
        out.ports().into_iter().map(|p| MidiDevice { id: p.id(), name: out.port_name(&p).unwrap_or_default() }).collect()
    }

    fn connect(&self, id: &str) -> Result<Box<dyn OutPort>, String> {
        let out = midir::MidiOutput::new("StinStudio").map_err(|e| e.to_string())?;
        let port = out.find_port_by_id(id).ok_or("the port is gone")?;
        let conn = out.connect(&port, "StinStudio out").map_err(|e| e.to_string())?;
        Ok(Box::new(MidirPort(conn)))
    }
}

struct MidirPort(midir::MidiOutputConnection);

/// How many of `bytes` are the real message: system real-time status bytes (`F8` clock,
/// `FA`/`FB`/`FC` transport) are one byte long, and everything padded after them is either
/// rejected by midir or read as running-status note data by a receiver.
pub fn live_len(bytes: &[u8]) -> usize {
    match bytes.first() {
        Some(&s) if s >= 0xF8 => 1,
        _ => bytes.len(),
    }
}

impl OutPort for MidirPort {
    fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.0.send(&bytes[..live_len(bytes)]).map_err(|e| e.to_string())
    }
}
