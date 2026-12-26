//! The kick designer's settings, the Rumble tail, and Match (fitting a kick's pitch and level
//! curves from audio).
//!
//! The designer's five layers play inside [`super::voices::Src`] (family Kick): Body (a sine
//! with a pitch sweep whose depth, time and curve are set here), Sub (the tail note through a
//! gentle shaper for harmonics), Click (one of 60 procedural clicks), Knock (a resonant mid
//! peak) and Sample (the lane's or the kick slot's sample, played by the hit).
//!
//! **Rumble** (the sixth layer): the kick's own sound through a short dark space whose combs
//! are tuned to the kick's note (so the drone stays in key), driven, low-passed, and ducked
//! by the next kick. One knob.

use crate::dsp::flush;
use crate::dsp::shared::svf::{Svf, SvfCoefs};

use super::voices::{t60, tau_k};

/// Everything a Kick-family hit reads from the designer (resolved off the parameter rows).
#[derive(Clone, Copy, Debug)]
pub struct KickSpec {
    /// Sweep depth in semitones above the tail note.
    pub start_st: f32,
    /// Sweep time (s): the pitch is within about 5 % of the tail note after it.
    pub sweep_s: f32,
    /// -1..1: below 0 a sharper drop, above 0 a held, more linear sweep.
    pub curve: f32,
    pub decay_s: f32,
    pub body: f32,
    pub sub: f32,
    pub subharm: f32,
    pub subdecay_s: f32,
    pub click: f32,
    pub click_type: usize,
    /// Octaves (-1..1).
    pub click_tone: f32,
    pub knock: f32,
    pub knock_freq: f32,
    pub knock_decay_s: f32,
    /// Tail gate 0..1 (0 = off).
    pub gate: f32,
    /// The click's colour follows the played pitch.
    pub track_click: bool,
    /// The knock's frequency follows the played pitch.
    pub track_knock: bool,
    /// The kick's own pitch (Hz): the played pitch over this moves a following click or knock.
    pub ref_hz: f32,
}

impl Default for KickSpec {
    fn default() -> Self {
        KickSpec {
            start_st: 30.0,
            sweep_s: 0.045,
            curve: 0.0,
            decay_s: 0.42,
            body: 1.0,
            sub: 0.4,
            subharm: 0.2,
            subdecay_s: 0.5,
            click: 0.5,
            click_type: 0,
            click_tone: 0.0,
            knock: 0.2,
            knock_freq: 220.0,
            knock_decay_s: 0.04,
            gate: 0.0,
            track_click: false,
            track_knock: false,
            ref_hz: 0.0,
        }
    }
}

/// Longest comb delay the Rumble space needs: five periods of the lowest kick note (24, about
/// 32.7 Hz), with room.
const RUMBLE_MAX_S: f32 = 0.2;
const RUMBLE_PERIODS: [f32; 4] = [1.0, 2.0, 3.0, 5.0];

/// The Rumble tail.
#[derive(Clone, Debug, Default)]
pub struct Rumble {
    buf: [Vec<f32>; 4],
    w: usize,
    len: usize,
    delay: [f32; 4],
    damp: [f32; 4],
    pre: Svf,
    pre_c: SvfCoefs,
    post: Svf,
    post_c: SvfCoefs,
    sr: f32,
    duck: f32,
    hold: u32,
    att_k: f32,
    rel_k: f32,
    hold_n: u32,
    pending: Option<f32>,
}

impl Rumble {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.len = (RUMBLE_MAX_S * sr) as usize + 4;
        for b in self.buf.iter_mut() {
            *b = vec![0.0; self.len];
        }
        self.att_k = 1.0 - tau_k(0.0008, sr);
        self.rel_k = 1.0 - tau_k(0.06, sr);
        self.hold_n = (0.03 * sr) as u32;
        self.set_pitch(49.0);
        self.set_tone(0.5);
        self.reset();
    }

    pub fn reset(&mut self) {
        for b in self.buf.iter_mut() {
            b.fill(0.0);
        }
        self.damp = [0.0; 4];
        self.pre.reset();
        self.post.reset();
        self.duck = 0.0;
        self.hold = 0;
        self.pending = None;
        self.w = 0;
    }

    fn set_pitch(&mut self, hz: f32) {
        let period = self.sr / hz.clamp(20.0, 400.0);
        for i in 0..4 {
            self.delay[i] = (period * RUMBLE_PERIODS[i]).min(self.len as f32 - 3.0);
        }
    }

    /// Darkness 0..1: the space's input and output low-pass.
    pub fn set_tone(&mut self, dark: f32) {
        let fc = 400.0 * (0.25f32).powf(dark.clamp(0.0, 1.0));
        self.pre_c = SvfCoefs::new(fc, 0.6, self.sr.max(8000.0));
        self.post_c = SvfCoefs::new(fc * 1.2, 0.7, self.sr.max(8000.0));
    }

    /// A kick hits: duck now; the combs retune to its note while ducked.
    pub fn kick(&mut self, hz: f32) {
        self.hold = self.hold_n;
        self.pending = Some(hz);
    }

    /// The tail duck's gain now (1 = open).
    pub fn duck_gain(&self) -> f32 {
        1.0 - self.duck
    }

    /// One sample: `x` the kick lanes' sound, `amt` 0..1.
    #[inline]
    pub fn tick(&mut self, x: f32, amt: f32) -> f32 {
        if self.len == 0 {
            return 0.0;
        }
        // duck: to −40 dB in about 2 ms, hold, release
        if self.hold > 0 {
            self.duck += (0.99 - self.duck) * self.att_k;
            self.hold -= 1;
            if self.duck > 0.95 {
                if let Some(hz) = self.pending.take() {
                    self.set_pitch(hz);
                }
            }
        } else {
            self.duck = flush(self.duck - self.duck * self.rel_k);
        }
        let inp = self.pre.tick(&self.pre_c, x).0;
        let fb = 0.72 + 0.22 * amt.clamp(0.0, 1.0);
        let mut sum = 0.0;
        for i in 0..4 {
            let d = self.delay[i];
            let mut rp = self.w as f32 - d;
            if rp < 0.0 {
                rp += self.len as f32;
            }
            let i0 = rp as usize;
            let fr = rp - i0 as f32;
            let i1 = if i0 + 1 >= self.len { 0 } else { i0 + 1 };
            let y = self.buf[i][i0] * (1.0 - fr) + self.buf[i][i1] * fr;
            self.damp[i] = flush(self.damp[i] + (y - self.damp[i]) * 0.5);
            self.buf[i][self.w] = flush(inp + self.damp[i] * fb * 0.98f32.powi(i as i32));
            sum += y;
        }
        self.w += 1;
        if self.w >= self.len {
            self.w = 0;
        }
        let driven = (sum * 0.6 * (1.0 + 3.0 * amt)).tanh();
        let out = self.post.tick(&self.post_c, driven).0;
        out * amt * (1.0 - self.duck)
    }
}

/// What Match found in a kick: the tail note and the body's pitch and level curves, in the
/// designer's terms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KickFit {
    pub f0: f32,
    pub start_st: f32,
    pub sweep_s: f32,
    pub decay_s: f32,
}

impl KickFit {
    /// The fitted pitch at `t` seconds.
    pub fn pitch_at(&self, t: f32) -> f32 {
        let tau = self.sweep_s / 3.0;
        self.f0 * (self.start_st * (-t / tau).exp() / 12.0).exp2()
    }
}

/// Fits a kick (mono, starting at its hit) to the designer's body: the tail note from the
/// last cycles, the sweep from the rising part of the instantaneous pitch (zero crossings), and
/// the decay from the cycle peaks. Off the audio thread. `None` when there is no clear pitch.
pub fn match_kick(x: &[f32], sr: f32) -> Option<KickFit> {
    let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    if peak <= 0.0 || x.len() < 64 {
        return None;
    }
    // upward zero crossings (interpolated), while the sound is above −50 dB of its peak
    let mut cross: Vec<f64> = Vec::new();
    let floor = peak * 0.003;
    let mut env = 0.0f32;
    for i in 1..x.len() {
        env = env.max(x[i].abs()) * 0.999;
        if x[i - 1] < 0.0 && x[i] >= 0.0 && env > floor {
            let f = x[i - 1] / (x[i - 1] - x[i]);
            cross.push((i - 1) as f64 + f as f64);
        }
    }
    if cross.len() < 8 {
        return None;
    }
    let pts: Vec<(f64, f64)> = cross.windows(2).map(|w| ((w[0] + w[1]) * 0.5 / sr as f64, sr as f64 / (w[1] - w[0]))).collect();
    let tail = &pts[pts.len() * 2 / 3..];
    let mut tf: Vec<f64> = tail.iter().map(|p| p.1).collect();
    tf.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let f0 = tf[tf.len() / 2];
    // ln(semitones above f0) is linear in t for an exponential sweep
    let (mut n, mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for &(t, f) in &pts {
        let st = 12.0 * (f / f0).log2();
        if st > 0.3 {
            let y = st.ln();
            n += 1.0;
            sx += t;
            sy += y;
            sxx += t * t;
            sxy += t * y;
        }
    }
    let (start_st, sweep_s) = if n >= 3.0 {
        let slope = (n * sxy - sx * sy) / (n * sxx - sx * sx);
        let icpt = (sy - slope * sx) / n;
        if slope < 0.0 {
            (icpt.exp() as f32, (3.0 / -slope) as f32)
        } else {
            (0.0, 0.01)
        }
    } else {
        (0.0, 0.01)
    };
    // decay: peaks of each cycle, ln(amp) against time after the loudest
    let mut pk: Vec<(f64, f64)> = Vec::new();
    for w in cross.windows(2) {
        let (a, b) = (w[0] as usize, (w[1] as usize).min(x.len()));
        let m = x[a..b].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        if m > 0.0 {
            pk.push((a as f64 / sr as f64, (m as f64).ln()));
        }
    }
    let i_max = pk.iter().enumerate().max_by(|a, b| a.1 .1.partial_cmp(&b.1 .1).unwrap()).map(|p| p.0).unwrap_or(0);
    let after = &pk[i_max..];
    let decay_s = if after.len() >= 3 {
        let n = after.len() as f64;
        let sx: f64 = after.iter().map(|p| p.0).sum();
        let sy: f64 = after.iter().map(|p| p.1).sum();
        let sxx: f64 = after.iter().map(|p| p.0 * p.0).sum();
        let sxy: f64 = after.iter().map(|p| p.0 * p.1).sum();
        let slope = (n * sxy - sx * sy) / (n * sxx - sx * sx);
        if slope < 0.0 {
            (6.907_755 / -slope) as f32
        } else {
            4.0
        }
    } else {
        0.4
    };
    Some(KickFit { f0: f0 as f32, start_st, sweep_s, decay_s })
}

/// The decay multiplier for `secs` (T60) per sample (re-exported for tests).
pub fn decay_k(secs: f32, sr: f32) -> f32 {
    t60(secs, sr)
}
