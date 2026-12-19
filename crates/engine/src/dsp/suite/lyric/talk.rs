//! Talk: vocoder and talkbox. The engine Vocoder (`dsp/vocoder.rs`: ZDF-SVF channel bank, LPC
//! talkbox, internal carrier, consonants, Odd/Even stereo) runs as it is; Lyric's rows set it,
//! and Lyric adds three engines and two carriers around it:
//!
//! - **Bank** / **Tube**: the Vocoder's Filterbank / LPC engines.
//! - **Bits** (robot speech): a pulse buzz at the voice's own pitch snapped to the scale and
//!   held for a step (1/8, 1/16, 1/32 of a beat) goes through an 8-band bank, and the output is
//!   held in 8 kHz steps: a speech-synth sound.
//! - **Choir**: the voice shifted to its scale triad (root, third, fifth, octave below; the
//!   harmony shifter) becomes the carrier of the bank, so the words sing as a chord.
//! - **Flesh**: the LPC talkbox on a glottal carrier with the formants warped, then a nasal
//!   filter (a lift near 300 Hz and 2.7 kHz around a dip near 1 kHz), by Nasal.
//! - Carriers: the Vocoder's Saw, Pulse, Noise, Chord and Glottal; **MIDI** (a saw for every held
//!   MIDI note, made here); **Key** (the sidechain; without one it falls back to Saw).

use crate::dsp::vocoder::{self, Vocoder};
use crate::dsp::{Biquad, FilterType};
use crate::model::FxKind;
use crate::pitch::{hz_to_midi, midi_to_hz, snap, Detector, Psola};
use crate::processor::{ParamBlock, ProcessCtx, Processor, MAX_PARAMS};

use super::params::{CAR_KEY, CAR_MIDI, ENG_BANK, ENG_BITS, ENG_CHOIR, ENG_FLESH, ENG_TUBE};
use super::voice::scale_step;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TalkSet {
    pub engine: usize,
    pub carrier: usize,
    pub bands: usize,
    pub formant: f32,
    /// 0..1
    pub cons: f32,
    pub width: f32,
    pub release: f32,
    pub note: usize,
    pub oct: f32,
    pub depth: f32,
    pub drive: f32,
    pub step: usize,
    pub nasal: f32,
    pub song_key: f32,
    pub song_scale: f32,
    pub key: u32,
    pub mask: u16,
    pub eco: bool,
}

impl Default for TalkSet {
    fn default() -> Self {
        TalkSet {
            engine: ENG_BANK,
            carrier: 0,
            bands: 1,
            formant: 0.0,
            cons: 0.4,
            width: 50.0,
            release: 55.0,
            note: 0,
            oct: 0.0,
            depth: 100.0,
            drive: 15.0,
            step: 1,
            nasal: 0.4,
            song_key: 0.0,
            song_scale: 0.0,
            key: 0,
            mask: 0xfff,
            eco: false,
        }
    }
}

/// Whether an engine runs the LPC talkbox (one LPC hop of latency).
pub fn uses_lpc(engine: usize) -> bool {
    engine == ENG_TUBE || engine == ENG_FLESH
}

pub fn latency(engine: usize, sr: f32) -> usize {
    vocoder::latency_samples(if uses_lpc(engine) { 1.0 } else { 0.0 }, sr)
}

const CHOIR: usize = 4;
const CHOIR_STEPS: [i32; CHOIR] = [0, 2, 4, -7];

pub struct TalkMode {
    sr: f32,
    pub voc: Box<Vocoder>,
    defs: [f32; MAX_PARAMS],
    pushed: Option<[f32; 32]>,
    set: TalkSet,
    carrier: Vec<f32>,
    // pitch for Bits and Choir
    det: Option<Detector>,
    period: f32,
    m: f32,
    choir: [Option<Psola>; CHOIR],
    // MIDI carrier
    held: u128,
    phases: [f32; 128],
    // Bits
    bits_hz: f32,
    bits_phase: f32,
    step_left: f64,
    hold_n: usize,
    hold_v: [f32; 2],
    hold_i: usize,
    // Flesh
    nasal: [[Biquad; 3]; 2],
    nasal_set: f32,
}

impl Default for TalkMode {
    fn default() -> Self {
        TalkMode {
            sr: 48_000.0,
            voc: Box::default(),
            defs: [0.0; MAX_PARAMS],
            pushed: None,
            set: TalkSet::default(),
            carrier: Vec::new(),
            det: None,
            period: 0.0,
            m: 0.0,
            choir: Default::default(),
            held: 0,
            phases: [0.0; 128],
            bits_hz: 0.0,
            bits_phase: 0.0,
            step_left: 0.0,
            hold_n: 1,
            hold_v: [0.0; 2],
            hold_i: 0,
            nasal: [[Biquad::default(); 3]; 2],
            nasal_set: -1.0,
        }
    }
}

impl TalkMode {
    pub fn prepare(&mut self, sr: f32, max_block: usize) {
        self.sr = sr;
        for (k, d) in crate::catalog::params(FxKind::Vocoder).iter().enumerate() {
            self.defs[k] = d.def as f32;
        }
        self.voc.prepare(sr, max_block);
        self.carrier = vec![0.0; max_block.max(16)];
        self.det = Some(Detector::new(sr));
        for c in &mut self.choir {
            *c = Some(Psola::new(sr));
        }
        self.hold_n = ((sr / 8000.0).round() as usize).max(1);
        self.pushed = None;
        self.nasal_set = -1.0;
        self.push();
        self.reset();
    }

    pub fn note_on(&mut self, key: u8) {
        self.held |= 1u128 << (key & 127);
    }

    pub fn note_off(&mut self, key: u8) {
        self.held &= !(1u128 << (key & 127));
    }

    pub fn set(&mut self, s: &TalkSet) {
        self.set = *s;
        self.push();
        if (s.nasal - self.nasal_set).abs() > 1e-4 {
            let n = s.nasal.clamp(0.0, 1.0);
            for ch in &mut self.nasal {
                ch[0].set(FilterType::Peak, self.sr, 300.0, 1.4, 9.0 * n);
                ch[1].set(FilterType::Peak, self.sr, 1000.0, 2.0, -12.0 * n);
                ch[2].set(FilterType::Peak, self.sr, 2700.0, 1.6, 4.0 * n);
            }
            self.nasal_set = s.nasal;
        }
    }

    /// Whether the carrier is made here and fed to the Vocoder's sidechain input.
    fn own_carrier(&self, key: bool) -> bool {
        let s = &self.set;
        matches!(s.engine, ENG_BITS | ENG_CHOIR) || s.carrier == CAR_MIDI || (s.carrier == CAR_KEY && key)
    }

    fn values(&self, key: bool) -> [f32; 32] {
        use vocoder::idx as v;
        let s = &self.set;
        let mut x = [0.0f32; 32];
        x[..30].copy_from_slice(&self.defs[..30]);
        x[v::ENGINE] = if uses_lpc(s.engine) { vocoder::ENG_LPC as f32 } else { vocoder::ENG_BANK as f32 };
        x[v::SOURCE] = if self.own_carrier(key) { vocoder::SRC_SIDECHAIN as f32 } else { vocoder::SRC_INTERNAL as f32 };
        x[v::WAVE] = match (s.engine, s.carrier) {
            (ENG_FLESH, _) => vocoder::WAVE_GLOTTAL,
            (_, 1) => vocoder::WAVE_PULSE,
            (_, 2) => vocoder::WAVE_NOISE,
            (_, 3) => vocoder::WAVE_CHORD,
            (_, 4) => vocoder::WAVE_GLOTTAL,
            _ => vocoder::WAVE_SAW,
        } as f32;
        x[v::NOTE] = s.note as f32;
        x[v::OCT] = s.oct;
        let bands = if s.engine == ENG_BITS {
            0
        } else if s.eco {
            s.bands.min(1)
        } else {
            s.bands
        };
        x[v::BANDS] = bands as f32;
        x[v::FORMANT] = s.formant;
        x[v::DEPTH] = s.depth;
        x[v::RELEASE] = s.release;
        x[v::DRIVE] = s.drive;
        x[v::UNVOICED] = 90.0 * s.cons;
        x[v::HF] = 50.0 * s.cons;
        x[v::WIDTH] = s.width;
        x[v::MIX] = 100.0;
        x[v::OUT] = 0.0;
        x[v::SONG_KEY] = s.song_key;
        x[v::SONG_SCALE] = s.song_scale;
        x
    }

    fn push_with(&mut self, key: bool) {
        let x = self.values(key);
        if self.pushed == Some(x) {
            return;
        }
        let mut pb = ParamBlock::default();
        pb.values[..32].copy_from_slice(&x);
        self.voc.set_params(&pb);
        self.pushed = Some(x);
    }

    fn push(&mut self) {
        self.push_with(false);
    }

    pub fn reset(&mut self) {
        self.voc.reset();
        if let Some(d) = self.det.as_mut() {
            d.clear();
        }
        for c in self.choir.iter_mut().flatten() {
            c.clear();
        }
        self.period = 0.0;
        self.m = 0.0;
        self.phases = [0.0; 128];
        self.bits_hz = 0.0;
        self.bits_phase = 0.0;
        self.step_left = 0.0;
        self.hold_v = [0.0; 2];
        self.hold_i = 0;
        for ch in &mut self.nasal {
            for b in ch {
                b.reset();
            }
        }
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], key: Option<&[f32]>, ctx: &ProcessCtx) {
        let cap = self.carrier.len().max(1);
        let mut at = 0;
        while at < l.len() {
            let end = (at + cap).min(l.len());
            let k = key.map(|k| &k[at..end]);
            self.chunk(&mut l[at..end], &mut r[at..end], k, ctx);
            at = end;
        }
    }

    fn chunk(&mut self, l: &mut [f32], r: &mut [f32], key: Option<&[f32]>, ctx: &ProcessCtx) {
        let s = self.set;
        let has_key = key.is_some();
        self.push_with(has_key);
        let n = l.len();
        let sr = self.sr;
        if self.own_carrier(has_key) {
            let spb = 60.0 / ctx.bpm.max(1.0) * sr as f64;
            let step = spb * [0.5, 0.25, 0.125][s.step.min(2)];
            let Some(mut det) = self.det.take() else { return };
            for i in 0..n {
                let x = (l[i] + r[i]) * 0.5;
                let x = if x.is_finite() { x } else { 0.0 };
                let c = match s.engine {
                    ENG_BITS | ENG_CHOIR => {
                        if det.push(x) {
                            if det.hz > 0.0 && det.confidence > 0.55 {
                                self.m = hz_to_midi(det.hz);
                                self.period = sr / det.hz;
                            } else {
                                self.period = 0.0;
                            }
                        }
                        if s.engine == ENG_BITS {
                            self.step_left -= 1.0;
                            if self.step_left <= 0.0 {
                                self.step_left += step.max(1.0);
                                self.bits_hz = if self.period > 0.0 { midi_to_hz(snap(self.m, s.key, s.mask)) } else { self.bits_hz };
                            }
                            if self.bits_hz > 0.0 {
                                self.bits_phase = (self.bits_phase + self.bits_hz / sr).fract();
                                if self.bits_phase < 0.25 {
                                    0.7
                                } else {
                                    -0.23
                                }
                            } else {
                                0.0
                            }
                        } else {
                            let mut sum = 0.0;
                            let note = snap(self.m, s.key, s.mask) as i32;
                            let voices = if s.eco { 2 } else { CHOIR };
                            for (k, c) in self.choir.iter_mut().take(voices).enumerate() {
                                let st = if self.period > 0.0 {
                                    (scale_step(note, CHOIR_STEPS[k], s.key, s.mask) - note) as f32 + (note as f32 - self.m)
                                } else {
                                    0.0
                                };
                                let ratio = (st.clamp(-24.0, 24.0) / 12.0).exp2();
                                if let Some(p) = c.as_mut() {
                                    sum += p.process(x, self.period, ratio, 1.0);
                                }
                            }
                            sum * 0.6
                        }
                    }
                    _ if s.carrier == CAR_MIDI => {
                        let mut sum = 0.0;
                        let mut bits = self.held;
                        while bits != 0 {
                            let k = bits.trailing_zeros() as usize;
                            bits &= bits - 1;
                            let f = midi_to_hz(k as f32 + 12.0 * s.oct.round());
                            self.phases[k] = (self.phases[k] + f / sr).fract();
                            sum += 2.0 * self.phases[k] - 1.0;
                        }
                        sum * 0.4
                    }
                    _ => key.map_or(0.0, |k| k[i]),
                };
                self.carrier[i] = c;
            }
            self.det = Some(det);
            let car = &self.carrier[..n];
            self.voc.process_keyed(l, r, car, ctx);
        } else {
            self.voc.process(l, r, ctx);
        }
        if s.engine == ENG_BITS {
            // 8 kHz steps
            for i in 0..n {
                if self.hold_i == 0 {
                    self.hold_v = [l[i], r[i]];
                }
                self.hold_i = (self.hold_i + 1) % self.hold_n;
                l[i] = self.hold_v[0];
                r[i] = self.hold_v[1];
            }
        } else if s.engine == ENG_FLESH {
            for i in 0..n {
                let (mut a, mut b) = (l[i], r[i]);
                for f in 0..3 {
                    a = self.nasal[0][f].tick(a);
                    b = self.nasal[1][f].tick(b);
                }
                l[i] = a;
                r[i] = b;
            }
        }
    }
}
