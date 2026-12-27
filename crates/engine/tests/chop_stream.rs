//! Chop Multi's Stream mode and Purge (chop.md §10 `chop_stream.rs`): a 2 GB synthetic library
//! (generated frames behind a simulated disk, so the test needs neither the disk nor the RAM)
//! plays 32 voices with no underrun at SSD speed; a slow disk gives counted, silent underruns
//! and never stalls the audio thread; streamed playback is bit-identical to in-RAM playback
//! (live and offline); Purge keeps every note the song plays bit-identical, frees the rest and
//! asks for what a new note needs; and refills, underruns, purged notes and a map swapped in
//! under streaming voices never allocate on the audio thread.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use wave_engine::dsp::suite::chop::multi::{self, Plan, Recording};
use wave_engine::dsp::suite::chop::stream::{FrameSource, Stats};
use wave_engine::dsp::suite::chop::{params as cp, Chop, ChopData};
use wave_engine::processor::{InstEvent, InstMsg, Instrument, ProcessCtx};
use wave_engine::StreamMode;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
}

fn note_alloc() {
    let _ = ARMED.try_with(|a| {
        if a.get() {
            ALLOCS.with(|n| n.set(n.get() + 1));
        }
    });
}

struct Counting;
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note_alloc();
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        note_alloc();
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note_alloc();
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static A: Counting = Counting;

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;

/// A generated recording behind a simulated disk: every read waits `latency` plus its bytes at
/// `bytes_per_s` (0: instant), as a drive would.
struct Disk {
    frames: usize,
    channels: u16,
    seed: u32,
    latency: Duration,
    bytes_per_s: f64,
    reads: AtomicU64,
}

impl Disk {
    fn new(frames: usize, channels: u16, seed: u32) -> Self {
        Disk { frames, channels, seed, latency: Duration::ZERO, bytes_per_s: 0.0, reads: AtomicU64::new(0) }
    }

    fn speed(mut self, latency: Duration, bytes_per_s: f64) -> Self {
        self.latency = latency;
        self.bytes_per_s = bytes_per_s;
        self
    }
}

/// Frame `f`, channel `c` of recording `seed`: two triangle waves (exact integers), so any
/// wrong or missing frame shows.
fn value(seed: u32, f: usize, c: usize) -> i16 {
    let p = 97 + (seed as usize * 13) % 300 + c * 7;
    let t = (f % p) as i32 * 2 * 9000 / p as i32 - 9000;
    let q = 2000 + seed as usize * 3;
    let u = (f % q) as i32 * 2 * 3000 / q as i32 - 3000;
    (t.abs() - 4500 + u) as i16
}

impl FrameSource for Disk {
    fn frames(&self) -> usize {
        self.frames
    }
    fn sr(&self) -> u32 {
        48_000
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn read(&self, at: usize, out: &mut [i16]) -> std::io::Result<usize> {
        let ch = self.channels as usize;
        let n = (out.len() / ch).min(self.frames.saturating_sub(at));
        if !self.latency.is_zero() || self.bytes_per_s > 0.0 {
            let xfer = if self.bytes_per_s > 0.0 { (n * ch * 2) as f64 / self.bytes_per_s } else { 0.0 };
            std::thread::sleep(self.latency + Duration::from_secs_f64(xfer));
        }
        self.reads.fetch_add(1, Ordering::Relaxed);
        for f in 0..n {
            for c in 0..ch {
                out[f * ch + c] = value(self.seed, at + f, c);
            }
        }
        Ok(n)
    }
}

fn values() -> Vec<f32> {
    let mut v: Vec<f32> = cp::params().iter().map(|d| d.def as f32).collect();
    v[cp::MODE] = cp::MODE_MULTI as f32;
    v
}

fn chop(bank: wave_engine::keys::KeysBank, info: multi::MultiInfo) -> Chop {
    let mut c = Chop::new();
    c.set_values(&values());
    let _ = c.set_data(ChopData::from_multi(None, bank, info));
    c.prepare(SR, BLOCK);
    c
}

fn build(text: &str, disks: &[Arc<Disk>], plan: &Plan) -> (wave_engine::keys::KeysBank, multi::MultiInfo, Arc<Stats>) {
    let (bank, info) = multi::build_with(text, plan, |id| {
        let d: Arc<dyn FrameSource> = disks.get(id as usize - 1)?.clone();
        Some(Recording::Frames(d))
    })
    .unwrap()
    .unwrap();
    let st = bank.stream_stats().unwrap().clone();
    (bank, info, st)
}

fn plan(stream: StreamMode, offline: bool) -> Plan {
    Plan { stream, keep: None, offline }
}

const CTX: ProcessCtx = ProcessCtx { sample_rate: SR, bpm: 120.0, beat: 0.0, playing: true };

/// Renders `blocks` blocks of `c` (stereo interleaved), events by block; `pace` = how many times
/// real time (0: as fast as it goes). Returns the audio and the longest block's time.
fn run(c: &mut Chop, blocks: usize, events: &dyn Fn(usize) -> Vec<InstEvent>, pace: f64) -> (Vec<f32>, Duration) {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut out = Vec::with_capacity(blocks * BLOCK * 2);
    let t0 = Instant::now();
    let mut worst = Duration::ZERO;
    for b in 0..blocks {
        let evs = events(b);
        l.fill(0.0);
        r.fill(0.0);
        let t = Instant::now();
        c.process(&evs, &mut l, &mut r, &CTX);
        worst = worst.max(t.elapsed());
        for i in 0..BLOCK {
            out.push(l[i]);
            out.push(r[i]);
        }
        if pace > 0.0 {
            let due = t0 + Duration::from_secs_f64((b + 1) as f64 * BLOCK as f64 / SR as f64 / pace);
            if let Some(w) = due.checked_duration_since(Instant::now()) {
                std::thread::sleep(w);
            }
        }
    }
    (out, worst)
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn on(offset: u32, key: u8, vel: f32, id: i32) -> InstEvent {
    InstEvent { offset, msg: InstMsg::NoteOn { key, vel, id, tuning: 0.0 } }
}

fn off(offset: u32, key: u8, id: i32) -> InstEvent {
    InstEvent { offset, msg: InstMsg::NoteOff { key, id } }
}

/// 32 recordings, one per key from C2, some played up to two semitones above their pitch.
fn library_map(n: usize) -> String {
    let mut t = String::from("<global> amp_veltrack=0 ampeg_release=0.05\n");
    for i in 0..n {
        let key = 36 + i;
        t += &format!("<region> sample=src{} lokey={key} hikey={key} pitch_keycenter={}\n", i + 1, key - i % 3);
    }
    t
}

#[test]
fn a_2gb_library_plays_32_voices_with_no_underrun_at_ssd_speed() {
    // 32 stereo recordings of 2^24 frames (5.8 min each): 2 GiB of 16-bit PCM; a drive with
    // 80 µs per read and 1.5 GB/s
    let disks: Vec<Arc<Disk>> = (0..32).map(|i| Arc::new(Disk::new(1 << 24, 2, i + 1).speed(Duration::from_micros(80), 1.5e9))).collect();
    let (bank, info, st) = build(&library_map(32), &disks, &plan(StreamMode::Auto, false));
    assert_eq!(st.full, 2 << 30, "the library is 2 GiB");
    assert_eq!(st.streamed, 32, "Auto streams a library over 500 MB");
    assert!(st.ram < 9 << 20, "RAM holds the heads only: {} bytes", st.ram);
    let mut c = chop(bank, info);
    let blocks = (3.0 * SR) as usize / BLOCK; // 3 s: 1.6 s past the 1.37 s heads
    let notes = |b: usize| if b == 0 { (0..32i32).map(|i| on(i as u32, 36 + i as u8, 0.8, i)).collect() } else { vec![] };
    let (out, _) = run(&mut c, blocks, &notes, 1.0);
    assert_eq!(st.underruns(), 0, "no voice ran dry");
    assert_eq!(st.rings.load(Ordering::Relaxed), 32, "a ring for each streaming voice");
    assert!(st.ram_now() < 12 << 20, "heads and rings: {} bytes", st.ram_now());
    let tail = &out[(2.2 * SR) as usize * 2..];
    assert!(rms(tail) > 0.05, "the streamed part plays: {}", rms(tail));
    assert!(disks.iter().all(|d| d.reads.load(Ordering::Relaxed) > 0), "every voice read from disk");
}

#[test]
fn a_slow_disk_gives_counted_silent_underruns_and_never_a_stall() {
    // 40 ms a read: far slower than 8 voices play
    let disks: Vec<Arc<Disk>> = (0..8).map(|i| Arc::new(Disk::new(1 << 20, 2, i + 1).speed(Duration::from_millis(40), 0.0))).collect();
    let (bank, info, st) = build(&library_map(8), &disks, &plan(StreamMode::On, false));
    assert_eq!(st.streamed, 8);
    let mut c = chop(bank, info);
    let blocks = (3.0 * SR) as usize / BLOCK;
    let notes = |b: usize| if b == 0 { (0..8i32).map(|i| on(i as u32, 36 + i as u8, 0.8, i)).collect() } else { vec![] };
    let (out, worst) = run(&mut c, blocks, &notes, 0.0);
    assert!(out.iter().all(|x| x.is_finite()));
    assert!(worst < Duration::from_millis(10), "the audio thread never waits for the disk: worst block {worst:?}");
    let n = st.underruns();
    assert!(n >= 8, "each voice's dropout is counted: {n}");
    let head = rms(&out[(0.2 * SR) as usize * 2..(1.2 * SR) as usize * 2]);
    let past = rms(&out[(2.0 * SR) as usize * 2..]);
    assert!(head > 0.05, "the heads play from RAM");
    assert!(past < 0.2 * head, "what did not arrive plays silence: {past} against {head}");
}

/// Recordings shorter and longer than a head, mono and stereo; zones with a start offset, a
/// sustain loop past the head (it stays in RAM, the release tail streams), a release sample,
/// pitched notes and two velocity layers.
fn mixed() -> (String, Vec<Arc<Disk>>) {
    let disks = vec![
        Arc::new(Disk::new(300_000, 2, 1)),
        Arc::new(Disk::new(250_000, 1, 2)),
        Arc::new(Disk::new(40_000, 2, 3)),
        Arc::new(Disk::new(400_000, 2, 4)),
        Arc::new(Disk::new(200_000, 2, 5)),
        Arc::new(Disk::new(180_000, 1, 6)),
    ];
    let text = "<global> ampeg_release=0.08\n\
        <region> sample=src1 lokey=48 hikey=59 pitch_keycenter=52 hivel=80\n\
        <region> sample=src4 lokey=48 hikey=59 pitch_keycenter=52 lovel=81\n\
        <region> sample=src2 lokey=60 hikey=67 pitch_keycenter=60 offset=12000\n\
        <region> sample=src3 lokey=68 hikey=71 pitch_keycenter=70\n\
        <region> sample=src5 lokey=72 hikey=79 pitch_keycenter=74 loop_mode=loop_sustain loop_start=70000 loop_end=95999\n\
        <region> sample=src6 lokey=60 hikey=67 trigger=release rt_decay=2\n"
        .to_string();
    (text, disks)
}

/// A phrase over the map: overlapping notes starting and stopping, held long enough to stream.
fn phrase(b: usize) -> Vec<InstEvent> {
    let keys = [50u8, 55, 62, 69, 73, 77, 52, 64];
    let mut v = vec![];
    for (i, &k) in keys.iter().enumerate() {
        let start = i * 90;
        if b == start {
            v.push(on(5 + i as u32, k, if i % 2 == 0 { 0.5 } else { 0.95 }, i as i32));
        }
        if b == start + 1100 {
            v.push(off(17, k, i as i32));
        }
    }
    v
}

#[test]
fn streamed_playback_is_bit_identical_to_ram_playback() {
    let (text, disks) = mixed();
    let (ram_bank, info, ram) = build(&text, &disks, &plan(StreamMode::Off, false));
    assert_eq!((ram.streamed, ram.purged), (0, 0));
    let blocks = 2200; // 5.9 s
    let mut a = chop(ram_bank, info);
    let (want, _) = run(&mut a, blocks, &phrase, 0.0);
    assert!(rms(&want) > 0.01);
    // live: the worker fills the rings while the phrase plays at twice real time
    let (bank, info, st) = build(&text, &disks, &plan(StreamMode::On, false));
    assert_eq!(st.streamed, 5, "every recording longer than its head streams");
    assert!(st.ram * 2 < ram.ram, "streaming holds less: {} against {}", st.ram, ram.ram);
    let mut b = chop(bank, info);
    let (got, _) = run(&mut b, blocks, &phrase, 2.0);
    assert_eq!(st.underruns(), 0, "no underrun at this pace");
    let first = want.iter().zip(&got).position(|(x, y)| x.to_bits() != y.to_bits());
    assert_eq!(first, None, "live streaming differs from RAM at sample {first:?}");
    // offline (a bounce): no worker, as fast as it goes, never drops out
    let (bank, info, st) = build(&text, &disks, &plan(StreamMode::On, true));
    let mut c = chop(bank, info);
    let (got, _) = run(&mut c, blocks, &phrase, 0.0);
    assert_eq!(st.underruns(), 0);
    assert!(want.iter().zip(&got).all(|(x, y)| x.to_bits() == y.to_bits()), "offline streaming is bit-identical");
}

#[test]
fn the_default_plan_plays_exactly_as_the_ram_map() {
    // what old projects hold (Stream Auto, no Purge) on a small map: everything in RAM, the
    // same sound as the plain build
    let (text, disks) = mixed();
    let (a, ia, sa) = build(&text, &disks, &plan(StreamMode::Auto, false));
    assert_eq!(sa.streamed, 0, "a small map stays in RAM");
    let (b, ib, _) = build(&text, &disks, &plan(StreamMode::Off, false));
    let (x, _) = run(&mut chop(a, ia), 900, &phrase, 0.0);
    let (y, _) = run(&mut chop(b, ib), 900, &phrase, 0.0);
    assert!(x.iter().zip(&y).all(|(p, q)| p.to_bits() == q.to_bits()));
    let m = wave_engine::ChopMulti { sfz: text.clone(), ..Default::default() };
    let j = serde_json::to_string(&m).unwrap();
    assert!(!j.contains("stream") && !j.contains("purge"), "an old map saves as it did: {j}");
    let back: wave_engine::ChopMulti = serde_json::from_str(r#"{"sfz":"<region> sample=src1"}"#).unwrap();
    assert_eq!((back.stream, back.purge), (StreamMode::Auto, false));
}

/// Twelve recordings on twelve keys from C4, a release sample on C4 and two layers on E4.
fn twelve() -> (String, Vec<Arc<Disk>>) {
    let disks: Vec<Arc<Disk>> = (0..14).map(|i| Arc::new(Disk::new(60_000 + i as usize * 5000, 2, i + 1))).collect();
    let mut t = String::from("<global> ampeg_release=0.05\n");
    for i in 0..12usize {
        let key = 60 + i;
        if key == 64 {
            t += "<region> sample=src5 lokey=64 hikey=64 pitch_keycenter=64 hivel=63\n<region> sample=src13 lokey=64 hikey=64 pitch_keycenter=64 lovel=64\n";
        } else {
            t += &format!("<region> sample=src{} lokey={key} hikey={key} pitch_keycenter={key}\n", i + 1);
        }
    }
    t += "<region> sample=src14 lokey=60 hikey=60 trigger=release\n";
    (t, disks)
}

#[test]
fn purge_keeps_every_note_the_song_plays_and_frees_the_rest() {
    let (text, disks) = twelve();
    let mut keep = Box::new([false; 128]);
    keep[60] = true;
    keep[64] = true;
    let full_plan = plan(StreamMode::Off, false);
    let purge_plan = Plan { keep: Some(keep.clone()), ..plan(StreamMode::Off, false) };
    let (fb, fi, fs) = build(&text, &disks, &full_plan);
    let (pb, pi, ps) = build(&text, &disks, &purge_plan);
    assert_eq!(fs.purged, 0);
    assert_eq!(ps.purged, 10, "C4, its release sample and both E4 layers stay: 4 of 14");
    assert!(ps.ram * 3 < fs.ram, "purged holds far less: {} against {}", ps.ram, fs.ram);
    // the song: C4 and E4, soft and hard
    let song = |b: usize| match b {
        0 => vec![on(3, 60, 0.4, 1), on(9, 64, 0.3, 2)],
        200 => vec![off(0, 60, 1), on(40, 64, 0.9, 3)],
        400 => vec![off(2, 64, 2), off(5, 64, 3), on(7, 60, 1.0, 4)],
        700 => vec![off(1, 60, 4)],
        _ => vec![],
    };
    let mut a = chop(fb, fi);
    let mut b = chop(pb, pi);
    let (x, _) = run(&mut a, 900, &song, 0.0);
    let (y, _) = run(&mut b, 900, &song, 0.0);
    assert!(rms(&x) > 0.01);
    assert!(x.iter().zip(&y).all(|(p, q)| p.to_bits() == q.to_bits()), "every note the song plays is untouched");
    // a new note on a purged key: silence now, and the key is asked for (once C4's release
    // sample has rung out)
    run(&mut b, 1200, &|_| vec![], 0.0);
    assert_eq!(ps.take_wanted(), [0, 0]);
    let new = |b: usize| if b == 0 { vec![on(0, 67, 0.8, 9)] } else { vec![] };
    let (z, _) = run(&mut b, 100, &new, 0.0);
    assert!(z.iter().all(|v| *v == 0.0), "a purged recording sounds nothing");
    let w = ps.take_wanted();
    assert_eq!(w, [0, 1 << (67 - 64)], "G4 is asked for");
    // loaded with the song's keys: it plays as the full map plays it
    keep[67] = true;
    let (pb, pi, ps2) = build(&text, &disks, &Plan { keep: Some(keep), ..plan(StreamMode::Off, false) });
    assert_eq!(ps2.purged, 9);
    let (z, _) = run(&mut chop(pb, pi), 300, &new, 0.0);
    let (fb, fi, _) = build(&text, &disks, &full_plan);
    let (zf, _) = run(&mut chop(fb, fi), 300, &new, 0.0);
    assert!(rms(&z) > 0.01 && z.iter().zip(&zf).all(|(p, q)| p.to_bits() == q.to_bits()));
}

#[test]
fn refills_underruns_purged_notes_and_a_swapped_map_never_allocate() {
    // a disk that keeps up only partly (refills and underruns both happen), Purge on one key
    let (text, _) = mixed();
    let disks: Vec<Arc<Disk>> =
        mixed().1.into_iter().map(|d| Arc::new(Disk::new(d.frames, d.channels, d.seed).speed(Duration::from_millis(8), 0.0))).collect();
    let mut keep = Box::new([true; 128]);
    keep[68..=71].fill(false); // the short recording on G#4..B4: purged
    let p = Plan { keep: Some(keep), ..plan(StreamMode::On, false) };
    let (bank, info, st) = build(&text, &disks, &p);
    assert_eq!(st.purged, 1);
    let mut c = chop(bank, info);
    let (bank2, info2, st2) = build(&text, &disks, &p);
    let mut spare = Some(Box::new(ChopData::from_multi(None, bank2, info2)) as Box<dyn std::any::Any + Send>);
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut back = None;
    let events: Vec<Vec<InstEvent>> = (0..2600)
        .map(|b| {
            let mut evs = phrase(b % 1300);
            if b % 300 == 150 {
                evs.push(on(60, 70, 0.7, 99));
            }
            evs
        })
        .collect();
    ARMED.with(|a| a.set(true));
    for (b, evs) in events.iter().enumerate() {
        if b == 1500 {
            // a new map under streaming voices: they rebind to its rings where they are
            back = c.swap_data(spare.take().unwrap());
        }
        c.process(evs, &mut l, &mut r, &CTX);
        if b % 4 == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    ARMED.with(|a| a.set(false));
    assert!(back.is_some());
    assert_eq!(ALLOCS.with(|n| n.get()), 0, "no allocation while streaming, refilling, dropping out or purging");
    assert!(st.underruns() + st2.underruns() > 0, "the slow disk did drop out (the underrun path ran)");
    assert!(st.take_wanted()[1] & 1 << (70 - 64) != 0, "the purged key was asked for");
    drop(back);
}

// ------------------------------------------------------------------ in the studio

mod studio {
    use super::*;
    use wave_engine::dsp::suite::cstudio;
    use wave_engine::*;

    const CH: Id = 4100;

    /// A library imported as files (as an imported SFZ arrives): ten 4 s recordings, five keys
    /// from C3 with two velocity layers each, mapped as a Chop Multi on a sampler channel that
    /// plays C4 and F#4.
    fn song(dir: &std::path::Path) -> (Arc<Engine>, Vec<Id>) {
        let mut p = Project::empty();
        p.bpm = 120.0;
        p.inserts[0].fx.clear();
        let e = Engine::new(p, Arc::new(NoPlugins));
        let roots = [48u8, 54, 60, 66, 72];
        let mut files = vec![];
        for (i, &root) in roots.iter().enumerate() {
            for layer in 0..2 {
                let f = 440.0 * 2f32.powf((root as f32 - 69.0) / 12.0);
                let g = if layer == 0 { 0.2 } else { 0.5 };
                let d: Vec<f32> = (0..192_000)
                    .flat_map(|n| {
                        let t = n as f32 / 48_000.0;
                        let y = g * (std::f32::consts::TAU * f * t).sin() * (-0.4 * t).exp();
                        [y, if i % 2 == 0 { y } else { 0.8 * y }]
                    })
                    .collect();
                let path = dir.join(format!("lib-{root}-{layer}.wav"));
                wave_engine::sources::write_wav(&path, &d, 48_000).unwrap();
                files.push(path);
            }
        }
        let (ids, _, errs) = e.import_audio(&files, None).unwrap();
        assert!(errs.is_empty() && ids.len() == 10);
        let mut sfz = String::from("<global> amp_veltrack=0 ampeg_release=0.2\n");
        for (i, &root) in roots.iter().enumerate() {
            sfz += &format!("<group> lokey={} hikey={} pitch_keycenter={root}\n", root - 2, root + 3);
            sfz += &format!("<region> sample=src{} hivel=63\n<region> sample=src{} lovel=64\n", ids[2 * i], ids[2 * i + 1]);
        }
        let mut c = Channel::sampler(CH, "Library", "#f2c14e", ids[4]);
        if let ChannelSrc::Sample { chop, .. } = &mut c.src {
            *chop = Some(ChopState {
                params: [("mode".to_string(), cp::MODE_MULTI as f64)].into_iter().collect(),
                multi: Some(Box::new(ChopMulti { sfz, ..Default::default() })),
                ..Default::default()
            });
        }
        let n = |step, len, key| Note::new(CH, step, len, Some(key));
        let pattern = Pattern {
            id: 1,
            name: "P".into(),
            color: "#e0a3da".into(),
            len: 16.0,
            min_len: 16.0,
            bar: 4.0,
            notes: vec![n(0.0, 24.0, 60), n(32.0, 24.0, 66)],
            swing: 0.0,
            channel_loops: Default::default(),
            channel_rates: Default::default(),
            channel_loop_modes: Default::default(),
            cc: Vec::new(),
            feel: Default::default(),
        };
        let clip = Clip {
            warp: Vec::new(),
            polarity: false,
            swap_stereo: false,
            id: 2,
            track: 0,
            start: 0.0,
            len: 16.0,
            offset: 0.0,
            kind: ClipKind::Pat,
            source: 1,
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
        };
        e.apply(&[Op::PutChannel { channel: c, index: None }, Op::PutPattern { pattern }, Op::PutClips { clips: vec![clip] }], false, None)
            .unwrap();
        (e, ids)
    }

    fn set_map(e: &Engine, id: Id, stream: StreamMode, purge: bool) {
        let mut c = e.project().channel(id).unwrap().clone();
        if let ChannelSrc::Sample { chop: Some(v), .. } = &mut c.src {
            let m = v.multi.as_deref_mut().unwrap();
            (m.stream, m.purge) = (stream, purge);
        }
        e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
    }

    fn render(e: &Engine) -> Vec<f32> {
        e.render(0.0, 16.0, 0.5, 48_000).unwrap()
    }

    fn same(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
    }

    /// Waits (driving the audio thread) until `f` holds, up to 10 s.
    fn until(rt: &mut Rt, f: impl Fn() -> bool) -> bool {
        let (mut l, mut r) = (vec![0f32; 256], vec![0f32; 256]);
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(10) {
            if f() {
                return true;
            }
            for _ in 0..4 {
                rt.process(&mut l, &mut r, None);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        f()
    }

    #[test]
    fn a_map_streams_purges_and_opens_from_its_stream_files() {
        let cache = std::env::temp_dir().join(format!("chop-stream-cache-{}", std::process::id()));
        std::env::set_var("WAVE_STREAM_CACHE", &cache);
        let dir = std::env::temp_dir().join(format!("chop-stream-song-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (e, _) = song(&dir);
        let id = CH;
        let base = render(&e);
        assert!(rms(&base) > 0.01);
        // Stream On and Purge: the bounce sounds exactly the same
        set_map(&e, id, StreamMode::On, true);
        assert!(same(&render(&e), &base), "Stream On and Purge change no note the song plays");
        // saved and opened: the takes open as their stream files (but the channel's own recording)
        let path = dir.join("p.synkopa");
        e.save(&path).unwrap();
        e.open(&path).unwrap();
        let m = cstudio::chop_state(e.project().channel(id).unwrap()).unwrap().multi.clone().unwrap();
        assert_eq!((m.stream, m.purge), (StreamMode::On, true), "Stream and Purge save with the project");
        let opened = render(&e);
        assert!(opened.iter().zip(&base).all(|(a, b)| (a - b).abs() < 1e-6), "the same sound after save and open");
        set_map(&e, id, StreamMode::Off, false);
        assert!(same(&render(&e), &opened), "the bounce read from the stream files is the in-RAM sound");
        set_map(&e, id, StreamMode::On, true);
        assert!(std::fs::read_dir(&cache).unwrap().count() >= 9, "the takes have stream files");
        // live: what the map holds, as Chop's Multi page shows it
        let mut rt = e.create_rt(48_000.0, 256);
        assert!(until(&mut rt, || e.chop_memory(id).is_some()));
        let mem = e.chop_memory(id).unwrap();
        assert_eq!((mem.samples, mem.on_disk), (10, 9), "every recording but the channel's own is on disk: {mem:?}");
        assert_eq!(mem.purged, 6, "C4 and F#4 keep their zones' two layers each: {mem:?}");
        assert!(mem.streamed > 0 && mem.disk > 0 && mem.ram < mem.full, "{mem:?}");
        // a live note on a purged key: Purge loads what it reaches
        e.typing_note(id, 72, 0.8, true);
        assert!(until(&mut rt, || e.chop_memory(id).is_some_and(|m| m.purged == 4)), "C5's layers load: {:?}", e.chop_memory(id));
        e.typing_note(id, 72, 0.8, false);
        // Purge again: back to the song's notes
        e.chop_purge(id).unwrap();
        assert!(until(&mut rt, || e.chop_memory(id).is_some_and(|m| m.purged == 6)));
        set_map(&e, id, StreamMode::Off, false);
        assert!(until(&mut rt, || e.chop_memory(id).is_some_and(|m| m.purged == 0 && m.streamed == 0)));
        assert!(e.chop_purge(id).is_err(), "Purge again needs Purge on");
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(cache);
    }
}

/// chop.md §9: Multi piano-size, 24 voices, crossfades, release samples, Stream: at most 70 µs a
/// 128-sample block at 48 kHz on one Apple Silicon core (+25 % here, as §10's bench allows).
#[test]
#[ignore = "timing: run with --release"]
fn multi_24_streamed_voices_fit_the_cpu_budget() {
    let disks: Vec<Arc<Disk>> = (0..36).map(|i| Arc::new(Disk::new(480_000, 2, i + 1))).collect();
    let mut t = String::from("<global> ampeg_release=0.3\n");
    for k in 0..12u32 {
        let key = 48 + k;
        // two velocity layers crossfading over the middle, and a release sample
        t += &format!(
            "<region> sample=src{} key={key} xfout_lovel=40 xfout_hivel=90\n<region> sample=src{} key={key} xfin_lovel=40 xfin_hivel=90\n\
             <region> sample=src{} key={key} trigger=release\n",
            k + 1,
            k + 13,
            k + 25
        );
    }
    let time = |mode: StreamMode| {
        let (bank, info, st) = build(&t, &disks, &plan(mode, false));
        let mut c = chop(bank, info);
        let blocks = (4.0 * SR) as usize / BLOCK;
        let notes = |b: usize| match b {
            0 => (0..12i32).map(|k| on(k as u32, 48 + k as u8, 0.6, k)).collect(),
            b if b == blocks - 200 => (0..12i32).map(|k| off(k as u32, 48 + k as u8, k)).collect(),
            _ => vec![],
        };
        let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
        let (mut sum, mut n, mut worst) = (Duration::ZERO, 0u32, Duration::ZERO);
        let t0 = Instant::now();
        for b in 0..blocks {
            let evs = notes(b);
            let at = Instant::now();
            c.process(&evs, &mut l, &mut r, &CTX);
            let dt = at.elapsed();
            if b as f32 * BLOCK as f32 / SR > 1.5 {
                sum += dt;
                n += 1;
                worst = worst.max(dt);
            }
            let due = t0 + Duration::from_secs_f64((b + 1) as f64 * BLOCK as f64 / SR as f64);
            if let Some(w) = due.checked_duration_since(Instant::now()) {
                std::thread::sleep(w);
            }
        }
        (sum / n.max(1), worst, st)
    };
    let (ram, _, _) = time(StreamMode::Off);
    let (mean, worst, st) = time(StreamMode::On);
    assert_eq!(st.streamed, 36);
    eprintln!("24 voices, crossfades, release samples: in RAM {ram:?} a block; streamed {mean:?} (worst {worst:?})");
    assert_eq!(st.underruns(), 0);
    assert!(mean <= Duration::from_micros(88), "{mean:?} a block (ceiling 70 µs + 25 %)");
}
