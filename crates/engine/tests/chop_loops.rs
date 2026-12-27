//! Chop Multi's layer select, group conditions, loop modes, drawn zone envelopes and
//! interpolation (lane G): measured on synthetic recordings through Chop itself, the map's SFZ
//! written out and read back, a project saved, reopened and undone, and no allocation on the
//! audio thread. Maps without the new opcodes read exactly as before.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use wave_engine::dsp::suite::chop::autosample::Spec;
use wave_engine::dsp::suite::chop::import::write_map;
use wave_engine::dsp::suite::chop::{multi, params as cp, Chop, ChopData};
use wave_engine::dsp::suite::cstudio;
use wave_engine::processor::{InstEvent, InstMsg, Instrument, ProcessCtx};
use wave_engine::sfz;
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

const SR: u32 = 48_000;

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// A stereo recording from a mono function of the frame.
fn rec(frames: usize, f: impl Fn(usize) -> f32) -> Arc<Audio> {
    Arc::new(Audio::from_stereo((0..frames).flat_map(|i| [f(i), f(i)]).collect(), SR, 2))
}

fn sine(hz: f32, amp: f32, secs: f32) -> Arc<Audio> {
    rec((secs * SR as f32) as usize, |i| amp * (std::f32::consts::TAU * hz * i as f32 / SR as f32).sin())
}

/// Goertzel power of `hz` in `x`.
fn power(x: &[f32], hz: f32) -> f32 {
    let w = std::f32::consts::TAU * hz / SR as f32;
    let c = 2.0 * w.cos();
    let (mut s1, mut s2) = (0f32, 0f32);
    for &v in x {
        let s = v + c * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    (s1 * s1 + s2 * s2 - c * s1 * s2).max(0.0) / (x.len() * x.len()) as f32
}

fn values(pairs: &[(usize, f32)]) -> Vec<f32> {
    let mut v: Vec<f32> = cp::params().iter().map(|d| d.def as f32).collect();
    v[cp::MODE] = cp::MODE_MULTI as f32;
    // no fade-in, no release override: the zones' own envelopes
    v[cp::VEL_AMT] = 0.0;
    for &(i, x) in pairs {
        v[i] = x;
    }
    v
}

fn chop(text: &str, audio: &HashMap<u64, Arc<Audio>>, v: &[f32]) -> Chop {
    let (bank, info) = multi::build(text, |id| audio.get(&id).cloned()).unwrap().expect("loaded");
    let mut c = Chop::new();
    c.set_values(v);
    let _ = c.set_data(ChopData::from_multi(None, bank, info));
    c.prepare(SR as f32, 256);
    c
}

/// Renders `frames` (left channel) with `events` at their frames, in blocks of 256.
fn run(c: &mut Chop, events: &[(usize, InstMsg)], frames: usize) -> Vec<f32> {
    let mut out = vec![0f32; frames];
    let mut r = vec![0f32; frames];
    let mut evs = events.to_vec();
    evs.sort_by_key(|e| e.0);
    let (mut at, mut k) = (0, 0);
    let mut buf = vec![];
    while at < frames {
        let end = (at + 256).min(frames);
        buf.clear();
        while k < evs.len() && evs[k].0 < end {
            buf.push(InstEvent { offset: (evs[k].0 - at) as u32, msg: evs[k].1 });
            k += 1;
        }
        let ctx = ProcessCtx { sample_rate: SR as f32, bpm: 120.0, beat: at as f64 / SR as f64 * 2.0, playing: true };
        c.process(&buf, &mut out[at..end], &mut r[at..end], &ctx);
        at = end;
    }
    out
}

fn on(key: u8, id: i32) -> InstMsg {
    InstMsg::NoteOn { key, vel: 1.0, id, tuning: 0.0 }
}

fn off(key: u8, id: i32) -> InstMsg {
    InstMsg::NoteOff { key, id }
}

fn cc(cc: u8, v: f32) -> InstMsg {
    InstMsg::Control { cc, value: v }
}

fn tones() -> HashMap<u64, Arc<Audio>> {
    [(1, sine(220.0, 0.5, 1.0)), (2, sine(660.0, 0.5, 1.0))].into_iter().collect()
}

/// Two layers on one key: CC 1 below the middle plays 220 Hz, above it 660 Hz.
const LAYERS: &str = "<control> chop_layer_cc=1 chop_layer_src=cc\n<region> sample=src1 pitch_keycenter=60 locc1=0 hicc1=63\n\
                      <region> sample=src2 pitch_keycenter=60 locc1=64 hicc1=127\n";

#[test]
fn the_layer_axis_picks_by_cc_or_by_the_layer_knob() {
    let audio = tones();
    let mut c = chop(LAYERS, &audio, &values(&[]));
    let low = run(&mut c, &[(0, on(60, 1))], 9600);
    assert!(power(&low, 220.0) > 100.0 * power(&low, 660.0), "CC 1 at its default (0): the low layer");
    let mut c = chop(LAYERS, &audio, &values(&[]));
    let high = run(&mut c, &[(0, cc(1, 0.9)), (10, on(60, 1))], 9600);
    assert!(power(&high, 660.0) > 100.0 * power(&high, 220.0), "CC 1 up: the high layer");
    // the mod wheel moving while the note sounds does not swap it (the layer is picked at the note's start)
    let mut c = chop(LAYERS, &audio, &values(&[]));
    let held = run(&mut c, &[(0, on(60, 1)), (2400, cc(1, 1.0))], 9600);
    assert!(power(&held[4800..], 220.0) > 100.0 * power(&held[4800..], 660.0));

    // knob mode: the Layer knob drives CC 1 and MIDI CC 1 is ignored
    let knob = LAYERS.replace("chop_layer_src=cc", "chop_layer_src=knob");
    let mut c = chop(&knob, &audio, &values(&[(cp::LAYER, 100.0)]));
    let k = run(&mut c, &[(0, cc(1, 0.0)), (10, on(60, 1))], 9600);
    assert!(power(&k, 660.0) > 100.0 * power(&k, 220.0), "Layer 100 of 127: the high layer, whatever CC 1 says");
    let mut c = chop(&knob, &audio, &values(&[(cp::LAYER, 20.0)]));
    let k = run(&mut c, &[(0, cc(1, 1.0)), (10, on(60, 1))], 9600);
    assert!(power(&k, 220.0) > 100.0 * power(&k, 660.0));
}

#[test]
fn groups_play_when_their_condition_holds() {
    let audio = tones();
    // MIDI channel: 220 Hz on channels 1-2, 660 Hz on 3-16
    let text =
        "<group> lochan=1 hichan=2\n<region> sample=src1 pitch_keycenter=60\n<group> lochan=3\n<region> sample=src2 pitch_keycenter=60\n";
    let mut c = chop(text, &audio, &values(&[]));
    c.note_channel(7, 4);
    let x = run(&mut c, &[(0, on(60, 7))], 9600);
    assert!(power(&x, 660.0) > 100.0 * power(&x, 220.0), "a note on channel 5 plays the second group");
    let mut c = chop(text, &audio, &values(&[]));
    let x = run(&mut c, &[(0, on(60, 8))], 9600);
    assert!(power(&x, 220.0) > 100.0 * power(&x, 660.0), "channel 1 the first");

    // key held (`sw_down`): the 660 Hz group plays only while C1 is held
    let text = "<global> sw_lokey=24 sw_hikey=25\n<group> sw_down=24\n<region> sample=src2 pitch_keycenter=60\n<group>\n<region> sample=src1 pitch_keycenter=60\n";
    let mut c = chop(text, &audio, &values(&[]));
    let x = run(&mut c, &[(0, on(24, 1)), (10, on(60, 2)), (20, off(24, 1)), (4800, off(60, 2)), (9600, on(62, 3))], 19200);
    assert!(power(&x[..4800], 660.0) > 0.1 * power(&x[..4800], 220.0), "held: both groups");
    let after = &x[14400..];
    assert!(power(after, 220.0) > 100.0 * power(after, 660.0), "let go: the held group no longer starts");

    // a CC range group (Kontakt's "start on controller"): CC 64 up plays the second group
    let text = "<group> hicc64=63\n<region> sample=src1 pitch_keycenter=60\n<group> locc64=64\n<region> sample=src2 pitch_keycenter=60\n";
    let mut c = chop(text, &audio, &values(&[]));
    let x = run(&mut c, &[(0, cc(64, 1.0)), (10, on(60, 1))], 9600);
    assert!(power(&x, 660.0) > 100.0 * power(&x, 220.0));
}

/// A recording whose loop region holds a 1 kHz sine that does not fit the loop's length (a
/// jump at the wrap), then 3 kHz past the loop.
fn loop_rec() -> Arc<Audio> {
    rec(48_000, |i| {
        let t = i as f32 / SR as f32;
        if i < 24_000 {
            0.5 * (std::f32::consts::TAU * 1000.0 * t).sin()
        } else {
            0.5 * (std::f32::consts::TAU * 3000.0 * t).sin()
        }
    })
}

fn biggest_step(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

#[test]
fn ping_pong_plays_on_without_a_jump_and_a_crossfade_hides_the_wrap() {
    let audio: HashMap<u64, Arc<Audio>> = [(1, loop_rec())].into_iter().collect();
    let held = |text: &str| {
        let mut c = chop(text, &audio, &values(&[]));
        run(&mut c, &[(0, on(60, 1))], 96_000)
    };
    // a 1 kHz sine of peak `a` moves by at most a·2π·1000/48000 per sample
    let plain = held("<region> sample=src1 pitch_keycenter=60\n");
    let a = plain[2000..20_000].iter().fold(0f32, |m, x| m.max(x.abs()));
    let smooth = a * std::f32::consts::TAU * 1000.0 / SR as f32 * 1.05;
    assert!(biggest_step(&plain[2000..20_000]) <= smooth);
    let fwd = held("<region> sample=src1 pitch_keycenter=60 loop_mode=loop_continuous loop_start=4000 loop_end=10011\n");
    assert!(biggest_step(&fwd[..90_000]) > 2.0 * smooth, "a plain forward loop jumps at its wrap");
    let pp = held("<region> sample=src1 pitch_keycenter=60 loop_mode=loop_continuous loop_type=alternate loop_start=4000 loop_end=10011\n");
    let level = rms(&plain[2000..20_000]);
    assert!(rms(&pp[80_000..90_000]) > 0.5 * level, "still sounding at 1.7 s: it loops");
    assert!(biggest_step(&pp[..90_000]) <= smooth, "ping-pong turns without a jump: {}", biggest_step(&pp[..90_000]));
    let xf = held("<region> sample=src1 pitch_keycenter=60 loop_mode=loop_continuous loop_crossfade=0.02 loop_start=4000 loop_end=10011\n");
    assert!(rms(&xf[80_000..90_000]) > 0.5 * level);
    assert!(biggest_step(&xf[..90_000]) <= 1.6 * smooth, "the crossfade hides the wrap: {}", biggest_step(&xf[..90_000]));
}

#[test]
fn a_release_loop_plays_past_the_loop_end_once_the_key_is_up() {
    let audio: HashMap<u64, Arc<Audio>> = [(1, loop_rec())].into_iter().collect();
    // loop while held, then on past the loop into the 3 kHz part; a second loop there rings while the release fades
    let text = "<region> sample=src1 pitch_keycenter=60 ampeg_release=5 loop_mode=loop_sustain loop_start=4000 loop_end=9999 \
                loop2_mode=loop_release loop2_start=30000 loop2_end=33999\n";
    let mut c = chop(text, &audio, &values(&[]));
    let x = run(&mut c, &[(0, on(60, 1)), (48_000, off(60, 1))], 120_000);
    let held = &x[30_000..48_000];
    assert!(power(held, 1000.0) > 1000.0 * power(held, 3000.0), "held: in the sustain loop (1 kHz only)");
    let rel = &x[90_000..110_000];
    assert!(rms(rel) > 0.2 * rms(held), "released at 1 s and still ringing at 2 s: the release loop holds it (the recording is 1 s long)");
    assert!(power(rel, 3000.0) > 1000.0 * power(rel, 1000.0), "released: past the loop's end, in the 3 kHz part");

    // an SF2-style "loop until release" (loop_sustain alone) plays on to the recording's end
    let text = "<region> sample=src1 pitch_keycenter=60 ampeg_release=3 loop_mode=loop_sustain loop_start=4000 loop_end=9999\n";
    let mut c = chop(text, &audio, &values(&[]));
    let x = run(&mut c, &[(0, on(60, 1)), (24_000, off(60, 1))], 96_000);
    let tail = &x[45_000..61_000];
    assert!(power(tail, 3000.0) > 100.0 * power(tail, 1000.0), "released: plays past the loop to the end");
    assert!(rms(&x[70_000..]) < 1e-6, "and stops at the recording's end");
}

#[test]
fn a_counted_loop_repeats_its_count_then_plays_on() {
    let audio: HashMap<u64, Arc<Audio>> = [(1, loop_rec())].into_iter().collect();
    let text = "<region> sample=src1 pitch_keycenter=60 loop_mode=loop_continuous loop_count=2 loop_start=0 loop_end=11999\n";
    let mut c = chop(text, &audio, &values(&[]));
    let x = run(&mut c, &[(0, on(60, 1))], 96_000);
    // 12000-frame loop played 3 times (2 repeats) = 36000 frames of 1 kHz, then the rest of the recording
    assert!(power(&x[30_000..35_000], 1000.0) > 100.0 * power(&x[30_000..35_000], 3000.0));
    let on3 = &x[50_000..58_000];
    assert!(power(on3, 3000.0) > 100.0 * power(on3, 1000.0), "after its repeats it plays on");
}

#[test]
fn a_drawn_amplitude_envelope_is_followed_and_overrides_the_adsr() {
    let audio: HashMap<u64, Arc<Audio>> = [(1, rec(96_000, |_| 0.5))].into_iter().collect();
    // up to full in 50 ms, down to a quarter by 150 ms (sustain point 2), released: to 0 over 100 ms
    let text = "<region> sample=src1 pitch_keycenter=60 ampeg_attack=1 ampeg_sustain=0 \
                eg01_ampeg=1 eg01_time0=0 eg01_level0=0 eg01_time1=0.05 eg01_level1=1 eg01_time2=0.1 eg01_level2=0.25 eg01_time3=0.1 eg01_level3=0 eg01_sustain=2\n";
    let mut c = chop(text, &audio, &values(&[]));
    let x = run(&mut c, &[(0, on(60, 1)), (24_000, off(60, 1))], 36_000);
    let at = |ms: f32| x[(ms / 1000.0 * SR as f32) as usize].abs();
    let full = at(50.0);
    assert!(full > 0.05, "it sounds (the ADSR's 1 s attack and zero sustain do not apply): {full}");
    assert!((at(25.0) / full - 0.5).abs() < 0.03, "halfway up at 25 ms");
    assert!((at(100.0) / full - 0.625).abs() < 0.03, "halfway down to a quarter at 100 ms");
    assert!((at(400.0) / full - 0.25).abs() < 0.02, "holds a quarter at the sustain point");
    assert!((at(550.0) / full - 0.125).abs() < 0.02, "released at 500 ms: half of a quarter 50 ms later");
    assert!(at(620.0) < 1e-4, "and silent at the end of its release");
}

#[test]
fn drawn_pitch_and_pan_envelopes_move_the_note() {
    let audio: HashMap<u64, Arc<Audio>> = [(1, sine(440.0, 0.5, 2.0))].into_iter().collect();
    // pitch: an octave up held from the start
    let text = "<region> sample=src1 pitch_keycenter=60 eg02_time0=0 eg02_level0=1 eg02_sustain=0 eg02_pitch=1200\n";
    let mut c = chop(text, &audio, &values(&[]));
    let x = run(&mut c, &[(0, on(60, 1))], 9600);
    assert!(power(&x[2000..], 880.0) > 100.0 * power(&x[2000..], 440.0), "an octave up");
    // pan: hard left
    let text = "<region> sample=src1 pitch_keycenter=60 eg03_time0=0 eg03_level0=-1 eg03_sustain=0 eg03_pan=100\n";
    let mut c = chop(text, &audio, &values(&[]));
    let (mut l, mut r) = (vec![0f32; 4864], vec![0f32; 4864]);
    let ctx = ProcessCtx { sample_rate: SR as f32, bpm: 120.0, beat: 0.0, playing: true };
    for (b, (l, r)) in l.chunks_mut(256).zip(r.chunks_mut(256)).enumerate() {
        let evs = if b == 0 { vec![InstEvent { offset: 0, msg: on(60, 1) }] } else { vec![] };
        c.process(&evs, l, r, &ctx);
    }
    assert!(rms(&l) > 0.01 && rms(&r) < 0.01 * rms(&l), "hard left: {} / {}", rms(&l), rms(&r));
}

#[test]
fn eco_and_best_interpolation_play_and_quality_is_the_cubic_read() {
    let audio: HashMap<u64, Arc<Audio>> = [(1, sine(1000.0, 0.5, 1.0))].into_iter().collect();
    let text = "<region> sample=src1 pitch_keycenter=60\n";
    let play = |q: f32| {
        let mut c = chop(text, &audio, &values(&[(cp::INTERP_ROW, q)]));
        run(&mut c, &[(0, on(67, 1))], 24_000)
    };
    let (eco, quality, best) = (play(0.0), play(1.0), play(2.0));
    let f = 1000.0 * (7.0f32 / 12.0).exp2();
    for (name, x) in [("eco", &eco), ("quality", &quality), ("best", &best)] {
        assert!(power(x, f) > 1e-3, "{name} plays the transposed tone");
    }
    assert!(eco.iter().zip(&quality).any(|(a, b)| (a - b).abs() > 1e-5), "Eco reads differently");
    // Best is cleaner than Eco: less of what is not the tone
    let resid = |x: &[f32]| {
        let p: f32 = power(x, f);
        rms(x).powi(2) - 2.0 * p
    };
    assert!(resid(&best) <= resid(&eco) + 1e-6);
}

#[test]
fn every_new_opcode_writes_out_and_reads_back() {
    let text = "<control> chop_layer_cc=11 chop_layer_src=knob set_hdcc11=0.25\n\
                <region> sample=src1 locc11=10 hicc11=90 lohdcc20=0.125 lochan=2 hichan=9 sw_down=30 \
                loop_mode=loop_sustain loop_start=10 loop_end=999 loop_type=alternate loop_count=3 loop_crossfade=0.01 \
                loop2_mode=loop_release loop2_start=2000 loop2_end=2999 loop2_type=backward loop2_count=2 loop2_crossfade=0.005 \
                eg01_ampeg=1 eg01_time0=0 eg01_level0=0 eg01_time1=0.1 eg01_level1=1 eg01_shape1=0.5 eg01_sustain=1 \
                eg04_time0=0.2 eg04_level0=-0.5 eg04_cutoff=1200 eg04_pitch=-50 eg04_pan=25 eg04_sustain=0\n";
    let a = sfz::parse_chop(text, Path::new("")).unwrap();
    let r = &a.regions[0];
    assert_eq!(a.layer, Some(sfz::LayerAxis { cc: 11, knob: true }));
    assert_eq!(r.cc_conds.len(), 2);
    assert_eq!((r.lochan, r.hichan, r.sw_down), (2, 9, Some(30)));
    assert_eq!((r.loop_type, r.loop_count, r.loops.len(), r.flex.len()), (sfz::LoopType::Alternate, 3, 1, 2));
    let out = write_map(&a, "t", |n| Some(n.to_string()));
    let b = sfz::parse_chop(&out, Path::new("")).unwrap();
    assert_eq!(a.layer, b.layer);
    assert_eq!(a.regions, b.regions, "the written map reads back the same:\n{out}");
    // the same text read by a Keys channel's parser: none of it (the zone plays as it always did)
    let k = sfz::parse("<region> sample=a loop_type=alternate eg01_ampeg=1 eg01_level0=1 lochan=3\n", Path::new("")).unwrap();
    assert_eq!(k.regions[0].loop_type, sfz::LoopType::Forward);
    assert!(k.regions[0].flex.is_empty() && k.regions[0].lochan == 1);
}

#[test]
fn maps_without_the_new_opcodes_read_exactly_as_before() {
    let maps = [
        "<global> amp_veltrack=0\n<region> sample=src1 hikey=63 seq_length=2 seq_position=1 loop_mode=loop_continuous loop_start=0 loop_end=47999\n\
         <region> sample=src2 lokey=64 trigger=release fil_type=hpf_2p cutoff=300 rt_decay=3\n",
        "<control> set_cc1=40\n<region> sample=src1 lovel=1 hivel=64 xfout_lovel=50 xfout_hivel=64 pitch_oncc1=100\n<region> sample=src2 loop_mode=loop_sustain loop_start=5 loop_end=900\n",
    ];
    for m in maps {
        let a = sfz::parse(m, Path::new("")).unwrap();
        let b = sfz::parse_chop(m, Path::new("")).unwrap();
        assert_eq!(a.regions, b.regions);
    }
    // rendering: a map's zones without loops lists or drawn envelopes play the Keys voice's own path;
    // a map rendered twice through Chop gives the same samples (no state left behind)
    let audio = tones();
    let mut c = chop(maps[0], &audio, &values(&[]));
    let a = run(&mut c, &[(0, on(60, 1)), (9000, off(60, 1)), (12_000, on(70, 2))], 30_000);
    let mut c = chop(maps[0], &audio, &values(&[]));
    let b = run(&mut c, &[(0, on(60, 1)), (9000, off(60, 1)), (12_000, on(70, 2))], 30_000);
    assert_eq!(a, b);
}

#[test]
fn layers_loops_envelopes_and_interpolation_never_allocate() {
    let audio: HashMap<u64, Arc<Audio>> = [(1, loop_rec()), (2, sine(660.0, 0.4, 1.0))].into_iter().collect();
    let text = "<control> chop_layer_cc=1 chop_layer_src=knob\n<global> sw_lokey=24 sw_hikey=25\n\
                <group> locc1=0 hicc1=63\n<region> sample=src1 hikey=59 loop_mode=loop_sustain loop_type=alternate loop_start=100 loop_end=9999 \
                loop2_mode=loop_release loop2_start=30000 loop2_end=33999 loop2_crossfade=0.01 \
                eg01_ampeg=1 eg01_time0=0 eg01_level0=0 eg01_time1=0.01 eg01_level1=1 eg01_sustain=1 eg01_time2=0.05 eg01_level2=0\n\
                <group> locc1=64 sw_down=24 lochan=1 hichan=16\n<region> sample=src2 hikey=59 fil_type=lpf_2p cutoff=2000 eg02_time0=0 eg02_level0=1 eg02_time1=0.2 eg02_level1=-1 eg02_sustain=1 eg02_cutoff=2400 eg02_pitch=100 eg02_pan=50\n\
                <group>\n<region> sample=src1 lokey=60 loop_mode=loop_continuous loop_crossfade=0.02 loop_count=5 loop_start=2000 loop_end=7000\n";
    let mut v = values(&[(cp::LAYER, 30.0)]);
    let mut c = Chop::new();
    c.set_values(&v);
    let (bank, info) = multi::build(text, |id| audio.get(&id).cloned()).unwrap().unwrap();
    let _ = c.set_data(ChopData::from_multi(None, bank, info));
    c.prepare(SR as f32, 256);
    let (mut l, mut r) = (vec![0f32; 256], vec![0f32; 256]);
    let ctx = ProcessCtx { sample_rate: SR as f32, bpm: 120.0, beat: 0.0, playing: true };
    ARMED.with(|a| a.set(true));
    for b in 0..400i32 {
        let k = 48 + (b % 24) as u8;
        if b % 50 == 0 {
            v[cp::LAYER] = ((b * 7) % 128) as f32;
            v[cp::INTERP_ROW] = (b / 50 % 3) as f32;
            c.set_values(&v);
        }
        let evs = [
            InstEvent { offset: 1, msg: on(24, 1000 + b) },
            InstEvent { offset: 3, msg: InstMsg::NoteOn { key: k, vel: 0.3 + 0.6 * ((b * 37) % 100) as f32 / 100.0, id: b, tuning: 0.0 } },
            InstEvent { offset: 100, msg: cc(1, ((b * 13) % 128) as f32 / 127.0) },
            InstEvent { offset: 120, msg: off(24, 1000 + b) },
            InstEvent { offset: 200, msg: off(k.wrapping_sub(3), b - 3) },
        ];
        c.process(&evs, &mut l, &mut r, &ctx);
    }
    ARMED.with(|a| a.set(false));
    assert_eq!(ALLOCS.with(|n| n.get()), 0, "no allocation playing layers, groups, loops, drawn envelopes or any interpolation");
    assert!(l.iter().chain(&r).all(|x| x.is_finite()));
}

// ------------------------------------------------------------------ in a project

const SYN: Id = 4200;

fn song() -> Arc<Engine> {
    let mut p = Project::empty();
    p.bpm = 120.0;
    p.inserts[0].fx.clear();
    let e = Engine::new(p, Arc::new(NoPlugins));
    let mut synth = SynthState::default();
    synth.params.insert("o1_wave".into(), 0.0);
    let channel = Channel { root: 60, ..Channel::new(SYN, "Pad", "#9b7cf8", ChannelSrc::Synth { synth }) };
    e.apply(&[Op::PutChannel { channel, index: None }], false, None).unwrap();
    e
}

fn temp(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("wave-choploops-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("p.synkopa")
}

#[test]
fn a_map_with_layers_loops_and_envelopes_saves_reopens_and_undoes() {
    let e = song();
    let spec = Spec { lo: 60, hi: 60, step: 12, layers: 1, rr: 1, hold: 1.0, tail: 0.3 };
    let r = e.auto_sample(SYN, &spec, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
    let id = e.project().next_id + 10;
    let mut c = Channel::sampler(id, &r.name, &r.color, r.source_id);
    c.root = r.root;
    if let ChannelSrc::Sample { chop, .. } = &mut c.src {
        *chop = Some(r.chop.clone());
    }
    let pt = Pattern {
        id: 1,
        name: "P".into(),
        color: "#4f8ef7".into(),
        len: 16.0,
        min_len: 16.0,
        bar: 4.0,
        notes: vec![Note::new(id, 0.0, 24.0, Some(60))],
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
    e.apply(&[Op::PutChannel { channel: c, index: None }, Op::PutPattern { pattern: pt }, Op::PutClips { clips: vec![clip] }], false, None)
        .unwrap();
    let mute: Vec<Op> =
        e.project().channels.iter().map(|c| Op::PutChannel { channel: Channel { mute: c.id != id, ..c.clone() }, index: None }).collect();
    e.apply(&mute, false, None).unwrap();
    let render = |e: &Engine| e.render(0.0, 8.0, 0.5, SR).unwrap();
    let plain = render(&e);
    assert!(rms(&plain) > 1e-3);
    // the map gains a ping-pong loop with a crossfade, a drawn level envelope and a layer axis on the knob
    let mut ch = e.project().channel(id).unwrap().clone();
    if let ChannelSrc::Sample { chop: Some(st), .. } = &mut ch.src {
        let m = st.multi.as_mut().unwrap();
        m.sfz = format!("<control> chop_layer_cc=1 chop_layer_src=knob\n{}", m.sfz);
        m.sfz = m.sfz.replace(
            "<region>",
            "<region> locc1=0 hicc1=127 loop_type=alternate loop_crossfade=0.01 eg01_ampeg=1 eg01_time0=0 eg01_level0=0 eg01_time1=0.4 eg01_level1=1 eg01_sustain=1",
        );
        st.params.insert("interp".into(), 2.0);
        st.params.insert("layer".into(), 64.0);
    }
    e.apply(&[Op::PutChannel { channel: ch, index: None }], true, None).unwrap();
    let edited = render(&e);
    assert!(edited.iter().all(|x| x.is_finite()));
    let diff: Vec<f32> = edited.iter().zip(&plain).map(|(a, b)| a - b).collect();
    assert!(rms(&diff) > 0.05 * rms(&plain), "the drawn envelope changes the sound");
    let path = temp("save");
    e.save(&path).unwrap();
    e.open(&path).unwrap();
    let st = cstudio::chop_state(e.project().channel(id).unwrap()).cloned().unwrap();
    assert!(st.multi.as_ref().unwrap().sfz.contains("loop_type=alternate"));
    assert_eq!(st.params.get("layer"), Some(&64.0));
    let again = render(&e);
    assert!(again.iter().zip(&edited).all(|(a, b)| (a - b).abs() < 1e-6), "the same sound after save and open");
    // one undo step back to the plain map (reopening cleared the history: edit and undo again)
    let mut ch = e.project().channel(id).unwrap().clone();
    if let ChannelSrc::Sample { chop: Some(st), .. } = &mut ch.src {
        let m = st.multi.as_mut().unwrap();
        m.sfz = m.sfz.replace("loop_type=alternate", "loop_type=backward");
    }
    e.apply(&[Op::PutChannel { channel: ch, index: None }], true, None).unwrap();
    assert!(e.undo());
    let undone = render(&e);
    assert!(undone.iter().zip(&edited).all(|(a, b)| (a - b).abs() < 1e-6), "undo puts the map back");
}

#[test]
fn a_soundfont_loop_until_release_imports_as_a_sustain_loop_and_plays_past_its_end() {
    use wave_engine::dsp::suite::chop::sf2::{self, build as b};
    // 1 kHz up to frame 24000 (the loop is inside it), 3 kHz after
    let data: Vec<i16> = (0..48_000)
        .map(|i| {
            let f = if i < 24_000 { 1000.0 } else { 3000.0 };
            (16_000.0 * (std::f32::consts::TAU * f * i as f32 / SR as f32).sin()) as i16
        })
        .collect();
    let samples =
        vec![b::Sample { name: "S", data, loop_start: 4000, loop_end: 10000, sr: SR, pitch: 60, correction: 0, link: 0, kind: 1 }];
    // sampleModes 3 (loop while held, then on to the end), a long release (timecents: 1200 = 2 s)
    let insts = vec![b::Inst { name: "I", zones: vec![vec![(54, 3), (38, 1200), (53, 0)]] }];
    let presets = vec![b::Preset { name: "P", program: 0, bank: 0, zones: vec![vec![(41, 0)]] }];
    let bytes = b::soundfont("F", &presets, &insts, &samples);
    let imp = sf2::import(&bytes, None, "f").unwrap();
    assert_eq!(imp.inst.regions[0].loop_mode, sfz::LoopMode::Sustain);
    let text = write_map(&imp.inst, "t", |_| Some("src1".into()));
    assert!(text.contains("loop_mode=loop_sustain"), "{text}");
    let pcm: Vec<f32> = match &imp.samples[0].data {
        wave_engine::dsp::suite::chop::import::SampleData::Pcm { data, .. } => data.clone(),
        _ => panic!("pcm"),
    };
    let audio: HashMap<u64, Arc<Audio>> = [(1, rec(pcm.len(), |i| pcm[i]))].into_iter().collect();
    let mut c = chop(&text, &audio, &values(&[]));
    let x = run(&mut c, &[(0, on(60, 1)), (24_000, off(60, 1))], 72_000);
    let held = &x[16_000..24_000];
    assert!(power(held, 1000.0) > 100.0 * power(held, 3000.0), "held: in the loop");
    let tail = &x[45_000..61_000];
    assert!(power(tail, 3000.0) > 100.0 * power(tail, 1000.0), "released: on past the loop's end");
}

#[test]
fn classic_mode_reads_with_the_interpolation_row_too() {
    let a = sine(1000.0, 0.5, 1.0);
    let play = |q: f32| {
        let mut v = values(&[(cp::INTERP_ROW, q)]);
        v[cp::MODE] = cp::MODE_CLASSIC as f32;
        let mut c = Chop::new();
        c.set_values(&v);
        let _ = c.set_data(ChopData::from_sampler(a.clone(), &wave_engine::model::SamplerState::default(), &[], 60, None));
        c.prepare(SR as f32, 256);
        run(&mut c, &[(0, on(67, 1))], 12_000)
    };
    let (eco, quality, best) = (play(0.0), play(1.0), play(2.0));
    let f = 1000.0 * (7.0f32 / 12.0).exp2();
    for x in [&eco, &quality, &best] {
        assert!(power(x, f) > 1e-4);
    }
    assert!(eco.iter().zip(&quality).any(|(a, b)| (a - b).abs() > 1e-5), "Eco reads differently");
    assert!(best.iter().zip(&quality).any(|(a, b)| (a - b).abs() > 1e-6), "Best reads differently");
}
