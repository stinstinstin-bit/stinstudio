//! Voice: character (pitch, formant, Transpose / Quantize / Robot, drive) on the engine Voice's
//! algorithm, plus up to four harmony voices from the same analysis: one detector, one PSOLA
//! per voice (`pitch::Psola`, the formant-keeping shifter the engine corrector uses; the doc picks
//! it over the shared splice shifter for a single voice, and Build's splice shifter would turn a
//! harmony into a chipmunk).
//!
//! Harmony intervals:
//! - **Scale**: scale degrees from the lead's note (2 = a third above in the key), so a stack
//!   stays in key whatever is sung.
//! - **Semitones**: a fixed interval.
//! - **Chord**: the nth chord tone of the song's chord above (or below) the lead's note; with
//!   no chord, the scale's triad (every other degree).
//! - **MIDI**: voice k sings the kth held MIDI note (lowest first); Latch keeps the last chord.
//!
//! Each voice moves from the lead's own pitch, so the singer's vibrato and slides carry into the
//! stack. Per voice: formant, pan, level, solo. Loose adds a fixed timing offset (up to 25 ms)
//! and a slow pitch drift (up to ±12 cents) per voice, like separate singers. On the sum: an
//! envelope that follows the lead's voicing (attack, release), a gate on the lead's level, low
//! and high cut, and width. Eco runs two harmony voices.

use crate::dsp::saturator::{self, Core as Sat};
use crate::dsp::{Biquad, FilterType};
use crate::pitch::{hz_to_midi, midi_to_hz, snap, Detector, Psola};

pub const HARM: usize = 4;
const ROBOT_NOTE: f32 = 60.0;
/// Longest Loose timing offset, seconds.
const LOOSE_S: f32 = 0.025;
/// Per-voice Loose timing (fraction of `LOOSE_S`) and drift rates (Hz): different, so the voices
/// never move together.
const LOOSE_T: [f32; HARM] = [0.35, 0.8, 0.55, 1.0];
const DRIFT_HZ: [f32; HARM] = [0.23, 0.31, 0.17, 0.27];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HarmVoice {
    pub on: bool,
    pub kind: usize,
    pub interval: f32,
    pub formant: f32,
    pub pan: f32,
    pub level_db: f32,
    pub solo: bool,
}

impl Default for HarmVoice {
    fn default() -> Self {
        HarmVoice { on: false, kind: 0, interval: 0.0, formant: 0.0, pan: 0.0, level_db: -6.0, solo: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceSet {
    pub pitch: f32,
    pub formant: f32,
    pub style: usize,
    pub link: bool,
    pub drive_db: f32,
    /// 0..1: harmony sum level
    pub harmony: f32,
    pub spread: f32,
    pub loose: f32,
    pub key: u32,
    pub mask: u16,
    pub chord: u16,
    pub voices: [HarmVoice; HARM],
    pub attack_ms: f32,
    pub release_ms: f32,
    pub lowcut: f32,
    pub highcut: f32,
    pub gate_db: f32,
    pub width: f32,
    pub latch: bool,
    pub eco: bool,
}

impl Default for VoiceSet {
    fn default() -> Self {
        VoiceSet {
            pitch: 0.0,
            formant: 0.0,
            style: 0,
            link: false,
            drive_db: 0.0,
            harmony: 0.0,
            spread: 0.5,
            loose: 0.0,
            key: 0,
            mask: 0xfff,
            chord: 0,
            voices: [HarmVoice::default(); HARM],
            attack_ms: 10.0,
            release_ms: 120.0,
            lowcut: 120.0,
            highcut: 12000.0,
            gate_db: -55.0,
            width: 1.0,
            latch: false,
            eco: false,
        }
    }
}

/// The lead's semitone shift (the engine Voice's rule).
pub fn lead_shift(style: usize, pitch: f32, m: f32) -> f32 {
    let st = match style {
        1 => m.round() - m + pitch,
        2 => ROBOT_NOTE + pitch.round() - m,
        _ => pitch,
    };
    st.clamp(-24.0, 24.0)
}

/// `note` moved by `n` steps of the scale (`key`, `mask` relative to the key); a note outside the
/// scale first snaps to it.
pub fn scale_step(note: i32, n: i32, key: u32, mask: u16) -> i32 {
    let mask = if mask & 0xfff == 0 { 0xfff } else { mask };
    let ok = |k: i32| mask & (1u16 << (k - key as i32).rem_euclid(12)) != 0;
    let mut k = snap(note as f32, key, mask) as i32;
    let dir = n.signum();
    for _ in 0..n.abs() {
        k += dir;
        let mut guard = 0;
        while !ok(k) && guard < 12 {
            k += dir;
            guard += 1;
        }
    }
    k
}

/// The `n`th tone of chord `chord` (absolute pitch-class mask) above (n > 0) or below (n < 0)
/// `note`; n = 0 is the nearest chord tone. With no chord, the scale's triad.
pub fn chord_step(note: i32, n: i32, key: u32, mask: u16, chord: u16) -> i32 {
    if chord & 0xfff == 0 {
        return scale_step(note, 2 * n, key, mask);
    }
    let ok = |k: i32| chord & (1u16 << k.rem_euclid(12)) != 0;
    if n == 0 {
        for d in 0..12 {
            if ok(note + d) {
                return note + d;
            }
            if ok(note - d) {
                return note - d;
            }
        }
        return note;
    }
    let dir = n.signum();
    let mut k = note;
    for _ in 0..n.abs() {
        k += dir;
        let mut guard = 0;
        while !ok(k) && guard < 12 {
            k += dir;
            guard += 1;
        }
    }
    k
}

/// The kth (0-based, lowest first) held note of `held`.
pub fn held_nth(held: u128, k: usize) -> Option<u8> {
    let mut bits = held;
    let mut i = 0;
    while bits != 0 {
        let n = bits.trailing_zeros();
        if i == k {
            return Some(n as u8);
        }
        bits &= bits - 1;
        i += 1;
    }
    None
}

#[derive(Default)]
struct Hv {
    ps: Option<Psola>,
    line: Vec<f32>,
    w: usize,
    shift: f32,
    want: f32,
    /// slowly moving drift phase
    phase: f32,
    gain: f32,
    on: f32,
}

pub struct VoiceMode {
    sr: f32,
    det: Option<Detector>,
    lead: Option<Psola>,
    align: Vec<f32>,
    align_w: usize,
    sat: Sat,
    sat_set_db: f32,
    hv: [Hv; HARM],
    set: VoiceSet,
    period: f32,
    want: f32,
    shift: f32,
    shift_k: f32,
    m: f32,
    last_m: f32,
    jump_t: f32,
    voiced: bool,
    env: f32,
    lvl: f32,
    held: u128,
    latched: u128,
    hp: [Biquad; 2],
    lp: [Biquad; 2],
    cut_set: (f32, f32),
    hbuf: [Vec<f32>; 2],
    pub meters: [f32; 4],
}

impl Default for VoiceMode {
    fn default() -> Self {
        VoiceMode {
            sr: 48_000.0,
            det: None,
            lead: None,
            align: Vec::new(),
            align_w: 0,
            sat: Sat::default(),
            sat_set_db: -1.0,
            hv: Default::default(),
            set: VoiceSet::default(),
            period: 0.0,
            want: 0.0,
            shift: 0.0,
            shift_k: 1.0,
            m: 0.0,
            last_m: 0.0,
            jump_t: 0.0,
            voiced: false,
            env: 0.0,
            lvl: 0.0,
            held: 0,
            latched: 0,
            hp: [Biquad::default(); 2],
            lp: [Biquad::default(); 2],
            cut_set: (0.0, 0.0),
            hbuf: [Vec::new(), Vec::new()],
            meters: [0.0; 4],
        }
    }
}

/// The engine Voice's drive voicing: triode, level-matched, 14 kHz roll-off, clean at 0 dB.
fn sat_settings(drive_db: f32) -> saturator::Settings {
    saturator::Settings {
        style: saturator::TRIODE,
        drive: saturator::drive_pos(drive_db),
        highcut: 14000.0,
        auto: true,
        mix: (drive_db / 3.0).clamp(0.0, 1.0),
        ..Default::default()
    }
}

fn align_delay(sr: f32) -> usize {
    Detector::new(sr).latency().saturating_sub(Psola::new(sr).half_grain())
}

/// Samples of delay Voice adds (the engine Voice's).
pub fn latency(sr: f32) -> usize {
    crate::vocal::tune_latency(sr)
}

impl VoiceMode {
    pub fn prepare(&mut self, sr: f32, max_block: usize) {
        self.sr = sr;
        self.hbuf = [vec![0.0; max_block.max(16)], vec![0.0; max_block.max(16)]];
        self.det = Some(Detector::new(sr));
        self.lead = Some(Psola::new(sr));
        self.sat.set(&sat_settings(self.set.drive_db));
        self.sat_set_db = self.set.drive_db;
        self.sat.prepare(sr, 1);
        self.align = vec![0.0; align_delay(sr).saturating_sub(self.sat.latency())];
        let line = (LOOSE_S * sr) as usize + 4;
        for h in &mut self.hv {
            h.ps = Some(Psola::new(sr));
            h.line = vec![0.0; line];
        }
        self.shift_k = 1.0 - (-1.0 / (sr * 0.004)).exp();
        self.cut_set = (0.0, 0.0);
        self.reset();
    }

    pub fn set(&mut self, s: &VoiceSet) {
        self.set = *s;
        if (s.drive_db - self.sat_set_db).abs() > 1e-4 {
            self.sat.set(&sat_settings(s.drive_db));
            self.sat_set_db = s.drive_db;
        }
        let cuts = (s.lowcut, s.highcut);
        if cuts != self.cut_set {
            for b in &mut self.hp {
                b.set(FilterType::Highpass, self.sr, s.lowcut.clamp(20.0, self.sr * 0.45), 0.707, 0.0);
            }
            for b in &mut self.lp {
                b.set(FilterType::Lowpass, self.sr, s.highcut.clamp(200.0, self.sr * 0.45), 0.707, 0.0);
            }
            self.cut_set = cuts;
        }
    }

    pub fn note_on(&mut self, key: u8) {
        if self.held == 0 {
            self.latched = 0;
        }
        self.held |= 1u128 << (key & 127);
        self.latched |= 1u128 << (key & 127);
    }

    pub fn note_off(&mut self, key: u8) {
        self.held &= !(1u128 << (key & 127));
    }

    pub fn reset(&mut self) {
        if let Some(d) = self.det.as_mut() {
            d.clear();
        }
        if let Some(p) = self.lead.as_mut() {
            p.clear();
        }
        self.align.fill(0.0);
        self.align_w = 0;
        for h in &mut self.hv {
            if let Some(p) = h.ps.as_mut() {
                p.clear();
            }
            h.line.fill(0.0);
            h.w = 0;
            h.shift = 0.0;
            h.want = 0.0;
            h.phase = 0.0;
            h.gain = 0.0;
            h.on = 0.0;
        }
        self.sat.reset();
        self.period = 0.0;
        self.want = if self.set.style == 0 { self.set.pitch } else { 0.0 };
        self.shift = self.want;
        self.m = 0.0;
        self.last_m = 0.0;
        self.jump_t = 0.0;
        self.voiced = false;
        self.env = 0.0;
        self.lvl = 0.0;
        for b in self.hp.iter_mut().chain(self.lp.iter_mut()) {
            b.reset();
        }
        self.meters = [0.0; 4];
    }

    /// The harmony voice `k`'s target shift (semitones from the sung pitch `m`), or `None` when it
    /// is silent (a MIDI voice with no note).
    fn harm_shift(&self, k: usize, m: f32, lead: f32) -> Option<f32> {
        let s = &self.set;
        let v = &s.voices[k];
        let out = m + lead;
        let n = v.interval.round() as i32;
        let st = match v.kind {
            1 => lead + v.interval,
            2 => {
                let ln = snap(out, s.key, s.mask) as i32;
                lead + (chord_step(ln, n, s.key, s.mask, s.chord) - ln) as f32
            }
            3 => {
                let notes = if s.latch && self.held == 0 { self.latched } else { self.held };
                let note = held_nth(notes, k)?;
                note as f32 - m
            }
            _ => {
                let ln = snap(out, s.key, s.mask) as i32;
                lead + (scale_step(ln, n, s.key, s.mask) - ln) as f32
            }
        };
        Some(st.clamp(-24.0, 24.0))
    }

    /// Processes the mono sum of `l`/`r` into a stereo lead plus harmonies (any block length:
    /// longer blocks than `prepare`'s go in chunks).
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let cap = self.hbuf[0].len().max(1);
        let mut at = 0;
        while at < l.len() {
            let end = (at + cap).min(l.len());
            self.chunk(&mut l[at..end], &mut r[at..end]);
            at = end;
        }
    }

    fn chunk(&mut self, l: &mut [f32], r: &mut [f32]) {
        let sr = self.sr;
        let s = self.set;
        let any_solo = s.voices.iter().take(if s.eco { 2 } else { HARM }).any(|v| v.on && v.solo);
        let n_h = if s.eco { 2 } else { HARM };
        let ka = if s.attack_ms > 0.0 { 1.0 - (-1.0 / (s.attack_ms * 0.001 * sr)).exp() } else { 1.0 };
        let kr = if s.release_ms > 0.0 { 1.0 - (-1.0 / (s.release_ms * 0.001 * sr)).exp() } else { 1.0 };
        let kl = 1.0 - (-1.0 / (0.01 * sr)).exp();
        let gate = crate::dsp::db_to_gain(s.gate_db);
        let harm_on = s.harmony > 0.0 && s.voices.iter().take(n_h).any(|v| v.on);
        // per-voice gains and pans (constant for the block)
        let mut gl = [0.0f32; HARM];
        let mut gr = [0.0f32; HARM];
        for k in 0..n_h {
            let v = &s.voices[k];
            let audible = v.on && (!any_solo || v.solo);
            let g = if audible { crate::dsp::db_to_gain(v.level_db) * s.harmony } else { 0.0 };
            let pan = (v.pan / 100.0 * s.spread * 2.0).clamp(-1.0, 1.0);
            let a = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
            gl[k] = g * a.cos() * std::f32::consts::SQRT_2;
            gr[k] = g * a.sin() * std::f32::consts::SQRT_2;
        }
        let Some(mut det) = self.det.take() else { return };
        let mut lead_buf_ok = true;
        for i in 0..l.len() {
            let x = (l[i] + r[i]) * 0.5;
            let x = if x.is_finite() { x } else { 0.0 };
            self.lvl += (x.abs() - self.lvl) * kl;
            if det.push(x) {
                let mut glitch = false;
                if det.hz > 0.0 && det.confidence > 0.55 && self.last_m > 0.0 && (hz_to_midi(det.hz) - self.last_m).abs() > 5.0 {
                    self.jump_t += 0.004;
                    glitch = self.jump_t < 0.04;
                } else {
                    self.jump_t = 0.0;
                }
                if glitch {
                } else if det.hz > 0.0 && det.confidence > 0.55 {
                    let m = hz_to_midi(det.hz);
                    self.last_m = m;
                    self.m = m;
                    det.hint = det.hz;
                    self.period = sr / det.hz;
                    self.voiced = true;
                    self.want = lead_shift(s.style, s.pitch, m);
                    self.meters = [det.hz, midi_to_hz(m + self.want), det.confidence, self.want];
                } else {
                    self.period = 0.0;
                    self.last_m = 0.0;
                    det.hint = 0.0;
                    self.voiced = false;
                    if s.style == 0 {
                        self.want = s.pitch;
                    }
                    self.meters = [0.0, 0.0, det.confidence, 0.0];
                }
                if harm_on {
                    for k in 0..n_h {
                        let t = if self.voiced { self.harm_shift(k, self.m, self.want) } else { None };
                        let h = &mut self.hv[k];
                        match t {
                            Some(st) => {
                                h.want = st;
                                h.on = 1.0;
                            }
                            None => {
                                if !self.voiced {
                                    // keep the last interval through consonants
                                } else {
                                    h.on = 0.0;
                                }
                            }
                        }
                        h.phase = (h.phase + DRIFT_HZ[k] * 0.004).fract();
                    }
                }
            }
            self.shift += (self.want - self.shift) * self.shift_k;
            let ratio = (self.shift / 12.0).exp2();
            let formant = ((s.formant + if s.link { self.shift } else { 0.0 }).clamp(-24.0, 24.0) / 12.0).exp2();
            let n = self.align.len();
            let xd = if n > 0 {
                let d = self.align[self.align_w];
                self.align[self.align_w] = x;
                self.align_w = (self.align_w + 1) % n;
                d
            } else {
                x
            };
            let y = match self.lead.as_mut() {
                Some(p) => p.process(xd, self.period, ratio, formant),
                None => {
                    lead_buf_ok = false;
                    xd
                }
            };
            let mut hl = 0.0f32;
            let mut hr = 0.0f32;
            if harm_on {
                let open = self.voiced && self.lvl > gate;
                let tgt = if open { 1.0 } else { 0.0 };
                self.env += (tgt - self.env) * if tgt > self.env { ka } else { kr };
                for k in 0..n_h {
                    let h = &mut self.hv[k];
                    let ln = h.line.len();
                    h.line[h.w] = xd;
                    let lag = ((LOOSE_T[k] * LOOSE_S * s.loose * sr) as usize).min(ln - 1);
                    let xin = h.line[(h.w + ln - lag) % ln];
                    h.w = (h.w + 1) % ln;
                    let drift = 0.12 * s.loose * (std::f32::consts::TAU * h.phase).sin();
                    h.shift += (h.want + drift - h.shift) * self.shift_k;
                    let hr_ratio = (h.shift / 12.0).exp2();
                    let hf = (s.voices[k].formant.clamp(-12.0, 12.0) / 12.0).exp2();
                    let target_gain = h.on * self.env;
                    h.gain += (target_gain - h.gain) * kl;
                    let hy = match h.ps.as_mut() {
                        Some(p) => p.process(xin, self.period, hr_ratio, hf),
                        None => 0.0,
                    };
                    let hy = hy * h.gain;
                    hl += hy * gl[k];
                    hr += hy * gr[k];
                }
                // width on the harmony sum (M/S)
                let mid = (hl + hr) * 0.5;
                let side = (hl - hr) * 0.5 * s.width;
                hl = self.lp[0].tick(self.hp[0].tick(mid + side));
                hr = self.lp[1].tick(self.hp[1].tick(mid - side));
            }
            l[i] = y;
            self.hbuf[0][i] = hl;
            self.hbuf[1][i] = hr;
        }
        let _ = lead_buf_ok;
        self.det = Some(det);
        // drive on the lead (after pitch and formant), then the harmonies around it
        self.sat.process_mono(l);
        for i in 0..l.len() {
            let y = l[i];
            l[i] = y + self.hbuf[0][i];
            r[i] = y + self.hbuf[1][i];
        }
    }
}
