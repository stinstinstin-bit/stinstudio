//! Hybrid channels: a StinStudio Instruments recording layered with the synth in one voice (model,
//! ops, rendering). The recordings are synthetic tones, as in `keys.rs`.

use std::sync::Arc;

use wave_engine::keys::{bank_from, KeysBank, DEFAULT_INSTRUMENT};
use wave_engine::sources::Audio;
use wave_engine::*;

const SR: u32 = 48000;
const CH: Id = 2000;

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

/// Dominant frequency of `x` by zero crossings.
fn freq(x: &[f32]) -> f64 {
    let n = x.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    n as f64 * SR as f64 / x.len() as f64
}

fn tone(hz: f64, amp: f32, secs: f64) -> Audio {
    let n = (SR as f64 * secs) as usize;
    let mut d = Vec::with_capacity(n * 2);
    for i in 0..n {
        let v = (i as f64 * hz * std::f64::consts::TAU / SR as f64).sin() as f32 * amp;
        d.extend([v, v]);
    }
    Audio::from_stereo(d, SR, 2)
}

/// C4 and D#4, each recorded soft and loud; keys 24..26 are keyswitches.
const MAPPING: &str = "
<global> sw_lokey=24 sw_hikey=26 sw_default=24
<group> lovel=1 hivel=63
<region> sample=c-soft lokey=27 hikey=61 pitch_keycenter=60
<region> sample=ds-soft lokey=62 hikey=127 pitch_keycenter=63
<group> lovel=64 hivel=127
<region> sample=c-loud lokey=27 hikey=61 pitch_keycenter=60
<region> sample=ds-loud lokey=62 hikey=127 pitch_keycenter=63
";

fn bank_of(secs: f64) -> Arc<KeysBank> {
    let s = vec![
        ("c-soft", tone(261.63, 0.1, secs)),
        ("c-loud", tone(261.63, 0.5, secs)),
        ("ds-soft", tone(311.13, 0.1, secs)),
        ("ds-loud", tone(311.13, 0.5, secs)),
    ];
    Arc::new(bank_from(MAPPING, s).unwrap())
}

fn bank() -> Arc<KeysBank> {
    bank_of(2.0)
}

fn state(params: &[(&str, f64)]) -> HybridState {
    let mut h = HybridState::default();
    h.synth.params = params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    h
}

fn project(notes: Vec<Note>, src: ChannelSrc) -> Project {
    let mut p = Project::empty();
    p.inserts[0].fx.clear();
    p.channels.push(Channel { name: "Hybrid".into(), root: 60, ..Channel::new(CH, "", "#5fb8a8", src) });
    p.patterns = vec![Pattern {
        id: 1,
        name: "P".into(),
        color: "#4f8ef7".into(),
        len: 4.0,
        min_len: 4.0,
        bar: 4.0,
        notes,
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    }];
    p.clips = vec![Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: 1,
        track: 0,
        start: 0.0,
        len: 4.0,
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
    }];
    p
}

fn hybrid(notes: Vec<Note>, params: &[(&str, f64)]) -> Project {
    project(notes, ChannelSrc::Hybrid { hybrid: state(params) })
}

/// The left channel of the first bar.
fn render(p: Project, bank: Option<Arc<KeysBank>>) -> Vec<f32> {
    let e = Engine::new(p, Arc::new(NoPlugins));
    if let Some(b) = bank {
        e.set_keys_bank(DEFAULT_INSTRUMENT, Some(b));
    }
    e.render(0.0, 4.0, 0.0, SR).unwrap().as_chunks::<2>().0.iter().map(|f| f[0]).collect()
}

fn note(step: f32, len: f32, key: u8, v: f32) -> Note {
    Note { v, ..Note::new(CH, step, len, Some(key)) }
}

#[test]
fn a_new_hybrid_plays_its_instrument_alone_once_it_is_loaded() {
    let p = hybrid(vec![note(0.0, 8.0, 60, 0.9)], &[]);
    // no recordings yet: oscillator 1 is down in a Hybrid's starting patch, so nothing sounds
    assert_eq!(rms(&render(p.clone(), None)), 0.0);
    let x = render(p.clone(), Some(bank()));
    assert!(rms(&x[2000..40000]) > 0.03, "rms {}", rms(&x[2000..40000]));
    let f = freq(&x[2000..40000]);
    assert!((f - 261.63).abs() < 3.0, "C4 expected, got {f:.1} Hz");
    // the engine asks for the instrument like it does for a StinStudio Instruments channel
    let e = Engine::new(p, Arc::new(NoPlugins));
    assert_eq!(e.keys_instruments(), [DEFAULT_INSTRUMENT]);
    assert!(e.uses_keys());
}

#[test]
fn the_recording_follows_the_note_and_the_layer_tuning() {
    // D4 (62) is mapped to the D#4 recording: one semitone down
    let x = render(hybrid(vec![note(0.0, 8.0, 62, 0.9)], &[]), Some(bank()));
    let f = freq(&x[2000..40000]);
    assert!((f - 293.66).abs() < 3.0, "D4 expected, got {f:.1} Hz");
    // an octave up on the layer's Coarse, 50 cents more on Fine
    let x = render(hybrid(vec![note(0.0, 8.0, 60, 0.9)], &[("smp_coarse", 12.0), ("smp_fine", 50.0)]), Some(bank()));
    let f = freq(&x[2000..40000]);
    let want = 261.63 * 2f64.powf(12.5 / 12.0);
    assert!((f - want).abs() < 5.0, "{want:.1} Hz expected, got {f:.1}");
}

#[test]
fn the_velocity_picks_the_recording_and_the_voice_sets_its_level() {
    // soft and loud recordings differ 5× in level; the voice's velocity curve is on top of that
    let soft = render(hybrid(vec![note(0.0, 8.0, 60, 0.3)], &[]), Some(bank()));
    let loud = render(hybrid(vec![note(0.0, 8.0, 60, 0.9)], &[]), Some(bank()));
    let velg = |v: f64| (0.2 + 0.8 * v).powi(2);
    let want = 5.0 * velg(0.9) / velg(0.3);
    let got = rms(&loud[2000..40000]) / rms(&soft[2000..40000]);
    assert!((got / want - 1.0).abs() < 0.05, "loud / soft {got:.2}, expected {want:.2}");
}

#[test]
fn the_layer_level_scales_the_recording() {
    let full = render(hybrid(vec![note(0.0, 8.0, 60, 0.9)], &[]), Some(bank()));
    let half = render(hybrid(vec![note(0.0, 8.0, 60, 0.9)], &[("smp_level", 50.0)]), Some(bank()));
    let r = rms(&half[2000..40000]) / rms(&full[2000..40000]);
    assert!((r - 0.5).abs() < 0.02, "half level is {r:.3} of full");
    // a layer turned down starts no recording at all
    let off = render(hybrid(vec![note(0.0, 8.0, 60, 0.9)], &[("smp_level", 0.0)]), Some(bank()));
    assert_eq!(rms(&off), 0.0);
}

#[test]
fn the_recording_goes_through_the_voice_filter_and_envelope() {
    let notes = || vec![note(0.0, 8.0, 60, 0.9)];
    let open = render(hybrid(notes(), &[]), Some(bank()));
    // a 24 dB low-pass two octaves below the 262 Hz recording
    let dark = render(hybrid(notes(), &[("flt_type", 1.0), ("flt_cutoff", 65.0)]), Some(bank()));
    assert!(
        rms(&dark[4000..40000]) < 0.02 * rms(&open[4000..40000]),
        "filtered {} open {}",
        rms(&dark[4000..40000]),
        rms(&open[4000..40000])
    );
    // a pluck envelope: the recording is 2 s long, the voice lets 0.15 s of it through
    let pluck = render(hybrid(notes(), &[("amp_d", 40.0), ("amp_s", 0.0)]), Some(bank()));
    assert!(rms(&pluck[..2000]) > 0.01);
    assert!(rms(&pluck[24000..40000]) < 1e-4, "tail {}", rms(&pluck[24000..40000]));
}

#[test]
fn oscillators_and_recording_sound_together() {
    let notes = || vec![note(0.0, 8.0, 60, 0.9)];
    let layer = render(hybrid(notes(), &[]), Some(bank()));
    let osc = render(hybrid(notes(), &[("smp_level", 0.0), ("o1_level", 80.0), ("o1_wave", 0.0)]), Some(bank()));
    let both = render(hybrid(notes(), &[("o1_level", 80.0), ("o1_wave", 0.0)]), Some(bank()));
    // the voice has no nonlinearity in this patch: the sum of the two is the two together
    let err: Vec<f32> = both.iter().zip(layer.iter().zip(&osc)).map(|(b, (l, o))| b - l - o).collect();
    assert!(rms(&err[..40000]) < 1e-3 * rms(&both[..40000]), "residual {}", rms(&err[..40000]));
    assert!(rms(&osc[2000..40000]) > 0.01);
}

#[test]
fn a_synth_channel_sounds_as_before_and_has_no_layer() {
    // the same patch on a synth channel and on a Hybrid whose layer is down: sample for sample
    let params = [("o1_level", 80.0), ("uni_voices", 2.0), ("flt_cutoff", 1800.0)];
    let synth = SynthState {
        preset: None,
        vertex: None,
        pulse: None,
        grove: None,
        params: params.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
    };
    let a = render(project(vec![note(0.0, 8.0, 57, 0.8)], ChannelSrc::Synth { synth }), Some(bank()));
    let mut h: Vec<(&str, f64)> = params.to_vec();
    h.push(("smp_level", 0.0));
    let b = render(hybrid(vec![note(0.0, 8.0, 57, 0.8)], &h), Some(bank()));
    assert!(rms(&a) > 0.01);
    assert_eq!(a, b);
    // the layer's parameters are the Hybrid's alone
    let mut p = Project::empty();
    let bad = SynthState { preset: None, vertex: None, pulse: None, grove: None, params: [("smp_level".to_string(), 50.0)].into() };
    let ch = Channel::new(CH, "S", "#fff", ChannelSrc::Synth { synth: bad });
    assert!(ops::apply(&mut p, &Op::PutChannel { channel: ch, index: None }).is_err());
}

#[test]
fn ops_check_the_instrument_and_the_parameters() {
    let mut p = Project::empty();
    let put = |p: &mut Project, h: HybridState| {
        ops::apply(p, &Op::PutChannel { channel: Channel::new(CH, "H", "#fff", ChannelSrc::Hybrid { hybrid: h }), index: None })
    };
    assert!(put(&mut p, state(&[("smp_level", 70.0), ("flt_cutoff", 900.0)])).is_ok());
    assert!(put(&mut p, state(&[("no_such", 1.0)])).is_err());
    assert!(put(&mut p, state(&[("smp_level", f64::NAN)])).is_err());
    assert!(put(&mut p, HybridState { instrument: "theremin".into(), ..Default::default() }).is_err());
    // the saved shape: the instrument next to the synth's preset and parameters
    let j = serde_json::to_value(ChannelSrc::Hybrid { hybrid: state(&[("smp_level", 70.0)]) }).unwrap();
    assert_eq!(
        j,
        serde_json::json!({ "kind": "hybrid", "hybrid": { "instrument": "grand-piano", "preset": null, "params": { "smp_level": 70.0 } } })
    );
    let back: ChannelSrc = serde_json::from_value(serde_json::json!({ "kind": "hybrid" })).unwrap();
    assert_eq!(back, ChannelSrc::Hybrid { hybrid: HybridState::default() });
}

#[test]
fn a_keyswitch_key_and_a_short_recording_leave_the_oscillators() {
    // key 24 switches articulations in the instrument: no recording, the oscillator still plays
    let p = hybrid(vec![note(0.0, 8.0, 24, 0.9)], &[("o1_level", 80.0), ("o1_wave", 0.0)]);
    let with = render(p.clone(), Some(bank()));
    let without = render(p, None);
    assert!(rms(&with) > 0.005);
    assert_eq!(with, without);
    // a 0.1 s recording under a held note: it ends, the voice goes on with the oscillator
    let x = render(hybrid(vec![note(0.0, 8.0, 60, 0.9)], &[("o1_level", 80.0), ("o1_wave", 0.0)]), Some(bank_of(0.1)));
    let o = render(hybrid(vec![note(0.0, 8.0, 60, 0.9)], &[("smp_level", 0.0), ("o1_level", 80.0), ("o1_wave", 0.0)]), None);
    assert!(rms(&x[..4000]) > 1.2 * rms(&o[..4000]), "the recording adds to the start");
    assert_eq!(x[9600..40000], o[9600..40000]);
}

#[test]
fn the_oscillators_can_fade_in_under_the_recording() {
    // a 100 ms fade-in: the oscillator is silent at the start and at full level after it
    let osc = |fade: f64| {
        render(
            hybrid(vec![note(0.0, 8.0, 60, 0.9)], &[("smp_level", 0.0), ("o1_level", 80.0), ("o1_wave", 0.0), ("smp_oscfade", fade)]),
            None,
        )
    };
    let (now, late) = (osc(0.0), osc(100.0));
    assert!(rms(&now[..480]) > 0.01);
    assert!(rms(&late[..480]) < 0.05 * rms(&now[..480]), "start {} vs {}", rms(&late[..480]), rms(&now[..480]));
    assert_eq!(now[9600..40000], late[9600..40000]);
    // the recording is not faded: it speaks at once
    let layer = |fade: f64| render(hybrid(vec![note(0.0, 8.0, 60, 0.9)], &[("smp_oscfade", fade)]), Some(bank()));
    assert_eq!(layer(0.0), layer(100.0));
}

#[test]
fn replacing_the_recordings_stops_the_layers_that_read_them() {
    let e = Engine::new(hybrid(vec![note(0.0, 16.0, 60, 0.9)], &[]), Arc::new(NoPlugins));
    e.set_keys_bank(DEFAULT_INSTRUMENT, Some(bank()));
    let a: Vec<f32> = e.render(0.0, 4.0, 0.0, SR).unwrap();
    // other recordings for the same instrument: the next render reads only the new bank
    e.set_keys_bank(DEFAULT_INSTRUMENT, Some(bank_of(0.05)));
    let b: Vec<f32> = e.render(0.0, 4.0, 0.0, SR).unwrap();
    assert!(rms(&a[20000..]) > 0.03);
    assert!(rms(&b[20000..]) < 1e-6, "the 50 ms recording is over");
    e.set_keys_bank(DEFAULT_INSTRUMENT, None);
    assert_eq!(rms(&e.render(0.0, 4.0, 0.0, SR).unwrap()), 0.0);
}

/// The in-browser mock backend serves the same Hybrid catalog as the engine: a generated copy in
/// ui/src/api/hybridCatalog.ts. Regenerate with `WAVE_UPDATE_UI=1 cargo test -p wave-engine --test hybrid`.
#[test]
fn the_ui_mock_catalog_is_current() {
    let json = serde_json::to_string_pretty(&poly::hybrid::catalog()).unwrap();
    let want = format!("// Generated from crates/engine/src/poly/hybrid.rs by `WAVE_UPDATE_UI=1 cargo test -p wave-engine --test hybrid`. Do not edit.\nimport type {{ HybridCatalog }} from './types';\n\nexport const HYBRID_CATALOG: HybridCatalog = {json};\n");
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/api/hybridCatalog.ts");
    if std::env::var("WAVE_UPDATE_UI").is_ok() {
        std::fs::write(&path, &want).unwrap();
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
    assert!(have == want, "ui/src/api/hybridCatalog.ts is stale: run WAVE_UPDATE_UI=1 cargo test -p wave-engine --test hybrid");
}
