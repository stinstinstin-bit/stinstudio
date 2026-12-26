//! The taught suite audit: every control that stayed quiet in the plain audit
//! (`audit/quiet-<Effect>.txt`) gets the condition it needs from `audit/spec-<Effect>.txt`
//! (a setting, a sidechain, notes, a sung input, the song key …), and must change the sound,
//! or the meters, under it. A control that stays quiet under its own condition is a fault.
//!
//! A spec's scenes: `mode`, `set <id> <v>`, `input <beat|vocal|held|breaths|key|notes|antiphase|
//! wide|squashed|bass>`, `song <key> <scale>`, `secs`, `watch meters`, `later <s> set <id> <v>` /
//! `later <s> gain <dB>` / `later <s> keygain <dB>` (changes partway), `note <key> <vel> <first
//! beat> <every beats, 0 = once> <len beats>` (pitched notes: Contour::note_events, Lyric::note_on),
//! `hold <s>` (an instrument's note length), `drop <beat>`, `stop <s>`, `online`, `instrument`,
//! `morphb`, `edit`, `irfile`; `needs <text>` marks a scene the harness can't run yet. Then
//! `covers <id>…`, and outside scenes `display <id> -- …` and `dead <id> -- …`.
//!
//! Run: `cargo test --release -p wave-engine --lib audit_taught -- --ignored --nocapture`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use super::testkit::*;
use super::{contour, forge, gstudio, lyric, studio};
use crate::catalog::ParamDef;
use crate::model::{Fx, FxKind, Project, Source};
use crate::processor::{ProcessCtx, Processor, Sidechain, METERS};

const KINDS: [(&str, FxKind); 10] = [
    ("Forge", FxKind::Forge),
    ("Expanse", FxKind::Expanse),
    ("Lens", FxKind::Lens),
    ("Contour", FxKind::Contour),
    ("Grip", FxKind::Grip),
    ("Carve", FxKind::Carve),
    ("Crest", FxKind::Crest),
    ("Gyre", FxKind::Gyre),
    ("Lyric", FxKind::Lyric),
    ("Grove", FxKind::Grove),
];

/// Rows the engine fills from the song (studio::values), moved through the project instead.
const SONG_ROWS: [&str; 4] = ["song_key", "song_scale", "song_drop", "limited"];

/// A change partway through a render.
#[derive(Clone, Debug)]
enum Later {
    /// a row moves (through `swap_data`, as the engine sends new values)
    Set(String, f64),
    /// the input's level from then on, dB
    Gain(f32),
    /// the sidechain key's level from then on, dB
    KeyGain(f32),
}

/// Pitched notes: `key` at velocity `vel` from beat `first`, again every `every` beats (0 = once),
/// each `len` beats long.
#[derive(Clone, Copy, Debug)]
struct Notes {
    key: u8,
    vel: f32,
    first: f64,
    every: f64,
    len: f64,
}

#[derive(Clone, Debug, Default)]
struct Scene {
    name: String,
    mode: Option<f64>,
    set: Vec<(String, f64)>,
    inputs: Vec<String>,
    song: Option<(u8, u32)>,
    secs: f32,
    meters: bool,
    needs: Vec<String>,
    covers: Vec<String>,
    later: Vec<(f32, Later)>,
    notes: Vec<Notes>,
    /// note length of an instrument scene, s
    hold: f32,
    /// a marker named Drop at this beat
    drop: Option<f64>,
    /// the transport stops at this time, s
    stop: Option<f32>,
    online: bool,
    instrument: bool,
    morph_b: bool,
    edit: bool,
    ir_file: bool,
}

impl Scene {
    fn has(&self, input: &str) -> bool {
        self.inputs.iter().any(|x| x == input)
    }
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

const INPUTS: [&str; 10] = ["beat", "vocal", "key", "notes", "held", "breaths", "antiphase", "wide", "squashed", "bass"];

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
        let cur = sp.scenes.last_mut();
        match head {
            "scene" => sp.scenes.push(Scene { name: rest.join(" "), secs: 1.0, hold: 0.35, ..Default::default() }),
            "display" => sp.display.push(rest[0].to_string()),
            "dead" => sp.dead.push(rest[0].to_string()),
            _ => {
                let s = cur.expect("a line before any scene");
                match head {
                    "mode" => s.mode = Some(num(rest[0])),
                    "set" => s.set.push((rest[0].to_string(), num(rest[1]))),
                    "input" => {
                        for x in &rest {
                            assert!(INPUTS.contains(x), "unknown input {x}");
                            s.inputs.push(x.to_string());
                        }
                    }
                    "song" => s.song = Some((num(rest[0]) as u8, rest.get(1).map_or(1, |x| num(x) as u32))),
                    "secs" => s.secs = num(rest[0]) as f32,
                    "watch" => s.meters = true,
                    "needs" => s.needs.push(rest.join(" ")),
                    "covers" => s.covers.extend(rest.iter().map(|x| x.to_string())),
                    "later" => {
                        let at = num(rest[0]) as f32;
                        let what = match rest[1] {
                            "set" => Later::Set(rest[2].to_string(), num(rest[3])),
                            "gain" => Later::Gain(num(rest[2]) as f32),
                            "keygain" => Later::KeyGain(num(rest[2]) as f32),
                            x => panic!("unknown later {x}"),
                        };
                        s.later.push((at, what));
                    }
                    "note" => s.notes.push(Notes {
                        key: num(rest[0]) as u8,
                        vel: num(rest[1]) as f32,
                        first: num(rest[2]),
                        every: num(rest[3]),
                        len: num(rest[4]),
                    }),
                    "hold" => s.hold = num(rest[0]) as f32,
                    "drop" => s.drop = Some(num(rest[0])),
                    "stop" => s.stop = Some(num(rest[0]) as f32),
                    "online" => s.online = true,
                    "instrument" => s.instrument = true,
                    "morphb" => s.morph_b = true,
                    "edit" => s.edit = true,
                    "irfile" => s.ir_file = true,
                    _ => panic!("unknown spec line: {line}"),
                }
            }
        }
    }
    for s in &mut sp.scenes {
        s.later.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    sp
}

fn read(name: &str) -> String {
    let p = format!("{}/src/dsp/suite/audit/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&p).unwrap_or_else(|_| panic!("{p}"))
}

// ------------------------------------------------------------------ inputs

fn biquad_bp(x: &[f32], f: f32, q: f32) -> Vec<f32> {
    let w = std::f32::consts::TAU * f / SR;
    let a = w.sin() / (2.0 * q);
    let (b0, b2, a0, a1, a2) = (a, -a, 1.0 + a, -2.0 * w.cos(), 1.0 - a);
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    x.iter()
        .map(|&s| {
            let y = (b0 * s + b2 * x2 - a1 * y1 - a2 * y2) / a0;
            x2 = x1;
            x1 = s;
            y2 = y1;
            y1 = y;
            y
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Sung {
    /// the pitch glides 180–300 Hz, phrases of 0.6 s with 0.25 s gaps
    Glide,
    /// each 1.8 s phrase on one steady pitch 25 cents above C3 (for Tune's humanize and vibrato)
    Held,
    /// as Glide with 0.5 s gaps, each silent for its first half, then a white breath at about −50 dBFS
    Breaths,
}

/// A sung-like voice: a sawtooth through three vowel formants, in phrases with gaps.
fn voice(n: usize, kind: Sung) -> Vec<f32> {
    let (on, off) = match kind {
        Sung::Glide => (0.6, 0.25),
        Sung::Held => (1.8, 0.2),
        Sung::Breaths => (0.6, 0.5),
    };
    let mut ph = 0.0f32;
    let src: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / SR;
            let f = if kind == Sung::Held { 130.81 * 2f32.powf(25.0 / 1200.0) } else { 240.0 + 60.0 * (t * 1.3).sin() };
            ph = (ph + f / SR).fract();
            if (t % (on + off)) < on {
                2.0 * ph - 1.0
            } else {
                0.0
            }
        })
        .collect();
    let a = biquad_bp(&src, 700.0, 5.0);
    let b = biquad_bp(&src, 1200.0, 6.0);
    let c = biquad_bp(&src, 2600.0, 8.0);
    let mut g = Lcg(7);
    (0..n)
        .map(|i| {
            let t = i as f32 / SR;
            let breath = kind == Sung::Breaths && (t % (on + off)) >= on + 0.5 * off;
            (a[i] + 0.6 * b[i] + 0.3 * c[i]) * 0.6 + if breath { g.bi() * 0.0055 } else { 0.0 }
        })
        .collect()
}

fn signals(s: &Scene, n: usize) -> (Vec<f32>, Vec<f32>) {
    let beat = beat_loop(SR, n);
    let both = |v: Vec<f32>| (v.clone(), v);
    if s.has("held") {
        return both(voice(n, Sung::Held));
    }
    if s.has("breaths") {
        return both(voice(n, Sung::Breaths));
    }
    if s.has("vocal") {
        return both(voice(n, Sung::Glide));
    }
    if s.has("bass") {
        return both(sine(100.0, SR, n, 0.4));
    }
    if s.has("antiphase") {
        return (beat.clone(), beat.iter().map(|x| -x).collect());
    }
    if s.has("wide") {
        let lo = biquad_bp(&beat, 80.0, 0.7);
        let nz = noise(99, n, 0.15);
        return (beat, lo.iter().zip(&nz).map(|(a, b)| a + b).collect());
    }
    if s.has("squashed") {
        return both(beat.iter().map(|x| (x * 4.0).tanh() * 0.9).collect());
    }
    let r = beat.iter().enumerate().map(|(i, x)| x * 0.8 + 0.06 * (std::f32::consts::TAU * 330.0 * i as f32 / SR).sin()).collect();
    (beat, r)
}

/// The scene's notes as (frame, key, velocity; 0 = note-off), in time order.
fn note_events(s: &Scene, n: usize) -> Vec<(usize, u8, f32)> {
    let frame = |beat: f64| (beat * 60.0 / BPM * SR as f64).round() as usize;
    let mut ev = Vec::new();
    for x in &s.notes {
        let mut b = x.first;
        while frame(b) < n {
            ev.push((frame(b), x.key, x.vel));
            ev.push((frame(b + x.len), x.key, 0.0));
            if x.every <= 0.0 {
                break;
            }
            b += x.every;
        }
    }
    ev.sort_by_key(|e| (e.0, e.2 > 0.0));
    ev
}

/// The source id `irfile` gives the project, and its file: a 0.3 s decaying noise burst.
const IR_ID: u64 = 1;

static IR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

fn ir_path() -> &'static std::path::Path {
    IR.get_or_init(|| {
        let p = std::env::temp_dir().join(format!("audit-taught-ir-{}.wav", std::process::id()));
        let spec = hound::WavSpec { channels: 1, sample_rate: SR as u32, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(&p, spec).expect("a temp WAV");
        let mut g = Lcg(3);
        for i in 0..(0.3 * SR) as usize {
            let y = g.bi() * (-(i as f32) / SR * 20.0).exp() * 0.8;
            w.write_sample((y * 32_767.0) as i16).unwrap();
        }
        w.finalize().unwrap();
        p
    })
}

// ------------------------------------------------------------------ rendering

#[derive(Clone)]
struct Song {
    key: Option<u8>,
    scale: u32,
    drop_at: Option<f64>,
    limited: bool,
    ir_file: bool,
}

fn project(s: &Song) -> Project {
    let mut p = Project::empty();
    p.key = s.key;
    p.scale = s.scale;
    if let Some(at) = s.drop_at {
        p.markers.push(serde_json::from_value(serde_json::json!({ "id": 900, "at": at, "name": "Drop" })).unwrap());
    }
    // the master chain: Project::empty's has a Limit, which studio::values reports to Lens
    p.inserts[0].fx.retain(|f| !matches!(f.kind, FxKind::Limit | FxKind::Master | FxKind::Crest));
    if s.limited {
        let crest: Fx =
            serde_json::from_value(serde_json::json!({ "id": 901, "type": FxKind::Crest, "bypass": false, "params": {} })).unwrap();
        p.inserts[0].fx.push(crest);
    }
    if s.ir_file {
        p.sources.push(Source {
            id: IR_ID,
            name: "ir".into(),
            color: "#ffffff".into(),
            path: ir_path().to_string_lossy().into_owned(),
            dur: 0.3,
            sr: SR as u32,
            ch: 1,
            peak_db: -2.0,
        });
    }
    p
}

fn fx_of(kind: FxKind, vals: &[(String, f64)]) -> Fx {
    let mut v = serde_json::json!({ "id": 1, "type": kind, "bypass": false, "params": {} });
    for (k, x) in vals {
        v["params"][k.as_str()] = serde_json::json!(x);
    }
    serde_json::from_value(v).unwrap()
}

fn row(t: &[ParamDef], id: &str) -> usize {
    t.iter().position(|d| d.id == id).unwrap_or_else(|| panic!("no row {id}"))
}

/// The device under test: any suite effect behind `Processor`, or the concrete type where the scene
/// plays pitched notes through an inherent hook.
enum Dev {
    Any(Box<dyn Processor>),
    Contour(Box<contour::Contour>),
    Lyric(Box<lyric::Lyric>),
}

impl Dev {
    fn p(&mut self) -> &mut dyn Processor {
        match self {
            Dev::Any(p) => p.as_mut(),
            Dev::Contour(c) => c.as_mut(),
            Dev::Lyric(l) => l.as_mut(),
        }
    }

    /// This block's notes, `(offset, key, velocity)`.
    fn notes(&mut self, ev: &[(u32, u8, f32)]) {
        match self {
            Dev::Contour(c) => c.note_events(ev),
            Dev::Lyric(l) => {
                for &(_, k, v) in ev {
                    if v > 0.0 {
                        l.note_on(k);
                    } else {
                        l.note_off(k);
                    }
                }
            }
            Dev::Any(_) => unreachable!(),
        }
    }
}

/// The device as `studio::create_in` makes it; for notes, the concrete type made the same way.
fn build(kind: FxKind, fx: &Fx, p: &Project, offline: bool, notes: bool) -> Dev {
    if !notes {
        return Dev::Any(studio::create_in(fx, p, SR, 512, offline).expect("a suite effect"));
    }
    let mut d = match kind {
        FxKind::Contour => {
            let mut c = Box::new(contour::Contour::new());
            c.set_scale(p.key.map(|k| (k, crate::pitch::scale_mask(p.scale))));
            Dev::Contour(c)
        }
        FxKind::Lyric => Dev::Lyric(Box::default()),
        _ => panic!("{kind:?} takes no pitched notes here"),
    };
    let pr = d.p();
    if let Some(data) = studio::values_data(kind, &studio::values(fx, Some(p))) {
        let _ = pr.swap_data(data);
    }
    pr.prepare(SR, 512);
    if let Some(pb) = studio::classic_block_in(fx, p) {
        pr.set_params(&pb);
    }
    d
}

/// One render of `kind` with `vals` (the scene's base plus the control under test).
fn render(kind: FxKind, s: &Scene, vals: &[(String, f64)], song: &Song) -> Vec<f32> {
    let n = (s.secs * SR) as usize;
    let p = project(song);
    let fx = fx_of(kind, vals);
    let t = studio::table(kind).unwrap();

    if s.instrument {
        assert_eq!(kind, FxKind::Grove, "only Grove plays as an instrument");
        let mut v = studio::values(&fx, Some(&p));
        v[row(t, "mode")] = s.mode.unwrap_or(0.0) as f32;
        let mut inst = gstudio::create(&v, BPM, SR, 512);
        let spb = (SR as f64 * 60.0 / BPM) as usize;
        let mut ev = Vec::new();
        for (j, at) in (0..n).step_by(spb).enumerate() {
            let key = [48u8, 60, 67][j % 3];
            ev.push((at, note_on(key, 0.6, j as i32)));
            ev.push(((at + (s.hold * SR) as usize).min(n - 1), note_off(key, j as i32)));
        }
        ev.sort_by_key(|e| e.0);
        let (l, r) = render_inst(inst.as_mut(), &ev, n, 512, SR);
        return [l, r].concat();
    }

    let notes = note_events(s, n);
    let mut dev = build(kind, &fx, &p, !s.online, !notes.is_empty());
    let pr = dev.p();
    if s.morph_b {
        let mut b = studio::values(&fx, Some(&p));
        b[row(t, "bass.drive")] = 100.0;
        b[row(t, "bass.sub")] = -24.0;
        b[row(t, "out")] = -12.0;
        let mut arr = Box::new([0.0f32; forge::params::N]);
        arr[..b.len()].copy_from_slice(&b);
        pr.swap_data(Box::new(forge::MorphB(arr)));
    }
    let (mut l, mut r) = signals(s, n);
    if s.edit {
        let mut take = lyric::edit::EditTake::analyze(&l, &r, SR);
        let all: Vec<usize> = (0..take.notes.len()).collect();
        take.tidy(&all, 1.0, 1.0, 0, 0xAB5);
        let mut er = take.to_render(0.0, BPM);
        for x in er.l.iter_mut().chain(er.r.iter_mut()) {
            *x *= 0.5;
        }
        pr.swap_data(Box::new(er));
    }

    let key = s.has("key");
    let kick = beat_loop(SR, n);
    let mut kbuf = vec![0.0f32; 512];
    let (mut gain, mut kgain) = (1.0f32, 1.0f32);
    let mut cur: Vec<(String, f64)> = vals.to_vec();
    let mut later = s.later.iter().peekable();
    let mut nev = notes.iter().peekable();
    let mut meters = Vec::new();
    let mut at = 0;
    while at < n {
        let end = (at + 512).min(n);
        let t0 = at as f32 / SR;
        while let Some((_, what)) = later.next_if(|(when, _)| *when <= t0) {
            match what {
                Later::Set(id, x) => {
                    cur.retain(|(k, _)| k != id);
                    cur.push((id.clone(), *x));
                    if let Some(d) = studio::values_data(kind, &studio::values(&fx_of(kind, &cur), Some(&p))) {
                        dev.p().swap_data(d);
                    }
                }
                Later::Gain(g) => gain = 10f32.powf(g / 20.0),
                Later::KeyGain(g) => kgain = 10f32.powf(g / 20.0),
            }
        }
        for x in l[at..end].iter_mut().chain(r[at..end].iter_mut()) {
            *x *= gain;
        }
        let mut block = Vec::new();
        while let Some(&(f, k, v)) = nev.next_if(|e| e.0 < end) {
            block.push(((f.max(at) - at) as u32, k, v));
        }
        if !block.is_empty() {
            dev.notes(&block);
        }
        let pr = dev.p();
        let beat = at as f64 / SR as f64 * BPM / 60.0;
        let playing = s.stop.is_none_or(|st| t0 < st);
        let ctx = ProcessCtx { sample_rate: SR, bpm: BPM, beat, playing };
        if s.has("notes") {
            let b1 = end as f64 / SR as f64 * BPM / 60.0;
            if beat.floor() != b1.floor() || at == 0 {
                let off = if at == 0 { 0 } else { (((b1.floor() * 60.0 / BPM) * SR as f64) as usize).saturating_sub(at) as u32 };
                pr.note_ons(&[off]);
            }
        }
        if key {
            let k = &mut kbuf[..end - at];
            for (o, x) in k.iter_mut().zip(&kick[at..end]) {
                *o = x * kgain;
            }
            let k = &kbuf[..end - at];
            pr.process_sidechain(&mut l[at..end], &mut r[at..end], Sidechain { mono: k, l: k, r: k }, &ctx);
        } else {
            pr.process(&mut l[at..end], &mut r[at..end], &ctx);
        }
        if s.meters {
            let mut m = [0.0f32; METERS];
            pr.meters(&mut m);
            meters.extend_from_slice(&m);
            meters.push(pr.gain_reduction_db());
        }
        at = end;
    }
    if s.meters {
        meters
    } else {
        [l, r].concat()
    }
}

fn differs(a: &[f32], b: &[f32]) -> bool {
    let scale = peak(b).max(1e-6);
    a.len() != b.len() || a.iter().zip(b).any(|(x, y)| !(x - y).abs().is_finite() || (x - y).abs() / scale > 1e-4)
}

/// The values a control is tried at: every option of a pick, else its min, max, default and middle.
fn tries(d: &ParamDef, base: f64) -> Vec<f64> {
    let v: Vec<f64> = match d.options {
        Some(o) => (0..o.len()).map(|x| x as f64).collect(),
        None => vec![d.min, d.max, d.def, 0.5 * (d.min + d.max)],
    };
    v.into_iter().filter(|x| (x - base).abs() > 1e-9).collect()
}

/// Song variants for a row the engine fills from the project.
fn song_tries(id: &str, base: &Song) -> Vec<Song> {
    let mut v = Vec::new();
    match id {
        "song_key" => {
            for k in [None, Some(0), Some(7)] {
                v.push(Song { key: k, ..base.clone() });
            }
        }
        "song_scale" => {
            for sc in [1, 2, 5] {
                v.push(Song { scale: sc, key: base.key.or(Some(0)), ..base.clone() });
            }
        }
        "song_drop" => {
            for d in [None, Some(1.0), Some(3.0)] {
                v.push(Song { drop_at: d, ..base.clone() });
            }
        }
        _ => v.push(Song { limited: !base.limited, ..base.clone() }),
    }
    v
}

struct Job {
    kind: usize,
    scene: Scene,
}

#[test]
#[ignore = "the taught audit: run with --release --ignored --nocapture"]
fn audit_taught() {
    let mut jobs = Vec::new();
    let mut specs = BTreeMap::new();
    for (ki, (name, _)) in KINDS.iter().enumerate() {
        let sp = parse(&read(&format!("spec-{name}.txt")));
        for sc in &sp.scenes {
            jobs.push(Job { kind: ki, scene: sc.clone() });
        }
        specs.insert(ki, sp);
    }
    // the long scenes first, so the threads finish together
    jobs.sort_by(|a, b| (b.scene.secs * b.scene.covers.len() as f32).total_cmp(&(a.scene.secs * a.scene.covers.len() as f32)));
    let next = AtomicUsize::new(0);
    let alive: Mutex<BTreeMap<(usize, String), bool>> = Mutex::new(BTreeMap::new());
    let skipped: Mutex<Vec<(usize, String, String)>> = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(job) = jobs.get(i) else { break };
                let (_, kind) = KINDS[job.kind];
                let s = &job.scene;
                let t = studio::table(kind).unwrap();
                if let Some(n) = s.needs.first() {
                    for id in &s.covers {
                        skipped.lock().unwrap().push((job.kind, id.clone(), format!("{}: {n}", s.name)));
                    }
                    continue;
                }
                let mut base: Vec<(String, f64)> = Vec::new();
                if let Some(m) = s.mode {
                    base.push(("mode".into(), m));
                }
                base.extend(s.set.iter().cloned());
                let song = Song {
                    key: s.song.map(|k| k.0),
                    scale: s.song.map_or(1, |k| k.1),
                    drop_at: s.drop,
                    limited: false,
                    ir_file: s.ir_file,
                };
                let b = render(kind, s, &base, &song);
                for id in &s.covers {
                    let mut ok = false;
                    if SONG_ROWS.contains(&id.as_str()) {
                        for v in song_tries(id, &song) {
                            if differs(&render(kind, s, &base, &v), &b) {
                                ok = true;
                                break;
                            }
                        }
                    } else if let Some(d) = t.iter().find(|d| d.id == id) {
                        let bv = base.iter().find(|(k, _)| k == id).map_or(d.def, |x| x.1);
                        for x in tries(d, bv) {
                            let mut vals: Vec<_> = base.iter().filter(|(k, _)| k != id).cloned().collect();
                            vals.push((id.clone(), x));
                            if differs(&render(kind, s, &vals, &song), &b) {
                                ok = true;
                                break;
                            }
                        }
                    } else {
                        panic!("{:?}: no row {id}", kind);
                    }
                    let mut a = alive.lock().unwrap();
                    let e = a.entry((job.kind, id.clone())).or_insert(false);
                    *e |= ok;
                }
            });
        }
    });
    if let Some(p) = IR.get() {
        let _ = std::fs::remove_file(p);
    }
    let alive = alive.into_inner().unwrap();
    let skipped = skipped.into_inner().unwrap();
    let mut total = (0, 0, 0, 0, 0);
    for (ki, (name, _)) in KINDS.iter().enumerate() {
        let sp = &specs[&ki];
        let quiet: Vec<String> = read(&format!("quiet-{name}.txt")).lines().map(|s| s.to_string()).filter(|s| !s.is_empty()).collect();
        let ok = alive.iter().filter(|((k, _), a)| *k == ki && **a).count();
        let still: Vec<&String> = alive.iter().filter(|((k, _), a)| *k == ki && !**a).map(|((_, id), _)| id).collect();
        let skip: Vec<String> =
            skipped.iter().filter(|s| s.0 == ki).map(|s| format!("{} ({})", s.1, s.2.chars().take(60).collect::<String>())).collect();
        let listed: std::collections::BTreeSet<&String> = alive
            .keys()
            .filter(|k| k.0 == ki)
            .map(|k| &k.1)
            .chain(skipped.iter().filter(|s| s.0 == ki).map(|s| &s.1))
            .chain(&sp.display)
            .chain(&sp.dead)
            .collect();
        let missing: Vec<&String> = quiet.iter().filter(|q| !listed.contains(q)).collect();
        println!(
            "{name}: {} quiet, {ok} alive under their condition, still quiet {:?}, display {:?}, dead {:?}, not run {:?}, missing from the spec {:?}",
            quiet.len(),
            still,
            sp.display,
            sp.dead,
            skip,
            missing
        );
        total.0 += quiet.len();
        total.1 += ok;
        total.2 += still.len();
        total.3 += sp.dead.len();
        total.4 += skip.len();
    }
    println!("TOTAL quiet {} alive {} still-quiet {} dead-by-code {} not-run {}", total.0, total.1, total.2, total.3, total.4);
    assert_eq!((total.2, total.3, total.4), (0, 0, 0), "every suite control changes the sound under its condition");
}

/// Grove's insert panel hides exactly the rows Audio in never reads: each hidden voice row was
/// quiet on an insert in the plain audit, and each quiet row its spec plays on a channel is hidden.
#[test]
fn grove_insert_hides_only_the_voice_rows() {
    let quiet: Vec<String> = read("quiet-Grove.txt").lines().map(str::to_string).collect();
    let t = studio::table(FxKind::Grove).unwrap();
    for d in t.iter().filter(|d| super::grove::params::voice_only(d.id)) {
        assert!(quiet.iter().any(|q| q == d.id), "{} is read by Audio in, so it must show on an insert", d.id);
    }
    let sp = parse(&read("spec-Grove.txt"));
    for s in sp.scenes.iter().filter(|s| s.instrument) {
        for id in &s.covers {
            assert!(super::grove::params::voice_only(id), "{id} only plays on a channel, so the insert must hide it");
        }
    }
}
