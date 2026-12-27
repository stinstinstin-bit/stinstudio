//! Chop Multi's parts with their own outputs (design §4 "Multitimbral parts with their own
//! outputs"), end to end through the studio: a part routed to its own mixer insert plays there
//! (and only there), the outputs add up to the single-output mix when every part is on Main,
//! the route saves, opens and undoes, a removed insert sends its part back to Main, a missing
//! insert is refused, delay compensation holds with a look-ahead effect on a part's insert, a
//! song bounce and an export-in-place hear it, and the audio callback never allocates for it.
//! Notes carry their MIDI channel (`Note::mch`): a pattern's notes pick Chop's parts by it in
//! playback and in a bounce, a recorded take keeps the device's channel, and it saves, opens
//! and undoes.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use wave_engine::dsp::suite::chop::parts::{self, Parts};
use wave_engine::dsp::suite::chop::{params as cp, Chop, ChopData};
use wave_engine::dsp::suite::cstudio;
use wave_engine::midi::MidiMsg;
use wave_engine::plug::PlugInst;
use wave_engine::processor::{ProcessCtx, MAX_AUX_OUTS};
use wave_engine::sources::Audio;
use wave_engine::*;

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

const SR: u32 = 44100;
const CH: Id = 9200;
/// The channel's own insert and the part's own output.
const MAIN_INS: Id = 9300;
const PART_INS: Id = 9301;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("stin-chop-outs-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::env::set_var("WAVE_STREAM_CACHE", std::env::temp_dir().join(format!("stin-chop-outs-cache-{}", std::process::id())));
    d
}

fn hz(key: f32) -> f32 {
    440.0 * 2f32.powf((key - 69.0) / 12.0)
}

fn wav(path: &Path, f: f32, secs: f32, amp: f32) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let spec = hound::WavSpec { channels: 1, sample_rate: SR, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for i in 0..(secs * SR as f32) as usize {
        let t = i as f32 / SR as f32;
        w.write_sample((amp * 32767.0 * (std::f32::consts::TAU * f * t).sin() * (-0.3 * t).exp()) as i16).unwrap();
    }
    w.finalize().unwrap();
}

/// Two recordings: a low tone (C3) and a high one (C5).
fn sfz(d: &Path) -> PathBuf {
    wav(&d.join("S/low.wav"), hz(48.0), 2.0, 0.5);
    wav(&d.join("S/high.wav"), hz(72.0), 2.0, 0.5);
    std::fs::write(
        d.join("Two.sfz"),
        "<control> default_path=S/\n<global> ampeg_release=0.1\n\
         <region> sample=low.wav lokey=36 hikey=54 pitch_keycenter=48\n\
         <region> sample=high.wav lokey=67 hikey=90 pitch_keycenter=72\n",
    )
    .unwrap();
    d.join("Two.sfz")
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn close(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).fold(0f32, |m, (x, y)| m.max((x - y).abs()))
}

fn engine() -> Arc<Engine> {
    let mut p = Project::empty();
    p.bpm = 120.0;
    p.inserts[0].fx.clear();
    let unity = p.inserts[0].clone();
    for (id, name) in [(MAIN_INS, "Chop"), (PART_INS, "Part 2")] {
        p.inserts.push(model::Insert { id, name: name.into(), fx: vec![], sends: vec![], master: true, ..unity.clone() });
    }
    Engine::new(p, Arc::new(NoPlugins))
}

fn pattern() -> Pattern {
    // C3 (part 1) at beat 0, C5 (part 2) at beat 2, a beat each
    let n = |step: f32, key: u8| Note::new(CH, step, 4.0, Some(key));
    Pattern {
        id: 8200,
        name: "P".into(),
        color: "#e0a3da".into(),
        len: 16.0,
        min_len: 16.0,
        bar: 4.0,
        notes: vec![n(0.0, 48), n(8.0, 72)],
        swing: 0.0,
        channel_loops: Default::default(),
        channel_rates: Default::default(),
        channel_loop_modes: Default::default(),
        cc: Vec::new(),
        feel: Default::default(),
    }
}

fn clip() -> Clip {
    Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: 8201,
        track: 0,
        start: 0.0,
        len: 8.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: 8200,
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

/// The import on a channel routed to its own insert, its map split into two parts (part 1 the
/// low zone, part 2 the high one), playing the pattern.
fn song(d: &Path) -> Arc<Engine> {
    song_with(d, pattern())
}

fn song_with(d: &Path, pat: Pattern) -> Arc<Engine> {
    let e = engine();
    let r = e.chop_import(&sfz(d), None).unwrap();
    let mut c = Channel::sampler(CH, &r.name, &r.color, r.source_id);
    c.root = r.root;
    c.insert = Some(MAIN_INS);
    let mut v = r.chop.clone();
    let m = v.multi.as_deref_mut().unwrap();
    let lines: Vec<String> = m.sfz.lines().map(str::to_string).collect();
    let (high, rest): (Vec<String>, Vec<String>) = lines.into_iter().partition(|l| l.contains("lokey=67"));
    assert_eq!(high.len(), 1, "{}", m.sfz);
    m.sfz = rest.join("\n") + "\n";
    m.parts = vec![ChopPart { set: ChopPartSet::default(), sfz: high.join("\n") + "\n" }];
    if let ChannelSrc::Sample { chop, .. } = &mut c.src {
        *chop = Some(v);
    }
    e.apply(
        &[Op::PutChannel { channel: c, index: None }, Op::PutPattern { pattern: pat }, Op::PutClips { clips: vec![clip()] }],
        false,
        None,
    )
    .unwrap();
    assert!(cstudio::full(e.project().channel(CH).unwrap()).is_some());
    e
}

fn multi_of(e: &Engine) -> ChopMulti {
    *cstudio::chop_state(e.project().channel(CH).unwrap()).unwrap().multi.clone().unwrap()
}

/// Part 2's own output set to `out`, as one edit.
fn route(e: &Engine, out: Option<Id>) -> Result<(), String> {
    let mut c = e.project().channel(CH).unwrap().clone();
    if let ChannelSrc::Sample { chop: Some(v), .. } = &mut c.src {
        v.multi.as_deref_mut().unwrap().parts[0].set.out = out;
    }
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).map(|_| ()).map_err(|e| e.to_string())
}

fn mix(e: &Engine) -> Vec<f32> {
    let out = e.render(0.0, 8.0, 0.5, 48000).unwrap();
    assert!(out.iter().all(|x| x.is_finite() && x.abs() < 4.0));
    out
}

fn stem(e: &Engine, ins: Id) -> Vec<f32> {
    e.render_stem(ins, 0.0, 8.0, 0.5, 48000, &AtomicBool::new(false)).unwrap()
}

/// Note `i`'s sound (beats 2i + 0.25 .. 2i + 0.75 at 120 BPM, interleaved stereo).
fn note(out: &[f32], i: usize) -> &[f32] {
    let at = |beat: f64| 2 * (beat * 0.5 * 48000.0) as usize;
    &out[at(2.0 * i as f64 + 0.25)..at(2.0 * i as f64 + 0.75)]
}

/// The first frame from `from` (frames) where the left channel passes `thr`.
fn onset(out: &[f32], from: usize, thr: f32) -> usize {
    (from..out.len() / 2).find(|&i| out[2 * i].abs() > thr).expect("a sound")
}

#[test]
fn a_part_plays_on_its_own_insert_and_the_outputs_add_up_to_the_single_mix() {
    let d = dir("route");
    let e = song(&d);
    let single = mix(&e);
    assert!(rms(note(&single, 0)) > 0.01 && rms(note(&single, 1)) > 0.01, "both parts sound on Main");
    // on Main the part's insert hears nothing, the channel's insert both notes
    assert!(rms(&stem(&e, PART_INS)) < 1e-6);
    // part 2 to its own insert (one undo step)
    route(&e, Some(PART_INS)).unwrap();
    let split = mix(&e);
    assert!(close(&split, &single) < 1e-5, "the outputs add up to the single-output mix ({})", close(&split, &single));
    let (own, main) = (stem(&e, PART_INS), stem(&e, MAIN_INS));
    assert!(rms(note(&own, 1)) > 0.01 && rms(note(&own, 0)) < 1e-6, "part 2 plays on its own insert, part 1 does not");
    assert!(rms(note(&main, 0)) > 0.01 && rms(note(&main, 1)) < 1e-6, "the channel's insert keeps part 1 only");
    // its insert's fader reaches only it
    let mut m = e.project().insert(PART_INS).unwrap().clone();
    m.muted = true;
    e.apply(&[Op::PutInsert { insert: m }], false, None).unwrap();
    let quiet = mix(&e);
    assert!(rms(note(&quiet, 1)) < 1e-6 && close(note(&quiet, 0), note(&single, 0)) < 1e-5, "muting the part's insert mutes only it");
    assert!(e.undo());
    // save and open: the route and the sound
    let p = d.join("song.synkopa");
    e.save(&p).unwrap();
    e.open(&p).unwrap();
    assert_eq!(multi_of(&e).parts[0].set.out, Some(PART_INS), "the part's output saves with the project");
    assert!(close(&stem(&e, PART_INS), &own) < 1e-6, "and plays there after opening");
    // undo the route: Main again
    route(&e, None).unwrap();
    assert!(rms(&stem(&e, PART_INS)) < 1e-6);
    assert!(e.undo());
    assert!(close(&stem(&e, PART_INS), &own) < 1e-6, "undo brings the route back");
    // a Multi without own outputs writes nothing new
    route(&e, None).unwrap();
    let json = serde_json::to_string(&e.project()).unwrap();
    assert!(!json.contains("\"out\""), "no `out` key for a part on Main");
}

#[test]
fn a_missing_insert_is_refused_and_a_removed_one_sends_its_part_back_to_main() {
    let d = dir("remove");
    let e = song(&d);
    let single = mix(&e);
    assert!(route(&e, Some(77_777)).is_err(), "a part cannot play into an insert that is not there");
    route(&e, Some(PART_INS)).unwrap();
    e.apply(&[Op::RemoveInsert { id: PART_INS }], false, None).unwrap();
    assert_eq!(multi_of(&e).parts[0].set.out, None, "the part plays on Main again");
    assert!(close(&mix(&e), &single) < 1e-5, "and the mix is the single-output one");
    assert!(e.undo(), "undo brings the insert and the route back");
    assert_eq!(multi_of(&e).parts[0].set.out, Some(PART_INS));
    assert!(rms(note(&stem(&e, PART_INS), 1)) > 0.01);
}

#[test]
fn delay_compensation_holds_with_a_look_ahead_effect_on_the_parts_insert() {
    let d = dir("pdc");
    let e = song(&d);
    route(&e, Some(PART_INS)).unwrap();
    let before = mix(&e);
    let from = 2 * 48000 / 2; // beat 2
    let (t0, t1) = (onset(&before, 0, 1e-3), onset(&before, from, 1e-3));
    e.apply(&[Op::PutFx { insert_id: PART_INS, fx: catalog::new_fx(9401, FxKind::Limit, 120.0), index: None }], false, None).unwrap();
    assert!(wave_engine::engine::playback_latency(&e.project(), 48000.0) > 0, "the limiter looks ahead");
    let after = mix(&e);
    assert_eq!(onset(&after, 0, 1e-3), t0, "part 1 (Main) stays where it was");
    assert!(onset(&after, from, 1e-3).abs_diff(t1) <= 2, "part 2 through the look-ahead insert is compensated");
}

#[test]
fn an_export_in_place_hears_the_part_on_its_own_insert() {
    let d = dir("inplace");
    let e = song(&d);
    route(&e, Some(PART_INS)).unwrap();
    // the part's insert with a different fader: an export in place renders through it
    let mut m = e.project().insert(PART_INS).unwrap().clone();
    m.vol *= 0.5;
    e.apply(&[Op::PutInsert { insert: m }], false, None).unwrap();
    let song_mix = mix(&e);
    let (n0, n1) = (rms(note(&song_mix, 0)), rms(note(&song_mix, 1)));
    let ip = e.export_in_place(&[8201], None, 48000, &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert!(e.project().clips.iter().find(|x| x.id == 8201).unwrap().muted, "the pattern clip is muted");
    assert!(e.project().clips.iter().any(|x| x.id == ip.clip_id));
    // what plays now is the rendered audio: part 2 at its insert's level, part 1 at its own
    let now = mix(&e);
    assert!((rms(note(&now, 1)) - n1).abs() < 0.1 * n1, "part 2 through its own insert ({} vs {n1})", rms(note(&now, 1)));
    assert!((rms(note(&now, 0)) - n0).abs() < 0.1 * n0, "part 1 through the channel's ({} vs {n0})", rms(note(&now, 0)));
}

// ------------------------------------------------------------------- the audio callback

fn tone(f: f32, secs: f32) -> Arc<Audio> {
    let n = (secs * 48000.0) as usize;
    let d = (0..n).flat_map(|i| [0.4 * (std::f32::consts::TAU * f * i as f32 / 48000.0).sin(); 2]).collect();
    Arc::new(Audio::from_stereo(d, 48000, 2))
}

fn zone(src: u64) -> String {
    format!("<region> sample=src{src} pitch_keycenter=60 loop_mode=loop_continuous loop_start=0 loop_end=47999\n")
}

#[test]
fn own_outputs_render_and_route_without_allocating() {
    let a: std::collections::HashMap<u64, Arc<Audio>> = (1..=4u64).map(|id| (id, tone(110.0 * id as f32, 1.0))).collect();
    let mut m = ChopMulti { sfz: zone(1), ..Default::default() };
    for id in 2..=4 {
        m.parts.push(ChopPart { set: ChopPartSet { out: (id % 2 == 0).then_some(PART_INS), ..Default::default() }, sfz: zone(id) });
    }
    let built = parts::build(&m, |id| a.get(&id).cloned()).unwrap().unwrap();
    let mut chop = Chop::new();
    let mut v = vec![0f32; cp::COUNT];
    wave_engine::dsp::suite::kit::defaults_into(cp::params(), &mut v);
    v[cp::MODE] = cp::MODE_MULTI as f32;
    chop.set_values(&v);
    chop.set_data(ChopData::from_parts(None, built, Parts::of(&m)));
    chop.prepare(48000.0, 512);
    let mut bank = wave_engine::plug::PlugBank::default();
    assert!(bank.add(Box::new(PlugInst::new(CH, Box::new(chop), 512))).is_none());
    // the other parts' settings flipped (own outputs on and off) on the way, made off the thread
    let mut flip = m.clone();
    for p in flip.parts.iter_mut() {
        p.set.out = if p.set.out.is_some() { None } else { Some(PART_INS) };
    }
    let swaps: Vec<_> = (0..4).map(|i| Box::new(Parts::of(if i % 2 == 0 { &flip } else { &m }))).collect();
    let mut swaps = swaps.into_iter();
    let ctx = ProcessCtx { sample_rate: 48000.0, bpm: 120.0, beat: 0.0, playing: true };
    let mut seen = [0f32; 1 + MAX_AUX_OUTS];
    let mut olds = Vec::with_capacity(8);
    ARMED.with(|x| x.set(true));
    for b in 0..200 {
        if b % 20 == 0 {
            bank.get(CH).unwrap().key_down(60, 0.8, wave_engine::synth::Dest::Insert(0));
        }
        if b % 20 == 10 {
            bank.key_up(CH, 60);
        }
        if b % 50 == 25 {
            if let Some(p) = swaps.next() {
                if let Some(old) = bank.swap_data(CH, p) {
                    olds.push(old);
                }
            }
        }
        bank.get(CH).unwrap().process_outs(256, &ctx, 1.0, 1.0, |out, _, l, _| {
            seen[out] = seen[out].max(l.iter().fold(0f32, |m, x| m.max(x.abs())));
        });
    }
    ARMED.with(|x| x.set(false));
    assert_eq!(ALLOCS.with(|n| n.get()), 0, "the audio callback allocated");
    drop(olds);
    assert!(seen[0] > 0.01, "Main plays part 1 (and the parts on Main)");
    assert!(seen[2] > 0.01 && seen[4] > 0.01, "parts 2 and 4 play on their own outputs");
    assert!(seen[3] > 0.01, "part 3 played on its own output after the flip");
}

// ------------------------------------------------------------------- notes' MIDI channels

/// Both parts take every key; part 1 answers MIDI channel 1, part 2 channel 2 (on its own
/// insert, so each note's part shows on its stem). Two notes on one key: channel 1, then 2.
fn by_channel(d: &Path) -> Arc<Engine> {
    let mut pat = pattern();
    pat.notes = vec![Note::new(CH, 0.0, 4.0, Some(60)), Note { mch: 1, ..Note::new(CH, 8.0, 4.0, Some(60)) }];
    let e = song_with(d, pat);
    let mut c = e.project().channel(CH).unwrap().clone();
    if let ChannelSrc::Sample { chop: Some(v), .. } = &mut c.src {
        let m = v.multi.as_deref_mut().unwrap();
        let wide = |t: &str| t.replace("lokey=36 hikey=54", "lokey=0 hikey=127").replace("lokey=67 hikey=90", "lokey=0 hikey=127");
        m.sfz = wide(&m.sfz);
        m.part.chan = 1;
        m.parts[0].sfz = wide(&m.parts[0].sfz);
        m.parts[0].set.chan = 2;
        m.parts[0].set.out = Some(PART_INS);
    }
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
    e
}

#[test]
fn pattern_notes_pick_chops_parts_by_their_midi_channel_in_playback_and_bounces() {
    let d = dir("mch");
    let e = by_channel(&d);
    let (own, main) = (stem(&e, PART_INS), stem(&e, MAIN_INS));
    assert!(rms(note(&main, 0)) > 0.01 && rms(note(&main, 1)) < 1e-6, "channel 1's note plays part 1 only");
    assert!(rms(note(&own, 1)) > 0.01 && rms(note(&own, 0)) < 1e-6, "channel 2's note plays part 2 only");
    // the song bounce hears both, each from its part
    let all = mix(&e);
    assert!(close(note(&all, 0), note(&main, 0)) < 1e-5 && close(note(&all, 1), note(&own, 1)) < 1e-5);
    // the channel is saved with the note (and not written for channel 1), opens and undoes
    let p = d.join("song.synkopa");
    e.save(&p).unwrap();
    let text = std::fs::read_to_string(&p).unwrap_or_default();
    if !text.is_empty() {
        assert_eq!(text.matches("\"mch\"").count(), 1, "only the channel-2 note writes its channel");
    }
    e.open(&p).unwrap();
    let pat = e.project().patterns.iter().find(|x| x.id == 8200).unwrap().clone();
    assert_eq!(pat.notes.iter().map(|n| n.mch).collect::<Vec<_>>(), [0, 1]);
    assert!(close(&stem(&e, PART_INS), &own) < 1e-6, "and plays the same after opening");
    // an edit of the note's channel is one undo step: back on channel 1 it plays part 1
    let mut q = pat.clone();
    q.notes[1].mch = 0;
    e.apply(&[Op::PutPattern { pattern: q }], false, None).unwrap();
    assert!(rms(note(&stem(&e, MAIN_INS), 1)) > 0.01 && rms(&stem(&e, PART_INS)) < 1e-6);
    assert!(e.undo());
    assert!(close(&stem(&e, PART_INS), &own) < 1e-6);
    // an old project's note (no `mch`) is channel 1
    let old: Note = serde_json::from_str(r#"{"ch":1,"step":0,"len":4,"p":60}"#).unwrap();
    assert_eq!(old.mch, 0);
    assert!(!serde_json::to_string(&old).unwrap().contains("mch"));
    // the channel costs a note nothing in size (it sits in padding)
    assert!(std::mem::size_of::<Note>() <= 64, "{}: the channel sits in the padding", std::mem::size_of::<Note>());
}

#[test]
fn a_recorded_take_keeps_each_notes_midi_channel_and_plays_its_part() {
    let d = dir("rec");
    let mut pat = pattern();
    pat.notes.clear();
    let e = by_channel(&d);
    e.apply(&[Op::PutPattern { pattern: pat }, Op::RemoveClips { ids: vec![8201] }], false, None).unwrap();
    let mut t = e.project().tracks[0].clone();
    t.arm = true;
    e.apply(&[Op::PutTrack { track: t }], false, None).unwrap();
    let bpm = e.project().bpm;
    let mut rt = e.create_rt(48_000.0, 256);
    let run = |rt: &mut Rt, beats: f64| {
        let (mut l, mut r) = (vec![0f32; 256], vec![0f32; 256]);
        for _ in 0..((beats * 60.0 / bpm * 48_000.0) as usize).div_ceil(256) {
            rt.process(&mut l, &mut r, None);
        }
    };
    e.midi_configure(Some(CH), true);
    e.set_transport(None, Some(false), Some(true), None);
    e.play(0.0);
    run(&mut rt, 0.5);
    e.midi_event(MidiMsg::NoteOn { ch: 0, key: 60, vel: 100 });
    // the same key on channel 2 while channel 1's is held: a note of its own
    e.midi_event(MidiMsg::NoteOn { ch: 1, key: 60, vel: 100 });
    run(&mut rt, 0.5);
    e.midi_event(MidiMsg::NoteOff { ch: 0, key: 60 });
    run(&mut rt, 1.0);
    e.midi_event(MidiMsg::NoteOff { ch: 1, key: 60 });
    run(&mut rt, 0.5);
    let _ = e.stop();
    let p = e.project();
    let clip = p.clips.iter().find(|c| c.kind == ClipKind::Pat).expect("the take");
    let pat = p.patterns.iter().find(|x| x.id == clip.source).unwrap();
    let mut got: Vec<(u8, u8, f32)> = pat.notes.iter().map(|n| (n.p.unwrap(), n.mch, n.len)).collect();
    got.sort_by_key(|g| g.1);
    assert_eq!(got.iter().map(|g| (g.0, g.1)).collect::<Vec<_>>(), [(60, 0), (60, 1)], "{got:?}");
    assert!(got[1].2 > got[0].2 + 2.0, "each channel's key ends with its own note-off: {got:?}");
    // played back, the channel-2 note plays part 2 on its own insert
    let at = clip.start;
    let own = e.render_stem(PART_INS, at, at + 4.0, 0.5, 48000, &AtomicBool::new(false)).unwrap();
    let main = e.render_stem(MAIN_INS, at, at + 4.0, 0.5, 48000, &AtomicBool::new(false)).unwrap();
    assert!(rms(&own) > 0.005 && rms(&main) > 0.005, "each part plays its channel's note ({} / {})", rms(&own), rms(&main));
}
