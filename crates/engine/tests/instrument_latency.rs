//! Delay compensation of plugin instruments: one that reports latency lines up with other
//! channels, audio clips, effects and rack chains, to the sample, live and in an export; it
//! follows the plugin when the latency changes and a clip that moves to another insert.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;

use wave_engine::midi::MidiMsg;
use wave_engine::rack::*;
use wave_engine::*;

const SR: u32 = 48000;
const BLOCK: usize = 256;
const LATE: Id = 7001;
const PLAIN: Id = 7002;
const PLAIN2: Id = 7003;
const RACK: Id = 7010;
const LAT: usize = 700;

/// One sample of the note's velocity × 0.25, `latency` samples after its note-on.
struct Ping {
    latency: Arc<AtomicUsize>,
    due: Vec<(u64, f32)>,
    now: u64,
}

impl Instrument for Ping {
    fn prepare(&mut self, _: f32, _: usize) {}
    fn process(&mut self, events: &[InstEvent], l: &mut [f32], r: &mut [f32], _: &ProcessCtx) {
        l.fill(0.0);
        r.fill(0.0);
        for e in events {
            if let InstMsg::NoteOn { vel, .. } = e.msg {
                self.due.push((self.now + u64::from(e.offset) + self.latency.load(Relaxed) as u64, 0.25 * vel));
            }
        }
        let (from, to) = (self.now, self.now + l.len() as u64);
        for &(at, v) in self.due.iter().filter(|d| (from..to).contains(&d.0)) {
            l[(at - from) as usize] += v;
            r[(at - from) as usize] += v;
        }
        self.due.retain(|d| d.0 >= to);
        self.now = to;
    }
    fn latency_samples(&self) -> usize {
        self.latency.load(Relaxed)
    }
}

/// An effect that only delays, and says so.
struct Delay(Vec<[f32; 2]>, usize);

impl Processor for Delay {
    fn prepare(&mut self, _: f32, _: usize) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _: &ProcessCtx) {
        for (a, b) in l.iter_mut().zip(r.iter_mut()) {
            [*a, *b] = std::mem::replace(&mut self.0[self.1], [*a, *b]);
            self.1 = (self.1 + 1) % self.0.len();
        }
    }
    fn latency_samples(&self) -> usize {
        self.0.len()
    }
}

/// `late` is what the instruments with class id "late" delay by and report; the others are on time.
struct Factory {
    late: Arc<AtomicUsize>,
}

impl PluginFactory for Factory {
    fn create(&self, _: Id, _: &PluginRef, _: f32, _: usize, _: bool) -> Result<Box<dyn Processor>, String> {
        Ok(Box::new(Delay(vec![[0.0; 2]; 480], 0)))
    }
    fn create_instrument(&self, _: Id, p: &PluginRef, _: f32, _: usize, _: bool) -> Result<Box<dyn Instrument>, String> {
        let latency = if p.cid == "late" { self.late.clone() } else { Arc::new(AtomicUsize::new(0)) };
        Ok(Box::new(Ping { latency, due: Vec::with_capacity(64), now: 0 }))
    }
    fn latency(&self, id: Id) -> Option<usize> {
        (id == LATE).then(|| self.late.load(Relaxed))
    }
}

fn factory() -> Arc<Factory> {
    Arc::new(Factory { late: Arc::new(AtomicUsize::new(LAT)) })
}

fn plugin(cid: &str) -> PluginRef {
    PluginRef {
        format: "vst3".into(),
        path: "/Library/Audio/Plug-Ins/VST3/Ping.vst3".into(),
        cid: cid.into(),
        name: "Ping".into(),
        vendor: "Test".into(),
        state: None,
    }
}

fn channel(id: Id, insert: Option<Id>) -> Channel {
    let cid = if id == LATE { "late" } else { "plain" };
    Channel { insert, ..Channel::new(id, "Ping", "#9b7cf8", ChannelSrc::Plugin { plugin: plugin(cid) }) }
}

/// The channels, each with a note on beat 1, in one pattern on track 0; no effects.
fn song(channels: Vec<Channel>, play: &[Id]) -> Project {
    let mut p = Project::routed();
    p.inserts.iter_mut().for_each(|m| m.fx.clear());
    p.channels = channels;
    p.next_id = 9000;
    p.patterns = vec![Pattern {
        feel: Default::default(),
        id: 8000,
        name: "P".into(),
        color: "#e0a3da".into(),
        len: 4.0,
        min_len: 4.0,
        bar: 4.0,
        notes: play.iter().map(|&id| Note::new(id, 4.0, 1.0, Some(60))).collect(),
        swing: 0.0,
        channel_loops: Default::default(),
        channel_rates: Default::default(),
        channel_loop_modes: Default::default(),
        cc: Vec::new(),
    }];
    p.clips = vec![serde_json::from_value(serde_json::json!({
        "id": 8001, "track": 0, "start": 0.0, "len": 4.0, "offset": 0, "kind": "pat", "ref": 8000,
        "muted": false, "gain": 0
    }))
    .unwrap()];
    p
}

fn insert(p: &Project, k: usize) -> Option<Id> {
    Some(p.inserts[k].id)
}

fn beat(p: &Project) -> usize {
    (60.0 / p.bpm * f64::from(SR)).round() as usize
}

/// Every sample that is not silent.
fn pings(x: &[f32]) -> Vec<(usize, f32)> {
    x.iter().copied().enumerate().filter(|(_, v)| v.abs() > 1e-4).collect()
}

/// All of it on one sample, at the summed level.
fn assert_one(x: &[f32], at: usize, level: f32, what: &str) {
    let got = pings(x);
    assert_eq!(got.len(), 1, "{what}: want one ping at {at}, got {got:?}");
    assert_eq!(got[0].0, at, "{what}");
    assert!((got[0].1 - level).abs() < 1e-3, "{what}: level {} want {level}", got[0].1);
}

fn export(e: &Engine) -> Vec<f32> {
    e.render(0.0, 4.0, 0.0, SR).unwrap().chunks(2).map(|f| f[0]).collect()
}

fn run(rt: &mut Rt, frames: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut out = Vec::with_capacity(frames);
    while out.len() < frames {
        let n = BLOCK.min(frames - out.len());
        rt.process(&mut l[..n], &mut r[..n], None);
        out.extend_from_slice(&l[..n]);
    }
    out
}

/// The export and the live stream both put everything on one sample; live, `lat` late.
fn check(p: Project, lat: usize, level: f32) {
    let b = beat(&p);
    let e = Engine::new(p, factory());
    assert_one(&export(&e), b, level, "export");
    let mut rt = e.create_rt(SR as f32, BLOCK);
    assert_eq!(e.playback_latency(), lat);
    e.play(0.0);
    assert_one(&run(&mut rt, b + lat + 5000), b + lat, level, "live");
}

#[test]
fn a_late_instrument_lines_up_with_channels_on_its_insert_on_others_and_on_the_master() {
    let base = Project::routed();
    let chans = || vec![channel(LATE, insert(&base, 1)), channel(PLAIN, insert(&base, 1)), channel(PLAIN2, insert(&base, 2))];
    check(song(chans(), &[LATE, PLAIN, PLAIN2]), LAT, 0.75);
    // on the master, next to an ordinary channel there and one on an insert
    let mut c = chans();
    c[0].insert = insert(&base, 0);
    c[1].insert = insert(&base, 0);
    check(song(c, &[LATE, PLAIN, PLAIN2]), LAT, 0.75);
    // routed by its clip's track, not by an insert of its own
    let mut c = chans();
    c[0].insert = None;
    check(song(c, &[LATE, PLAIN, PLAIN2]), LAT, 0.75);
}

#[test]
fn it_adds_to_the_latency_of_effects_and_buses() {
    let base = Project::routed();
    let mut p = song(
        vec![channel(LATE, insert(&base, 1)), channel(PLAIN, insert(&base, 2)), channel(PLAIN2, insert(&base, 3))],
        &[LATE, PLAIN, PLAIN2],
    );
    // 1 (instrument) → bus 3; 2 has an effect 480 late and goes to the bus too; 3 is the bus
    let bus = p.inserts[3].id;
    for k in [1, 2] {
        p.inserts[k].master = false;
        p.inserts[k].sends = vec![InsertSend { to: bus, gain: 1.0 }];
    }
    let mut fx = wave_engine::catalog::new_fx(7100, FxKind::Plugin, p.bpm);
    fx.plugin = Some(plugin("delay"));
    p.inserts[2].fx = vec![fx.clone()];
    check(p.clone(), LAT, 0.75);
    // the effect behind the instrument instead: the two add up
    p.inserts[2].fx.clear();
    p.inserts[1].fx = vec![fx];
    check(p, LAT + 480, 0.75);
}

#[test]
fn the_chains_of_an_instrument_rack_line_up() {
    let base = Project::routed();
    let mut p = song(vec![channel(LATE, insert(&base, 1)), channel(PLAIN, insert(&base, 2))], &[RACK]);
    let rack = RackState {
        mode: RackMode::Layers,
        chains: vec![RackChain::new(LATE), RackChain::new(PLAIN)],
        macros: Macros::default(),
        ..Default::default()
    };
    p.channels.push(Channel::new(RACK, "Rack", "#9b7cf8", ChannelSrc::Rack { rack }));
    check(p.clone(), LAT, 0.5);
    // a look-ahead of 10 ms on the other chain
    let mut fx = wave_engine::catalog::new_fx(7100, FxKind::Plugin, p.bpm);
    fx.plugin = Some(plugin("delay"));
    p.inserts[2].fx = vec![fx];
    check(p.clone(), LAT, 0.5);
    // the built-in Gate's own 10 ms (ratio 1:1: it changes nothing but the time)
    let mut gate = wave_engine::catalog::new_fx(7101, FxKind::Gate, p.bpm);
    gate.params.insert("look".into(), 4.0);
    gate.params.insert("ratio".into(), 1.0);
    p.inserts[2].fx = vec![gate];
    check(p.clone(), LAT, 0.5);
    // chains without inserts of their own play where the rack does
    p.inserts[2].fx.clear();
    p.channels[0].insert = None;
    p.channels[1].insert = None;
    p.channels[2].insert = insert(&base, 4);
    check(p, LAT, 0.5);
}

#[test]
fn an_audio_clip_lines_up_with_it() {
    let base = Project::routed();
    let p = song(vec![channel(LATE, Some(base.tracks[1].insert))], &[LATE]);
    let b = beat(&p);
    let d = std::env::temp_dir().join(format!("wave-inst-lat-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let e = Engine::new(p, factory());
    e.save(&d.join("song.wave")).unwrap();
    let wav = d.join("click.wav");
    let mut x = vec![0.4f32; 200];
    x.extend(std::iter::repeat_n(0.0, 2000));
    sources::write_wav(&wav, &x, SR).unwrap();
    // on the insert the instrument plays into, and on another one
    e.import_audio(std::slice::from_ref(&wav), Some((1, 1.0))).unwrap();
    e.import_audio(&[wav], Some((2, 1.0))).unwrap();
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.play(0.0);
    for (x, at) in [(export(&e), b), (run(&mut rt, b + LAT + 5000), b + LAT)] {
        // the clips start within a frame of the beat; the ping sits on top of them there
        let first = pings(&x)[0].0;
        assert!(first.abs_diff(at) <= 1, "starts at {first}, want {at}");
        let peak = (0..x.len()).max_by(|a, b| x[*a].abs().total_cmp(&x[*b].abs())).unwrap();
        assert!(peak.abs_diff(at) <= 1, "the ping is at {peak}, want {at}");
        assert!(x[at + 300..].iter().all(|v| v.abs() < 1e-4), "something comes late");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_latency_that_changes_while_loaded_is_followed() {
    let base = Project::routed();
    let p = song(vec![channel(LATE, insert(&base, 1)), channel(PLAIN, insert(&base, 1))], &[LATE, PLAIN]);
    let b = beat(&p);
    let f = factory();
    let e = Engine::new(p, f.clone());
    let mut rt = e.create_rt(SR as f32, BLOCK);
    assert!(!e.refresh_plugin_latency(), "nothing changed");
    for lat in [1500, 64, 0, LAT] {
        f.late.store(lat, Relaxed);
        assert!(e.refresh_plugin_latency());
        assert_eq!(e.playback_latency(), lat);
        let _ = e.stop();
        run(&mut rt, BLOCK * 20);
        e.play(0.0);
        assert_one(&run(&mut rt, b + lat + 5000), b + lat, 0.5, "after a change");
    }
    // changed in the middle of playing: the next beat is right
    let _ = e.stop();
    run(&mut rt, BLOCK * 20);
    e.play(0.0);
    run(&mut rt, BLOCK * 10);
    f.late.store(1200, Relaxed);
    assert!(e.refresh_plugin_latency());
    assert_one(&run(&mut rt, b + 1200 + 5000 - BLOCK * 10), b + 1200 - BLOCK * 10, 0.5, "changed while playing");
}

#[test]
fn a_clip_moved_to_another_insert_keeps_everything_in_time() {
    let base = Project::routed();
    let p = song(vec![channel(LATE, None), channel(PLAIN, Some(base.tracks[2].insert))], &[LATE, PLAIN]);
    let b = beat(&p);
    let e = Engine::new(p, factory());
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let mut clip = e.project().clips[0].clone();
    clip.track = 2;
    e.apply(&[Op::PutClips { clips: vec![clip] }], false, None).unwrap();
    e.play(0.0);
    assert_one(&run(&mut rt, b + LAT + 5000), b + LAT, 0.5, "after the move");
}

#[test]
fn stopped_live_keys_do_not_wait_for_it() {
    let base = Project::routed();
    let e = Engine::new(song(vec![channel(LATE, insert(&base, 1)), channel(PLAIN, insert(&base, 1))], &[]), factory());
    let mut rt = e.create_rt(SR as f32, BLOCK);
    rt.set_instant_start(Some(0.7));
    run(&mut rt, BLOCK * 2);
    e.midi_configure(Some(PLAIN), true);
    e.midi_event(MidiMsg::NoteOn { ch: 0, key: 60, vel: 127 });
    let x = run(&mut rt, BLOCK * 8);
    assert!(pings(&x).first().is_some_and(|p| p.0 < BLOCK), "{:?}", pings(&x));
}

#[test]
fn monitoring_stays_live_and_the_playback_on_that_insert_stays_in_time() {
    let base = Project::routed();
    let own = Some(base.tracks[0].insert);
    let mut p = song(vec![channel(LATE, own), channel(PLAIN, own), channel(PLAIN2, Some(base.tracks[1].insert))], &[LATE, PLAIN, PLAIN2]);
    p.tracks.iter_mut().for_each(|t| t.arm = false);
    p.tracks[0].arm = true;
    let b = beat(&p);
    let e = Engine::new(p, factory());
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.set_transport(None, None, None, Some(true));
    e.play(0.0);
    let (mut out, hit) = (vec![], 3000);
    let (mut l, mut r) = ([0f32; BLOCK], [0f32; BLOCK]);
    while out.len() < b + LAT + 5000 {
        let input: Vec<f32> = (0..BLOCK).map(|i| if out.len() + i == hit { 0.9 } else { 0.0 }).collect();
        rt.process(&mut l, &mut r, Some((&input, &input)));
        out.extend_from_slice(&l);
    }
    let got = pings(&out);
    assert_eq!(got.iter().map(|p| p.0).collect::<Vec<_>>(), vec![hit, b + LAT], "{got:?}");
    assert!((got[1].1 - 0.75).abs() < 1e-3, "{got:?}");
}
