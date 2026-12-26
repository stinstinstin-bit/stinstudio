//! What Vertex's screen draws: each oscillator's waveform (one or four cycles as it sounds at
//! rest, and the wavetable behind it) and the filters' curves. Everything is measured on a
//! [`Vertex`] of its own playing the patch, so the picture is what the engine plays, in every
//! oscillator mode and filter type. Off the audio thread only: it builds and renders a synth.

use realfft::RealFftPlanner;
use serde::Serialize;

use crate::model::VertexState;
use crate::processor::{InstEvent, InstMsg, Instrument, ProcessCtx};

use super::vertex::oscs::pick_table;
use super::vertex::params as pr;
use super::vertex::table_edit::UserTables;
use super::vertex::Vertex;
use super::vstudio;

/// Points per drawn waveform and per wavetable frame.
pub const WAVE_POINTS: usize = 128;
const FRAME_POINTS: usize = 64;
/// Wavetable frames drawn at most.
const MAX_FRAMES: usize = 24;
/// Points of a filter curve, evenly spaced on the log axis from 20 Hz to 20 kHz.
pub const CURVE_POINTS: usize = 96;
/// Samples per cycle of the test note, and its key: A4 for waves, A1 for filter curves (a
/// harmonic every 55 Hz).
const WAVE_CYCLE: usize = 256;
const CURVE_CYCLE: usize = 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OscView {
    pub on: bool,
    /// The waveform at rest (macros applied; envelopes and LFOs at zero), peak 1.
    pub wave: Vec<f32>,
    /// The picked wavetable's frames, first to last; empty in modes that play no table.
    pub frames: Vec<Vec<f32>>,
    /// Where in the table the wave is (0..1), macros applied.
    pub pos: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VertexView {
    pub oscs: Vec<OscView>,
    /// Filter 1's and 2's gain in dB; empty for a filter that is off.
    pub filters: Vec<Vec<f32>>,
}

/// The patch at rest, dry: no note modules, layers, buses or filters, and only the macros'
/// modulation (they are where the knobs stand; an envelope or LFO has no value at rest).
fn at_rest(v: &[f32]) -> Vec<f32> {
    let mut x = v.to_vec();
    let mut put = |id: &str, y: f32| {
        if let Some(i) = pr::index_of(id) {
            x[i] = y;
        }
    };
    for (id, y) in [
        ("engine", 0.0),
        ("voicing", 0.0),
        ("drift", 0.0),
        ("glide", 0.0),
        ("bus_on", 0.0),
        ("arp_mode", 0.0),
        ("note_mode", 0.0),
        ("acid_voice", 0.0),
        ("voice_split", 0.0),
        ("gesture_on", 0.0),
        ("mpe", 0.0),
        ("layer_mode", 0.0),
        ("filter_route", 0.0),
        ("filter_link", 0.0),
        ("sub_on", 0.0),
        ("noise_on", 0.0),
        ("f1_on", 0.0),
        ("f2_on", 0.0),
        ("amp_delay", 0.0),
        ("amp_attack", 0.1),
        ("amp_hold", 0.0),
        ("amp_sustain", 100.0),
    ] {
        put(id, y);
    }
    for i in 0..pr::N_SLOTS {
        let s = pr::slot(i);
        let source = x[s + pr::m::SRC] as usize;
        let macro_row = (pr::src::MACRO1..pr::src::MACRO1 + pr::N_MACRO).contains(&source);
        if !macro_row || x[s + pr::m::AUX] >= 0.5 {
            x[s + pr::m::DST] = 0.0;
        }
    }
    for k in 0..pr::N_OSC {
        let o = pr::osc(k);
        for (row, y) in [(pr::o::UNISON, 1.0), (pr::o::RAND, 0.0), (pr::o::PAN, 0.0), (pr::o::DRIFT, 0.0)] {
            x[o + row] = y;
        }
    }
    x
}

/// Holds one note on `v` and returns the last `len` of `total` samples, and the lead voice's
/// table positions.
fn play(v: &[f32], files: &VertexState, audio: &AudioOf, cycle: usize, key: u8, total: usize, len: usize) -> (Vec<f32>, [f32; pr::N_OSC]) {
    let sr = (cycle as f64 * 440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0)) as f32;
    let mut s = Vertex::new();
    s.set_values(v);
    s.prepare(sr, super::vertex::TICK);
    // the tuning is left out: the drawing needs whole cycles
    for d in vstudio::files_data(&VertexState { tuning: None, ..files.clone() }, audio) {
        let _ = s.swap_data(d);
    }
    let mut out = Vec::with_capacity(total);
    let (mut l, mut r) = ([0f32; super::vertex::TICK], [0f32; super::vertex::TICK]);
    while out.len() < total {
        let on = [InstEvent { offset: 0, msg: InstMsg::NoteOn { key, vel: 1.0, id: 1, tuning: 0.0 } }];
        let ev = if out.is_empty() { &on[..] } else { &[] };
        l.fill(0.0);
        r.fill(0.0);
        let ctx = ProcessCtx { sample_rate: sr, bpm: 120.0, beat: out.len() as f64 / f64::from(sr) * 2.0, playing: false };
        s.process(ev, &mut l, &mut r, &ctx);
        out.extend(l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)));
    }
    let pos = s.rings().pos;
    out.truncate(total);
    (out.split_off(total - len), pos)
}

/// Reads a project recording (as [`vstudio::files_data`]).
pub type AudioOf<'a> = dyn Fn(crate::model::Id) -> Option<std::sync::Arc<crate::sources::Audio>> + 'a;

/// `x` at `n` points, its peak brought to 1 (silence stays silence).
fn drawn(x: &[f32], n: usize) -> Vec<f32> {
    let pk = x.iter().fold(0f32, |m, v| m.max(v.abs()));
    let g = if pk > 1e-5 && pk.is_finite() { 1.0 / pk } else { 0.0 };
    (0..n).map(|i| (x[i * x.len() / n] * g * 1000.0).round() / 1000.0).collect()
}

/// A Sample, Multisample, Granular, Physical or Input oscillator has no single cycle: four are drawn.
fn cycles(mode: usize) -> usize {
    if matches!(mode, 3 | 4 | 5 | 7 | 10) {
        4
    } else {
        1
    }
}

fn frames(v: &[f32], k: usize, user: &UserTables) -> Vec<Vec<f32>> {
    let o = pr::osc(k);
    if v[o + pr::o::MODE] as usize != 0 {
        return vec![];
    }
    let t = pick_table(crate::dsp::shared::wavetable::factory(), &user.tables, v[o + pr::o::TABLE] as u8);
    let n = t.frames().min(MAX_FRAMES);
    (0..n)
        .map(|i| {
            let f = if n > 1 { i * (t.frames() - 1) / (n - 1) } else { 0 };
            (0..FRAME_POINTS).map(|p| (t.read_level(f, 0, p as f32 / FRAME_POINTS as f32) * 1000.0).round() / 1000.0).collect()
        })
        .collect()
}

/// Harmonic levels of a saw through filter `k` (`None`: with every filter off).
fn harmonics(rest: &[f32], full: &[f32], k: Option<usize>) -> Vec<f32> {
    let mut x = rest.to_vec();
    for i in 0..pr::N_OSC {
        x[pr::osc(i) + pr::o::ON] = f32::from(i == 0);
    }
    let init = vstudio::values(&VertexState::default());
    let o = pr::osc(0);
    x[o..o + pr::o::LEN].copy_from_slice(&init[o..o + pr::o::LEN]);
    for (row, y) in [(pr::o::MODE, 1.0), (pr::o::UNISON, 1.0), (pr::o::RAND, 0.0), (pr::o::LEVEL, 25.0)] {
        x[o + row] = y;
    }
    x[o + pr::o::ROUTE] = if k == Some(1) { 1.0 } else { 0.0 };
    // the macros move the filter only, not the test saw
    for i in 0..pr::N_SLOTS {
        let s = pr::slot(i);
        let name = pr::params()[s + pr::m::DST].options.as_ref().and_then(|n| n.get(x[s + pr::m::DST] as usize)).copied().unwrap_or("");
        if !name.starts_with("Filter") {
            x[s + pr::m::DST] = 0.0;
        }
    }
    if let Some(k) = k {
        let on = pr::index_of(if k == 0 { "f1_on" } else { "f2_on" });
        let track = pr::index_of(if k == 0 { "f1_keytrack" } else { "f2_keytrack" });
        if let (Some(on), Some(track)) = (on, track) {
            x[on] = full[on];
            x[track] = 0.0;
        }
    }
    let (mut y, _) = play(&x, &VertexState::default(), &|_| None, CURVE_CYCLE, 33, CURVE_CYCLE * 9, CURVE_CYCLE);
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(CURVE_CYCLE);
    let mut sp = fft.make_output_vec();
    if fft.process(&mut y, &mut sp).is_err() {
        return vec![];
    }
    sp.iter().map(|c| c.norm()).collect()
}

fn curve(dry: &[f32], wet: &[f32]) -> Vec<f32> {
    (0..CURVE_POINTS)
        .map(|i| {
            let hz = 20.0 * 1000f32.powf(i as f32 / (CURVE_POINTS - 1) as f32);
            let h = (hz / 55.0).clamp(1.0, (dry.len().min(wet.len()) - 2) as f32);
            let (a, f) = (h as usize, h.fract());
            let db = |j: usize| 20.0 * (wet[j].max(1e-7) / dry[j].max(1e-7)).log10();
            let y = db(a) + (db(a + 1) - db(a)) * f;
            (y.clamp(-60.0, 36.0) * 10.0).round() / 10.0
        })
        .collect()
}

/// Measures values `v` (a whole row set, from [`vstudio::values`]) with `state`'s loaded files.
pub fn view(v: &[f32], state: &VertexState, audio: &AudioOf) -> VertexView {
    let rest = at_rest(v);
    let user = vstudio::files_data(&VertexState { sample: None, tuning: None, ..state.clone() }, audio)
        .into_iter()
        .find_map(|d| d.downcast::<UserTables>().ok())
        .map(|b| *b)
        .unwrap_or_default();
    let oscs = (0..pr::N_OSC)
        .map(|k| {
            let o = pr::osc(k);
            if v[o + pr::o::ON] < 0.5 {
                return OscView::default();
            }
            let mut x = rest.clone();
            // the others stay on, unheard: one may be this one's FM source
            for i in 0..pr::N_OSC {
                x[pr::osc(i) + pr::o::LEVEL] = if i == k { 100.0 } else { 0.0 };
            }
            x[o + pr::o::ROUTE] = 3.0;
            for row in [pr::o::OCT, pr::o::SEMI, pr::o::FINE] {
                x[o + row] = 0.0;
            }
            x[o + pr::o::KEYTRACK] = 1.0;
            let len = WAVE_CYCLE * cycles(v[o + pr::o::MODE] as usize);
            let (y, pos) = play(&x, state, audio, WAVE_CYCLE, 69, WAVE_CYCLE * 12, len);
            OscView { on: true, wave: drawn(&y, WAVE_POINTS), frames: frames(v, k, &user), pos: pos[k].clamp(0.0, 1.0) }
        })
        .collect();
    let on = |id: &str| pr::index_of(id).is_some_and(|i| v[i] >= 0.5);
    let live = [on("f1_on"), on("f2_on")];
    let dry = if live[0] || live[1] { harmonics(&rest, v, None) } else { vec![] };
    let filters = (0..2).map(|k| if live[k] && !dry.is_empty() { curve(&dry, &harmonics(&rest, v, Some(k))) } else { vec![] }).collect();
    VertexView { oscs, filters }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(p: &[(&str, f64)]) -> VertexState {
        VertexState { params: p.iter().map(|(k, x)| (k.to_string(), *x)).collect(), ..VertexState::default() }
    }

    fn see(p: &[(&str, f64)]) -> VertexView {
        let s = state(p);
        view(&vstudio::values(&s), &s, &|_| None)
    }

    #[test]
    fn a_sine_is_drawn_as_a_sine_and_off_oscillators_as_nothing() {
        let v = see(&[("osca_mode", 1.0), ("osca_wave", 4.0)]);
        assert_eq!(v.oscs.len(), pr::N_OSC);
        assert!(v.oscs[0].on && !v.oscs[1].on && v.oscs[1].wave.is_empty());
        let w = &v.oscs[0].wave;
        // one cycle: opposite halves mirror each other, and it is 0.707 RMS at peak 1
        let half = WAVE_POINTS / 2;
        assert!((0..half).all(|i| (w[i] + w[i + half]).abs() < 0.03), "{w:?}");
        let rms = (w.iter().map(|x| x * x).sum::<f32>() / w.len() as f32).sqrt();
        assert!((rms - 0.707).abs() < 0.02, "rms {rms}");
    }

    #[test]
    fn position_and_its_macro_move_the_drawn_wave() {
        let a = see(&[("osca_table", 1.0), ("osca_pos", 0.0)]);
        let b = see(&[("osca_table", 1.0), ("osca_pos", 100.0)]);
        assert!(a.oscs[0].frames.len() > 2, "the table is drawn behind");
        assert_ne!(a.oscs[0].wave, b.oscs[0].wave);
        assert!(b.oscs[0].pos > a.oscs[0].pos);
        let m = see(&[("osca_table", 1.0), ("osca_pos", 0.0), ("position", 100.0)]);
        assert!(m.oscs[0].pos > a.oscs[0].pos, "the Position macro is seen");
    }

    #[test]
    fn every_mode_draws_something_finite() {
        // Input (10) plays a mixer track, which a drawing does not have
        for mode in 0..10 {
            let v = see(&[("osca_mode", f64::from(mode))]);
            let w = &v.oscs[0].wave;
            assert!(w.iter().all(|x| x.is_finite()) && w.iter().any(|x| x.abs() > 0.5), "mode {mode}: {w:?}");
        }
    }

    #[test]
    fn a_low_pass_curve_passes_the_lows_and_falls_above_the_cutoff() {
        let v = see(&[("f1_on", 1.0), ("f1_cutoff", 1000.0), ("f1_slope", 2.0), ("cutoff", 0.0), ("resonance", 0.0), ("velocity", 0.0)]);
        let c = &v.filters[0];
        assert_eq!(c.len(), CURVE_POINTS);
        assert!(v.filters[1].is_empty(), "filter 2 is off");
        let at = |hz: f32| c[((hz / 20.0).log(1000.0) * (CURVE_POINTS - 1) as f32) as usize];
        assert!(at(110.0).abs() < 1.5, "110 Hz: {}", at(110.0));
        assert!(at(8000.0) < -40.0, "8 kHz: {}", at(8000.0));
    }

    #[test]
    fn every_factory_preset_can_be_drawn() {
        let defs = vstudio::table();
        for (i, p) in vstudio::presets().iter().enumerate().step_by(9) {
            let s = VertexState { params: p.params.iter().map(|(k, x)| (k.to_string(), *x)).collect(), ..VertexState::default() };
            assert!(s.params.keys().all(|k| defs.iter().any(|d| d.id == k)));
            let v = view(&vstudio::values(&s), &s, &|_| None);
            let bad = v.oscs.iter().flat_map(|o| &o.wave).chain(v.filters.iter().flatten()).any(|x| !x.is_finite());
            assert!(!bad, "preset {i} {}", p.name);
        }
    }
}
