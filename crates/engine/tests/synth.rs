//! The built-in synth: channel model and ops, playback from patterns and the MIDI keyboard,
//! catalog, and the DSP acceptance measurements (aliasing, clicks, loudness, determinism).

use std::sync::Arc;

use wave_engine::midi::MidiMsg;
use wave_engine::poly::params::{self, ix};
use wave_engine::poly::{lab, presets, tables, voice, SynthInst};
use wave_engine::synth::Dest;
use wave_engine::*;

const SR: u32 = 48000;
const BLOCK: usize = 256;

fn synth_channel(id: Id, preset: &str) -> Channel {
    Channel {
        func: Default::default(),
        midi_out: None,
        frozen: false,
        id,
        name: preset.into(),
        color: "#9b7cf8".into(),
        src: ChannelSrc::Synth { synth: poly::preset_state(preset).unwrap() },
        vol: VOL_UNITY,
        pan: 0.0,
        mute: false,
        solo: false,
        insert: None,
        root: 60,
        group: None,
        harmony_of: None,
    }
}

/// An empty project (no master limiter) with one synth channel and one pattern clip.
fn song(preset: &str, notes: &[(f32, f32, u8)], beats: f64) -> (Project, Id) {
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    let id = p.alloc_id();
    p.channels.push(synth_channel(id, preset));
    let pid = p.alloc_id();
    p.patterns = vec![Pattern {
        id: pid,
        name: "P".into(),
        color: "#e0a3da".into(),
        len: beats,
        min_len: beats,
        bar: 4.0,
        notes: notes.iter().map(|&(s, l, k)| Note::new(id, s, l, Some(k))).collect(),
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    }];
    let cid = p.alloc_id();
    p.clips = vec![Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: cid,
        track: 0,
        start: 0.0,
        len: beats,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: pid,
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
    }];
    (p, id)
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0f32, |m, v| m.max(v.abs()))
}

#[test]
fn synth_channels_round_trip_and_old_projects_still_load() {
    let (p, id) = song("Pad Warm", &[], 4.0);
    let json = serde_json::to_value(&p).unwrap();
    let ch = json["channels"].as_array().unwrap().iter().find(|c| c["id"] == id).unwrap();
    assert_eq!(ch["kind"], "synth");
    assert_eq!(ch["synth"]["preset"], "Pad Warm");
    assert_eq!(ch["synth"]["params"].as_object().unwrap().len(), params::SYNTH_COUNT);
    let back: Project = serde_json::from_value(json).unwrap();
    assert_eq!(back, p);
    // a synth channel written without its `synth` object plays the default patch
    let c: Channel = serde_json::from_str(r##"{"id":7,"name":"S","color":"#fff","kind":"synth"}"##).unwrap();
    assert_eq!(c.src, ChannelSrc::Synth { synth: SynthState::default() });
}

#[test]
fn put_channel_validates_synth_params_and_takes_the_fast_path() {
    let (mut p, id) = song("Pad Warm", &[], 4.0);
    let mut c = p.channel(id).unwrap().clone();
    if let ChannelSrc::Synth { synth } = &mut c.src {
        synth.params.insert("flt_cutoff".into(), 900.0);
        synth.preset = None;
    }
    let d = ops::apply(&mut p, &Op::PutChannel { channel: c.clone(), index: None }).unwrap();
    assert!(d.params && !d.timeline, "a knob on a synth must not rebuild the timeline: {d:?}");
    let mut bad = c.clone();
    if let ChannelSrc::Synth { synth } = &mut bad.src {
        synth.params.insert("nope".into(), 1.0);
    }
    assert!(ops::apply(&mut p, &Op::PutChannel { channel: bad, index: None }).is_err());
    let mut nan = c;
    if let ChannelSrc::Synth { synth } = &mut nan.src {
        synth.params.insert("flt_res".into(), f64::NAN);
    }
    assert!(ops::apply(&mut p, &Op::PutChannel { channel: nan, index: None }).is_err());
}

#[test]
fn patterns_play_synth_channels_deterministically() {
    let (p, _) = song("Supersaw Hymn", &[(0.0, 4.0, 60), (4.0, 4.0, 64), (8.0, 8.0, 67)], 4.0);
    let e = Engine::new(p, Arc::new(NoPlugins));
    let a = e.render(0.0, 4.0, 0.5, SR).unwrap();
    let b = e.render(0.0, 4.0, 0.5, SR).unwrap();
    assert!(peak(&a) > 0.05, "synth pattern is silent");
    assert_eq!(a, b, "offline renders must be bit-identical");
    // the first note starts on the downbeat (within the drive's oversampler latency + attack)
    let first = a.iter().step_by(2).position(|v| v.abs() > 1e-4).unwrap();
    assert!(first < 200, "onset at {first}");
}

#[test]
fn muting_a_synth_channel_silences_it() {
    let (mut p, id) = song("Supersaw Hymn", &[(0.0, 4.0, 60)], 2.0);
    p.channels.iter_mut().find(|c| c.id == id).unwrap().mute = true;
    let x = Engine::new(p, Arc::new(NoPlugins)).render(0.0, 2.0, 0.2, SR).unwrap();
    assert_eq!(peak(&x), 0.0);
}

/// Renders `frames` of output and returns the peak of the master bus.
fn run(rt: &mut Rt, frames: usize) -> f32 {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut pk = 0f32;
    let mut done = 0;
    while done < frames {
        let n = BLOCK.min(frames - done);
        rt.process(&mut l[..n], &mut r[..n], None);
        pk = l[..n].iter().chain(r[..n].iter()).fold(pk, |a, x| a.max(x.abs()));
        done += n;
    }
    pk
}

#[test]
fn preset_browser_auditions_the_loaded_preset_without_editing_the_project() {
    let (p, id) = song("Pad Warm", &[], 4.0);
    let e = Engine::new(p, Arc::new(NoPlugins));
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let revision = e.revision();

    e.preview_synth_preset(id, "808 Deep"); // a stale UI request
    assert_eq!(run(&mut rt, SR as usize / 5), 0.0);

    e.preview_synth_preset(id, "Pad Warm");
    assert!(run(&mut rt, SR as usize / 2) > 0.01);
    assert!(run(&mut rt, SR as usize / 2) > 0.01, "the pad needs time to open up");
    assert_eq!(e.shared().preview_pos(), -1.0, "no sample-player waveform for a synth preview");
    assert_eq!(e.revision(), revision);

    let pid = e.project().patterns[0].id;
    e.pattern_play(Some(pid), 0.0, None).unwrap();
    run(&mut rt, SR as usize / 100); // allow the short fade when playback starts
    e.preview_synth_preset(id, "Pad Warm");
    assert_eq!(run(&mut rt, SR as usize / 2), 0.0);

    e.play(0.0);
    e.preview_synth_preset(id, "Pad Warm");
    assert_eq!(run(&mut rt, SR as usize / 2), 0.0);
}

#[test]
fn the_midi_keyboard_plays_a_synth_channel_and_parameter_edits_reach_it() {
    let (p, id) = song("Pad Warm", &[], 4.0);
    let e = Engine::new(p, Arc::new(NoPlugins));
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.midi_configure(Some(id), true);
    assert_eq!(run(&mut rt, SR as usize / 10), 0.0);
    e.midi_event(MidiMsg::NoteOn { ch: 0, key: 60, vel: 100 });
    e.midi_event(MidiMsg::ModWheel { ch: 0, value: 127 });
    let held = run(&mut rt, SR as usize);
    assert!(held > 0.01, "held key is silent ({held})");
    // a knob: the output trim down 30 dB, through PutChannel on the running instance
    let mut c = e.project().channel(id).unwrap().clone();
    if let ChannelSrc::Synth { synth } = &mut c.src {
        synth.params.insert("fx_out".into(), -30.0);
    }
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
    run(&mut rt, SR as usize / 10);
    let quiet = run(&mut rt, SR as usize / 4);
    assert!(quiet < held * 0.1, "trim did not reach the instance: {quiet} vs {held}");
    e.midi_event(MidiMsg::NoteOff { ch: 0, key: 60 });
    run(&mut rt, SR as usize * 9); // 2.4 s release + 3.5 s reverb tail
    assert!(run(&mut rt, SR as usize / 10) < 1e-6);
    // removing the channel drops its instance
    e.apply(&[Op::RemoveChannel { id }], false, None).unwrap();
    e.midi_event(MidiMsg::NoteOn { ch: 0, key: 60, vel: 100 });
    run(&mut rt, SR as usize / 10);
}

#[test]
fn the_catalog_lists_sections_and_complete_presets() {
    let cat = catalog::catalog();
    let ids: Vec<&str> = cat.synth.sections.iter().map(|s| s.id).collect();
    assert_eq!(
        ids,
        [
            "osc1", "osc2", "subnoise", "unison", "analog", "filter", "ampenv", "modenv", "lfo1", "lfo2", "matrix", "voice", "fx",
            "macros", "arp"
        ]
    );
    assert!(cat.synth.presets.len() >= 30);
    let mut names: Vec<&str> = cat.synth.presets.iter().map(|p| p.name).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), cat.synth.presets.len(), "preset names must be unique");
    for p in &cat.synth.presets {
        assert_eq!(p.params.len(), params::SYNTH_COUNT, "{}", p.name);
        assert!(cat.synth.categories.contains(&p.category), "{}", p.name);
        for (k, v) in &p.params {
            let d = &params::PARAMS[params::index_of(k).unwrap()];
            assert!(*v >= d.min && *v <= d.max, "{}: {k} = {v} out of range", p.name);
        }
    }
    for c in ["808 Deep", "808 Distorted"] {
        assert!(names.contains(&c));
    }
    // the JSON the UI reads
    let j = serde_json::to_value(&cat).unwrap();
    assert_eq!(j["synth"]["sections"][0]["params"][0]["id"], "o1_wave");
    assert!(j["synth"]["sections"][0]["params"][0]["options"].is_array());
}

#[test]
fn saw_and_square_stay_alias_free_up_to_c7() {
    for k in [24, 48, 72, 96, 108] {
        let f = 440.0 * 2f64.powf((k as f64 - 69.0) / 12.0);
        for (w, sh) in [(tables::SAW, 0.0), (tables::SQUARE, 0.0), (tables::SQUARE, 0.6)] {
            let x = voice::render_osc(w, sh, f as f32, SR as f32, SR as usize);
            let snr = lab::alias_snr(&x, f, SR as f64, SR as f64 / 2.0);
            assert!(snr > 60.0, "wave {w} shape {sh} key {k}: alias SNR {snr:.1} dB");
        }
    }
}

#[test]
fn the_click_detector_catches_cuts_and_steps() {
    let sine: Vec<f32> = (0..48000).map(|i| (i as f32 * 0.0137).sin() * 0.5).collect();
    assert!(lab::click_flags(&sine, SR as f32, 3.0).is_empty());
    let mut cut = sine.clone();
    cut[24000..].fill(0.0);
    assert_eq!(lab::click_flags(&cut, SR as f32, 3.0).len(), 1);
    let mut step = sine;
    step[30000..].iter_mut().for_each(|v| *v += 0.05);
    assert_eq!(lab::click_flags(&step, SR as f32, 3.0).len(), 1);
}

fn clicks(l: &[f32], r: &[f32]) -> usize {
    lab::click_flags(l, SR as f32, 3.0).len() + lab::click_flags(r, SR as f32, 3.0).len()
}

#[test]
fn stealing_retriggering_legato_and_preset_changes_do_not_click() {
    let sr = SR as f32;
    let ms = |x: f32| (x * sr / 1000.0) as u32;
    let all = presets::all();
    for name in [
        "808 Deep",
        "808 Distorted",
        "808 Glide",
        "Supersaw Hymn",
        "Growl Bass",
        "FM Bass",
        "Sync Bass",
        "Click Bass",
        "Pluck Progressive",
        "Lead Sync",
        "EP FM",
        "Pad Motion",
        "Ladder Bass",
        "Melodic Bass",
        "Bite Lead",
        "Analog Pad",
        "Analog Keys",
    ] {
        let i = all.iter().position(|p| p.name == name).unwrap();
        let (p, next) = (&all[i], &all[(i + 1) % all.len()]);
        let key = p.probe_key();
        // 20 stacked notes: 4 voices are stolen
        let mut s = SynthInst::new(1, p.patch, sr);
        for n in 0..20u32 {
            s.note(ms(30.0 * n as f32), ms(1000.0), (key as u32 - 12 + 2 * n) as u8, 0.8, Dest::Click);
        }
        let (l, r) = lab::run(&mut s, 1.5, sr);
        assert!(s.active_voices() <= 20);
        assert_eq!(clicks(&l, &r), 0, "{name}: steal");
        // retrigger with gaps and overlaps, mono and legato with glide, and the preset's own
        // mode (poly overlaps of distorted 808s are left out: two square-ish waves whose edges
        // happen to coincide read as a spike to the detector, see docs/synth.md)
        let own = p.patch[ix::V_MODE];
        for mode in [own, 1.0, 2.0] {
            let mut q = p.patch;
            q[ix::V_MODE] = mode;
            q[ix::V_GLIDE] = 80.0;
            let mut s = SynthInst::new(1, q, sr);
            for n in 0..6 {
                s.note(ms(150.0 * n as f32), ms(if n % 2 == 0 { 120.0 } else { 220.0 }), key + [0, 7, 3, 12, 5, 0][n], 0.8, Dest::Click);
            }
            let (l, r) = lab::run(&mut s, 1.6, sr);
            assert_eq!(clicks(&l, &r), 0, "{name}: retrigger in mode {mode}");
        }
        // preset change on held notes
        let mut s = SynthInst::new(1, p.patch, sr);
        s.note(0, ms(1200.0), key, 0.8, Dest::Click);
        s.note(ms(100.0), ms(1100.0), key + 7, 0.8, Dest::Click);
        let (mut l, mut r) = lab::run(&mut s, 0.6, sr);
        s.set_patch(&next.patch);
        let (l2, r2) = lab::run(&mut s, 1.2, sr);
        l.extend(l2);
        r.extend(r2);
        assert_eq!(clicks(&l, &r), 0, "{name} → {}: preset change", next.name);
    }
}

#[test]
fn presets_are_loudness_matched() {
    let sr = SR as f32;
    for p in presets::all() {
        let (l, r) = lab::probe(p, sr);
        let (lufs, tp) = lab::loudness(&l, &r, sr);
        // polyphonic patches play 12 dB lower (POLY_HEADROOM) so chords fit below full scale
        let hr = if p.patch[ix::V_MODE] == 0.0 { 20.0 * poly::POLY_HEADROOM.log10() as f64 } else { 0.0 };
        let target = if matches!(p.category, "808" | "Bas" | "Pad") { -19.0 } else { -18.0 } + hr;
        assert!(tp <= -2.9 + hr, "{}: true peak {tp:.1} dBTP", p.name);
        // short, peaky sounds hit the true-peak ceiling before the loudness target
        let peak_limited = tp > -3.2 + hr;
        assert!(
            (lufs - target).abs() <= 1.5 || (peak_limited && lufs < target),
            "{}: {lufs:.1} LUFS (target {target}), {tp:.1} dBTP",
            p.name
        );
    }
}

#[test]
fn a_patch_change_on_an_idle_instance_applies_at_once() {
    let sr = SR as f32;
    let all = presets::all();
    let mut s = SynthInst::new(1, all[0].patch, sr);
    s.set_patch(&all[1].patch);
    s.note(0, 4800, 48, 0.8, Dest::Click);
    let (a, _) = lab::run(&mut s, 0.3, sr);
    let mut t = SynthInst::new(1, all[1].patch, sr);
    t.note(0, 4800, 48, 0.8, Dest::Click);
    let (b, _) = lab::run(&mut t, 0.3, sr);
    assert_eq!(a, b);
}

/// A sequenced note's own pan moves that note in the synth's stereo image.
#[test]
fn a_notes_pan_moves_it_left_or_right() {
    let sr = SR as f32;
    let patch = presets::all()[0].patch;
    let energy = |pan: f32| {
        let mut s = SynthInst::new(1, patch, sr);
        s.note_pan(0, 9600, 48, 0.8, Dest::Click, pan);
        let (l, r) = lab::run(&mut s, 0.3, sr);
        (l.iter().map(|x| x * x).sum::<f32>(), r.iter().map(|x| x * x).sum::<f32>())
    };
    let (cl, cr) = energy(0.0);
    let (rl, rr) = energy(1.0);
    let (ll, lr) = energy(-1.0);
    assert!(cl > 0.0 && cr > 0.0);
    assert!(rr > rl * 2.0 && rl < cl * 0.5, "right: {rl} {rr} (centre {cl} {cr})");
    assert!(ll > lr * 2.0 && lr < cr * 0.5, "left: {ll} {lr} (centre {cl} {cr})");
}

/// The in-browser mock backend serves the same synth catalog as the engine: a generated copy in
/// ui/src/api/synthCatalog.ts. Regenerate with `WAVE_UPDATE_UI=1 cargo test -p wave-engine --test synth`.
#[test]
fn the_ui_mock_catalog_is_current() {
    let json = serde_json::to_string_pretty(&poly::catalog()).unwrap();
    let want = format!("// Generated from crates/engine/src/poly by `WAVE_UPDATE_UI=1 cargo test -p wave-engine --test synth`. Do not edit.\nimport type {{ SynthCatalog }} from './types';\n\nexport const SYNTH_CATALOG: SynthCatalog = {json};\n");
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/api/synthCatalog.ts");
    if std::env::var("WAVE_UPDATE_UI").is_ok() {
        std::fs::write(&path, &want).unwrap();
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
    // a rounded-off zero keeps its sign, and macOS and Linux round it off from different sides
    let zeros = |s: &str| s.replace("-0.0,", "0.0,").replace("-0.0\n", "0.0\n");
    assert!(
        zeros(&have) == zeros(&want),
        "ui/src/api/synthCatalog.ts is stale: run WAVE_UPDATE_UI=1 cargo test -p wave-engine --test synth"
    );
}

/// Mean power of `l`/`r` over `[a, b)` seconds.
fn power(l: &[f32], r: &[f32], a: f32, b: f32) -> f64 {
    let (a, b) = ((a * SR as f32) as usize, (b * SR as f32) as usize);
    (a..b).map(|i| (l[i] as f64).powi(2) + (r[i] as f64).powi(2)).sum::<f64>() / (b - a) as f64
}

/// A six-note chord of `patch`, rendered with only the notes in `on` sounding (the others are
/// struck at velocity 0, so every voice gets the same random start phases as in the full chord).
fn chord(patch: &params::Patch, k0: u8, on: impl Fn(usize) -> bool) -> (Vec<f32>, Vec<f32>) {
    let sr = SR as f32;
    let mut s = SynthInst::new(1, *patch, sr);
    for (i, d) in [0u8, 4, 7, 12, 16, 19].into_iter().enumerate() {
        s.note(0, sr as u32, k0 + d, if on(i) { 1.0 } else { 0.0 }, Dest::Click);
    }
    lab::run(&mut s, 1.5, sr)
}

/// Energy of `a − b` against the energy of `b`, in dB.
fn residual_db(a: &[f32], b: &[f32]) -> f64 {
    let e: f64 = a.iter().zip(b).map(|(x, y)| ((x - y) as f64).powi(2)).sum();
    let r: f64 = b.iter().map(|y| (*y as f64).powi(2)).sum();
    10.0 * (e / r.max(1e-30)).log10()
}

#[test]
fn a_chord_is_the_sum_of_its_notes() {
    // an output limiter used to squash chords by 5–11 dB: notes got quieter and the tone
    // changed as keys were added. Without global drive a polyphonic patch is linear: the chord
    // is exactly its notes played alone, added up.
    for p in presets::all().iter().filter(|p| p.patch[ix::V_MODE] == 0.0 && p.patch[ix::FX_DRIVE] == 0.0) {
        let k0 = p.probe_key();
        let (l, r) = chord(&p.patch, k0, |_| true);
        let (mut sl, mut sr) = (vec![0f32; l.len()], vec![0f32; r.len()]);
        for k in 0..6 {
            let (a, b) = chord(&p.patch, k0, |i| i == k);
            sl.iter_mut().zip(a).for_each(|(s, x)| *s += x);
            sr.iter_mut().zip(b).for_each(|(s, x)| *s += x);
        }
        // a patch with less than full velocity tracking still sounds notes struck at velocity 0:
        // each render above holds the other five of those, so take them out again
        let (a, b) = chord(&p.patch, k0, |_| false);
        sl.iter_mut().zip(a).for_each(|(s, x)| *s -= 5.0 * x);
        sr.iter_mut().zip(b).for_each(|(s, x)| *s -= 5.0 * x);
        let db = residual_db(&l, &sl).max(residual_db(&r, &sr));
        assert!(db < -60.0, "{}: chord departs from the sum of its notes ({db:.0} dB)", p.name);
    }
}

#[test]
fn polyphonic_presets_keep_global_drive_off() {
    // the global drive saturates the sum of all notes: on a chord it adds intermodulation
    // (−8 to −17 dB on four notes), so poly presets get their grit from the per-voice drive
    for p in presets::all().iter().filter(|p| p.patch[ix::V_MODE] == 0.0) {
        assert_eq!(p.patch[ix::FX_DRIVE], 0.0, "{}", p.name);
    }
}

#[test]
fn chords_fit_below_full_scale_without_clicks() {
    // presets are levelled for one note; an 8-note chord of a keys patch is 9–13 dB louder
    let sr = SR as f32;
    for p in presets::all() {
        let mut s = SynthInst::new(1, p.patch, sr);
        let k0 = p.probe_key();
        for (i, d) in [0u8, 4, 7, 11, 14, 16, 19, 24].into_iter().enumerate() {
            s.note((i as f32 * 0.003 * sr) as u32, (1.0 * sr) as u32, k0 + d, 0.8, Dest::Click);
        }
        let (l, r) = lab::run(&mut s, 1.6, sr);
        let pk = peak(&l).max(peak(&r));
        assert!(pk <= 1.0, "{}: chord peak {:.1} dBFS", p.name, 20.0 * pk.log10());
        assert_eq!(clicks(&l, &r), 0, "{}: chord", p.name);
    }
}

#[test]
fn switching_poly_and_mono_glides_the_headroom() {
    let sr = SR as f32;
    let p = presets::all().iter().find(|p| p.name == "Pad Warm").unwrap();
    let mut s = SynthInst::new(1, p.patch, sr);
    s.note(0, (2.0 * sr) as u32, 60, 1.0, Dest::Click);
    let (mut l, mut r) = lab::run(&mut s, 0.5, sr);
    let mut q = p.patch;
    q[ix::V_MODE] = 1.0;
    s.set_patch(&q);
    let (l2, r2) = lab::run(&mut s, 0.5, sr);
    l.extend(l2);
    r.extend(r2);
    assert_eq!(clicks(&l, &r), 0);
    // the level steps up by the headroom, without a click
    let db = 10.0 * (power(&l, &r, 0.8, 0.95) / power(&l, &r, 0.3, 0.45)).log10();
    assert!(db > 6.0, "mono against poly: {db:+.1} dB");
}

#[test]
fn notes_of_a_chord_do_not_glide_from_each_other() {
    // poly glide used to slide every note of a chord from the note struck just before it
    // (a smeared, detuned chord); notes struck together now share the glide origin
    let sr = SR as f32;
    let p = presets::all().iter().find(|p| p.name == "Supersaw Hymn").unwrap();
    let render = |glide: f32, spread: f32| {
        let mut q = p.patch;
        q[ix::V_MODE] = 0.0;
        q[ix::V_GLIDE] = glide;
        let mut s = SynthInst::new(1, q, sr);
        for (i, k) in [60u8, 64, 67, 72].into_iter().enumerate() {
            s.note((i as f32 * spread * sr) as u32, sr as u32, k, 0.9, Dest::Click);
        }
        lab::run(&mut s, 1.0, sr)
    };
    // the first chord has nothing before it: exactly the chord without glide, struck at once
    // or rolled over 15 ms
    for spread in [0.0, 0.005] {
        assert_eq!(render(300.0, spread), render(0.0, spread), "spread {spread}");
    }
}

#[test]
fn wavetables_scan_their_frames_and_the_catalog_draws_them() {
    let cat = poly::catalog();
    assert_eq!(cat.waves.len(), params::WAVES.len());
    for (w, frames) in cat.waves.iter().enumerate() {
        assert_eq!(frames.len(), tables::frames(w as u8), "wave {w}");
        for f in frames {
            assert_eq!(f.len(), 96);
            let pk = f.iter().fold(0f32, |m, v| m.max(v.abs()));
            assert!((0.7..=1.001).contains(&pk), "wave {w}: peak {pk}");
        }
    }
    // Position moves through the frames: the start and the end of a table differ, and halfway
    // between two frames is between them
    let x0 = voice::render_osc(tables::HARMONICS, 0.0, 110.0, SR as f32, 4800);
    let x1 = voice::render_osc(tables::HARMONICS, 1.0, 110.0, SR as f32, 4800);
    let diff: f32 = x0.iter().zip(&x1).map(|(a, b)| (a - b).abs()).sum::<f32>() / x0.len() as f32;
    assert!(diff > 0.1, "Harmonics: position 0 and 1 sound alike ({diff})");
}

#[test]
fn warps_stay_clean_up_to_c6() {
    // live phase warps cannot be band-limited exactly; the mip choice and the smooth warp curves
    // keep them above 50 dB SNR to C6 (docs/synth.md: `synth_lab warps`)
    for (mode, amt) in [(voice::warp::SYNC, 0.6), (voice::warp::BEND, 0.6), (voice::warp::ASYM, 1.0), (voice::warp::FM, 0.6)] {
        for k in [36, 60, 84] {
            let f = 440.0 * 2f64.powf((k as f64 - 69.0) / 12.0);
            let x = voice::render_warped(tables::SAW, 0.0, mode, amt, f as f32, SR as f32, SR as usize);
            let snr = lab::alias_snr(&x, f, SR as f64, 20000.0);
            assert!(snr > 50.0, "warp {mode} key {k}: {snr:.1} dB");
        }
    }
}

#[test]
fn an_lfo_rise_fades_its_depth_in_from_the_note_start() {
    // vibrato (LFO 1 → pitch) with a 500 ms rise: 10–60 ms hold their pitch, later the
    // pitch moves
    let sr = SR as f32;
    let mut p = params::defaults();
    p[ix::O1_WAVE] = 0.0;
    p[ix::L1_RATE] = 6.0;
    p[ix::L1_RISE] = 500.0;
    p[ix::M1_SRC] = 2.0;
    p[ix::M1_DST] = 0.0;
    p[ix::M1_AMT] = 2.0; // ±~1 st
    let mut s = SynthInst::new(1, p, sr);
    s.note(0, sr as u32, 69, 0.8, Dest::Click);
    let (l, _) = lab::run(&mut s, 1.0, sr);
    // period (zero-crossing spacing) spread in a window
    let spread = |a: usize, b: usize| {
        let z: Vec<usize> = (a + 1..b).filter(|&i| l[i - 1] <= 0.0 && l[i] > 0.0).collect();
        let d: Vec<f32> = z.windows(2).map(|w| (w[1] - w[0]) as f32).collect();
        let (lo, hi) = d.iter().fold((f32::MAX, 0f32), |(lo, hi), &v| (lo.min(v), hi.max(v)));
        hi - lo
    };
    let early = spread((0.01 * sr) as usize, (0.06 * sr) as usize);
    let late = spread((0.6 * sr) as usize, (0.9 * sr) as usize);
    assert!(early <= 2.0, "pitch moves during the rise: {early}");
    assert!(late >= 6.0, "no vibrato after the rise: {late}");
}

#[test]
fn old_polish_preset_names_load_as_their_english_names() {
    // a project saved before 0.9.30: a synth channel named after its preset, an insert named
    // after the channel, a sampler and a synth the user named themselves
    let mut p = Project::empty();
    let mut old = synth_channel(900, "Arp Digital");
    old.name = "Arp Cyfrowy".into();
    if let ChannelSrc::Synth { synth } = &mut old.src {
        synth.preset = Some("Arp Cyfrowy".into());
    }
    let mut mine = synth_channel(901, "Organ");
    mine.name = "My organ".into();
    p.channels.push(old);
    p.channels.push(mine);
    p.inserts[1].name = "Arp Cyfrowy".into();
    p.patterns[0].name = "Pattern 1 – Arp Cyfrowy".into();
    let sampler_named = p.channels[0].name.clone();
    p.channels[0].name = "Smyczki".into(); // a sampler: the user's own word, kept

    p.migrate();
    let ch = |id| p.channels.iter().find(|c| c.id == id).unwrap();
    assert_eq!(ch(900).name, "Arp Digital");
    match &ch(900).src {
        ChannelSrc::Synth { synth } => assert_eq!(synth.preset.as_deref(), Some("Arp Digital")),
        _ => unreachable!(),
    }
    assert_eq!(ch(901).name, "My organ");
    assert_eq!(p.inserts[1].name, "Arp Digital");
    assert_eq!(p.patterns[0].name, "Pattern 1 – Arp Digital");
    assert_eq!(p.channels[0].name, "Smyczki", "{sampler_named} renamed by the user stays");
    // the CLI still takes an old name
    assert_eq!(poly::preset_state("Klawisz Miękki").unwrap().preset.as_deref(), Some("Keys Soft"));
    // idempotent
    let q = p.clone();
    p.migrate();
    assert_eq!(p, q);
}

#[test]
fn every_legacy_name_points_at_a_preset() {
    for (old, new) in presets::LEGACY_NAMES {
        assert!(presets::all().iter().any(|p| p.name == *new), "{old} → {new}");
        assert!(!presets::all().iter().any(|p| p.name == *old), "{old} is still a preset name");
    }
}

/// One note of `patch` alone on instance `chan`, `secs` long.
fn note_of(patch: &params::Patch, chan: Id, key: u8, secs: f32) -> (Vec<f32>, Vec<f32>) {
    let sr = SR as f32;
    let mut s = SynthInst::new(chan, *patch, sr);
    s.note(0, (secs * sr) as u32, key, 0.8, Dest::Click);
    lab::run(&mut s, secs + 0.3, sr)
}

/// Frequency of `x` over `[a, b)` seconds by rising zero crossings.
fn pitch(x: &[f32], a: f32, b: f32) -> f32 {
    let (a, b) = ((a * SR as f32) as usize, (b * SR as f32) as usize);
    let (mut first, mut last, mut n) = (0usize, 0usize, 0usize);
    for i in a + 1..b {
        if x[i - 1] <= 0.0 && x[i] > 0.0 {
            if n == 0 {
                first = i;
            }
            last = i;
            n += 1;
        }
    }
    (n - 1) as f32 * SR as f32 / (last - first) as f32
}

fn sine_patch() -> params::Patch {
    let mut p = params::defaults();
    p[ix::O1_WAVE] = tables::SINE as f32;
    p[ix::FLT_CUTOFF] = 20000.0;
    p
}

#[test]
fn analog_character_is_off_by_default_and_every_render_repeats() {
    let d = params::defaults();
    assert_eq!(d[ix::FLT_MODEL], 0.0);
    assert_eq!(d[ix::AN_DRIFT], 0.0);
    assert_eq!(d[ix::AN_VAR], 0.0);
    assert_eq!(d[ix::AN_PHASE], 0.0);
    assert!(d[ix::FLT_HPF] <= params::HPF_OFF);
    // drift, variance, free phase and an analog model: the same channel renders the same twice
    for name in ["Analog Pad", "Ladder Bass", "Bite Lead"] {
        let p = presets::by_name(name).unwrap();
        let k = p.probe_key();
        let mut a = SynthInst::new(3, p.patch, SR as f32);
        let mut b = SynthInst::new(3, p.patch, SR as f32);
        for s in [&mut a, &mut b] {
            for n in 0..4u32 {
                s.note(n * 6000, 20000, k + 3 * n as u8, 0.8, Dest::Click);
            }
        }
        assert_eq!(lab::run(&mut a, 1.5, SR as f32), lab::run(&mut b, 1.5, SR as f32), "{name}");
    }
}

#[test]
fn drift_wanders_slowly_within_a_few_cents() {
    let mut p = sine_patch();
    p[ix::V_MODE] = 1.0;
    let (still, _) = note_of(&p, 1, 69, 4.0);
    p[ix::AN_DRIFT] = 100.0;
    let (moving, _) = note_of(&p, 1, 69, 4.0);
    let cents = |f: f32| 1200.0 * (f / 440.0).log2();
    let flat: Vec<f32> = (0..8).map(|i| cents(pitch(&still, 0.2 + 0.45 * i as f32, 0.6 + 0.45 * i as f32))).collect();
    let wander: Vec<f32> = (0..8).map(|i| cents(pitch(&moving, 0.2 + 0.45 * i as f32, 0.6 + 0.45 * i as f32))).collect();
    assert!(flat.iter().all(|c| c.abs() < 0.5), "no drift: {flat:?}");
    let (lo, hi) = wander.iter().fold((f32::MAX, f32::MIN), |(a, b), &c| (a.min(c), b.max(c)));
    assert!(hi - lo > 1.0, "drift moves the pitch: {wander:?}");
    assert!(lo > -9.0 && hi < 9.0, "drift stays within ±9 cents: {wander:?}");
}

#[test]
fn variance_gives_each_voice_card_its_own_tuning() {
    // the same key struck repeatedly rotates through the voice cards
    let mut p = sine_patch();
    p[ix::AN_VAR] = 100.0;
    let sr = SR as f32;
    let tunings = |p: &params::Patch| {
        let mut s = SynthInst::new(5, *p, sr);
        for n in 0..6u32 {
            s.note((n as f32 * 0.5 * sr) as u32, (0.4 * sr) as u32, 69, 0.8, Dest::Click);
        }
        let (l, _) = lab::run(&mut s, 3.2, sr);
        (0..6).map(|n| 1200.0 * (pitch(&l, 0.5 * n as f32 + 0.05, 0.5 * n as f32 + 0.35) / 440.0).log2()).collect::<Vec<f32>>()
    };
    let spread = tunings(&p);
    let (lo, hi) = spread.iter().fold((f32::MAX, f32::MIN), |(a, b), &c| (a.min(c), b.max(c)));
    assert!(hi - lo > 2.0, "voices differ: {spread:?}");
    assert!(lo > -10.0 && hi < 10.0, "within ±9 cents: {spread:?}");
    // and it is the same every time (cards are fixed per channel)
    assert_eq!(spread, tunings(&p));
    p[ix::AN_VAR] = 0.0;
    assert!(tunings(&p).iter().all(|c| c.abs() < 0.5));
}

#[test]
fn free_phase_starts_each_note_somewhere_else() {
    let mut p = params::defaults();
    p[ix::O1_WAVE] = tables::SAW as f32;
    let first = |p: &params::Patch| {
        let sr = SR as f32;
        let mut s = SynthInst::new(1, *p, sr);
        s.note(0, 2400, 60, 0.8, Dest::Click);
        s.note(9600, 2400, 60, 0.8, Dest::Click);
        let (l, _) = lab::run(&mut s, 0.5, sr);
        (l[200..600].to_vec(), l[9800..10200].to_vec())
    };
    let (a, b) = first(&p);
    assert!(residual_db(&a, &b) < -40.0, "reset: both notes start alike");
    p[ix::AN_PHASE] = 1.0;
    let (a, b) = first(&p);
    assert!(residual_db(&a, &b) > -10.0, "free: they start at different points");
}

#[test]
fn the_high_pass_thins_the_bass_and_is_off_at_its_minimum() {
    let mut p = params::defaults();
    p[ix::O1_WAVE] = tables::SAW as f32;
    let (base, _) = note_of(&p, 1, 36, 0.8);
    p[ix::FLT_HPF] = 20.0;
    assert_eq!(note_of(&p, 1, 36, 0.8).0, base, "20 Hz is off");
    p[ix::FLT_HPF] = 400.0;
    let (thin, _) = note_of(&p, 1, 36, 0.8);
    let e = |x: &[f32]| x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
    assert!(e(&thin) < e(&base) * 0.5, "a 400 Hz high pass takes most of a C2 saw");
}

#[test]
fn analog_models_play_every_mode_cleanly_under_heavy_modulation() {
    let sr = SR as f32;
    let ms = |x: f32| (x * sr / 1000.0) as u32;
    for model in 1..=3 {
        for mode in 0..5 {
            let mut p = params::defaults();
            p[ix::O1_WAVE] = tables::SAW as f32;
            p[ix::O2_WAVE] = tables::SQUARE as f32;
            p[ix::O2_LEVEL] = 60.0;
            p[ix::FLT_MODEL] = model as f32;
            p[ix::FLT_TYPE] = mode as f32;
            p[ix::FLT_CUTOFF] = 800.0;
            p[ix::FLT_RES] = 90.0;
            p[ix::FLT_DRIVE] = 50.0;
            p[ix::FLT_ENV] = 6.0;
            p[ix::AN_DRIFT] = 100.0;
            p[ix::AN_VAR] = 100.0;
            p[ix::AN_PHASE] = 1.0;
            p[ix::MOD_D] = 120.0;
            // LFO 1 sweeping the cutoff over ±4 octaves at 8 Hz, resonance on the mod wheel
            p[ix::L1_RATE] = 8.0;
            p[ix::M1_SRC] = 2.0;
            p[ix::M1_DST] = 7.0;
            p[ix::M1_AMT] = 50.0;
            let mut s = SynthInst::new(1, p, sr);
            for n in 0..20u32 {
                s.note(ms(40.0 * n as f32), ms(300.0), (36 + 3 * n) as u8, 0.9, Dest::Click);
            }
            let (l, r) = lab::run(&mut s, 1.5, sr);
            assert!(l.iter().chain(&r).all(|v| v.is_finite()), "model {model} mode {mode}: not finite");
            let pk = peak(&l).max(peak(&r));
            assert!(pk < 8.0, "model {model} mode {mode}: peak {pk}");
            assert!(pk > 1e-3, "model {model} mode {mode}: silent");
        }
    }
}

#[test]
fn chorus_types_widen_the_sound_and_switch_without_clicks() {
    let sr = SR as f32;
    let mut p = params::defaults();
    p[ix::O1_WAVE] = tables::SAW as f32;
    p[ix::FLT_CUTOFF] = 3000.0;
    p[ix::FX_CHORUS] = 60.0;
    let side = |l: &[f32], r: &[f32]| {
        let (s, m): (f64, f64) =
            l.iter().zip(r).fold((0.0, 0.0), |(s, m), (a, b)| (s + ((a - b) as f64).powi(2), m + ((a + b) as f64).powi(2)));
        10.0 * (s / m).log10()
    };
    for mode in 0..3 {
        p[ix::FX_CMODE] = mode as f32;
        let (l, r) = note_of(&p, 1, 57, 1.0);
        let w = side(&l[4800..], &r[4800..]);
        assert!(w > -20.0, "chorus type {mode} is stereo: side/mid {w:.1} dB");
    }
    // switching types on a held chord crossfades
    p[ix::FX_CMODE] = 0.0;
    let mut s = SynthInst::new(1, p, sr);
    for k in [48, 55, 60, 64] {
        s.note(0, (2.0 * sr) as u32, k, 0.8, Dest::Click);
    }
    let (mut l, mut r) = lab::run(&mut s, 0.6, sr);
    for mode in [1.0, 2.0, 0.0] {
        p[ix::FX_CMODE] = mode;
        s.set_patch(&p);
        let (a, b) = lab::run(&mut s, 0.4, sr);
        l.extend(a);
        r.extend(b);
    }
    assert_eq!(clicks(&l, &r), 0);
}

#[test]
fn new_musical_wavetables_stay_alias_free() {
    let sr = SR as f32;
    for wave in [tables::WARM, tables::TINES, tables::BOWED, tables::CHOIR, tables::SOFT_FM, tables::WOOD] {
        for pos in [0.0f32, 0.5, 1.0] {
            for k in [36u8, 60, 84, 96] {
                let f = 440.0 * 2f64.powf((k as f64 - 69.0) / 12.0);
                let x = voice::render_osc(wave, pos, f as f32, sr, sr as usize);
                let snr = lab::alias_snr(&x, f, sr as f64, 20000.0);
                assert!(snr > 55.0, "wave {wave} pos {pos} MIDI {k}: alias SNR {snr:.1} dB");
            }
        }
    }
}

#[test]
fn per_osc_unison_pan_and_blend_shape_stereo_image() {
    // Osc 1 panned hard left, Osc 2 panned hard right
    let mut p = params::defaults();
    p[ix::O1_WAVE] = tables::SINE as f32;
    p[ix::O1_LEVEL] = 80.0;
    p[ix::O1_PAN] = -100.0;
    p[ix::O2_LEVEL] = 0.0;
    let (l, r) = note_of(&p, 1, 60, 0.4);
    assert!(peak(&l) > 0.05 && peak(&r) < 1e-4, "o1_pan -100 should isolate left");

    // Independent Osc 2 unison widens Osc 2 even when global unison is 1
    let mut p2 = params::defaults();
    p2[ix::O1_LEVEL] = 0.0;
    p2[ix::O2_WAVE] = tables::WARM as f32;
    p2[ix::O2_LEVEL] = 80.0;
    p2[ix::UNI_VOICES] = 0.0; // 1 voice globally
    p2[ix::O2_UNI] = 3.0; // 5 voices on Osc 2
    p2[ix::O2_DETUNE] = 35.0;
    p2[ix::UNI_WIDTH] = 90.0;
    let (l2, r2) = note_of(&p2, 1, 60, 0.5);
    let diff: f32 = l2.iter().zip(&r2).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(diff > 0.02, "independent osc 2 unison should produce stereo spread");

    // Lowering uni_blend narrows the side energy while keeping the centre voice solid
    let mut pb = params::defaults();
    pb[ix::O1_WAVE] = tables::SAW as f32;
    pb[ix::UNI_VOICES] = 2.0; // 5 voices
    pb[ix::UNI_DETUNE] = 40.0;
    pb[ix::UNI_WIDTH] = 100.0;
    pb[ix::UNI_BLEND] = 100.0;
    let (la, ra) = note_of(&pb, 1, 60, 0.5);
    let side_a: f64 = la.iter().zip(&ra).map(|(a, b)| ((a - b) as f64).powi(2)).sum();
    pb[ix::UNI_BLEND] = 0.0;
    let (lb, rb) = note_of(&pb, 1, 60, 0.5);
    let side_b: f64 = lb.iter().zip(&rb).map(|(a, b)| ((a - b) as f64).powi(2)).sum();
    assert!(side_b < side_a * 0.01, "uni_blend=0 should mute side voices: {side_b} vs {side_a}");
}

#[test]
fn per_voice_lfo_and_wander_modulate_voices_independently() {
    let mut p = sine_patch();
    p[ix::L1_WAVE] = 5.0; // Wander
    p[ix::L1_RATE] = 3.0;
    p[ix::L1_MODE] = 1.0; // Voice
    p[ix::M1_SRC] = 2.0; // LFO 1
    p[ix::M1_DST] = 9.0; // Pan
    p[ix::M1_AMT] = 80.0;
    let (l, r) = note_of(&p, 1, 60, 1.0);
    let diff: f32 = l.iter().zip(&r).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(diff > 0.02, "per-voice Wander LFO should modulate pan smoothly");
    assert_eq!(clicks(&l, &r), 0);
}

#[test]
fn textured_noise_modes_produce_stereo_output() {
    for mode in [1.0f32, 2.0, 3.0] {
        let mut p = params::defaults();
        p[ix::O1_LEVEL] = 0.0;
        p[ix::NOISE_LEVEL] = 60.0;
        p[ix::NOISE_MODE] = mode;
        let (l, r) = note_of(&p, 1, 60, 0.4);
        let diff: f32 = l.iter().zip(&r).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(peak(&l) > 0.005 && diff > 0.005, "noise mode {mode} should be audible and stereo");
    }
}

#[test]
fn fx_dimension_reverb_tone_and_air_shelf_work_cleanly() {
    let mut p = params::defaults();
    p[ix::O1_WAVE] = tables::SAW as f32;
    p[ix::FLT_CUTOFF] = 4000.0;
    p[ix::FX_DIM] = 80.0;
    let (l, r) = note_of(&p, 1, 60, 0.6);
    let diff: f32 = l.iter().zip(&r).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(diff > 0.02, "fx_dim should widen mono saw into stereo");
    assert_eq!(clicks(&l, &r), 0);

    // Air shelf boosts high-frequency energy compared to cut
    p[ix::FX_DIM] = 0.0;
    p[ix::FLT_CUTOFF] = 18000.0;
    p[ix::FX_AIR] = -10.0;
    let (ld, _) = note_of(&p, 1, 72, 0.4);
    p[ix::FX_AIR] = 10.0;
    let (lb, _) = note_of(&p, 1, 72, 0.4);
    let hf = |x: &[f32]| x.windows(2).map(|w| ((w[1] - w[0]) as f64).powi(2)).sum::<f64>();
    assert!(hf(&lb) > hf(&ld) * 1.5, "fx_air should boost high-frequency shelf");
}

#[test]
fn arpeggiator_steps_and_sparkles_cleanly() {
    let sr = SR as f32;
    // Off by default
    assert_eq!(params::defaults()[ix::ARP_MODE], 0.0);

    // Up mode arpeggiates a held chord into rhythmic steps across octaves without clicks
    let mut p = sine_patch();
    p[ix::AMP_A] = 3.0;
    p[ix::AMP_D] = 90.0;
    p[ix::AMP_S] = 0.0;
    p[ix::AMP_R] = 40.0;
    p[ix::ARP_MODE] = 1.0; // Up
    p[ix::ARP_RATE] = 4.0; // 1/16 at 120 BPM = 0.125s/step
    p[ix::ARP_OCT] = 1.0; // 2 oct
    p[ix::ARP_GATE] = 50.0;
    let mut s = SynthInst::new(1, p, sr);
    let dur = (1.0 * sr) as u32;
    s.note(0, dur, 60, 0.8, Dest::Click);
    s.note(0, dur, 64, 0.8, Dest::Click);
    s.note(0, dur, 67, 0.8, Dest::Click);
    let (l, r) = lab::run(&mut s, 1.3, sr);
    assert!(peak(&l) > 0.1, "arp should produce audible steps");
    assert_eq!(clicks(&l, &r), 0);
    // After the held chord ends (1.0s + release), output decays to near silence
    let tail_peak = peak(&l[(1.2 * sr) as usize..]);
    assert!(tail_peak < 0.01, "arp should stop cleanly when held notes release: {tail_peak}");

    // Sparkle mode adds stereo width / upper harmonics on a single held note
    let mut sp = p;
    sp[ix::ARP_MODE] = 5.0; // Sparkle
    let mut ss = SynthInst::new(2, sp, sr);
    ss.note(0, dur, 60, 0.85, Dest::Click);
    let (sl, sr_buf) = lab::run(&mut ss, 1.2, sr);
    let diff: f32 = sl.iter().zip(&sr_buf).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(peak(&sl) > 0.1 && diff > 0.01, "sparkle mode should twinkle in stereo");
    assert_eq!(clicks(&sl, &sr_buf), 0);
}
