//! Styles (`styles.md`): save then apply round-trips a song's sound bit-identically at full
//! strength; every apply is one undo step; an export leaves restricted audio out; every factory
//! Style applies and renders finite, in key and in tempo; Blend at 0 and 1 is A and B; a
//! `.wavechain` loads as a one-part Style that renders as before; the same reference drafts the
//! same Style and stores none of its audio; the Style macros move the song.
//!
//! (The doc's `style_roundtrip`, `style_apply_undo`, `style_blend`, `style_wavechain_compat`,
//! `style_export_licence` and `style_reference` are the sections of this one file, so the suite
//! links one test binary.)

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::sync::Arc;

use wave_engine::catalog::new_fx;
use wave_engine::dsp::suite::compass::api::reference_analysis;
use wave_engine::dsp::suite::{kstudio, pstudio, studio, vertex, vstudio};
use wave_engine::styles::apply::{self, ApplyOptions, Mapping};
use wave_engine::styles::blend::{self, Side};
use wave_engine::styles::capture::{self, SaveOptions};
use wave_engine::styles::{factory, file, reference, Licence, NoFinder, Role, Sound, Style};
use wave_engine::*;

const SR: u32 = 48000;
const DRUMS: Id = 7001;
const BASS: Id = 7002;

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn render(e: &Engine) -> Vec<f32> {
    e.render(0.0, 8.0, 0.5, SR).unwrap()
}

fn suite(kind: FxKind, preset: &str) -> Fx {
    let i = studio::suite_presets(kind).iter().position(|p| p.name == preset).unwrap();
    let mut fx = new_fx(0, kind, 126.0);
    assert!(catalog::load_preset(&mut fx, i, 126.0));
    fx
}

fn vertex_preset(name: &str) -> VertexState {
    let i = vertex::presets::list().position(|p| p.preset.name == name).unwrap();
    let mut v = VertexState::default();
    assert!(vstudio::load_preset(&mut v, i));
    v
}

fn pulse_preset(name: &str) -> PulseState {
    let i = dsp::suite::pulse::presets::PRESETS.iter().position(|p| p.name == name).unwrap();
    let mut v = PulseState::default();
    assert!(pstudio::load_preset(&mut v, i));
    v
}

fn put_fx(p: &mut Project, insert: Id, mut fx: Fx) {
    fx.id = p.alloc_id();
    p.inserts.iter_mut().find(|m| m.id == insert).unwrap().fx.push(fx);
}

/// A small song: a Pulse kit (insert 1, Grip), a Vertex bass with Keystone (insert 2, Forge and
/// Carve), the starter kit's clap playing notes (insert 3), the master with Crest and Lens.
fn song() -> Project {
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    p.key = Some(5);
    p.scale = 2;
    p.bpm = 128.0;
    let drums = SynthState { pulse: Some(pulse_preset("Two-Step Pirate")), ..SynthState::default() };
    p.channels.push(Channel { insert: Some(1), ..Channel::new(DRUMS, "Drums", "#f08a4b", ChannelSrc::Synth { synth: drums }) });
    let bass = SynthState { vertex: Some(vertex_preset("Two-Step Wobble")), ..SynthState::default() };
    p.channels.push(Channel {
        insert: Some(2),
        vol: 0.7,
        root: 60,
        ..Channel::new(BASS, "Bass", "#4b9bf0", ChannelSrc::Synth { synth: bass })
    });
    p.stin.keystone.insert(BASS, kstudio::style_state(dsp::suite::keystone::library::find("UKG 2-step").unwrap(), 0, 0, &p));
    let clap = p.channels.iter().find(|c| c.name == "Clap").unwrap().id;
    p.channels.iter_mut().find(|c| c.id == clap).unwrap().insert = Some(3);
    p.patterns[0].notes = (0..4).map(|b| Note::new(clap, b as f32 * 8.0 + 4.0, 2.0, None)).collect();
    p.patterns[0].len = 32.0 / 4.0;
    put_fx(&mut p, 1, suite(FxKind::Grip, "Drum Bus Glue"));
    put_fx(&mut p, 2, suite(FxKind::Forge, "Garage Reese Glide"));
    put_fx(&mut p, 2, suite(FxKind::Carve, "Sub Clean Split"));
    put_fx(&mut p, 0, suite(FxKind::Crest, "Garage Shine"));
    put_fx(&mut p, 0, suite(FxKind::Lens, "Club Ready"));
    p.inserts[3].vol = 0.6;
    p.inserts[3].width = 1.3;
    p
}

fn engine(p: Project) -> Arc<Engine> {
    let e = Engine::new(p, Arc::new(NoPlugins));
    let clip = Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: 9001,
        track: 0,
        start: 0.0,
        len: 8.0,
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
    e.apply(&[Op::PutClips { clips: vec![clip] }], false, None).unwrap();
    e
}

fn save_all(name: &str) -> SaveOptions {
    SaveOptions { name: name.into(), ..SaveOptions::default() }
}

fn full() -> ApplyOptions {
    ApplyOptions { strength: 1.0, song: false, add_missing: false }
}

/// Restyle through the same path the verb takes (no library sounds to add in these songs).
fn restyle(e: &Engine, s: &Style, map: &[Mapping], o: ApplyOptions) -> apply::Report {
    let p = e.project();
    let target = apply::restyle_target(&p, s, map, o.strength);
    let at = apply::locate_sounds(&p, &target, &NoFinder);
    assert!(apply::library_files(&at).is_empty(), "the song already has its bundled sounds");
    let ids = apply::sound_ids(&at, &Default::default());
    let (ops, rep) = apply::restyle(&p, s, map, &o, &ids).unwrap();
    e.apply_labeled(&ops, false, None, Some("Restyle")).unwrap();
    rep
}

// ------------------------------------------------------------------ style_roundtrip

#[test]
fn save_then_apply_round_trips_the_sound_bit_identically() {
    let e = engine(song());
    let before = render(&e);
    assert!(rms(&before) > 1e-3, "the song plays");
    let s = capture::capture(&e.project(), &save_all("My Garage"), &NoFinder).unwrap();
    let roles: Vec<Role> = s.parts.iter().map(|p| p.role).collect();
    assert!(roles.contains(&Role::Drums) && roles.contains(&Role::Bass) && roles.contains(&Role::Master), "{roles:?}");
    assert_eq!(s.sounds.len(), 4, "the starter kit's samples, by hash");
    assert!(s.sounds.iter().all(|x| x.licence == Licence::Bundled && !x.hash.starts_with("path:")));
    assert!(!s.macros.is_empty() && s.macros.len() <= 8);
    assert!(s.mix.is_some(), "the master's Lens gives the mix targets");
    assert_eq!(s.theory.as_ref().unwrap().key, Some(5));
    // saved and read back: the same parts, macros and targets
    let dir = tempfile::tempdir().unwrap();
    let path = file::save(dir.path(), &s, false).unwrap();
    assert!(file::save(dir.path(), &s, false).unwrap_err().starts_with(errors::ERR_EXISTS));
    assert_eq!(file::read(&path).unwrap(), s);
    // saving changed nothing in the song
    assert_eq!(bits(&render(&e)), bits(&before));
    // the song's sound changed everywhere…
    let mut p = e.project();
    let synth = |p: &mut Project, id: Id| match &mut p.channels.iter_mut().find(|c| c.id == id).unwrap().src {
        ChannelSrc::Synth { synth } => synth.clone(),
        _ => unreachable!(),
    };
    let mut d = synth(&mut p, DRUMS);
    d.pulse = Some(pulse_preset("Up the Warehouse"));
    let mut b = synth(&mut p, BASS);
    b.vertex = Some(vertex_preset("Organ Pressure"));
    let mut ops = vec![
        Op::PutChannel { channel: Channel { src: ChannelSrc::Synth { synth: d }, ..p.channel(DRUMS).unwrap().clone() }, index: None },
        Op::PutChannel {
            channel: Channel { src: ChannelSrc::Synth { synth: b }, vol: 0.5, ..p.channel(BASS).unwrap().clone() },
            index: None,
        },
        Op::PutKeystone { chan_id: BASS, keystone: None },
    ];
    ops.extend(p.inserts[2].fx.iter().map(|f| Op::RemoveFx { fx_id: f.id }));
    ops.extend(p.inserts[0].fx.iter().take(1).map(|f| Op::RemoveFx { fx_id: f.id }));
    e.apply(&ops, false, None).unwrap();
    p = e.project();
    assert_ne!(bits(&render(&e)), bits(&before));
    // …and the Style at full strength brings it back, sample for sample
    let map = apply::propose_mapping(&p, &s);
    assert!(map.iter().all(|m| m.chan.is_some() || m.insert.is_some()), "every part finds its channel: {map:?}");
    let rep = restyle(&e, &s, &map, full());
    assert!(rep.missing.is_empty() && rep.unmapped.is_empty(), "{rep:?}");
    assert_eq!(bits(&render(&e)), bits(&before), "full strength is the saved sound exactly");
    assert!(e.project().stin.style.is_some(), "its macros sit in the mixer header");
}

// ------------------------------------------------------------------ style_apply_undo

#[test]
fn every_apply_is_one_undo_step() {
    let e = engine(song());
    let s = factory::find("Bass House Growl").unwrap();
    let p0 = e.project();
    let before = render(&e);
    let map = apply::propose_mapping(&p0, &s);
    restyle(&e, &s, &map, ApplyOptions { strength: 1.0, song: true, add_missing: true });
    let after = e.project();
    assert_ne!(after, p0);
    assert_eq!(after.bpm, 128.0, "Restyle keeps the tempo inside the Style's range (124–128)");
    assert!(e.undo());
    assert_eq!(e.project(), p0, "one undo takes the whole Restyle back");
    assert_eq!(bits(&render(&e)), bits(&before));
    // one part onto one channel, also one step
    let (ops, _) = apply::part_onto_channel(&p0, &s, "bass", BASS, &[]).unwrap();
    e.apply(&ops, false, None).unwrap();
    assert_ne!(e.project().channel(BASS), p0.channel(BASS));
    assert_eq!(e.project().patterns, p0.patterns, "its notes and clips stay");
    assert!(e.undo());
    assert_eq!(e.project(), p0);
}

#[test]
fn strength_runs_from_suggest_to_full() {
    let e = engine(song());
    let s = factory::find("Two-Step Garage 132").unwrap();
    let p0 = e.project();
    let map = apply::propose_mapping(&p0, &s);
    // suggest: the groove and the mix targets only; every instrument stays as it is
    restyle(&e, &s, &map, ApplyOptions { strength: 0.0, song: false, add_missing: false });
    let p = e.project();
    for id in [DRUMS, BASS] {
        assert_eq!(p.channel(id).unwrap().src, p0.channel(id).unwrap().src, "suggest leaves the instruments");
    }
    let lens = p.inserts[0].fx.iter().find(|f| f.kind == FxKind::Lens).unwrap();
    let m = s.mix.as_ref().unwrap();
    assert_eq!(lens.params.get("monohz").copied().unwrap_or(120.0), m.mono_hz);
    assert!(e.undo());
    // halfway: the bass's Vertex values sit between the song's and the Style's
    restyle(&e, &s, &map, ApplyOptions { strength: 0.5, song: false, add_missing: false });
    let half = e.project();
    assert_ne!(half.channel(BASS), p0.channel(BASS), "half strength moves the bass");
    assert!(e.undo());
    restyle(&e, &s, &map, full());
    let fullp = e.project();
    let bass_part = s.part("bass").unwrap().instrument.as_ref().unwrap();
    assert_eq!(&fullp.channel(BASS).unwrap().src, &bass_part.src, "full strength is the Style's part exactly");
}

// ------------------------------------------------------------------ factory Styles

#[test]
fn every_factory_style_applies_and_renders_finite_in_key_and_in_tempo() {
    let built = factory::check_all();
    assert_eq!(built.len(), 15);
    let mut ducked = 0;
    for (name, s) in built {
        let s = s.unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!s.name.chars().any(|c| c == '\''), "named by style");
        assert_eq!(s.macros.len(), 8, "{name}: all 8 Style macros find something to move");
        let (p, rep) = apply::new_song(&s, &NoFinder).unwrap();
        assert!(rep.missing.is_empty() && rep.unmapped.is_empty(), "{name}: {rep:?}");
        let song = s.song.as_ref().unwrap();
        assert_eq!(p.bpm, song.bpm, "{name}: in tempo");
        assert!(song.bpm_lo <= p.bpm && p.bpm <= song.bpm_hi);
        assert_eq!(p.key, s.theory.as_ref().unwrap().key, "{name}: in key");
        assert!(!p.markers.is_empty(), "{name}: the Blueprint is laid out");
        assert_eq!(p.stin.style.as_ref().map(|l| l.macros.len()), Some(8), "{name}: the macros reach the song");
        assert!(p.loop_range.is_some(), "{name}: an 8-bar loop to start on");
        // the bass gives way to the kick (the mix assistant's keyed fix), where they are apart
        let ins_of = |role: &str| {
            let names: Vec<&str> = s.parts.iter().filter(|x| x.role.id() == role).map(|x| x.name.as_str()).collect();
            p.channels.iter().find(|c| names.contains(&c.name.as_str())).and_then(|c| c.insert)
        };
        if let (Some(kick), Some(bass)) = (ins_of("kick").or_else(|| ins_of("drums")), ins_of("bass")) {
            if kick != bass {
                assert!(wave_engine::masking::keyed_from(p.insert(bass).unwrap(), kick), "{name}: the bass ducks under the kick");
                ducked += 1;
            }
        }
        // the Keystone parts follow the song key: their notes are in its scale
        let mask = pitch::scale_mask(p.scale);
        let root = p.key.unwrap();
        let mut notes = 0;
        let mut in_key = 0;
        for (&ch, k) in &p.stin.keystone {
            for n in kstudio::pattern_notes(k, &p, ch, 4) {
                let pc = (i32::from(n.p.unwrap()) - i32::from(root)).rem_euclid(12);
                notes += 1;
                in_key += usize::from(mask & (1 << pc) != 0);
            }
        }
        assert!(notes > 0, "{name}: Keystone plays");
        assert!(in_key as f32 >= notes as f32 * 0.9, "{name}: {in_key} of {notes} notes in key");
        // the drums are notes on the grid, not a beat hidden in the kit
        for c in p.channels.iter().filter(|c| pstudio::full(c).is_some()) {
            assert_eq!(pstudio::full(c).unwrap().params.get("seq"), Some(&0.0), "{name}: {} plays its notes", c.name);
            let pat =
                p.patterns.iter().find(|x| x.notes.iter().any(|n| n.ch == c.id)).unwrap_or_else(|| panic!("{name}: {} has notes", c.name));
            assert!(p.clips.iter().any(|x| x.kind == ClipKind::Pat && x.source == pat.id), "{name}: and a clip plays them");
        }
        let e = Engine::new(p, Arc::new(NoPlugins));
        let a = e.render(0.0, 16.0, 0.5, SR).unwrap();
        assert!(a.iter().all(|x| x.is_finite()), "{name}: finite");
        assert!(rms(&a) > 1e-3, "{name}: a groove, a bass and chords at the press of one button ({})", rms(&a));
    }
    assert!(ducked >= 10, "most factory Styles have a kick and a bass apart: {ducked} ducked");
}

#[test]
fn two_step_garage_is_a_garage_song_at_one_press() {
    let s = factory::find("Two-Step Garage 132").unwrap();
    let (p, _) = apply::new_song(&s, &NoFinder).unwrap();
    assert_eq!(p.bpm, 132.0);
    let roles: Vec<&str> = p.channels.iter().map(|c| c.name.as_str()).collect();
    assert!(
        roles.iter().any(|n| n.starts_with("Drums"))
            && roles.iter().any(|n| n.starts_with("Bass"))
            && roles.iter().any(|n| n.starts_with("Chords"))
    );
    let drums = p.channels.iter().find(|c| c.name.starts_with("Drums")).unwrap();
    let pulse = pstudio::full(drums).unwrap();
    assert_eq!(capture::pulse_name(pulse).as_deref(), Some("Two-Step Pirate"), "the UKG 2-step kit and its grooves");
    let ks: Vec<&str> =
        p.stin.keystone.values().filter_map(|k| k.style).map(|g| dsp::suite::keystone::library::GENRES[g as usize].name).collect();
    assert!(ks.iter().all(|g| *g == "UKG 2-step"), "bass and chords written by Keystone's UKG 2-step: {ks:?}");
    assert!(p.markers.iter().any(|m| m.name == "Hook"), "the UKG Blueprint: verse and hook trade every 16 bars");
}

// ------------------------------------------------------------------ style_blend

fn same_content(a: &Style, b: &Style) -> bool {
    a.parts == b.parts
        && a.groove == b.groove
        && a.theory == b.theory
        && a.song == b.song
        && a.mix == b.mix
        && a.sounds == b.sounds
        && a.macros == b.macros
}

#[test]
fn blend_at_0_and_1_is_a_and_b_and_locked_slots_never_roll() {
    let a = factory::find("Two-Step Garage 132").unwrap();
    let b = factory::find("Speed Garage Organ").unwrap();
    let none = BTreeMap::new();
    assert!(same_content(&blend::blend(&a, &b, 0.0, &none), &a), "blend 0 is A");
    assert!(same_content(&blend::blend(&a, &b, 1.0, &none), &b), "blend 1 is B");
    let mid = blend::blend(&a, &b, 0.5, &none);
    assert!(mid.draft && mid.check().is_ok());
    let bpm = mid.song.as_ref().unwrap().bpm;
    assert!(bpm > 132.0 && bpm < 134.0, "tempo interpolates: {bpm}");
    // the bass is Vertex in both: its knobs interpolate
    let v = |s: &Style| match &s.part("bass").unwrap().instrument.as_ref().unwrap().src {
        ChannelSrc::Synth { synth } => synth.vertex.clone().unwrap(),
        _ => unreachable!(),
    };
    let (va, vb, vm) = (v(&a), v(&b), v(&mid));
    let t = vstudio::table();
    let row = |s: &VertexState, id: &str| s.params.get(id).copied().unwrap_or_else(|| t.iter().find(|d| d.id == id).unwrap().def);
    let knob = t.iter().find(|d| d.options.is_none() && row(&va, d.id) != row(&vb, d.id) && !d.log).expect("a knob that differs");
    let (x, y, m) = (row(&va, knob.id), row(&vb, knob.id), row(&vm, knob.id));
    assert!((m - (x + y) / 2.0).abs() < 1e-9, "{}: {x} {y} → {m}", knob.id);
    // a slot locked to A stays on A whatever Roll does
    let slots = blend::slots(&a, &b, 0.5, &none);
    assert!(slots.iter().any(|s| s.id == "groove"));
    let locked: BTreeSet<String> = ["groove".to_string()].into();
    let mut choices: BTreeMap<String, Side> = BTreeMap::new();
    choices.insert("groove".into(), Side::A);
    let locked_slots = blend::slots(&a, &b, 0.5, &choices);
    for seed in 0..32 {
        let rolled = blend::roll(&locked_slots, &locked, seed);
        assert_eq!(rolled["groove"], Side::A);
        let out = blend::blend(&a, &b, 0.5, &rolled);
        assert_eq!(out.groove.as_ref().unwrap().template, a.groove.as_ref().unwrap().template);
    }
    // the sources are untouched
    assert_eq!(a, factory::find("Two-Step Garage 132").unwrap());
}

// ------------------------------------------------------------------ style_wavechain_compat

#[test]
fn a_wavechain_loads_as_a_one_part_style_and_renders_as_before() {
    let e = engine(song());
    let before = render(&e);
    let p = e.project();
    // the chain on insert 2, written as the app's FX Chains menu writes it
    let fx: Vec<Fx> = p.inserts[2].fx.iter().map(|f| Fx { id: 0, key: None, ..f.clone() }).collect();
    let text = serde_json::to_string_pretty(&serde_json::json!({ "format": "wave-fx-chain", "version": 1, "fx": fx })).unwrap();
    let s = file::from_wavechain("Bass Chain", &text).unwrap();
    assert_eq!(s.parts.len(), 1);
    assert!(s.parts[0].instrument.is_none(), "a chain is a part with no instrument");
    // the insert loses its chain (and its fader moves), then the Style puts the chain back alone
    let mut ops: Vec<Op> = p.inserts[2].fx.iter().map(|f| Op::RemoveFx { fx_id: f.id }).collect();
    ops.push(Op::PutInsert { insert: Insert { vol: 0.5, ..p.inserts[2].clone() } });
    e.apply(&ops, false, None).unwrap();
    let map = vec![Mapping { part: "bus".into(), chan: None, insert: Some(2) }];
    restyle(&e, &s, &map, full());
    assert_eq!(e.project().inserts[2].vol, 0.5, "a chain never moves the fader");
    e.apply(&[Op::PutInsert { insert: Insert { vol: p.inserts[2].vol, ..e.project().inserts[2].clone() } }], false, None).unwrap();
    assert_eq!(bits(&render(&e)), bits(&before));
    assert!(file::from_wavechain("x", "{\"format\":\"other\"}").is_err());
}

// ------------------------------------------------------------------ style_export_licence

#[test]
fn an_export_leaves_restricted_audio_out() {
    let dir = tempfile::tempdir().unwrap();
    let mk = |name: &str, bytes: &[u8]| {
        let sub = dir.path().join(name);
        std::fs::create_dir_all(sub.parent().unwrap()).unwrap();
        std::fs::write(&sub, bytes).unwrap();
        sub.to_string_lossy().into_owned()
    };
    let own = mk("Recordings/my take.wav", b"RIFF-own-take");
    let pack = mk("Splice/sounds/pack vox.wav", b"RIFF-splice-vox");
    let unknown = mk("Downloads/found.wav", b"RIFF-found");
    let mut s = factory::find("Two-Step Garage 132").unwrap();
    for (name, path, licence) in [("take", &own, Licence::Own), ("vox", &pack, Licence::ThirdParty), ("found", &unknown, Licence::Unknown)]
    {
        s.sounds.push(Sound {
            name: name.into(),
            hash: styles::content_hash(&std::fs::read(path).unwrap()),
            licence,
            path: Some(path.clone()),
            fingerprint: None,
            file: None,
        });
    }
    let out = dir.path().join("shared.stinstyle");
    let left = file::export(&s, &out).unwrap();
    assert_eq!(left, vec!["vox".to_string(), "found".to_string()]);
    // inside the file: the document and your own take, nothing else
    let mut z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
    let names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().to_string()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    for i in 0..z.len() {
        let mut b = Vec::new();
        z.by_index(i).unwrap().read_to_end(&mut b).unwrap();
        assert!(!b.windows(5).any(|w| w == b"splic") && !b.windows(10).any(|w| w == b"RIFF-found"), "restricted audio never goes inside");
    }
    // import: your take unpacks next to the library; the others stay fingerprints to find
    let lib = dir.path().join("Styles");
    let back = file::import(&lib, &out, false).unwrap();
    let take = back.sounds.iter().find(|x| x.name == "take").unwrap();
    assert!(take.path.as_deref().is_some_and(|p| p.starts_with(lib.to_str().unwrap())));
    assert_eq!(std::fs::read(take.path.as_ref().unwrap()).unwrap(), b"RIFF-own-take");
    assert_eq!(
        back.sounds.iter().find(|x| x.name == "vox").unwrap().path.as_deref(),
        Some(pack.as_str()),
        "a pack sound keeps only where it was"
    );
    assert_eq!(file::list(&lib).len(), 1);
}

// ------------------------------------------------------------------ style_reference

#[test]
fn the_same_reference_drafts_the_same_style_and_stores_none_of_its_audio() {
    let s = factory::find("Rolling Tech House 126").unwrap();
    let (p, _) = apply::new_song(&s, &NoFinder).unwrap();
    let e = Engine::new(p, Arc::new(NoPlugins));
    let audio = e.render(0.0, 64.0, 0.0, 44100).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("reference track.wav");
    let spec = hound::WavSpec { channels: 2, sample_rate: 44100, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for x in &audio {
        w.write_sample(*x).unwrap();
    }
    w.finalize().unwrap();
    let a = reference::draft(&reference_analysis(&path).unwrap());
    let b = reference::draft(&reference_analysis(&path).unwrap());
    assert_eq!(a, b, "the same reference, the same draft");
    assert!(a.draft && a.check().is_ok());
    assert!(a.sounds.is_empty(), "no reference audio is stored");
    let text = a.to_json().unwrap();
    assert!(!text.contains("reference track"), "not even its name");
    let bpm = a.song.as_ref().unwrap().bpm;
    assert!((bpm - 126.0).abs() <= 2.0, "its tempo: {bpm}");
    assert!(a.name.ends_with(&format!("{}", bpm.round() as i64)), "named by traits and tempo: {}", a.name);
}

// ------------------------------------------------------------------ Style macros

#[test]
fn style_macros_move_the_whole_song_in_one_step() {
    let s = factory::find("Rolling Tech House 126").unwrap();
    let (p, _) = apply::new_song(&s, &NoFinder).unwrap();
    let e = Engine::new(p, Arc::new(NoPlugins));
    let p0 = e.project();
    let link = p0.stin.style.clone().unwrap();
    let dark = link.macros.iter().position(|m| m.name == "Darkness").unwrap();
    let ops = apply::macro_ops(&p0, dark, 1.0).unwrap();
    e.apply(&ops, false, None).unwrap();
    let p1 = e.project();
    assert_eq!(p1.stin.style.as_ref().unwrap().macros[dark].value, 1.0);
    let cut = |p: &Project, name: &str| {
        let c = p.channels.iter().find(|c| c.name.starts_with(name)).unwrap();
        let v = vstudio::full(c).unwrap();
        v.params.get("cutoff").copied().unwrap_or(100.0)
    };
    assert!(cut(&p1, "Bass") < cut(&p0, "Bass") && cut(&p1, "Chords") < cut(&p0, "Chords"), "one knob darkens every part");
    let a = e.render(0.0, 8.0, 0.0, SR).unwrap();
    assert!(a.iter().all(|x| x.is_finite()));
    assert!(e.undo());
    assert_eq!(e.project(), p0);
    assert!(apply::macro_ops(&p0, 99, 0.5).is_err());
    // the song saved as a Style keeps its macros, mapped back onto its parts
    let back = capture::capture(&p0, &save_all("Again"), &NoFinder).unwrap();
    assert_eq!(back.macros.iter().map(|m| &m.name).collect::<Vec<_>>(), link.macros.iter().map(|m| &m.name).collect::<Vec<_>>());
}
