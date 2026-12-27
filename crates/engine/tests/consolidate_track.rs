//! *Consolidate track* (FL's "Consolidate this track", Ableton's Freeze): a track's clips
//! rendered to one audio clip on a new track below, the clips muted, and the channels nothing
//! else plays frozen — a plugin instrument unloaded, the insert only it fed parked even with a
//! hosted effect of unknown tail — so the frozen track stops costing CPU. Unfreeze and undo
//! bring everything back in one step.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use wave_engine::*;

const SR: u32 = 48000;
const BLOCK: usize = 256;

/// A plugin instrument: DC of the sounding notes' velocity (as in `plugin_instruments.rs`),
/// counting its live `process` calls (the CPU it costs) and burning some on each when `heavy`.
struct Toy {
    on: Vec<(i32, f32)>,
    calls: Option<Arc<AtomicUsize>>,
    heavy: bool,
}

/// Burns about the time a heavy synth takes on a block (a few µs per frame).
fn burn(n: usize) -> f32 {
    let mut x = 0.0f32;
    for i in 0..n * 64 {
        x = (x + i as f32 * 1e-7).sin();
    }
    x
}

impl Instrument for Toy {
    fn prepare(&mut self, _: f32, _: usize) {}
    fn process(&mut self, events: &[InstEvent], l: &mut [f32], r: &mut [f32], _: &ProcessCtx) {
        if let Some(c) = &self.calls {
            c.fetch_add(1, Relaxed);
        }
        let junk = if self.heavy { burn(l.len()) } else { 0.0 };
        let mut next = 0;
        for i in 0..l.len() {
            while next < events.len() && events[next].offset as usize == i {
                match events[next].msg {
                    InstMsg::NoteOn { vel, id, .. } => self.on.push((id, vel)),
                    InstMsg::NoteOff { id, .. } => self.on.retain(|n| n.0 != id),
                    _ => {}
                }
                next += 1;
            }
            let v = self.on.iter().map(|n| n.1 * 0.5).sum::<f32>() + junk * 0.0;
            l[i] = v;
            r[i] = v;
        }
    }
}

/// A hosted effect that reports no tail (as every VST3 does here): passes audio, counts its live calls.
struct Reverbish {
    calls: Option<Arc<AtomicUsize>>,
}

impl Processor for Reverbish {
    fn prepare(&mut self, _: f32, _: usize) {}
    fn process(&mut self, _: &mut [f32], _: &mut [f32], _: &ProcessCtx) {
        if let Some(c) = &self.calls {
            c.fetch_add(1, Relaxed);
        }
    }
}

#[derive(Default)]
struct Factory {
    inst_calls: Arc<AtomicUsize>,
    fx_calls: Arc<AtomicUsize>,
    live: AtomicUsize,
    released: Mutex<Vec<Id>>,
    heavy: bool,
    /// What the live instrument's editor holds (saved into the channel before it is unloaded).
    state: Mutex<Option<String>>,
}

impl PluginFactory for Factory {
    fn create(&self, _: Id, _: &PluginRef, _: f32, _: usize, live: bool) -> Result<Box<dyn Processor>, String> {
        Ok(Box::new(Reverbish { calls: live.then(|| Arc::clone(&self.fx_calls)) }))
    }
    fn create_instrument(&self, _: Id, _: &PluginRef, _: f32, _: usize, live: bool) -> Result<Box<dyn Instrument>, String> {
        if live {
            self.live.fetch_add(1, Relaxed);
        }
        Ok(Box::new(Toy { on: vec![], calls: live.then(|| Arc::clone(&self.inst_calls)), heavy: self.heavy && live }))
    }
    fn release(&self, id: Id) {
        self.released.lock().unwrap().push(id);
    }
    fn state(&self, _: Id) -> Option<String> {
        self.state.lock().unwrap().clone()
    }
}

fn plugin() -> PluginRef {
    PluginRef {
        format: "vst3".into(),
        path: "C:\\Program Files\\Common Files\\VST3\\Toy.vst3".into(),
        cid: "0011".into(),
        name: "Toy Synth".into(),
        vendor: "Test".into(),
        state: None,
    }
}

fn clip(id: Id, track: u32, start: f64, len: f64, kind: ClipKind, source: Id) -> Clip {
    Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id,
        track,
        start,
        len,
        offset: 0.0,
        kind,
        source,
        muted: false,
        gain: 0.0,
        fade_in: 0.0,
        fade_out: 0.0,
        pan: 0.0,
        norm: false,
        rev: false,
        tune: None,
        stretch: 1.0,
        resample: false,
        stretch_mode: Default::default(),
        stretch_amount: wave_engine::model::STRETCH_AMOUNT,
        follow_tempo: false,
        pitch: 0.0,
        insert: None,
        root: 60,
        group: None,
    }
}

struct Song {
    p: Project,
    synth: Id,
    lead: Id,
    clip: Id,
}

/// Track 0 (insert 1, which holds a hosted effect) plays a plugin synth's pattern from beat 4
/// to 12; track 2 plays a second plugin channel (`lead`) that track 0's pattern also uses.
fn song() -> Song {
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    p.channels.clear();
    p.patterns.clear();
    let synth = p.alloc_id();
    p.channels.push(Channel::new(synth, "Synth", "#9b7cf8", ChannelSrc::Plugin { plugin: plugin() }));
    let lead = p.alloc_id();
    p.channels.push(Channel::new(lead, "Lead", "#9b7cf8", ChannelSrc::Plugin { plugin: plugin() }));
    let fx_id = p.alloc_id();
    let mut fx = catalog::new_fx(fx_id, FxKind::Plugin, 120.0);
    fx.plugin = Some(PluginRef { name: "Reverbish".into(), cid: "0022".into(), ..plugin() });
    p.inserts[1].fx.push(fx);
    let pat = |id: Id, notes: Vec<Note>| Pattern {
        id,
        name: format!("P{id}"),
        color: "#e0a3da".into(),
        len: 8.0,
        min_len: 8.0,
        bar: 4.0,
        notes,
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    let (a, b) = (p.alloc_id(), p.alloc_id());
    p.patterns.push(pat(a, vec![Note::new(synth, 0.0, 8.0, Some(48)), Note::new(lead, 16.0, 4.0, Some(72))]));
    p.patterns.push(pat(b, vec![Note::new(lead, 0.0, 4.0, Some(60))]));
    let clip_id = p.alloc_id();
    p.clips.push(clip(clip_id, 0, 4.0, 8.0, ClipKind::Pat, a));
    let other = p.alloc_id();
    p.clips.push(clip(other, 2, 0.0, 8.0, ClipKind::Pat, b));
    Song { p, synth, lead, clip: clip_id }
}

fn run(rt: &mut Rt, frames: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut out = Vec::with_capacity(frames);
    let mut done = 0;
    while done < frames {
        let n = BLOCK.min(frames - done);
        rt.process(&mut l[..n], &mut r[..n], None);
        out.extend_from_slice(&l[..n]);
        done += n;
    }
    out
}

fn left(x: &[f32]) -> Vec<f32> {
    x.chunks(2).map(|f| f[0]).collect()
}

fn consolidate(e: &Engine, track: u32, from_song_start: bool) -> Result<InPlace, EngineError> {
    e.consolidate_track(track, from_song_start, SR, &AtomicBool::new(false), &mut |_| {})
}

#[test]
fn consolidating_renders_the_track_mutes_it_and_freezes_what_only_it_plays() {
    let s = song();
    let f = Arc::new(Factory::default());
    let e = Engine::new(s.p.clone(), f.clone());
    let before = left(&e.render(0.0, 16.0, 0.0, SR).unwrap());
    let r = consolidate(&e, 0, false).unwrap();
    let p = e.project();
    // a new track right below, named after the track, routed to the master, holding one audio clip
    assert_eq!(r.track, 1);
    let t = &p.tracks[1];
    assert_eq!(t.name, "Track 1 (consolidated)");
    assert_eq!(t.insert, 0);
    let c = p.clips.iter().find(|c| c.id == r.clip_id).unwrap();
    assert_eq!((c.track, c.kind, c.start), (1, ClipKind::Audio, 4.0), "from track start: the first clip's start");
    // the source clip is muted; the synth only it plays is frozen; the lead, also on track 2, is not
    assert!(p.clips.iter().find(|c| c.id == s.clip).unwrap().muted);
    assert!(p.channel(s.synth).unwrap().frozen);
    assert!(!p.channel(s.lead).unwrap().frozen);
    assert_eq!(r.frozen, vec![s.synth]);
    assert_eq!(t.consolidated, Some(Consolidated { track: p.tracks[0].id, clips: vec![s.clip], channels: vec![s.synth] }));
    // and the song sounds the same: the audio plays what the frozen synth played (but for the
    // few ms where the new clip's exposed start is declicked: the synth starts on its first sample)
    let after = left(&e.render(0.0, 16.0, 0.0, SR).unwrap());
    let beat = (60.0 / p.bpm * f64::from(SR)) as usize;
    let edge = |i: usize| (i as isize - 4 * beat as isize).unsigned_abs() < SR as usize / 40;
    let worst = before.iter().zip(&after).enumerate().filter(|(i, _)| !edge(*i)).map(|(_, (a, b))| (a - b).abs()).fold(0f32, f32::max);
    assert!(worst < 1e-3, "the consolidated song differs from the original by {worst}");
    assert!(before.iter().any(|v| v.abs() > 0.2), "the synth was heard");
    // one undo step brings back the clips, the channels and the track list
    assert!(e.undo());
    let back = e.project();
    assert_eq!(back.tracks.len(), s.p.tracks.len());
    assert!(!back.clips.iter().find(|c| c.id == s.clip).unwrap().muted);
    assert!(!back.channel(s.synth).unwrap().frozen);
}

#[test]
fn a_frozen_track_stops_costing_cpu_and_unfreezing_brings_its_instrument_back() {
    let s = song();
    // the lead plays only on track 2 here: track 0's insert is the frozen synth's alone
    let mut p = s.p.clone();
    p.patterns[0].notes.retain(|n| n.ch == s.synth);
    let f = Arc::new(Factory::default());
    let e = Engine::new(p.clone(), f.clone());
    let mut rt = e.create_rt(SR as f32, BLOCK);
    // playing through the synth's note wakes the hosted effect; with no tail reported it then never sleeps
    e.play(4.0);
    run(&mut rt, SR as usize);
    let (i0, x0) = (f.inst_calls.load(Relaxed), f.fx_calls.load(Relaxed));
    assert!(i0 > 0 && x0 > 0, "the plugin synths and the hosted effect run ({i0}, {x0})");
    *f.state.lock().unwrap() = Some("edited".into());
    consolidate(&e, 0, false).unwrap();
    // the frozen synth's instance is gone (its editor's state kept in the channel), the lead's is not
    assert!(f.released.lock().unwrap().contains(&s.synth));
    assert!(!f.released.lock().unwrap().contains(&s.lead));
    assert_eq!(e.project().channel(s.synth).unwrap().plugin().unwrap().state.as_deref(), Some("edited"));
    run(&mut rt, BLOCK * 4);
    let i1 = f.inst_calls.load(Relaxed);
    run(&mut rt, SR as usize);
    let lead_only = f.inst_calls.load(Relaxed) - i1;
    // one instance (the lead) still runs: half the instrument calls of before
    assert_eq!(lead_only, (SR as usize).div_ceil(BLOCK), "only the lead's instance runs");
    // the insert only the frozen track fed parks its hosted effect once it has been quiet 2 s
    run(&mut rt, 3 * SR as usize);
    let x1 = f.fx_calls.load(Relaxed);
    run(&mut rt, SR as usize);
    assert_eq!(f.fx_calls.load(Relaxed), x1, "the frozen track's effect still runs");
    // unfreeze: the clip plays, the synth is loaded again, the consolidated track and its audio go
    let p = e.project();
    let src = p.clips.iter().find(|c| c.track == 1).unwrap().source;
    let live = f.live.load(Relaxed);
    e.unfreeze_track(0).unwrap();
    let p = e.project();
    assert_eq!(p.tracks.len(), s.p.tracks.len());
    assert!(!p.clips.iter().find(|c| c.id == s.clip).unwrap().muted);
    assert!(!p.channel(s.synth).unwrap().frozen);
    assert!(!p.sources.iter().any(|x| x.id == src), "the consolidated audio left with its track");
    assert_eq!(f.live.load(Relaxed), live + 1, "the synth has a live instance again");
    let x2 = f.fx_calls.load(Relaxed);
    e.play(4.0);
    run(&mut rt, SR as usize / 2);
    assert!(f.fx_calls.load(Relaxed) > x2, "the effect is fed again and runs");
    // and it is one undo step
    assert!(e.undo());
    assert!(e.project().channel(s.synth).unwrap().frozen);
    assert_eq!(e.project().tracks.len(), s.p.tracks.len() + 1);
}

/// CPU of a heavy plugin synth, measured: wall time of one second of audio, stopped, before
/// and after its track is consolidated.
#[test]
fn consolidating_a_heavy_synth_saves_its_cpu() {
    let s = song();
    let f = Arc::new(Factory { heavy: true, ..Default::default() });
    let mut p = s.p.clone();
    // only the heavy synth: no lead to share the measurement
    p.clips.retain(|c| c.track == 0);
    for pt in p.patterns.iter_mut() {
        pt.notes.retain(|n| n.ch == s.synth);
    }
    p.channels.retain(|c| c.id == s.synth);
    let e = Engine::new(p, f.clone());
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let time = |rt: &mut Rt| {
        let t = std::time::Instant::now();
        run(rt, SR as usize);
        t.elapsed().as_secs_f64()
    };
    time(&mut rt);
    let before = time(&mut rt);
    consolidate(&e, 0, false).unwrap();
    run(&mut rt, 3 * SR as usize);
    let after = time(&mut rt);
    eprintln!("one second of audio, stopped: {:.2} ms before, {:.2} ms after consolidating", before * 1e3, after * 1e3);
    assert!(after < before * 0.5, "frozen: {after:.4} s vs {before:.4} s");
}

#[test]
fn from_song_start_lines_the_audio_up_with_bar_one() {
    let mut s = song();
    // a name of its own: the file it reads back is not one another test is writing at the same time
    s.p.tracks[0].name = "Song start".into();
    let e = Engine::new(s.p.clone(), Arc::new(Factory::default()));
    let r = consolidate(&e, 0, true).unwrap();
    let p = e.project();
    let c = p.clips.iter().find(|c| c.id == r.clip_id).unwrap();
    assert_eq!(c.start, 0.0);
    assert!(c.len >= 12.0, "it covers the song up to the clip's end: {}", c.len);
    // the first four beats are silence, then the synth
    let src = p.sources.iter().find(|x| x.id == r.source_id).unwrap();
    let a: Vec<f32> = hound::WavReader::open(&src.path).unwrap().samples::<f32>().map(Result::unwrap).collect();
    let beat = (60.0 / p.bpm * f64::from(SR)) as usize;
    assert!(a[..(4 * beat - 64) * 2].iter().all(|v| v.abs() < 1e-6));
    assert!(a[(4 * beat + 64) * 2..(5 * beat) * 2].iter().any(|v| v.abs() > 0.2));
}

#[test]
fn unmuting_a_consolidated_clip_wakes_its_frozen_channel() {
    let s = song();
    let e = Engine::new(s.p.clone(), Arc::new(Factory::default()));
    consolidate(&e, 0, false).unwrap();
    let c = e.project().clips.iter().find(|c| c.id == s.clip).unwrap().clone();
    e.apply(&[Op::PutClips { clips: vec![Clip { muted: false, ..c }] }], false, None).unwrap();
    assert!(!e.project().channel(s.synth).unwrap().frozen, "a clip that plays cannot have a frozen instrument");
    // in the same undo step
    assert!(e.undo());
    assert!(e.project().channel(s.synth).unwrap().frozen);
}

#[test]
fn nothing_to_consolidate_cancel_and_unfreeze_of_a_plain_track_change_nothing() {
    let s = song();
    let e = Engine::new(s.p.clone(), Arc::new(Factory::default()));
    let rev = e.revision();
    let err = consolidate(&e, 3, false).unwrap_err().to_string();
    assert!(err.contains("nothing plays on track 'Track 4'"), "{err}");
    assert!(consolidate(&e, 99, false).is_err());
    // muted and automation clips alone do not count
    let c = e.project().clips.iter().find(|c| c.id == s.clip).unwrap().clone();
    e.apply(&[Op::PutClips { clips: vec![Clip { muted: true, ..c }] }], false, None).unwrap();
    assert!(consolidate(&e, 0, false).is_err());
    e.undo();
    let rev = rev.max(e.revision());
    let cancel = AtomicBool::new(true);
    let err = e.consolidate_track(0, false, SR, &cancel, &mut |_| {}).unwrap_err();
    assert!(matches!(err, EngineError::Cancelled), "{err}");
    assert_eq!(e.revision(), rev, "a cancelled consolidate changes nothing");
    assert!(!e.project().channel(s.synth).unwrap().frozen);
    let err = e.unfreeze_track(0).unwrap_err().to_string();
    assert!(err.contains("was not consolidated"), "{err}");
}

#[test]
fn frozen_channels_round_trip_and_older_projects_have_none() {
    let s = song();
    let e = Engine::new(s.p.clone(), Arc::new(Factory::default()));
    consolidate(&e, 0, false).unwrap();
    let json = serde_json::to_value(e.project()).unwrap();
    let ch = json["channels"].as_array().unwrap().iter().find(|c| c["id"] == s.synth).unwrap();
    assert_eq!(ch["frozen"], true);
    assert!(json["channels"].as_array().unwrap().iter().find(|c| c["id"] == s.lead).unwrap().get("frozen").is_none());
    assert_eq!(json["tracks"][1]["consolidated"]["clips"][0], s.clip);
    assert!(json["tracks"][0].get("consolidated").is_none());
    let back: Project = serde_json::from_value(json).unwrap();
    assert_eq!(back, e.project());
}

#[test]
fn consolidating_a_group_s_first_track_keeps_the_group_whole() {
    let mut s = song();
    // tracks 1 and 2 are sub-tracks of track 0's group
    s.p.tracks[1].grouped = true;
    s.p.tracks[2].grouped = true;
    let e = Engine::new(s.p.clone(), Arc::new(Factory::default()));
    consolidate(&e, 0, false).unwrap();
    let p = e.project();
    assert!(p.tracks[1].name.ends_with("(consolidated)"), "{}", p.tracks[1].name);
    // the rendered track joins the group: the old sub-tracks still belong to track 0
    assert!(p.tracks[1].grouped && p.tracks[2].grouped && p.tracks[3].grouped);
    assert!(!p.tracks[0].grouped);
}
