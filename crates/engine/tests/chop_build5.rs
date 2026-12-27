//! Chop for Mac build 5, end to end through the studio (the engine's own render, save, open
//! and undo, as the app drives them): every import format (SFZ, SoundFont 2, SoundFont 3,
//! Decent Sampler, a folder) plays, saves and opens the same and undoes as one step; an
//! import's recordings go straight to their stream files and Stream mode plays them exactly as
//! RAM does, Velocity Morph included; zone edits and parts (with their settings) sound, save,
//! open and undo; the SFZ filter, its envelope and the pitch envelope reach the sound; Stream
//! and Purge cover every part (Purge keeps each part's transposed keys); a part's map exports
//! on its own.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use wave_engine::dsp::suite::chop::sf2::build::{self as b, range};
use wave_engine::dsp::suite::chop::{multi, params as cp};
use wave_engine::dsp::suite::cstudio;
use wave_engine::*;

const SR: u32 = 44100;
const CH: Id = 9100;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("stin-chop-b5-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    // stream files of this run's recordings, away from the user's cache (the same for every test)
    std::env::set_var("WAVE_STREAM_CACHE", std::env::temp_dir().join(format!("stin-chop-b5-cache-{}", std::process::id())));
    d
}

fn hz(key: f32) -> f32 {
    440.0 * 2f32.powf((key - 69.0) / 12.0)
}

/// A mono 16-bit WAV of a decaying sine (a tone `secs` long at `amp`).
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

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// Dominant frequency by the interpolated upward zero crossings of the left channel.
fn freq(x: &[f32]) -> f64 {
    let l: Vec<f32> = x.chunks(2).map(|f| f[0]).collect();
    let mut c = vec![];
    for i in 1..l.len() {
        if l[i - 1] < 0.0 && l[i] >= 0.0 {
            c.push((i - 1) as f64 + f64::from(-l[i - 1] / (l[i] - l[i - 1])));
        }
    }
    assert!(c.len() > 2, "no pitch: silence?");
    (c.len() - 1) as f64 * 48000.0 / (c[c.len() - 1] - c[0])
}

fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (a / b).log2()
}

fn engine() -> Arc<Engine> {
    let mut p = Project::empty();
    p.bpm = 120.0;
    p.inserts[0].fx.clear();
    Engine::new(p, Arc::new(NoPlugins))
}

/// The pattern the channel plays: `notes` (key, velocity), one beat each, two beats apart.
fn pattern(notes: &[(u8, f32)]) -> Pattern {
    Pattern {
        id: 8100,
        name: "P".into(),
        color: "#4f8ef7".into(),
        len: 64.0,
        min_len: 64.0,
        bar: 4.0,
        notes: notes.iter().enumerate().map(|(i, &(k, v))| Note { v, ..Note::new(CH, 8.0 * i as f32, 4.0, Some(k)) }).collect(),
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
        id: 8101,
        track: 0,
        start: 0.0,
        len: 16.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: 8100,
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

/// The import on a new sampler channel playing `notes`, as the UI adds it (one edit).
fn play(e: &Engine, r: &ChopImport, notes: &[(u8, f32)]) {
    let mut c = Channel::sampler(CH, &r.name, &r.color, r.source_id);
    c.root = r.root;
    if let ChannelSrc::Sample { chop, .. } = &mut c.src {
        *chop = Some(r.chop.clone());
    }
    e.apply(
        &[Op::PutChannel { channel: c, index: None }, Op::PutPattern { pattern: pattern(notes) }, Op::PutClips { clips: vec![clip()] }],
        false,
        None,
    )
    .unwrap();
    assert!(cstudio::full(e.project().channel(CH).unwrap()).is_some(), "Multi with a map plays a Chop instance");
}

/// The channel's Chop state changed by `f`, as one edit (an undo step).
fn edit(e: &Engine, f: impl FnOnce(&mut ChopState)) {
    let mut c = e.project().channel(CH).unwrap().clone();
    if let ChannelSrc::Sample { chop: Some(v), .. } = &mut c.src {
        f(v);
    }
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
}

fn multi_of(e: &Engine) -> ChopMulti {
    *cstudio::chop_state(e.project().channel(CH).unwrap()).unwrap().multi.clone().unwrap()
}

fn render(e: &Engine) -> Vec<f32> {
    let out = e.render(0.0, 16.0, 0.5, 48000).unwrap();
    assert!(out.iter().all(|x| x.is_finite() && x.abs() < 4.0), "finite, bounded");
    out
}

/// Note `i`'s sound (from a quarter beat in, half a beat long).
fn note(out: &[f32], i: usize) -> &[f32] {
    let at = |beat: f64| 2 * (beat * 0.5 * 48000.0) as usize;
    &out[at(2.0 * i as f64 + 0.25)..at(2.0 * i as f64 + 0.75)]
}

fn close(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).fold(0f32, |m, (x, y)| m.max((x - y).abs()))
}

fn same(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

/// Saved and opened again: the same Chop and the same sound.
fn saves_and_opens(e: &Engine, d: &Path, out: &[f32]) {
    let before = multi_of(e);
    let p = d.join("song.synkopa");
    e.save(&p).unwrap();
    e.open(&p).unwrap();
    assert_eq!(multi_of(e), before, "the Multi (maps, parts, Stream, Purge) saves with the project");
    let again = render(e);
    assert!(close(&again, out) < 1e-6, "the same sound after save and open ({})", close(&again, out));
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

// ---------------------------------------------------------------- the formats

/// An SFZ: C3 and C4 zones, two velocity layers on C4 (three seconds each, so they stream).
fn sfz_file(d: &Path) -> PathBuf {
    wav(&d.join("S/c3.wav"), hz(48.0), 3.0, 0.5);
    wav(&d.join("S/c4 soft.wav"), hz(60.0), 3.0, 0.2);
    wav(&d.join("S/c4 hard.wav"), hz(60.0) * 1.003, 3.0, 0.6);
    wav(&d.join("S/c5.wav"), hz(72.0), 3.0, 0.5);
    std::fs::write(
        d.join("Keys.sfz"),
        "<control> default_path=S/\n<global> ampeg_release=0.2\n\
         <region> sample=c3.wav lokey=36 hikey=54 pitch_keycenter=48\n\
         <region> sample=c4 soft.wav lokey=55 hikey=66 pitch_keycenter=60 hivel=80 xfout_lovel=40 xfout_hivel=80\n\
         <region> sample=c4 hard.wav lokey=55 hikey=66 pitch_keycenter=60 lovel=40 xfin_lovel=40 xfin_hivel=80\n\
         <region> sample=c5.wav lokey=67 hikey=90 pitch_keycenter=72\n",
    )
    .unwrap();
    d.join("Keys.sfz")
}

fn sf2_file(d: &Path) -> PathBuf {
    let sine = |f: f32| -> Vec<i16> {
        (0..SR as usize).map(|i| (0.5 * 32767.0 * (std::f32::consts::TAU * f * i as f32 / SR as f32).sin()) as i16).collect()
    };
    let s = |name, f, pitch| b::Sample { name, data: sine(f), loop_start: 0, loop_end: 0, sr: SR, pitch, correction: 0, link: 0, kind: 1 };
    let samples = vec![s("C4", hz(60.0), 60), s("C5", hz(72.0), 72)];
    let insts = vec![b::Inst { name: "Tone", zones: vec![vec![(43, range(0, 65)), (53, 0)], vec![(43, range(66, 127)), (53, 1)]] }];
    let presets = vec![b::Preset { name: "Tone", program: 0, bank: 0, zones: vec![vec![(41, 0)]] }];
    let p = d.join("Tone.sf2");
    std::fs::write(&p, b::soundfont("Tone", &presets, &insts, &samples)).unwrap();
    p
}

/// An SF3 (Ogg Vorbis samples): the library's pluck loop as its one sample, root C4.
fn sf3_file(d: &Path) -> (PathBuf, Vec<u8>) {
    let ogg = factory::file("loop-pluck-eerie-140-amin.ogg").expect("the library's pluck loop").bytes.to_vec();
    let samples =
        vec![b::Sample { name: "Pluck", data: vec![], loop_start: 0, loop_end: 0, sr: 44100, pitch: 60, correction: 0, link: 0, kind: 1 }];
    let insts = vec![b::Inst { name: "Pluck", zones: vec![vec![(53, 0)]] }];
    let presets = vec![b::Preset { name: "Pluck", program: 0, bank: 0, zones: vec![vec![(41, 0)]] }];
    let p = d.join("Pluck.sf3");
    std::fs::write(&p, b::soundfont3("Pluck", &presets, &insts, &samples, &[&ogg])).unwrap();
    (p, ogg)
}

fn ds_file(d: &Path) -> PathBuf {
    wav(&d.join("D/low.wav"), hz(48.0), 1.5, 0.5);
    wav(&d.join("D/high.wav"), hz(67.0), 1.5, 0.5);
    std::fs::write(
        d.join("Pad.dspreset"),
        r#"<DecentSampler><groups release="0.2">
  <group><sample path="D/low.wav" rootNote="48" loNote="0" hiNote="59"/>
  <sample path="D/high.wav" rootNote="67" loNote="60" hiNote="127"/></group>
</groups></DecentSampler>"#,
    )
    .unwrap();
    d.join("Pad.dspreset")
}

fn folder(d: &Path) -> PathBuf {
    let f = d.join("Bells");
    for (n, k) in [("Bell C4", 60.0), ("Bell G4", 67.0)] {
        wav(&f.join(format!("{n}.wav")), hz(k), 1.5, 0.5);
    }
    f
}

#[test]
fn every_format_loads_plays_saves_opens_and_undoes_as_one_step() {
    let d = dir("formats");
    let (sf3, ogg) = sf3_file(&d);
    for (file, notes, want) in [
        (sfz_file(&d), vec![(48, 1.0), (60, 1.0), (72, 1.0)], [48.0f32, 60.0, 72.0]),
        (sf2_file(&d), vec![(60, 1.0), (62, 1.0), (72, 1.0)], [60.0, 62.0, 72.0]),
        (ds_file(&d), vec![(48, 1.0), (55, 1.0), (67, 1.0)], [48.0, 55.0, 67.0]),
        (folder(&d), vec![(60, 1.0), (62, 1.0), (67, 1.0)], [60.0, 62.0, 67.0]),
    ] {
        let e = engine();
        let (rev, n) = (e.revision(), e.project().sources.len());
        let r = e.chop_import(&file, None).unwrap();
        play(&e, &r, &notes);
        let out = render(&e);
        for (i, k) in want.iter().enumerate() {
            let got = freq(note(&out, i));
            assert!(cents(got, f64::from(hz(*k))).abs() < 15.0, "{}: note {i} at {got} Hz, not {} Hz", file.display(), hz(*k));
        }
        saves_and_opens(&e, &d, &out);
        // one undo takes the channel and every recording the load brought
        let e = engine();
        let r = e.chop_import(&file, None).unwrap();
        play(&e, &r, &notes);
        assert!(e.undo());
        assert_eq!((e.project().sources.len(), e.project().channel(CH).is_none()), (n, true), "{}", file.display());
        assert!(e.revision() > rev);
    }
    // SF3: the Ogg sample decodes to what the library file decodes to, and plays
    let i = wave_engine::dsp::suite::chop::import::import_instrument(&sf3, None).unwrap();
    assert_eq!((i.format, i.inst.regions.len(), i.samples.len()), ("SoundFont", 1, 1));
    let wave_engine::dsp::suite::chop::import::SampleData::Pcm { data, channels: 1, .. } = &i.samples[0].data else {
        panic!("{:?}", i.samples[0].data)
    };
    let path = d.join("pluck.ogg");
    std::fs::write(&path, &ogg).unwrap();
    let whole = wave_engine::sources::Audio::load(&path).unwrap();
    assert_eq!(data.len(), whole.frames, "every frame of the Ogg stream");
    assert!(data.iter().zip(whole.content().iter().step_by(2)).all(|(a, b)| (a - b).abs() < 1e-6), "the left channel, decoded");
    let e = engine();
    let r = e.chop_import(&sf3, None).unwrap();
    play(&e, &r, &[(60, 1.0)]);
    let out = render(&e);
    assert!(rms(note(&out, 0)) > 0.01, "the SF3's sample sounds");
    saves_and_opens(&e, &d, &out);
}

// ---------------------------------------------------------------- Stream, Purge, Morph

#[test]
fn an_import_goes_to_stream_files_and_streams_exactly_as_ram_with_velocity_morph() {
    let d = dir("stream");
    let e = engine();
    let r = e.chop_import(&sfz_file(&d), None).unwrap();
    // a note between the two C4 layers, and C3 and C5
    play(&e, &r, &[(48, 0.9), (60, 0.5), (72, 0.9)]);
    // every recording but the channel's own went straight to its stream file (the audio thread
    // running, as in the app)
    let mut rt = e.create_rt(48_000.0, 256);
    assert!(until(&mut rt, || e.chop_memory(CH).is_some()), "the map's figures");
    let mem = e.chop_memory(CH).unwrap();
    assert_eq!((mem.samples, mem.on_disk, mem.writing), (4, 3, 0), "{mem:?}");
    let ram = render(&e);
    edit(&e, |v| v.multi.as_deref_mut().unwrap().stream = StreamMode::On);
    let streamed = render(&e);
    assert!(same(&streamed, &ram), "Stream On plays exactly what RAM plays");
    assert!(until(&mut rt, || e.chop_memory(CH).is_some_and(|m| m.streamed > 0)));
    let mem = e.chop_memory(CH).unwrap();
    assert!(mem.streamed >= 3 && mem.disk > 0 && mem.ram < mem.full, "{mem:?}");
    // Velocity Morph measures each zone's opening, held in RAM when it streams: the same both ways
    edit(&e, |v| {
        v.params.insert("morph".into(), 100.0);
    });
    let morph_streamed = render(&e);
    edit(&e, |v| v.multi.as_deref_mut().unwrap().stream = StreamMode::Off);
    let morph_ram = render(&e);
    assert!(same(&morph_streamed, &morph_ram), "Morph on a streamed map sounds as on the RAM map");
    assert!(close(note(&morph_ram, 1), note(&ram, 1)) > 1e-3, "Morph changes the note between layers");
    assert!(close(note(&morph_ram, 0), note(&ram, 0)) < 1e-6, "and not a key with one layer");
    // undo takes Stream Off, then Morph back
    assert!(e.undo());
    assert_eq!(multi_of(&e).stream, StreamMode::On);
    assert!(e.undo());
    assert!(same(&render(&e), &streamed));
    edit(&e, |v| {
        v.params.insert("morph".into(), 100.0);
        let m = v.multi.as_deref_mut().unwrap();
        (m.stream, m.purge) = (StreamMode::On, true);
    });
    let out = render(&e);
    assert!(same(&out, &morph_ram), "Purge keeps every note the song plays");
    saves_and_opens(&e, &d, &out);
}

/// A map of the C3/C4/C5 recordings a part plays (`src` ids by key).
fn map3(ids: &[Id; 3]) -> String {
    format!(
        "<region> sample=src{} lokey=36 hikey=54 pitch_keycenter=48\n<region> sample=src{} lokey=55 hikey=66 pitch_keycenter=60\n\
         <region> sample=src{} lokey=67 hikey=90 pitch_keycenter=72\n",
        ids[0], ids[1], ids[2]
    )
}

/// The project sources the import made, by file name.
fn sources_by_name(e: &Engine, r: &ChopImport) -> std::collections::HashMap<String, Id> {
    r.sources.iter().map(|id| (e.project().sources.iter().find(|s| s.id == *id).unwrap().name.clone(), *id)).collect()
}

#[test]
fn zone_edits_and_parts_sound_save_open_undo_and_purge_each_parts_keys() {
    let d = dir("parts");
    let e = engine();
    let r = e.chop_import(&sfz_file(&d), None).unwrap();
    let by = sources_by_name(&e, &r);
    let ids = [by["c3"], by["c4 hard"], by["c5"]];
    // C4 then G5 (part 1 has no zone on G5 at first)
    play(&e, &r, &[(60, 1.0), (91, 1.0)]);
    let first = render(&e);
    assert!(rms(note(&first, 0)) > 0.01 && rms(note(&first, 1)) < 1e-5);
    // a zone editor edit: C5's zone stretched over G5 (one undo step)
    edit(&e, |v| {
        let m = v.multi.as_deref_mut().unwrap();
        m.sfz = m.sfz.replace("lokey=67 hikey=90", "lokey=67 hikey=95");
    });
    let stretched = render(&e);
    assert!(cents(freq(note(&stretched, 1)), f64::from(hz(91.0))).abs() < 15.0, "G5 plays C5's recording up");
    assert!(e.undo());
    assert!(same(&render(&e), &first), "undo takes the edit back");
    // part 2: its own map, two octaves down on keys 84 and up (G5 plays its C5 zone at G3)
    edit(&e, |v| {
        let m = v.multi.as_deref_mut().unwrap();
        m.parts = vec![ChopPart { set: ChopPartSet { lokey: 84, transpose: -24, ..Default::default() }, sfz: map3(&ids) }];
        m.part.hikey = 83;
    });
    let two = render(&e);
    assert!(close(note(&two, 0), note(&first, 0)) < 1e-6, "part 1 plays C4 as before");
    assert!(cents(freq(note(&two, 1)), f64::from(hz(67.0))).abs() < 15.0, "part 2 plays G5 as G3 from its C5 zone");
    // a part setting alone (mute): the maps play on, part 2 goes quiet
    edit(&e, |v| v.multi.as_deref_mut().unwrap().parts[0].set.mute = true);
    let muted = render(&e);
    assert!(rms(note(&muted, 1)) < 1e-5 && close(note(&muted, 0), note(&first, 0)) < 1e-6);
    assert!(e.undo());
    assert!(close(&render(&e), &two) < 1e-6, "undo unmutes it");
    // Stream and Purge cover both parts: part 1 keeps C4's zone, part 2 its transposed G3 (the C5 zone)
    edit(&e, |v| {
        let m = v.multi.as_deref_mut().unwrap();
        (m.stream, m.purge) = (StreamMode::On, true);
    });
    let purged = render(&e);
    assert!(close(&purged, &two) < 1e-6, "every note the song plays still sounds, in each part");
    saves_and_opens(&e, &d, &purged);
    // what the parts hold, as the Multi page shows it: each part's own figures, added up
    let mut rt = e.create_rt(48_000.0, 256);
    assert!(until(&mut rt, || e.chop_memory(CH).is_some_and(|m| m.purged == 4)), "{:?}", e.chop_memory(CH));
    let mem = e.chop_memory(CH).unwrap();
    assert_eq!((mem.samples, mem.purged, mem.zones), (4 + 3, 2 + 2, 4 + 3), "{mem:?}");
    // live: a played note on a purged key loads its recording (part 1's C3), and part 2's
    // through its key range and transpose
    e.typing_note(CH, 48, 0.8, true);
    assert!(until(&mut rt, || e.chop_memory(CH).is_some_and(|m| m.purged == 3)), "{:?}", e.chop_memory(CH));
    e.typing_note(CH, 48, 0.8, false);
    e.typing_note(CH, 84, 0.8, true);
    assert!(until(&mut rt, || e.chop_memory(CH).is_some_and(|m| m.purged == 2)), "part 2's C4 zone (84 − 24): {:?}", e.chop_memory(CH));
    e.typing_note(CH, 84, 0.8, false);
    // part 2's map saves as an .sfz of its own
    let x = d.join("out/Part2.sfz");
    std::fs::create_dir_all(x.parent().unwrap()).unwrap();
    let done = e.chop_export_part_sfz(CH, 1, &x).unwrap();
    assert_eq!((done.zones, done.samples), (3, 3));
    let back = wave_engine::dsp::suite::chop::import::import_instrument(&x, None).unwrap();
    assert_eq!(back.inst.regions.iter().map(|r| (r.lokey, r.hikey)).collect::<Vec<_>>(), [(36, 54), (55, 66), (67, 90)]);
    assert!(e.chop_export_part_sfz(CH, 5, &x).is_err());
}

// ---------------------------------------------------------------- the SFZ sound opcodes

#[test]
fn the_filter_and_pitch_envelope_opcodes_sound_through_the_studio_and_reopen() {
    let d = dir("opcodes");
    // a bright recording: a 3 kHz tone over C4
    let path = d.join("bright.wav");
    let data: Vec<f32> = (0..96_000)
        .flat_map(|n| {
            let t = n as f32 / 48_000.0;
            let y = 0.3 * (std::f32::consts::TAU * hz(60.0) * t).sin() + 0.3 * (std::f32::consts::TAU * 3000.0 * t).sin();
            [y, y]
        })
        .collect();
    wave_engine::sources::write_wav(&path, &data, 48_000).unwrap();
    let e = engine();
    let (ids, _, errs) = e.import_audio(&[path], None).unwrap();
    assert!(errs.is_empty());
    let src = ids[0];
    let sfz = |ops: &str| format!("<region> sample=src{src} pitch_keycenter=60 {ops}\n");
    let r = ChopImport {
        source_id: src,
        sources: vec![src],
        chop: ChopState {
            params: [(cp::params()[cp::MODE].id.to_string(), cp::MODE_MULTI as f64)].into_iter().collect(),
            multi: Some(Box::new(ChopMulti { sfz: sfz(""), ..Default::default() })),
            ..Default::default()
        },
        root: 60,
        name: "Bright".into(),
        color: "#69c3d6".into(),
        format: "SFZ".into(),
        zones: 1,
        samples: 1,
        warnings: vec![],
    };
    play(&e, &r, &[(60, 1.0)]);
    let open = render(&e);
    let set = |ops: &str| edit(&e, |v| v.multi.as_deref_mut().unwrap().sfz = sfz(ops));
    set("cutoff=400 fil_type=lpf_2p");
    let dark = render(&e);
    let high = |x: &[f32]| {
        // what is left once the C4 tone is cancelled: the 3 kHz part, roughly
        let l: Vec<f32> = x.chunks(2).map(|f| f[0]).collect();
        let d: Vec<f32> = l.windows(2).map(|w| w[1] - w[0]).collect();
        rms(&d)
    };
    assert!(high(note(&dark, 0)) < 0.3 * high(note(&open, 0)), "the low-pass takes the 3 kHz off");
    assert!(rms(note(&dark, 0)) > 0.05, "the C4 tone stays");
    // the pitch envelope holds the note a fifth up at its sustain
    set("pitcheg_depth=700 pitcheg_sustain=100");
    let up = render(&e);
    assert!(cents(freq(note(&up, 0)), f64::from(hz(60.0))) > 600.0, "{}", freq(note(&up, 0)));
    // the filter envelope opens a closed filter
    set("cutoff=200 fileg_depth=4800 fileg_sustain=100");
    let opened = render(&e);
    assert!(high(note(&opened, 0)) > 2.0 * high(note(&dark, 0)), "the envelope opens the cutoff");
    assert!(e.undo());
    assert!(multi_of(&e).sfz.contains("pitcheg_depth=700"), "undo takes the map back a step");
    assert!(same(&render(&e), &up));
    assert!(e.redo());
    assert_eq!(multi::sources(&multi_of(&e).sfz).unwrap(), [src]);
    saves_and_opens(&e, &d, &opened);
}
