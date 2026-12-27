//! Chop Multi loading other samplers' instruments (design `chop.md` §10 `chop_import.rs`): a
//! SoundFont built here byte by byte maps its presets, key and velocity ranges, roots, tuning,
//! loops, attenuation, envelope, exclusive class and stereo pairs; an SFZ set written with its
//! own WAVs loads with known region counts and opcodes; a Decent Sampler preset maps groups,
//! samples, round robin, release samples and choke tags; folders map by their file names;
//! malformed files are refused with a message and change nothing; every imported map plays the
//! right recording for a key and velocity through the studio, saves and opens the same, undoes
//! as one step, and exports to an `.sfz` that loads back identically.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use wave_engine::dsp::suite::chop::import::{self as imp, SampleData};
use wave_engine::dsp::suite::chop::sf2::build::{self as b, range};
use wave_engine::dsp::suite::chop::{dspreset, folder, multi, params as cp, sf2};
use wave_engine::dsp::suite::cstudio;
use wave_engine::sfz::{LoopMode, Trigger};
use wave_engine::*;

const SR: u32 = 44100;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("stin-chop-import-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn sine(f: f32, secs: f32, amp: f32) -> Vec<i16> {
    (0..(secs * SR as f32) as usize).map(|i| (amp * 32767.0 * (std::f32::consts::TAU * f * i as f32 / SR as f32).sin()) as i16).collect()
}

/// A mono 16-bit WAV, with a `smpl` chunk (unity note, one loop) when given.
fn wav(path: &Path, f: f32, secs: f32, smpl: Option<(u32, u32, u32)>) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let spec = hound::WavSpec { channels: 1, sample_rate: SR, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for x in sine(f, secs, 0.5) {
        w.write_sample(x).unwrap();
    }
    w.finalize().unwrap();
    if let Some((root, ls, le)) = smpl {
        let mut bytes = std::fs::read(path).unwrap();
        let mut c = vec![0u8; 36 + 24];
        c[12..16].copy_from_slice(&root.to_le_bytes());
        c[28..32].copy_from_slice(&1u32.to_le_bytes());
        c[44..48].copy_from_slice(&ls.to_le_bytes());
        c[48..52].copy_from_slice(&le.to_le_bytes());
        bytes.extend_from_slice(b"smpl");
        bytes.extend_from_slice(&(c.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&c);
        let riff = (bytes.len() - 8) as u32;
        bytes[4..8].copy_from_slice(&riff.to_le_bytes());
        std::fs::write(path, bytes).unwrap();
    }
}

fn hz(key: f32) -> f32 {
    440.0 * 2f32.powf((key - 69.0) / 12.0)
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

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (a / b).log2()
}

// ---------------------------------------------------------------- SoundFont

fn soundfont() -> Vec<u8> {
    let u = |x: i16| x as u16;
    let samples = vec![
        b::Sample {
            name: "A4",
            data: sine(440.0, 1.0, 0.5),
            loop_start: 1000,
            loop_end: 41000,
            sr: SR,
            pitch: 69,
            correction: -5,
            link: 0,
            kind: 1,
        },
        b::Sample {
            name: "C5",
            data: sine(hz(72.0), 1.0, 0.5),
            loop_start: 0,
            loop_end: 0,
            sr: SR,
            pitch: 72,
            correction: 0,
            link: 0,
            kind: 1,
        },
        b::Sample {
            name: "L",
            data: sine(220.0, 0.5, 0.5),
            loop_start: 0,
            loop_end: 0,
            sr: SR,
            pitch: 57,
            correction: 0,
            link: 3,
            kind: 4,
        },
        b::Sample {
            name: "R",
            data: sine(330.0, 0.5, 0.25),
            loop_start: 0,
            loop_end: 0,
            sr: SR,
            pitch: 57,
            correction: 0,
            link: 2,
            kind: 2,
        },
    ];
    let insts = vec![
        b::Inst {
            name: "Keys",
            zones: vec![
                vec![(34, u(-1200)), (38, 0), (37, 60)],
                vec![
                    (43, range(0, 63)),
                    (44, range(1, 80)),
                    (52, 10),
                    (54, 1),
                    // the filter (cutoff 9000 cents, 6 dB of resonance), the modulation envelope
                    // to the cutoff and the pitch (at once at its half-way sustain, a release of a
                    // quarter second), a vibrato LFO
                    (8, 9000),
                    (9, 60),
                    (11, u(-1200)),
                    (7, 100),
                    (30, u(-2400)),
                    (29, 500),
                    (6, 50),
                    (53, 0),
                ],
                vec![(43, range(64, 127)), (58, 72), (51, 1), (48, 100), (17, u(-250)), (57, 3), (53, 1)],
            ],
        },
        b::Inst { name: "Wide", zones: vec![vec![(17, u(-500)), (53, 2)], vec![(17, 500), (53, 3)]] },
    ];
    let presets = vec![
        b::Preset { name: "Wide Pad", program: 5, bank: 0, zones: vec![vec![(41, 1)]] },
        b::Preset { name: "Keys", program: 0, bank: 0, zones: vec![vec![(48, 20)], vec![(43, range(0, 100)), (41, 0)]] },
    ];
    b::soundfont("Test Font", &presets, &insts, &samples)
}

#[test]
fn a_soundfont_maps_presets_ranges_roots_tuning_loops_levels_envelope_and_choke() {
    let bytes = soundfont();
    let list = sf2::presets(&bytes).unwrap();
    assert_eq!(list.iter().map(|p| (p.name.as_str(), p.program, p.index)).collect::<Vec<_>>(), [("Keys", 0, 1), ("Wide Pad", 5, 0)]);
    let i = sf2::import(&bytes, None, "font").unwrap();
    assert_eq!(i.name, "Keys", "the first preset by bank and program");
    let r = &i.inst.regions;
    assert_eq!(r.len(), 2);
    let (a, z) = (&r[0], &r[1]);
    // zone A: its own ranges, the sample's root and correction, loop, the preset's attenuation
    assert_eq!((a.lokey, a.hikey, a.lovel, a.hivel, a.keycenter), (0, 63, 1, 80, 69.0));
    assert!((a.tune - 5.0).abs() < 1e-4, "fine +10, correction -5: {}", a.tune);
    assert_eq!((a.loop_mode, a.loop_start, a.loop_end), (LoopMode::Continuous, 1000, Some(40999)));
    assert!((a.volume + 0.8).abs() < 1e-4, "20 cB × 0.4: {}", a.volume);
    assert!((a.eg.attack - 0.5).abs() < 1e-4 && (a.eg.release - 1.0).abs() < 1e-4, "{:?}", a.eg);
    assert!((a.eg.sustain - 10f32.powf(-0.3)).abs() < 1e-4, "{:?}", a.eg);
    assert_eq!((a.group, a.off_by, a.pan), (0, 0, 0.0));
    // its filter (a quarter of the cutoff at velocity 0, up 2400 cents at full: SF2's default
    // velocity modulator) and modulation envelope, to the cutoff and to the pitch
    let f = a.filter.expect("cutoff under 13500 cents");
    assert!((f.cutoff * 4.0 - 8.176 * 2f32.powf(9000.0 / 1200.0)).abs() < 0.5, "{f:?}");
    assert_eq!((f.resonance, f.veltrack), (6.0, 2400.0));
    assert_eq!((a.fileg.depth, a.pitcheg.depth), (-1200.0, 100.0));
    assert!((a.fileg.release - 0.25).abs() < 1e-4 && (a.fileg.sustain - 0.5).abs() < 1e-6 && a.fileg.attack == 0.0, "{:?}", a.fileg);
    assert!(z.filter.is_none() && !z.fileg.on() && !z.pitcheg.on(), "zone B has none");
    assert!(i.warnings.iter().any(|w| w.contains("vibrato")), "{:?}", i.warnings);
    assert!(!i.warnings.iter().any(|w| w.contains("filter") || w.contains("envelope")), "{:?}", i.warnings);
    // zone B: key range met with the preset's, overriding root, coarse tune, its attenuation
    // added to the preset's, pan, exclusive class
    assert_eq!((z.lokey, z.hikey, z.lovel, z.hivel, z.keycenter), (64, 100, 1, 127, 72.0));
    assert!((z.tune - 100.0).abs() < 1e-4);
    assert!((z.volume + 4.8).abs() < 1e-4, "{}", z.volume);
    assert!((z.pan + 0.5).abs() < 1e-6);
    assert_eq!((z.group, z.off_by, z.loop_mode), (3, 3, LoopMode::NoLoop));
    assert_eq!(i.samples.len(), 2);
    let SampleData::Pcm { data, channels: 1, sr: SR, bits: 16 } = &i.samples[0].data else { panic!("{:?}", i.samples[0].data) };
    assert_eq!(data.len(), SR as usize);
    // a stereo pair on twin zones is one stereo recording, centred
    let w = sf2::import(&bytes, Some(0), "font").unwrap();
    assert_eq!(w.inst.regions.len(), 1);
    assert_eq!(w.inst.regions[0].pan, 0.0);
    let SampleData::Pcm { data, channels: 2, .. } = &w.samples[0].data else { panic!("stereo") };
    let l = sine(220.0, 0.5, 0.5);
    let rr = sine(330.0, 0.5, 0.25);
    assert_eq!((data[200], data[201]), (f32::from(l[100]) / 32768.0, f32::from(rr[100]) / 32768.0));
    assert!(sf2::import(&bytes, Some(9), "font").is_err());
}

#[test]
fn malformed_soundfonts_are_refused_with_a_message() {
    let bytes = soundfont();
    for (bad, why) in
        [(b"RIFF\x04\0\0\0WAVE".to_vec(), "SoundFont"), (bytes[..bytes.len() / 2].to_vec(), "past the end"), (vec![0u8; 3], "SoundFont")]
    {
        let e = sf2::presets(&bad).err().unwrap_or_default();
        assert!(e.contains(why), "{e}");
    }
    // a preset pointing at an instrument that is not there
    let broken = b::soundfont(
        "x",
        &[b::Preset { name: "P", program: 0, bank: 0, zones: vec![vec![(41, 7)]] }],
        &[b::Inst { name: "I", zones: vec![vec![(53, 0)]] }],
        &[b::Sample { name: "s", data: vec![0; 100], loop_start: 0, loop_end: 0, sr: SR, pitch: 60, correction: 0, link: 0, kind: 1 }],
    );
    assert!(sf2::import(&broken, None, "x").unwrap_err().contains("instrument"));
}

// ---------------------------------------------------------------- the studio

fn engine() -> Arc<Engine> {
    let mut p = Project::empty();
    p.bpm = 120.0;
    p.inserts[0].fx.clear();
    Engine::new(p, Arc::new(NoPlugins))
}

const CH: Id = 9000;

/// The imported instrument on a new sampler channel, playing `notes` (key, velocity) one beat
/// each, two beats apart, as the UI adds it (one edit).
fn play(e: &Engine, r: &ChopImport, notes: &[(u8, f32)]) -> Id {
    let mut c = Channel::sampler(CH, &r.name, &r.color, r.source_id);
    c.root = r.root;
    if let ChannelSrc::Sample { chop, .. } = &mut c.src {
        *chop = Some(r.chop.clone());
    }
    let notes = notes.iter().enumerate().map(|(i, &(k, v))| Note { v, ..Note::new(CH, 8.0 * i as f32, 4.0, Some(k)) }).collect();
    let pattern = Pattern {
        id: 8000,
        name: "P".into(),
        color: "#e0a3da".into(),
        len: 64.0,
        min_len: 64.0,
        bar: 4.0,
        notes,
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
        id: 8001,
        track: 0,
        start: 0.0,
        len: 16.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: 8000,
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
    assert!(cstudio::full(e.project().channel(CH).unwrap()).is_some(), "Multi with a map plays a Chop instance");
    CH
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

#[test]
fn a_soundfont_preset_plays_in_the_studio_saves_opens_and_undoes_as_one_step() {
    let d = dir("sf2");
    let file = d.join("Test.sf2");
    std::fs::write(&file, soundfont()).unwrap();
    let e = engine();
    let presets = Engine::chop_import_presets(&file).unwrap();
    assert_eq!(presets.len(), 2);
    let r = e.chop_import(&file, Some(presets[0].index)).unwrap();
    assert_eq!((r.name.as_str(), r.format.as_str(), r.zones, r.samples), ("Keys", "SoundFont", 2, 2));
    assert_eq!(r.sources.len(), 2);
    assert_eq!(r.chop.params.get(cp::params()[cp::MODE].id).copied(), Some(cp::MODE_MULTI as f64));
    assert_eq!(r.chop.multi.as_deref().unwrap().from.as_deref(), Some("Test.sf2"));
    // the PCM became WAVs of the project's media
    for id in &r.sources {
        let s = e.project().sources.iter().find(|s| s.id == *id).unwrap().clone();
        assert!(Path::new(&s.path).is_file(), "{}", s.path);
    }
    // key 60 soft: zone A (its A4 recording a sixth down, + 5 cents, and its pitch envelope's
    // sustain, + 50 cents); key 72: zone B (root 72, +100 cents); key 101: nothing
    play(&e, &r, &[(60, 0.5), (72, 1.0), (101, 1.0)]);
    let out = render(&e);
    assert!(cents(freq(note(&out, 0)), f64::from(hz(60.0)) * 2f64.powf(55.0 / 1200.0)).abs() < 3.0, "{}", freq(note(&out, 0)));
    assert!(cents(freq(note(&out, 1)), f64::from(hz(73.0))).abs() < 3.0, "{}", freq(note(&out, 1)));
    assert!(rms(note(&out, 2)) < 1e-4, "key 101 is outside every zone");
    // saved and opened: the same sound
    let p = d.join("song.synkopa");
    e.save(&p).unwrap();
    e.open(&p).unwrap();
    let again = render(&e);
    assert!(again.iter().zip(&out).all(|(a, b)| (a - b).abs() < 1e-6), "the same after save and open");
    // one undo takes the channel and the recordings
    let e = engine();
    let before = e.project().sources.len();
    let r = e.chop_import(&file, None).unwrap();
    play(&e, &r, &[(60, 1.0)]);
    assert!(e.undo());
    assert_eq!(e.project().sources.len(), before);
    assert!(e.project().channel(CH).is_none());
}

// ---------------------------------------------------------------- SFZ

fn sfz_set(d: &Path) -> PathBuf {
    wav(&d.join("Samples/low.wav"), hz(48.0), 1.0, None);
    wav(&d.join("Samples/mid soft.wav"), hz(60.0), 1.0, None);
    wav(&d.join("Samples/mid hard.wav"), hz(62.0), 1.0, Some((62, 2000, 30000)));
    wav(&d.join("Samples/high.wav"), hz(72.0), 1.0, None);
    wav(&d.join("Samples/rel.wav"), hz(84.0), 0.3, None);
    std::fs::write(d.join("common.txt"), "ampeg_release=0.3 amp_veltrack=50").unwrap();
    std::fs::write(
        d.join("Piano.sfz"),
        "// test set\n<control> default_path=Samples/\n#define $SOFT 64\n\
         <global> #include \"common.txt\"\n\
         <group> lokey=c3 hikey=b3 pitch_keycenter=48 <region> sample=low.wav tune=-3\n\
         <group> lokey=c4 hikey=b4 pitch_keycenter=c4\n\
         <region> sample=mid soft.wav hivel=$SOFT xfout_lovel=50 xfout_hivel=64\n\
         <region> sample=mid hard.wav lovel=65 pitch_keycenter=62 loop_mode=loop_continuous\n\
         <region> sample=rel.wav trigger=release rt_decay=6 volume=-6\n\
         <group> lokey=c5 hikey=127 pitch_keycenter=72 seq_length=2\n\
         <region> sample=high.wav seq_position=1 group=2 off_by=2\n\
         <region> sample=high.wav seq_position=2 pan=-40 fil_type=lpf_2p cutoff=3000 resonance=3 fil_keytrack=20 fil_veltrack=600 \
         fileg_attack=0.05 fileg_decay=0.2 fileg_sustain=30 fileg_depth=1200 pitcheg_decay=0.1 pitcheg_depth=50 \
         cutoff_oncc74=1200 cutoff_smoothcc74=20 volume_oncc1=-3 volume_curvecc1=4 effect1=20\n\
         <region> sample=gone.wav key=20\n",
    )
    .unwrap();
    d.join("Piano.sfz")
}

#[test]
fn an_sfz_set_loads_with_its_regions_opcodes_and_files() {
    let d = dir("sfz");
    let file = sfz_set(&d);
    let i = imp::import_instrument(&file, None).unwrap();
    assert_eq!((i.name.as_str(), i.format), ("Piano", "SFZ"));
    let r = &i.inst.regions;
    assert_eq!(r.len(), 6, "the zone whose file is missing is left out");
    assert_eq!(i.samples.len(), 5, "the same file once");
    assert!(i.warnings.iter().any(|w| w.contains("gone.wav")), "{:?}", i.warnings);
    assert!(i.warnings.iter().any(|w| w.contains("effect1")), "{:?}", i.warnings);
    assert_eq!((r[0].lokey, r[0].hikey, r[0].keycenter, r[0].tune), (48, 59, 48.0, -3.0));
    assert_eq!((r[0].eg.release, r[0].amp_veltrack), (0.3, 0.5), "#include in <global>");
    assert_eq!((r[1].hivel, r[1].xfout_vel), (64, (50, 64)), "#define");
    assert_eq!((r[2].loop_mode, r[2].loop_start, r[2].loop_end), (LoopMode::Continuous, 2000, Some(30000)), "the file's own loop");
    assert_eq!((r[3].trigger, r[3].rt_decay, r[3].volume), (Trigger::Release, 6.0, -6.0));
    assert_eq!((r[4].seq_length, r[4].seq_position, r[4].group, r[4].off_by), (2, 1, 2, 2));
    assert_eq!((r[5].seq_position, r[5].pan), (2, -0.4));
    // the filter, its envelope, the pitch envelope and the live CC modulations come with the zone
    let f = r[5].filter.expect("cutoff turns the filter on");
    assert_eq!((f.cutoff, f.resonance, f.keytrack, f.veltrack), (3000.0, 3.0, 20.0, 600.0));
    assert_eq!((r[5].fileg.depth, r[5].fileg.sustain, r[5].pitcheg.depth), (1200.0, 0.3, 50.0));
    assert_eq!(r[5].cc_mods.len(), 2, "{:?}", r[5].cc_mods);
    match &i.samples[0].data {
        SampleData::File(p) => assert!(p.ends_with("Samples/low.wav")),
        other => panic!("{other:?}"),
    }
    // the zone map keeps every opcode
    let text = imp::write_map(&i.inst, "x", |k| i.samples.iter().position(|s| s.key == k).map(|n| multi::sample_name(n as u64 + 1)));
    let back = multi::parse(&text).unwrap();
    assert_eq!(back.regions.len(), 6);
    for (a, b) in r.iter().zip(&back.regions) {
        assert_eq!(wave_engine::sfz::Region { sample: a.sample.clone(), ..b.clone() }, *a);
    }
}

#[test]
fn an_sfz_plays_the_right_sample_for_key_and_velocity_and_exports_identically() {
    let d = dir("sfz-play");
    let file = sfz_set(&d);
    let e = engine();
    let r = e.chop_import(&file, None).unwrap();
    assert_eq!((r.zones, r.samples), (6, 5));
    // C3 → low.wav (−3 cents); C4 soft → mid soft; C4 hard → mid hard (root 62, so a tone lower); C5 → high
    play(&e, &r, &[(48, 0.4), (60, 0.3), (60, 1.0), (72, 1.0)]);
    let out = render(&e);
    assert!(cents(freq(note(&out, 0)), f64::from(hz(48.0)) * 2f64.powf(-3.0 / 1200.0)).abs() < 3.0);
    assert!(cents(freq(note(&out, 1)), f64::from(hz(60.0))).abs() < 3.0);
    assert!(cents(freq(note(&out, 2)), f64::from(hz(60.0))).abs() < 3.0, "mid hard.wav at 62, played at 60");
    assert!(cents(freq(note(&out, 3)), f64::from(hz(72.0))).abs() < 3.0);
    // exported and loaded back: the same zones and the same sound
    let x = d.join("out/My Piano.sfz");
    std::fs::create_dir_all(x.parent().unwrap()).unwrap();
    let done = e.chop_export_sfz(CH, &x).unwrap();
    assert_eq!((done.zones, done.samples), (6, 5));
    assert!(Path::new(&done.folder).join("low.wav").is_file(), "{}", done.folder);
    let again = imp::import_instrument(&x, None).unwrap();
    let first = imp::import_instrument(&file, None).unwrap();
    assert_eq!(again.inst.regions.len(), first.inst.regions.len());
    for (a, b) in first.inst.regions.iter().zip(&again.inst.regions) {
        assert_eq!(wave_engine::sfz::Region { sample: a.sample.clone(), ..b.clone() }, *a);
    }
    let e2 = engine();
    let r2 = e2.chop_import(&x, None).unwrap();
    play(&e2, &r2, &[(48, 0.4), (60, 0.3), (60, 1.0), (72, 1.0)]);
    let out2 = render(&e2);
    let worst = out.iter().zip(&out2).fold(0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(worst < 1e-6, "the exported instrument sounds the same ({worst})");
}

// ---------------------------------------------------------------- older maps (before build 5)

/// The level an older map (not `ChopMulti::unity`) plays its zones at under their recordings, dB.
fn headroom_db() -> f32 {
    wave_engine::dsp::gain_to_db(wave_engine::synth::KEYS_HEADROOM)
}

fn edit(e: &Engine, f: impl FnOnce(&mut ChopMulti)) {
    let mut c = e.project().channel(CH).unwrap().clone();
    if let ChannelSrc::Sample { chop: Some(v), .. } = &mut c.src {
        f(v.multi.as_deref_mut().unwrap());
    }
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
}

fn multi_of(e: &Engine) -> ChopMulti {
    *cstudio::chop_state(e.project().channel(CH).unwrap()).unwrap().multi.clone().unwrap()
}

fn worst(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).fold(0f32, |m, (x, y)| m.max((x - y).abs()))
}

/// The notes the older-map tests play: C3 (low.wav), C4 soft and hard, C5's two round robins.
const OLD_NOTES: [(u8, f32); 5] = [(48, 0.4), (60, 0.3), (60, 1.0), (72, 1.0), (72, 1.0)];

#[test]
fn an_older_map_exports_at_the_level_it_plays_and_loads_back_sounding_the_same() {
    let d = dir("older-export");
    let file = sfz_set(&d);
    // the same instrument loaded now (at its recordings' level) and as an older map
    let e0 = engine();
    let r0 = e0.chop_import(&file, None).unwrap();
    assert!(r0.chop.multi.as_deref().unwrap().unity);
    play(&e0, &r0, &OLD_NOTES);
    let now = render(&e0);
    let e = engine();
    let mut r = e.chop_import(&file, None).unwrap();
    r.chop.multi.as_deref_mut().unwrap().unity = false;
    play(&e, &r, &OLD_NOTES);
    let old = render(&e);
    for i in 0..OLD_NOTES.len() {
        let ratio = rms(note(&old, i)) / rms(note(&now, i));
        assert!((ratio - wave_engine::synth::KEYS_HEADROOM).abs() < 1e-3, "note {i}: the older map plays 12 dB under ({ratio})");
    }
    // saved as an SFZ: its zones' levels say the 12 dB, each zone's own level kept on top
    let x = d.join("older/Older.sfz");
    std::fs::create_dir_all(x.parent().unwrap()).unwrap();
    e.chop_export_sfz(CH, &x).unwrap();
    let first = imp::import_instrument(&file, None).unwrap();
    let back = imp::import_instrument(&x, None).unwrap();
    assert_eq!(back.inst.regions.len(), first.inst.regions.len());
    for (a, b) in first.inst.regions.iter().zip(&back.inst.regions) {
        assert!((b.volume - (a.volume + headroom_db())).abs() < 1e-4, "{} → {}", a.volume, b.volume);
        assert_eq!(wave_engine::sfz::Region { sample: a.sample.clone(), volume: a.volume, ..b.clone() }, *a);
    }
    // loaded back (a map at its recordings' level, as any player reads it): the older map's sound
    let e2 = engine();
    let r2 = e2.chop_import(&x, None).unwrap();
    assert!(r2.chop.multi.as_deref().unwrap().unity);
    play(&e2, &r2, &OLD_NOTES);
    let again = render(&e2);
    assert!(worst(&again, &old) < 1e-5, "the exported older map sounds as it did ({})", worst(&again, &old));
    // a map at its recordings' level exports its levels as they are
    let y = d.join("now/Now.sfz");
    std::fs::create_dir_all(y.parent().unwrap()).unwrap();
    e0.chop_export_sfz(CH, &y).unwrap();
    let same = imp::import_instrument(&y, None).unwrap();
    for (a, b) in first.inst.regions.iter().zip(&same.inst.regions) {
        assert_eq!(a.volume, b.volume);
    }
}

#[test]
fn an_instrument_loaded_into_one_part_of_an_older_map_plays_at_file_level_and_the_other_parts_as_before() {
    let d = dir("older-part");
    let file = sfz_set(&d);
    let notes = [(48, 1.0), (60, 1.0)];
    // reference: the instrument loaded now, at its recordings' level
    let e0 = engine();
    let r0 = e0.chop_import(&file, None).unwrap();
    play(&e0, &r0, &notes);
    let now = render(&e0);
    // an older map in two parts: part 1 below C4, part 2 from C4 up (the same zones)
    let e = engine();
    let mut r = e.chop_import(&file, None).unwrap();
    {
        let m = r.chop.multi.as_deref_mut().unwrap();
        m.unity = false;
        m.part.hikey = 59;
        m.parts = vec![ChopPart { set: ChopPartSet { lokey: 60, ..Default::default() }, sfz: m.sfz.clone() }];
    }
    play(&e, &r, &notes);
    let old = render(&e);
    for i in 0..2 {
        let ratio = rms(note(&old, i)) / rms(note(&now, i));
        assert!((ratio - wave_engine::synth::KEYS_HEADROOM).abs() < 1e-3, "part {}: 12 dB under ({ratio})", i + 1);
    }
    // the instrument loaded into part 2 (as the UI does it: the part's zones and its own level, one edit)
    let r2 = e.chop_import(&file, None).unwrap();
    let sfz2 = r2.chop.multi.as_deref().unwrap().sfz.clone();
    edit(&e, |m| {
        m.parts[0].sfz = sfz2;
        m.parts[0].set.unity = true;
    });
    let loaded = render(&e);
    assert!(worst(note(&loaded, 0), note(&old, 0)) < 1e-6, "part 1 sounds exactly as it did");
    assert!(worst(note(&loaded, 1), note(&now, 1)) < 1e-5, "part 2 at its file's level ({})", worst(note(&loaded, 1), note(&now, 1)));
    // the part's level alone changing rebuilds its map (back under, then undone)
    edit(&e, |m| m.parts[0].set.unity = false);
    assert!(worst(note(&render(&e), 1), note(&old, 1)) < 1e-5, "without its own level, part 2 plays as the older parts do");
    assert!(e.undo());
    assert!(worst(&render(&e), &loaded) < 1e-6, "undo gives part 2 its file level back");
    // saved and opened: the same parts and the same sound
    let before = multi_of(&e);
    assert!(!before.unity && !before.part.unity && before.parts[0].set.unity);
    let p = d.join("song.synkopa");
    e.save(&p).unwrap();
    e.open(&p).unwrap();
    assert_eq!(multi_of(&e), before, "each part's level saves with the project");
    assert!(worst(&render(&e), &loaded) < 1e-6, "the same sound after save and open");
    // each part saves as it sounds: part 1 (older) with the 12 dB in its levels, part 2 as loaded
    let x1 = d.join("parts/P1.sfz");
    let x2 = d.join("parts/P2.sfz");
    std::fs::create_dir_all(x1.parent().unwrap()).unwrap();
    e.chop_export_part_sfz(CH, 0, &x1).unwrap();
    e.chop_export_part_sfz(CH, 1, &x2).unwrap();
    let first = imp::import_instrument(&file, None).unwrap();
    let (b1, b2) = (imp::import_instrument(&x1, None).unwrap(), imp::import_instrument(&x2, None).unwrap());
    for ((a, p1), p2) in first.inst.regions.iter().zip(&b1.inst.regions).zip(&b2.inst.regions) {
        assert!((p1.volume - (a.volume + headroom_db())).abs() < 1e-4);
        assert_eq!(p2.volume, a.volume);
    }
    // part 1's file loaded back plays part 1's sound
    let e3 = engine();
    let r3 = e3.chop_import(&x1, None).unwrap();
    play(&e3, &r3, &notes);
    assert!(worst(note(&render(&e3), 0), note(&old, 0)) < 1e-5);
}

#[test]
fn malformed_or_empty_instruments_are_refused_and_change_nothing() {
    let d = dir("bad");
    std::fs::write(d.join("empty.sfz"), "<group> volume=-3").unwrap();
    std::fs::write(d.join("missing.sfz"), "<region> sample=nope.wav").unwrap();
    std::fs::write(d.join("junk.sf2"), b"not a soundfont at all").unwrap();
    std::fs::write(d.join("junk.dspreset"), "<DecentSampler><groups><group>").unwrap();
    std::fs::write(d.join("other.dspreset"), "<html><body/></html>").unwrap();
    std::fs::write(d.join("none.dspreset"), "<DecentSampler><groups><group><sample path=\"x.wav\"/></group></groups></DecentSampler>")
        .unwrap();
    std::fs::write(d.join("x.txt"), "hi").unwrap();
    let e = engine();
    let (rev, n) = (e.revision(), e.project().sources.len());
    for (f, why) in [
        ("empty.sfz", "no playable"),
        ("missing.sfz", "nope.wav"),
        ("junk.sf2", "SoundFont"),
        ("junk.dspreset", "broken"),
        ("other.dspreset", "not a Decent Sampler"),
        ("none.dspreset", "x.wav"),
        ("x.txt", "not an SFZ"),
        ("absent.sfz", "absent"),
    ] {
        let err = e.chop_import(&d.join(f), None).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(err.contains(why), "{f}: {err}");
    }
    let empty = dir("bad-folder");
    assert!(e.chop_import(&empty, None).unwrap_err().to_string().contains("no WAV"));
    assert_eq!((e.revision(), e.project().sources.len()), (rev, n), "nothing changed");
}

// ---------------------------------------------------------------- Decent Sampler

fn ds_set(d: &Path) -> PathBuf {
    wav(&d.join("Samples/C4 rr1.wav"), hz(60.0), 1.0, None);
    wav(&d.join("Samples/C4 rr2.wav"), hz(60.0), 1.0, None);
    wav(&d.join("Samples/G4.wav"), hz(67.0), 1.0, Some((67, 1000, 40000)));
    wav(&d.join("Samples/noise.wav"), hz(90.0), 0.2, None);
    std::fs::write(
        d.join("Strings.dspreset"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<DecentSampler minVersion="1.0.0">
  <ui width="812" height="375"><tab name="main"/></ui>
  <groups attack="0.01" decay="0.2" sustain="0.8" release="0.6" volume="-3dB" globalTuning="0.1">
    <group name="sustain" volume="0.5" seqMode="round_robin" seqLength="2" tags="body">
      <sample path="Samples/C4 rr1.wav" rootNote="60" loNote="0" hiNote="63" seqPosition="1"/>
      <sample path="Samples/C4 rr2.wav" rootNote="60" loNote="0" hiNote="63" seqPosition="2" pan="25" glideTime="0.1"/>
      <sample path="Samples/G4.wav" rootNote="67" loNote="64" hiNote="127" loVel="1" hiVel="100" loopEnabled="true" loopCrossfade="500" release="1.2"/>
    </group>
    <group name="releases" trigger="release" volume="-12dB" silencedByTags="body">
      <sample path="Samples/noise.wav" rootNote="60" loNote="0" hiNote="127" tuning="-1"/>
    </group>
    <group name="off" enabled="false"><sample path="Samples/noise.wav"/></group>
  </groups>
  <effects><effect type="reverb"/></effects>
</DecentSampler>"#,
    )
    .unwrap();
    d.join("Strings.dspreset")
}

#[test]
fn a_decent_sampler_preset_maps_groups_samples_round_robin_release_and_choke() {
    let d = dir("ds");
    let file = ds_set(&d);
    let i = dspreset::import(&file).unwrap();
    assert_eq!((i.name.as_str(), i.format), ("Strings", "Decent Sampler"));
    let r = &i.inst.regions;
    assert_eq!(r.len(), 4, "the switched-off group is left out");
    let db = |x: f32| 20.0 * x.log10();
    // inherited: the ADSR from <groups>, the levels multiplied, the tunings added
    assert_eq!((r[0].eg.attack, r[0].eg.decay, r[0].eg.sustain, r[0].eg.release), (0.01, 0.2, 0.8, 0.6));
    assert!((r[0].volume - (-3.0 + db(0.5))).abs() < 1e-4, "{}", r[0].volume);
    assert!((r[0].tune - 10.0).abs() < 1e-4);
    assert_eq!((r[0].lokey, r[0].hikey, r[0].keycenter), (0, 63, 60.0));
    assert_eq!((r[0].seq_length, r[0].seq_position, r[1].seq_position), (2, 1, 2));
    assert_eq!(r[1].pan, 0.25);
    // a sample's own release; its loop with the crossfade baked into a copy
    assert_eq!(
        (r[2].eg.release, r[2].hivel, r[2].loop_mode, r[2].loop_start, r[2].loop_end),
        (1.2, 100, LoopMode::Continuous, 1000, Some(40000))
    );
    let xf = i.samples.iter().find(|s| s.key == r[2].sample).unwrap();
    assert!(matches!(xf.data, SampleData::Crossfade { start: 1000, end: 40000, frames: 500, power: true, .. }), "{:?}", xf.data);
    // the release group: trigger, level, tuning; silenced by the body's tag
    assert_eq!(r[3].trigger, Trigger::Release);
    assert!((r[3].volume - (-12.0 - 3.0)).abs() < 1e-4);
    assert!((r[3].tune - (-100.0 + 10.0)).abs() < 1e-4);
    assert!(r[0].group > 0 && r[3].off_by == r[0].group, "choke by tag");
    for w in ["<ui>", "<effects>", "glideTime", "switched off"] {
        assert!(i.warnings.iter().any(|x| x.contains(w)), "{w}: {:?}", i.warnings);
    }
    // in the studio: C4 alternates its round robins, G4 plays (crossfaded copy), and plays out
    let e = engine();
    let ci = e.chop_import(&file, None).unwrap();
    assert_eq!(ci.samples, 4);
    play(&e, &ci, &[(60, 1.0), (67, 0.7)]);
    let out = render(&e);
    assert!(cents(freq(note(&out, 0)), f64::from(hz(60.0)) * 2f64.powf(10.0 / 1200.0)).abs() < 3.0);
    assert!(cents(freq(note(&out, 1)), f64::from(hz(67.0)) * 2f64.powf(10.0 / 1200.0)).abs() < 3.0);
    let baked =
        ci.sources.iter().filter_map(|id| e.project().sources.iter().find(|s| s.id == *id).cloned()).find(|s| s.name == "G4").unwrap();
    assert!(!baked.path.ends_with("Samples/G4.wav"), "the crossfade is baked into a copy: {}", baked.path);
}

// ---------------------------------------------------------------- folders

#[test]
fn a_folder_maps_by_note_velocity_and_round_robin_tokens() {
    let d = dir("folder");
    // named with C4 = 60, two velocity layers and two round robins on C4
    for (name, key) in
        [("Keys C4 v40 rr1", 60.0), ("Keys C4 v40 rr2", 60.0), ("Keys C4 v110", 60.0), ("Keys G4 v40", 67.0), ("Keys C5 v100", 72.0)]
    {
        wav(&d.join(format!("{name}.wav")), hz(key), 1.0, None);
    }
    let i = folder::import(&d).unwrap();
    assert_eq!((i.format, i.inst.regions.len(), i.samples.len()), ("Folder", 5, 5));
    let by = |n: &str| i.inst.regions.iter().find(|r| r.sample.contains(n)).unwrap().clone();
    let (a, b, c, g, h) = (by("C4 v40 rr1"), by("C4 v40 rr2"), by("C4 v110"), by("G4"), by("C5"));
    assert_eq!((a.keycenter, a.lokey, a.hikey), (60.0, 0, 63), "spread to halfway to G4");
    assert_eq!((g.keycenter, g.lokey, g.hikey), (67.0, 64, 69));
    assert_eq!((h.lokey, h.hikey), (70, 127));
    assert_eq!((a.lovel, a.hivel, c.lovel, c.hivel), (1, 75, 76, 127), "layers split halfway between 40 and 110");
    assert_eq!((a.seq_length, a.seq_position, b.seq_position), (2, 1, 2));
    assert_eq!((g.lovel, g.hivel), (1, 127), "one layer on G4");
    // named with C3 = 60 (the files sound an octave above what C4 = 60 reads): heard and fixed
    let d2 = dir("folder-c3");
    for (name, key) in [("Pad C3", 60.0), ("Pad E3", 64.0), ("Pad G3", 67.0)] {
        wav(&d2.join(format!("{name}.wav")), hz(key), 1.0, None);
    }
    let j = folder::import(&d2).unwrap();
    let mut roots: Vec<f32> = j.inst.regions.iter().map(|r| r.keycenter).collect();
    roots.sort_by(f32::total_cmp);
    assert_eq!(roots, [60.0, 64.0, 67.0], "{:?}", j.warnings);
    assert!(j.warnings.iter().any(|w| w.contains("C3 as middle C")));
    // nothing in the names and nothing pitched: one per key from C3, in name order, one-shots
    let d3 = dir("folder-hits");
    for n in ["Hit 10", "Hit 2", "Hit 1"] {
        let spec = hound::WavSpec { channels: 1, sample_rate: SR, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(d3.join(format!("{n}.wav")), spec).unwrap();
        let mut x = 12345u32;
        for k in 0..4000 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            let env = (-(k as f32) / 600.0).exp();
            w.write_sample(((x as f32 / u32::MAX as f32 - 0.5) * 20000.0 * env) as i16).unwrap();
        }
        w.finalize().unwrap();
    }
    let h = folder::import(&d3).unwrap();
    let keys: Vec<(String, u8, u8)> = h.inst.regions.iter().map(|r| (imp::stem(Path::new(&r.sample)), r.lokey, r.hikey)).collect();
    assert_eq!(keys, [("Hit 1".to_string(), 48, 48), ("Hit 2".to_string(), 49, 49), ("Hit 10".to_string(), 50, 50)]);
    assert!(h.inst.regions.iter().all(|r| r.loop_mode == LoopMode::OneShot));
    assert!(h.warnings.iter().any(|w| w.contains("from C3")));
    // through the studio: a folder import plays its right file
    let e = engine();
    let r = e.chop_import(&d, None).unwrap();
    assert_eq!(r.chop.multi.as_deref().unwrap().from.as_deref(), Some(format!("{}/", d.file_name().unwrap().to_string_lossy()).as_str()));
    play(&e, &r, &[(67, 1.0), (60, 0.2)]);
    let out = render(&e);
    assert!(cents(freq(note(&out, 0)), f64::from(hz(67.0))).abs() < 3.0);
    assert!(cents(freq(note(&out, 1)), f64::from(hz(60.0))).abs() < 3.0);
}
