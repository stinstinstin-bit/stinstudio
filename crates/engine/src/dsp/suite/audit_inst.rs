//! The suite instruments' audit (Vertex, Pulse, Chop, Keystone, Grove on a channel), as the effects'
//! (`audit_tests.rs`, `audit_taught.rs`):
//!
//! - **Plain pass** (`audit_inst_plain`): each instrument with its defaults plays a few notes
//!   (pitches, velocities under 1, held for the envelopes; every lane's trigger key for Pulse; a
//!   phrase over the slices for Chop; Keystone's own output notes are compared, not audio), every
//!   control moved to its ends (every option of a pick), in every value of its mode row (Vertex
//!   `engine`, Pulse/Chop/Grove `mode`, Keystone `gen`). The rows that never change the output are
//!   listed (`AUDIT_WRITE=1` writes them to `audit/quiet-<Instrument>.txt`).
//! - **Taught pass** (`audit_inst_taught`): every quiet row gets its condition from
//!   `audit/spec-<Instrument>.txt` and must change the output under it, or be marked display/dead.
//!
//! Spec lines (as the effects' specs, plus the instruments' own): `scene`, `mode <v>`,
//! `set <id> <v>`, `secs <s>`, `song <key> <scale>`, `note <at s> <key> <vel> <len s> [cents]` (replaces
//! the default playing), `bend <at s> <v>`, `cc <at s> <cc> <v>`, `stop <s>` (the transport stops),
//! `layerb <id> <v>` / `layer` (Vertex's Layer B: defaults plus these), `bank <style>` (Pulse plays
//! that genre style's groove bank), `sample <vox|drums|tone>` (Chop's recording), `kick <mask>`
//! (Keystone's kick figure), `audioin` (a drum loop through `set_audio_in`: Grove's
//! and Vertex's Audio in / Input), `twice`, `bankall` (Pulse), `multi` (Chop), `notechan <ch>`, `needs <text>`, `covers <id>…`; outside scenes `display <id> -- …` and
//! `dead <id> -- …`.
//!
//! Run: `cargo test --release -p wave-engine --lib audit_inst_taught -- --ignored --nocapture` (about 5 minutes
//! on 4 threads); the plain pass `audit_inst_plain` takes about 35 (Vertex alone 31: 2,222 rows, picks with up
//! to 64 options, two engines). `AUDIT_ONLY=Vertex,Pulse,Chop,Keystone,Grove-channel` (any of them) narrows
//! either pass. A row may be covered by more than one scene: it is alive if any proves it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::keystone::theory::{self, Key};
use super::keystone::{Keystone, NoteBuf};
use super::pulse::genres;
use super::pulse::pattern::PatternBank;
use super::testkit::*;
use super::{cstudio, gstudio, kit, kstudio, pstudio, vstudio};
use crate::catalog::ParamDef;
use crate::model::{Channel, KeystoneState, Project, VertexState};
use crate::processor::{InstEvent, InstMsg, ProcessCtx};
use crate::sources::Audio;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Inst {
    Vertex,
    Pulse,
    Chop,
    Keystone,
    Grove,
}

const INSTS: [Inst; 5] = [Inst::Vertex, Inst::Pulse, Inst::Chop, Inst::Keystone, Inst::Grove];

impl Inst {
    fn name(self) -> &'static str {
        match self {
            Inst::Vertex => "Vertex",
            Inst::Pulse => "Pulse",
            Inst::Chop => "Chop",
            Inst::Keystone => "Keystone",
            Inst::Grove => "Grove-channel",
        }
    }

    fn table(self) -> &'static [ParamDef] {
        match self {
            Inst::Vertex => vstudio::table(),
            Inst::Pulse => pstudio::table(),
            Inst::Chop => cstudio::table(),
            Inst::Keystone => kstudio::table(),
            Inst::Grove => gstudio::table(),
        }
    }

    /// The row the plain pass runs every value of, and those values. Grove on a channel: Layers and
    /// Morph (Audio in plays another insert's audio, proven on the insert in `audit_taught`).
    fn mode(self) -> (&'static str, Vec<f64>) {
        match self {
            Inst::Vertex => ("engine", vec![0.0, 1.0]),
            Inst::Pulse => (pstudio::mode_row(), vec![0.0, 1.0, 2.0]),
            Inst::Chop => ("mode", (0..5).map(f64::from).collect()),
            Inst::Keystone => ("gen", (0..4).map(f64::from).collect()),
            Inst::Grove => ("mode", vec![0.0, 1.0]),
        }
    }

    fn secs(self) -> f32 {
        match self {
            Inst::Pulse | Inst::Keystone => 2.0,
            _ => 1.5,
        }
    }
}

// ------------------------------------------------------------------ scenes

#[derive(Clone, Copy, Debug)]
enum Msg {
    /// key, velocity, length s, fine pitch in cents
    Note(u8, f32, f32, f32),
    Bend(f32),
    Cc(u8, f32),
}

#[derive(Clone, Debug, Default)]
struct Scene {
    name: String,
    mode: Option<f64>,
    set: Vec<(String, f64)>,
    secs: Option<f32>,
    song: Option<(u8, u32)>,
    /// (time s, message); notes replace the default playing
    msgs: Vec<(f32, Msg)>,
    stop: Option<f32>,
    layer: bool,
    layer_b: Vec<(String, f64)>,
    bank: Option<usize>,
    sample: Option<String>,
    kick: Option<u16>,
    /// Grove: a drum loop reaches Audio in (`Instrument::set_audio_in`, as a channel's input insert)
    audio_in: bool,
    /// the default playing twice (again 1 s later, at this fine pitch in cents): a lane's second hit
    /// (glide, cut-by)
    twice: Option<f32>,
    /// Pulse plays a groove in which every lane steps 8ths, accents and ghosts mixed in
    bank_all: bool,
    /// Chop: a Multi zone map, two velocity layers, the soft one three round robins
    multi: bool,
    /// every second note comes from this MIDI channel (Instrument::note_channel, as plug.rs:178 tells it)
    note_chan: Option<u8>,
    /// a MIDI device's per-channel expression (time s, channel, kind, value): Instrument::channel_expr
    expr: Vec<(f32, u8, u8, f32)>,
    needs: Vec<String>,
    covers: Vec<String>,
}

#[derive(Default)]
struct Spec {
    scenes: Vec<Scene>,
    display: Vec<String>,
    dead: Vec<String>,
}

fn num(s: &str) -> f64 {
    s.parse().unwrap_or_else(|_| panic!("not a number: {s}"))
}

fn parse(text: &str) -> Spec {
    let mut sp = Spec::default();
    for raw in text.lines() {
        let line = raw.split(" #").next().unwrap().trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut w = line.split_whitespace();
        let head = w.next().unwrap();
        let rest: Vec<&str> = w.collect();
        match head {
            "scene" => sp.scenes.push(Scene { name: rest.join(" "), ..Default::default() }),
            "display" => sp.display.push(rest[0].to_string()),
            "dead" => sp.dead.push(rest[0].to_string()),
            _ => {
                let s = sp.scenes.last_mut().expect("a line before any scene");
                match head {
                    "mode" => s.mode = Some(num(rest[0])),
                    "set" => s.set.push((rest[0].to_string(), num(rest[1]))),
                    "secs" => s.secs = Some(num(rest[0]) as f32),
                    "song" => s.song = Some((num(rest[0]) as u8, rest.get(1).map_or(1, |x| num(x) as u32))),
                    "note" => s.msgs.push((
                        num(rest[0]) as f32,
                        Msg::Note(num(rest[1]) as u8, num(rest[2]) as f32, num(rest[3]) as f32, rest.get(4).map_or(0.0, |x| num(x) as f32)),
                    )),
                    "bend" => s.msgs.push((num(rest[0]) as f32, Msg::Bend(num(rest[1]) as f32))),
                    "cc" => s.msgs.push((num(rest[0]) as f32, Msg::Cc(num(rest[1]) as u8, num(rest[2]) as f32))),
                    "stop" => s.stop = Some(num(rest[0]) as f32),
                    "layer" => s.layer = true,
                    "layerb" => {
                        s.layer = true;
                        s.layer_b.push((rest[0].to_string(), num(rest[1])));
                    }
                    "bank" => s.bank = Some(num(rest[0]) as usize),
                    "sample" => s.sample = Some(rest[0].to_string()),
                    "kick" => s.kick = Some(num(rest[0]) as u16),
                    "audioin" => s.audio_in = true,
                    "twice" => s.twice = Some(rest.first().map_or(0.0, |x| num(x) as f32)),
                    "bankall" => s.bank_all = true,
                    "multi" => s.multi = true,
                    "notechan" => s.note_chan = Some(num(rest[0]) as u8),
                    "expr" => s.expr.push((num(rest[0]) as f32, num(rest[1]) as u8, num(rest[2]) as u8, num(rest[3]) as f32)),
                    "needs" => s.needs.push(rest.join(" ")),
                    "covers" => s.covers.extend(rest.iter().map(|x| x.to_string())),
                    _ => panic!("unknown spec line: {line}"),
                }
            }
        }
    }
    sp
}

fn read(name: &str) -> Option<String> {
    std::fs::read_to_string(format!("{}/src/dsp/suite/audit/{name}", env!("CARGO_MANIFEST_DIR"))).ok()
}

// ------------------------------------------------------------------ playing

/// The default playing: (time s, key, velocity, length s).
fn default_notes(inst: Inst) -> Vec<(f32, u8, f32, f32)> {
    match inst {
        Inst::Pulse => {
            // every lane's trigger key as the table has it (moving a key row then misses the hit)
            let t = pstudio::table();
            (0..super::pulse::params::N_LANES)
                .map(|i| {
                    let k = t[super::pulse::params::lane(i, super::pulse::params::l::KEY)].def as u8;
                    (0.05 * i as f32, k, if i % 2 == 0 { 0.55 } else { 0.85 }, 0.04)
                })
                .collect()
        }
        Inst::Chop => {
            let mut v: Vec<_> =
                [36u8, 38, 37, 40, 39, 41].iter().enumerate().map(|(i, &k)| (0.12 * i as f32, k, 0.55 + 0.07 * i as f32, 0.16)).collect();
            v.push((0.75, 60, 0.8, 0.3));
            v.push((1.1, 64, 0.5, 0.3));
            v
        }
        _ => vec![(0.0, 48, 0.7, 0.7), (0.25, 60, 0.5, 0.6), (0.5, 67, 0.85, 0.5), (0.9, 72, 0.6, 0.3)],
    }
}

fn events(inst: Inst, s: &Scene, n: usize) -> Vec<(usize, InstMsg)> {
    let f = |t: f32| ((t * SR) as usize).min(n.saturating_sub(1));
    let mut ev = Vec::new();
    let mut id = 1;
    let mut note = |ev: &mut Vec<(usize, InstMsg)>, at: f32, k: u8, vel: f32, len: f32, tuning: f32| {
        ev.push((f(at), InstMsg::NoteOn { key: k, vel, id, tuning }));
        ev.push((f(at + len), note_off(k, id)));
        id += 1;
    };
    let has_notes = s.msgs.iter().any(|m| matches!(m.1, Msg::Note(..)));
    if !has_notes {
        for (at, k, v, len) in default_notes(inst) {
            note(&mut ev, at, k, v, len, 0.0);
            if let Some(c) = s.twice {
                note(&mut ev, at + 1.0, k, v, len, c);
            }
        }
    }
    for &(at, m) in &s.msgs {
        match m {
            Msg::Note(k, v, len, c) => note(&mut ev, at, k, v, len, c),
            Msg::Bend(b) => ev.push((f(at), InstMsg::Bend(b))),
            Msg::Cc(cc, v) => ev.push((f(at), InstMsg::Control { cc, value: v })),
        }
    }
    // offs before ons at the same frame
    ev.sort_by_key(|e| (e.0, !matches!(e.1, InstMsg::NoteOff { .. })));
    ev
}

fn project(s: &Scene) -> Project {
    let mut p = Project::empty();
    if let Some((k, sc)) = s.song {
        p.key = Some(k);
        p.scale = sc;
    }
    p.bpm = BPM;
    p
}

fn state(vals: &[(String, f64)]) -> VertexState {
    VertexState { params: vals.iter().cloned().collect(), ..Default::default() }
}

/// The values the studio hands the instrument for `vals` (by row id) in the scene's song.
fn values(inst: Inst, s: &Scene, vals: &[(String, f64)]) -> Vec<f32> {
    let st = state(vals);
    let p = project(s);
    let song = s.song.is_some().then_some(&p);
    match inst {
        Inst::Vertex => match song {
            Some(p) => vstudio::values_in(&st, p),
            None => vstudio::values(&st),
        },
        Inst::Pulse => pstudio::values(&crate::model::PulseState { params: st.params, ..Default::default() }, song),
        Inst::Chop => cstudio::values(&st, song),
        Inst::Grove => gstudio::values(&st, song),
        Inst::Keystone => kstudio::values(&KeystoneState { params: st.params, ..Default::default() }),
    }
}

/// A voice-like tone (fundamental and harmonics) at MIDI `m`, `secs` long, 8 ms fades, stereo.
fn tone_into(out: &mut Vec<f32>, m: f32, secs: f32, amp: f32) {
    let f = crate::synth::mtof(m);
    let n = (secs * SR) as usize;
    let fade = (0.008 * SR) as usize;
    for i in 0..n {
        let w = std::f32::consts::TAU * f * i as f32 / SR;
        let x = w.sin() + 0.3 * (2.0 * w).sin() + 0.15 * (3.0 * w).sin() + 0.08 * (4.0 * w).sin();
        let g = (i.min(n - 1 - i) as f32 / fade as f32).min(1.0);
        let y = x * g * amp * 0.6;
        out.push(y);
        out.push(y);
    }
}

/// Chop's recordings: six sung notes with gaps (`vox`), a one-bar drum loop (`drums`), one long tone.
fn recording(kind: &str) -> Arc<Audio> {
    static CACHE: std::sync::OnceLock<Mutex<BTreeMap<String, Arc<Audio>>>> = std::sync::OnceLock::new();
    let c = CACHE.get_or_init(Default::default);
    if let Some(a) = c.lock().unwrap().get(kind) {
        return a.clone();
    }
    let mut d = Vec::new();
    match kind {
        "vox" => {
            for &m in &[57.0, 60.0, 64.0, 67.0, 62.0, 69.0] {
                tone_into(&mut d, m, 0.2, 0.8);
                d.extend(std::iter::repeat_n(0.0, 2 * (0.04 * SR) as usize));
            }
        }
        "drums" => {
            let n = (4.0 * 60.0 / BPM * SR as f64) as usize;
            d = beat_loop(SR, n).iter().flat_map(|&x| [x, x]).collect();
        }
        "tone" => tone_into(&mut d, 60.0, 1.5, 0.8),
        "tone64" => tone_into(&mut d, 64.0, 1.5, 0.6),
        "tone67" => tone_into(&mut d, 67.0, 1.5, 0.7),
        x => panic!("no recording {x}"),
    }
    let a = Arc::new(Audio::from_stereo(d, SR as u32, 2));
    c.lock().unwrap().insert(kind.to_string(), a.clone());
    a
}

/// Pulse's `bankall`: one pattern, every lane on every 16th, the beats accented, some ghosts, the
/// off-16ths nudged late (for Quantise), and a last step that plays only in a fill.
fn bank_all() -> PatternBank {
    use super::pulse::pattern::{Cond, Pattern, Step};
    let mut p = Pattern::default();
    for ls in p.lanes.iter_mut() {
        for k in 0..16 {
            let mut st = Step::hit(0.7);
            st.accent = k % 4 == 0;
            st.ghost = k % 6 == 3;
            if k % 2 == 1 {
                st.nudge = 0.3;
            }
            if k == 15 {
                st.cond = Cond::Fill;
            }
            ls.steps[k] = st;
        }
    }
    PatternBank { pats: vec![p], ..Default::default() }
}

/// Chop's `multi` zone map over sources 1–4 (`recording`).
fn zone_map() -> crate::model::ChopMulti {
    let rr =
        |i: u32| format!("<region> sample=src{i} lokey=0 hikey=127 pitch_keycenter=60 lovel=1 hivel=80 seq_length=3 seq_position={i}\n");
    let sfz = format!("{}{}{}<region> sample=src4 lokey=0 hikey=127 pitch_keycenter=60 lovel=81 hivel=127\n", rr(1), rr(2), rr(3));
    crate::model::ChopMulti { sfz, ..Default::default() }
}

fn encode(out: &mut Vec<f32>, at: usize, e: &InstEvent) {
    let f = (at + e.offset as usize) as f32;
    out.extend_from_slice(&match e.msg {
        InstMsg::NoteOn { key, vel, tuning, .. } => [f, 1.0, f32::from(key), vel, tuning],
        InstMsg::NoteOff { key, .. } => [f, 0.0, f32::from(key), 0.0, 0.0],
        InstMsg::Control { cc, value } => [f, 3.0, f32::from(cc), value, 0.0],
        InstMsg::Bend(b) => [f, 4.0, b, 0.0, 0.0],
    });
}

/// One render: the audio (L then R), or for Keystone its output notes encoded. `true` with it:
/// compare exactly.
fn render(inst: Inst, s: &Scene, vals: &[(String, f64)]) -> (Vec<f32>, bool) {
    let n = (s.secs.unwrap_or(inst.secs()) * SR) as usize;
    let v = values(inst, s, vals);
    let ev = events(inst, s, n);
    let playing = |at: usize| s.stop.is_none_or(|st| (at as f32) / SR < st);
    if inst == Inst::Keystone {
        let mut ks = Keystone::new();
        ks.set_values(&v);
        let p = project(s);
        ks.set_song_key(p.key.map(|k| Key::new(k, theory::from_project_scale(p.scale))));
        if let Some(m) = s.kick {
            ks.set_kick_mask(m);
        }
        ks.prepare(SR, 512);
        let mut out = NoteBuf::default();
        let mut enc = Vec::new();
        let mut buf = Vec::new();
        let (mut at, mut k) = (0, 0);
        while at < n {
            let end = (at + 512).min(n);
            buf.clear();
            while k < ev.len() && ev[k].0 < end {
                buf.push(InstEvent { offset: (ev[k].0.max(at) - at) as u32, msg: ev[k].1 });
                k += 1;
            }
            let beat = at as f64 / SR as f64 * BPM / 60.0;
            ks.process(&buf, end - at, &ProcessCtx { sample_rate: SR, bpm: BPM, beat, playing: playing(at) }, &mut out);
            for e in out.events() {
                encode(&mut enc, at, e);
            }
            at = end;
        }
        return (enc, true);
    }
    let mut ins = match inst {
        Inst::Vertex => {
            let b = s.layer.then(|| values(inst, s, &s.layer_b));
            let mut x = vstudio::create_layered(1, &v, b.as_deref(), SR, 512);
            // the Suite slots' engines, as the engine hands them over (vstudio::suite_slots)
            for d in vstudio::suite_slots(&v, &crate::model::Project::routed(), SR) {
                let _ = x.swap_data(d);
            }
            x
        }
        Inst::Pulse => {
            let bank = if s.bank_all { bank_all() } else { s.bank.map_or_else(PatternBank::default, genres::groove_bank) };
            // a lane sample layer on every lane: the recording `sample` names
            let lanes = s.sample.as_deref().map_or_else(Vec::new, |k| {
                let a = recording(k);
                (0..super::pulse::params::N_LANES).map(|l| (l, pstudio::lane_data(a.clone()))).collect()
            });
            pstudio::create(&v, bank, lanes, SR, 512)
        }
        Inst::Chop => {
            let mode = kit::choice(v[super::chop::params::MODE], super::chop::params::MODES.len());
            let kind = s.sample.as_deref().unwrap_or(if mode == super::chop::params::MODE_LOOP { "drums" } else { "vox" });
            let mut c = Channel::sampler(1, "audit", "#ffffff", 1);
            if s.multi {
                if let Some(ch) = cstudio::chop_state_mut(&mut c) {
                    *ch = Some(VertexState { params: state(vals).params, multi: Some(Box::new(zone_map())), ..Default::default() });
                }
            }
            let src = |id: u64| Some(recording(["tone", "tone64", "tone67", "vox"][(id as usize).clamp(1, 4) - 1]));
            let data = cstudio::build_data_with(&c, recording(kind), &v, BPM, None, &src).expect("the zone map's recordings");
            cstudio::create(&v, data, SR, 512)
        }
        Inst::Grove => gstudio::create(&v, BPM, SR, 512),
        Inst::Keystone => unreachable!(),
    };
    let mut l = vec![0.0; n];
    let mut r = vec![0.0; n];
    let input = if s.audio_in { beat_loop(SR, n) } else { Vec::new() };
    if let Some(ch) = s.note_chan {
        for (_, m) in &ev {
            if let InstMsg::NoteOn { id, .. } = *m {
                ins.note_channel(id, if id % 2 == 0 { ch } else { 0 });
            }
        }
    }
    let mut buf = Vec::new();
    let (mut at, mut k) = (0, 0);
    while at < n {
        let end = (at + 512).min(n);
        buf.clear();
        while k < ev.len() && ev[k].0 < end {
            buf.push(InstEvent { offset: (ev[k].0.max(at) - at) as u32, msg: ev[k].1 });
            k += 1;
        }
        let beat = at as f64 / SR as f64 * BPM / 60.0;
        if s.audio_in {
            ins.set_audio_in(&input[at..end], &input[at..end]);
        }
        for &(t, ch, kind, v) in &s.expr {
            let f = (t * SR) as usize;
            if f >= at && f < end {
                ins.channel_expr(ch, kind, v);
            }
        }
        ins.process(&buf, &mut l[at..end], &mut r[at..end], &ProcessCtx { sample_rate: SR, bpm: BPM, beat, playing: playing(at) });
        at = end;
    }
    l.extend_from_slice(&r);
    (l, false)
}

fn differs(a: &(Vec<f32>, bool), b: &(Vec<f32>, bool)) -> bool {
    if a.1 {
        return a.0 != b.0;
    }
    let scale = peak(&b.0).max(1e-6);
    a.0.len() != b.0.len() || a.0.iter().zip(&b.0).any(|(x, y)| !(x - y).abs().is_finite() || (x - y).abs() / scale > 1e-4)
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// Runs `jobs` over every thread.
fn par<J: Sync>(jobs: &[J], f: impl Fn(&J) + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..threads() {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(j) = jobs.get(i) else { break };
                f(j);
            });
        }
    });
}

fn only() -> Option<String> {
    std::env::var("AUDIT_ONLY").ok()
}

// ------------------------------------------------------------------ the plain pass

/// The rows spec-Grove.txt's `instrument` scenes cover (audit_taught plays them on gstudio::create).
fn grove_instrument_covers() -> BTreeSet<String> {
    let (mut out, mut cur, mut inst) = (BTreeSet::new(), Vec::new(), false);
    let mut flush = |cur: &mut Vec<String>, inst: bool| {
        if inst {
            out.extend(cur.drain(..));
        }
        cur.clear();
    };
    for line in read("spec-Grove.txt").unwrap_or_default().lines() {
        let w: Vec<&str> = line.split(" #").next().unwrap().split_whitespace().collect();
        match w.first() {
            Some(&"scene") => {
                flush(&mut cur, inst);
                inst = false;
            }
            Some(&"instrument") => inst = true,
            Some(&"covers") => cur.extend(w[1..].iter().map(|x| x.to_string())),
            _ => {}
        }
    }
    flush(&mut cur, inst);
    out
}

#[test]
#[ignore = "the instruments' plain audit: run with --release --ignored --nocapture"]
fn audit_inst_plain() {
    let t0 = std::time::Instant::now();
    let insts: Vec<Inst> = INSTS.iter().copied().filter(|i| only().is_none_or(|o| o.split(',').any(|x| x == i.name()))).collect();
    // the base render of each instrument in each value of its mode row
    type Bases = Mutex<BTreeMap<(Inst, usize), (Vec<f32>, bool)>>;
    let bases: Bases = Mutex::new(BTreeMap::new());
    let bjobs: Vec<(Inst, usize)> = insts.iter().flat_map(|&i| (0..i.mode().1.len()).map(move |m| (i, m))).collect();
    let plain = Scene::default();
    par(&bjobs, |&(i, m)| {
        let (row, modes) = i.mode();
        let b = render(i, &plain, &[(row.to_string(), modes[m])]);
        bases.lock().unwrap().insert((i, m), b);
    });
    let bases = bases.into_inner().unwrap();
    let jobs: Vec<(Inst, usize)> =
        insts.iter().flat_map(|&i| (0..i.table().len()).filter(move |&r| i.table()[r].id != i.mode().0).map(move |r| (i, r))).collect();
    let quiet: Mutex<BTreeMap<Inst, BTreeSet<usize>>> = Mutex::new(BTreeMap::new());
    par(&jobs, |&(i, r)| {
        let (row, modes) = i.mode();
        let d = &i.table()[r];
        let ends: Vec<f64> = match d.options {
            Some(o) => (0..o.len()).map(|x| x as f64).filter(|&x| x != d.def).collect(),
            None => [d.min, d.max].into_iter().filter(|&x| x != d.def).collect(),
        };
        for (m, &mv) in modes.iter().enumerate() {
            let base = &bases[&(i, m)];
            for &x in &ends {
                if differs(&render(i, &plain, &[(row.to_string(), mv), (d.id.to_string(), x)]), base) {
                    return;
                }
            }
        }
        quiet.lock().unwrap().entry(i).or_default().insert(r);
    });
    let quiet = quiet.into_inner().unwrap();
    for i in insts {
        let t = i.table();
        let mut q: Vec<&str> = quiet.get(&i).map(|s| s.iter().map(|&r| t[r].id).collect()).unwrap_or_default();
        println!("{} ({} rows, {} values of {}): {} quiet", i.name(), t.len(), i.mode().1.len(), i.mode().0, q.len());
        if i == Inst::Grove {
            // the voice rows audit_taught's Grove `instrument` scenes prove on this same path
            let proven = grove_instrument_covers();
            q.retain(|id| !proven.contains(*id));
            println!("  {} of them not proven by spec-Grove.txt's instrument scenes", q.len());
        }
        if std::env::var("AUDIT_WRITE").is_ok() {
            let p = format!("{}/src/dsp/suite/audit/quiet-{}.txt", env!("CARGO_MANIFEST_DIR"), i.name());
            std::fs::write(p, q.join("\n") + "\n").unwrap();
        } else {
            println!("  {q:?}");
        }
    }
    println!("plain pass took {:.0} s on {} threads", t0.elapsed().as_secs_f32(), threads());
}

// ------------------------------------------------------------------ the taught pass

/// The values a control is tried at: every option of a pick, else its min, max, default and middle.
fn tries(d: &ParamDef, base: f64) -> Vec<f64> {
    let v: Vec<f64> = match d.options {
        Some(o) => (0..o.len()).map(|x| x as f64).collect(),
        None => vec![d.min, d.max, d.def, 0.5 * (d.min + d.max)],
    };
    v.into_iter().filter(|x| (x - base).abs() > 1e-9).collect()
}

#[test]
#[ignore = "the instruments' taught audit: run with --release --ignored --nocapture"]
fn audit_inst_taught() {
    let t0 = std::time::Instant::now();
    let insts: Vec<Inst> = INSTS.iter().copied().filter(|i| only().is_none_or(|o| o.split(',').any(|x| x == i.name()))).collect();
    let mut specs = BTreeMap::new();
    let mut jobs: Vec<(Inst, Scene, String)> = Vec::new();
    for &i in &insts {
        let sp = parse(&read(&format!("spec-{}.txt", i.name())).unwrap_or_default());
        for s in &sp.scenes {
            if s.needs.is_empty() {
                for id in &s.covers {
                    jobs.push((i, s.clone(), id.clone()));
                }
            }
        }
        specs.insert(i, sp);
    }
    let alive: Mutex<BTreeMap<(Inst, String), bool>> = Mutex::new(BTreeMap::new());
    type Bases = Mutex<BTreeMap<(Inst, String), Arc<(Vec<f32>, bool)>>>;
    let bases: Bases = Mutex::new(BTreeMap::new());
    // `mode <v>` sets the instrument's mode row (Vertex `engine`, Keystone `gen`)
    let base_vals = |i: Inst, s: &Scene| {
        let mut b: Vec<(String, f64)> = Vec::new();
        if let Some(m) = s.mode {
            b.push((i.mode().0.into(), m));
        }
        b.extend(s.set.iter().cloned());
        b
    };
    par(&jobs, |(i, s, id)| {
        let t = i.table();
        let base = base_vals(*i, s);
        let key = (*i, s.name.clone());
        let got = bases.lock().unwrap().get(&key).cloned();
        let b = got.unwrap_or_else(|| {
            let b = Arc::new(render(*i, s, &base));
            bases.lock().unwrap().insert(key, b.clone());
            b
        });
        let d = t.iter().find(|d| d.id == id).unwrap_or_else(|| panic!("{}: no row {id}", i.name()));
        let bv = base.iter().rev().find(|(k, _)| k == id).map_or(d.def, |x| x.1);
        let mut ok = false;
        for x in tries(d, bv) {
            let mut vals: Vec<_> = base.iter().filter(|(k, _)| k != id).cloned().collect();
            vals.push((id.clone(), x));
            if differs(&render(*i, s, &vals), &b) {
                ok = true;
                break;
            }
        }
        *alive.lock().unwrap().entry((*i, id.clone())).or_insert(false) |= ok;
    });
    let alive = alive.into_inner().unwrap();
    let mut total = (0, 0, 0, 0, 0, 0, 0);
    for &i in &insts {
        let sp = &specs[&i];
        let quiet: Vec<String> =
            read(&format!("quiet-{}.txt", i.name())).unwrap_or_default().lines().map(str::to_string).filter(|s| !s.is_empty()).collect();
        let ok = alive.iter().filter(|((k, _), a)| *k == i && **a).count();
        let still: Vec<&String> = alive.iter().filter(|((k, _), a)| *k == i && !**a).map(|((_, id), _)| id).collect();
        let skip: Vec<String> = sp
            .scenes
            .iter()
            .filter(|s| !s.needs.is_empty())
            .flat_map(|s| s.covers.iter().map(move |c| format!("{c} ({})", s.needs[0])))
            .collect();
        let covered: BTreeSet<&String> = sp.scenes.iter().flat_map(|s| &s.covers).collect();
        let mut marked: BTreeMap<&String, usize> = BTreeMap::new();
        for id in sp.display.iter().chain(&sp.dead) {
            *marked.entry(id).or_default() += 1;
        }
        let missing: Vec<&String> = quiet.iter().filter(|q| !covered.contains(q) && !marked.contains_key(q)).collect();
        let twice: Vec<&&String> = marked.iter().filter(|(id, n)| **n > 1 || covered.contains(**id)).map(|(id, _)| id).collect();
        println!(
            "{}: {} quiet, {ok} alive under their condition, still quiet {:?}, display {}, dead {:?}, not run {:?}, missing from the spec {:?}, both scene and display/dead {:?}",
            i.name(),
            quiet.len(),
            still,
            sp.display.len(),
            sp.dead,
            skip,
            missing,
            twice
        );
        total.0 += quiet.len();
        total.1 += ok;
        total.2 += still.len();
        total.3 += sp.dead.len();
        total.4 += skip.len();
        total.5 += missing.len();
        total.6 += twice.len();
    }
    println!(
        "TOTAL quiet {} alive {} still-quiet {} dead-by-code {} not-run {} missing {} ({:.0} s)",
        total.0,
        total.1,
        total.2,
        total.3,
        total.4,
        total.5,
        t0.elapsed().as_secs_f32()
    );
    assert_eq!(
        (total.2, total.3, total.4, total.5, total.6),
        (0, 0, 0, 0, 0),
        "every instrument control changes the output under its condition (the dead ones are listed in the specs)"
    );
}
