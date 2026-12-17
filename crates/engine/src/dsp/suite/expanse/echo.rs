//! **Echo**: single, dual, ping-pong, 16-tap and dub delays in twelve voicings (the Timeless 3,
//! EchoBoy and Valhalla Delay jobs). The old engine Delay is the thirteenth voice, "Classic"
//! (see `compat.rs`).
//!
//! ```text
//! in × send ─ + ─ line A ─ head (Ta) ─ loop chain ─┬─ out (odd repeats, ×accent)
//!             ▲                                    └─ × feedback ─ line B ─ head (Tb) ─ loop chain ─┬─ out (even repeats)
//!             └──────────────────────────── × feedback ─────────────────────────────────────────────┘
//! loop chain: tone ─ voicing filters (age) ─ 6 loop filters (serial / parallel / per channel)
//!             ─ saturation ─ lo-fi (rate, bits) ─ DC block ─ diffusion ─ pitch
//! ```
//!
//! - Two segments per channel make **Groove** exact: the odd repeats land at `T·(1+s) + feel`
//!   after the even ones (swing 0–75 %, feel ±30 ms) and **Accent** leans on one set; with no
//!   groove both segments are TIME long and the repeats fall at T, 2T, 3T … with gains 1, fb,
//!   fb² ….
//! - **Layouts**: Single (each side its own echo), Dual (right at Right time × TIME), Ping-pong
//!   (mono in, odd repeats left, even right), Multi-tap (16 taps on a grid with level and pan;
//!   the last tap feeds back), Dub (Single with a dub loop: high-passed, darker, driven,
//!   diffused).
//! - **Voicings**: Tape, Worn Tape, Bucket, Digital, Sampler, Ghost, Pitch, Reverse, Diffused,
//!   Dub Spring, Clean, Cloud: each sets loop filters, drive, wobble, lo-fi, diffusion, pitch or
//!   reversed reads; the Character rows (saturation, diffusion, lo-fi, age) trim them.
//! - **Time**: free or synced (follows tempo changes); without Keep pitch a change glides like
//!   tape (Time glide), with it two heads crossfade (40 ms) and the pitch never bends.
//! - **Safety**: feedback to 125 %; every loop write passes a soft limiter (never above ±2);
//!   saturation has unity small-signal gain. **Freeze**: feedback 1, the chain blended out and
//!   the wobble stopped, so the loop holds; Hold mutes the input.

use std::f32::consts::PI;

use super::super::super::flush;
use super::super::super::shared::delayline::DelayLine;
use super::super::super::shared::fdn::soft_limit;
use super::super::super::shared::pitchshift::PitchShift;
use super::super::super::shared::svf::{Svf, SvfCoefs};
use super::super::kit::{beats_to_samples, choice};
use super::params::{idx, sync_beats, ECHO_TAPS, SLOTS, TAP_GRID_BEATS, VOICES};
use super::Ctl;

/// Longest echo (s).
pub const MAX_ECHO_S: f32 = 4.0;
const XFADE_S: f32 = 0.04;
const PITCH_WIN_MS: f32 = 50.0;

pub const SINGLE: usize = 0;
pub const DUAL: usize = 1;
pub const PINGPONG: usize = 2;
pub const MULTITAP: usize = 3;
pub const DUB: usize = 4;

#[derive(Clone, Copy, Debug)]
pub struct VoiceDef {
    /// loop low-pass and high-pass (Hz, 0 = off)
    pub lp: f32,
    pub hp: f32,
    pub sat: f32,
    pub wob: f32,
    /// lo-fi amount 0..1 (rate and bits)
    pub lofi: f32,
    pub diff: f32,
    pub pitch: f32,
    pub pitch_mix: f32,
    pub reverse: bool,
}

const fn voice(lp: f32, hp: f32, sat: f32, wob: f32, lofi: f32, diff: f32) -> VoiceDef {
    VoiceDef { lp, hp, sat, wob, lofi, diff, pitch: 0.0, pitch_mix: 0.0, reverse: false }
}

/// The twelve voicings, in [`VOICES`] order (Classic is the compat voice).
pub const VOICE_DEFS: [VoiceDef; 12] = [
    voice(7000.0, 60.0, 0.35, 1.0, 0.0, 0.0),
    voice(3800.0, 120.0, 0.55, 2.0, 0.1, 0.0),
    voice(3200.0, 80.0, 0.25, 0.5, 0.0, 0.0),
    voice(0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
    voice(9000.0, 0.0, 0.1, 0.0, 0.6, 0.0),
    VoiceDef { pitch: 12.0, pitch_mix: 0.35, ..voice(6000.0, 200.0, 0.1, 0.3, 0.0, 0.6) },
    VoiceDef { pitch: 12.0, pitch_mix: 1.0, ..voice(0.0, 0.0, 0.0, 0.2, 0.0, 0.0) },
    VoiceDef { reverse: true, ..voice(9000.0, 0.0, 0.0, 0.0, 0.0, 0.0) },
    voice(8000.0, 0.0, 0.0, 0.3, 0.0, 0.75),
    voice(2600.0, 180.0, 0.45, 0.5, 0.0, 0.55),
    voice(0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
    voice(6000.0, 0.0, 0.05, 1.0, 0.0, 0.9),
];
const _: () = assert!(VOICE_DEFS.len() + 1 == VOICES.len());

const AP_MS: [f32; 4] = [4.7, 7.3, 11.1, 16.9];
const AP_G: f32 = 0.6;

/// A read head: glides like tape, or crossfades to a new time (Keep pitch).
#[derive(Clone, Copy, Debug, Default)]
struct Head {
    cur: f32,
    next: f32,
    xf: f32,
    fading: bool,
}

impl Head {
    #[inline]
    fn read(&mut self, line: &DelayLine, target: f32, keep: bool, k_glide: f32, xf_step: f32, wob: f32) -> f32 {
        if keep {
            if !self.fading && (target - self.cur).abs() > 0.5 {
                self.next = target;
                self.fading = true;
                self.xf = 0.0;
            }
            let a = line.read_cubic(self.cur + wob);
            if self.fading {
                self.xf += xf_step;
                let b = line.read_cubic(self.next + wob);
                let y = a + (b - a) * self.xf.min(1.0);
                if self.xf >= 1.0 {
                    self.cur = self.next;
                    self.fading = false;
                }
                y
            } else {
                a
            }
        } else {
            self.fading = false;
            if self.cur != target {
                self.cur += (target - self.cur) * k_glide;
                if (target - self.cur).abs() < 1e-3 {
                    self.cur = target;
                }
            }
            line.read_cubic(self.cur + wob)
        }
    }
}

/// Reversed reads: two grains sweep backwards through the last `w` samples.
#[derive(Clone, Copy, Debug, Default)]
struct RevHead {
    phase: f32,
}

impl RevHead {
    #[inline]
    fn read(&mut self, line: &DelayLine, w: f32) -> f32 {
        let w = w.max(64.0);
        self.phase += 1.0 / w;
        self.phase -= self.phase.floor();
        let p2 = (self.phase + 0.5).fract();
        let a = line.read_lin(2.0 + 2.0 * self.phase * w);
        let b = line.read_lin(2.0 + 2.0 * p2 * w);
        let ga = (PI * self.phase).sin();
        let gb = (PI * p2).sin();
        a * ga * ga + b * gb * gb
    }
}

struct Allpass {
    line: DelayLine,
    d: usize,
}

impl Allpass {
    fn new(sr: f32, ms: f32) -> Self {
        let d = ((ms / 1000.0 * sr) as usize).max(1);
        Allpass { line: DelayLine::new(d + 2), d }
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let z = self.line.tap(self.d);
        let v = x + AP_G * z;
        self.line.push(flush(v));
        z - AP_G * v
    }
}

/// The loop chain's settings (shared by every chain).
#[derive(Clone, Copy, Debug, Default)]
struct ChainSet {
    tone_k: f32,
    tone: i8,
    lp_k: f32,
    hp_k: f32,
    filt: [(u8, SvfCoefs); 6],
    /// each filter's 1/Q (band-pass and notch are normalised by it)
    fk: [f32; 6],
    any_filt: bool,
    route: usize,
    sat_k: f32,
    lofi_step: f32,
    bits_q: f32,
    diff: f32,
    pitch_mix: f32,
}

struct Chain {
    tone_z: f32,
    lp_z: f32,
    hp_z: f32,
    svf: [Svf; 6],
    hold: f32,
    hold_ph: f32,
    dc: (f32, f32),
    ap: [Allpass; 4],
    shift: PitchShift,
}

impl Chain {
    fn new(sr: f32, side: usize) -> Self {
        let sc = if side == 0 { 1.0 } else { 1.07 };
        Chain {
            tone_z: 0.0,
            lp_z: 0.0,
            hp_z: 0.0,
            svf: [Svf::default(); 6],
            hold: 0.0,
            hold_ph: 0.0,
            dc: (0.0, 0.0),
            ap: std::array::from_fn(|i| Allpass::new(sr, AP_MS[i] * sc)),
            shift: PitchShift::new(sr, PITCH_WIN_MS * sc),
        }
    }

    fn clear(&mut self) {
        self.tone_z = 0.0;
        self.lp_z = 0.0;
        self.hp_z = 0.0;
        for s in self.svf.iter_mut() {
            s.reset();
        }
        self.hold = 0.0;
        self.hold_ph = 0.0;
        self.dc = (0.0, 0.0);
        for a in self.ap.iter_mut() {
            a.line.clear();
        }
        self.shift.clear();
    }

    #[inline]
    fn tick(&mut self, x: f32, s: &ChainSet, side: usize) -> f32 {
        let mut v = x;
        if s.tone != 0 {
            self.tone_z = flush(v + (self.tone_z - v) * s.tone_k);
            v = if s.tone < 0 { self.tone_z } else { v - self.tone_z };
        }
        if s.lp_k > 0.0 {
            self.lp_z = flush(v + (self.lp_z - v) * s.lp_k);
            v = self.lp_z;
        }
        if s.hp_k > 0.0 {
            self.hp_z = flush(v + (self.hp_z - v) * s.hp_k);
            v -= self.hp_z;
        }
        if s.any_filt {
            let pick = |t: u8, o: (f32, f32, f32), x: f32, k: f32| match t {
                1 => o.0,
                2 => o.2,
                3 => o.1 * k,
                4 => x - o.1 * k,
                _ => x,
            };
            match s.route {
                1 => {
                    let mut acc = 0.0;
                    let mut n = 0;
                    for (i, (f, (t, c))) in self.svf.iter_mut().zip(s.filt.iter()).enumerate() {
                        if *t != 0 {
                            let o = f.tick(c, v);
                            acc += pick(*t, o, v, s.fk[i]);
                            n += 1;
                        }
                    }
                    if n > 0 {
                        v = acc / n as f32;
                    }
                }
                r => {
                    let (from, to) = if r == 2 {
                        if side == 0 {
                            (0, 3)
                        } else {
                            (3, 6)
                        }
                    } else {
                        (0, 6)
                    };
                    for i in from..to {
                        let (t, c) = &s.filt[i];
                        if *t != 0 {
                            let o = self.svf[i].tick(c, v);
                            v = pick(*t, o, v, s.fk[i]);
                        }
                    }
                }
            }
        }
        if s.sat_k > 1.001 {
            v = (s.sat_k * v).tanh() / s.sat_k;
        }
        if s.lofi_step < 1.0 {
            self.hold_ph += s.lofi_step;
            if self.hold_ph >= 1.0 {
                self.hold_ph -= 1.0;
                self.hold = if s.bits_q > 0.0 { (v * s.bits_q).round() / s.bits_q } else { v };
            }
            v = self.hold;
        }
        let (x1, y1) = self.dc;
        let y = flush(0.99965 * (v - x1) + 0.9993 * y1);
        self.dc = (v, y);
        v = y;
        if s.diff > 1e-4 {
            let mut a = v;
            for ap in self.ap.iter_mut() {
                a = ap.tick(a);
            }
            v += (a - v) * s.diff;
        }
        if s.pitch_mix > 0.0 {
            let p = self.shift.tick(v);
            v += (p - v) * s.pitch_mix;
        }
        v
    }
}

/// Tape drift for one channel: wow, flutter and a slow wander.
#[derive(Clone, Copy, Debug, Default)]
struct Wobble {
    wow: (f32, f32),
    flut: (f32, f32),
    wander: f32,
    target: f32,
    seed: u32,
    left: u32,
}

pub struct Echo {
    sr: f32,
    a: [DelayLine; 2],
    b: [DelayLine; 2],
    ha: [Head; 2],
    hb: [Head; 2],
    ra: [RevHead; 2],
    rb: [RevHead; 2],
    ca: [Chain; 2],
    cb: [Chain; 2],
    set: ChainSet,
    wob: [Wobble; 2],
    wow_rot: (f32, f32),
    flut_rot: (f32, f32),
    wob_depth: f32,
    wob_tgt: f32,
    k_wob: f32,
    // times (samples): per channel, segment A and B
    ta: [f32; 2],
    tb: [f32; 2],
    grid: f32,
    grid_tgt: f32,
    taps: [(f32, f32, f32); ECHO_TAPS],
    last_tap: usize,
    fb: f32,
    fb_tgt: f32,
    k20: f32,
    send: f32,
    ga: f32,
    gb: f32,
    keep: bool,
    k_glide: f32,
    xf_step: f32,
    frz: f32,
    frz_tgt: f32,
    in_gain: f32,
    in_tgt: f32,
    k_in: f32,
    layout: usize,
    voice: usize,
    clearing: usize,
    loop_bound: f32,
    lofi_amt: f32,
}

fn wobbles() -> [Wobble; 2] {
    let mut wob = [Wobble::default(); 2];
    for (c, w) in wob.iter_mut().enumerate() {
        w.seed = 0x51ED_270B ^ (c as u32 + 1).wrapping_mul(0x9E37_79B9);
        w.wow = (1.0, 0.0);
        w.flut = if c == 0 { (1.0, 0.0) } else { (0.0, 1.0) };
    }
    wob
}

impl Echo {
    pub fn new(sr: f32) -> Self {
        let n = (2.0 * MAX_ECHO_S * sr) as usize + (0.1 * sr) as usize;
        let wob = wobbles();
        let rot = |hz: f32| {
            let w = 2.0 * PI * hz / sr;
            (w.cos(), w.sin())
        };
        Echo {
            sr,
            a: [DelayLine::new(n), DelayLine::new(n)],
            b: [DelayLine::new(n / 2), DelayLine::new(n / 2)],
            ha: [Head::default(); 2],
            hb: [Head::default(); 2],
            ra: [RevHead::default(); 2],
            rb: [RevHead { phase: 0.25 }; 2],
            ca: [Chain::new(sr, 0), Chain::new(sr, 1)],
            cb: [Chain::new(sr, 0), Chain::new(sr, 1)],
            set: ChainSet::default(),
            wob,
            wow_rot: rot(0.55),
            flut_rot: rot(6.3),
            wob_depth: 0.0,
            wob_tgt: 0.0,
            k_wob: 1.0 - (-1.0 / (0.05 * sr)).exp(),
            ta: [1000.0; 2],
            tb: [1000.0; 2],
            grid: 1000.0,
            grid_tgt: 1000.0,
            taps: [(0.0, 0.0, 0.0); ECHO_TAPS],
            last_tap: 0,
            fb: 0.0,
            fb_tgt: 0.0,
            k20: 1.0 - (-1.0 / (0.02 * sr)).exp(),
            send: 1.0,
            ga: 1.0,
            gb: 1.0,
            keep: false,
            k_glide: 1.0,
            xf_step: 1.0 / (XFADE_S * sr),
            frz: 0.0,
            frz_tgt: 0.0,
            in_gain: 1.0,
            in_tgt: 1.0,
            k_in: 1.0,
            layout: usize::MAX,
            voice: usize::MAX,
            clearing: 0,
            loop_bound: 0.0,
            lofi_amt: 0.0,
        }
    }

    /// Echo time (ms) for the settings: free or synced.
    pub fn time_ms(v: &[f32; SLOTS], bpm: f64) -> f32 {
        match sync_beats(v[idx::ECHO_SYNC]) {
            Some(b) => (b * 60.0 / bpm.max(1.0) * 1000.0) as f32,
            None => v[idx::ECHO_TIME],
        }
    }

    pub fn control(&mut self, v: &[f32; SLOTS], cx: &Ctl) {
        let sr = self.sr;
        if cx.discrete_ok {
            self.layout = choice(v[idx::ECHO_LAYOUT], 5);
            self.voice = choice(v[idx::ECHO_VOICE], VOICE_DEFS.len() + 1).min(VOICE_DEFS.len() - 1);
            self.keep = choice(v[idx::ECHO_KEEP], 2) == 1;
            let route = choice(v[idx::ECHO_F_ROUTE], 3);
            let mut any = false;
            for f in 0..6 {
                let t = choice(v[idx::ECHO_F1_TYPE + 3 * f], 5) as u8;
                if t != self.set.filt[f].0 {
                    for c in self.ca.iter_mut().chain(self.cb.iter_mut()) {
                        c.svf[f].reset();
                    }
                }
                self.set.filt[f].0 = t;
                any |= t != 0;
            }
            self.set.any_filt = any;
            self.set.route = route;
        }
        let vd = VOICE_DEFS[self.voice.min(VOICE_DEFS.len() - 1)];
        let dub = self.layout == DUB;
        let age = v[idx::ECHO_AGE] / 100.0;
        // loop filters
        let mut peak = 1.0f32;
        for f in 0..6 {
            let b = idx::ECHO_F1_TYPE + 3 * f;
            let res = (v[b + 2] / 100.0).clamp(0.0, 1.0);
            let q = 0.5 + 11.5 * res * res;
            self.set.filt[f].1 = SvfCoefs::new(v[b + 1], q, sr);
            self.set.fk[f] = 1.0 / q;
            if self.set.filt[f].0 != 0 {
                peak *= q.max(1.0);
            }
        }
        // tone and voicing filters
        let tone = (v[idx::ECHO_TONE] / 100.0).clamp(-1.0, 1.0);
        self.set.tone = if tone < -0.01 {
            -1
        } else if tone > 0.01 {
            1
        } else {
            0
        };
        let tone_hz = if tone < 0.0 { 20_000.0 * (300.0f32 / 20_000.0).powf(-tone) } else { 20.0 * (2_000.0f32 / 20.0).powf(tone) };
        let one_pole = |hz: f32| (-2.0 * PI * hz.clamp(10.0, sr * 0.45) / sr).exp();
        self.set.tone_k = one_pole(tone_hz);
        let mut lp = vd.lp;
        let mut hp = vd.hp;
        if dub {
            lp = if lp > 0.0 { lp.min(2800.0) } else { 2800.0 };
            hp = hp.max(150.0);
        }
        if age > 0.0 {
            lp = if lp > 0.0 { lp } else { 16_000.0 } * (1.0 - 0.75 * age);
        }
        self.set.lp_k = if lp > 0.0 && lp < sr * 0.45 { one_pole(lp) } else { 0.0 };
        self.set.hp_k = if hp > 0.0 { one_pole(hp) } else { 0.0 };
        let sat = (vd.sat + v[idx::ECHO_SAT] / 100.0 + 0.3 * age + if dub { 0.3 } else { 0.0 }).clamp(0.0, 1.0);
        self.set.sat_k = 1.0 + 4.0 * sat;
        self.lofi_amt = (vd.lofi + v[idx::ECHO_LOFI] / 100.0).clamp(0.0, 1.0);
        let lf = self.lofi_amt;
        self.set.lofi_step = if lf > 0.0 { ((48_000.0 * (4_000.0f32 / 48_000.0).powf(lf)) / sr).min(1.0) } else { 1.0 };
        self.set.bits_q = if lf > 0.0 { 2f32.powf(16.0 - 10.0 * lf) } else { 0.0 };
        self.set.diff = (vd.diff + v[idx::ECHO_DIFF] / 100.0 + if dub { 0.3 } else { 0.0 }).clamp(0.0, 1.0);
        let pitch = (vd.pitch + v[idx::ECHO_PITCH]).clamp(-24.0, 24.0);
        let pmix = if vd.pitch_mix > 0.0 {
            vd.pitch_mix
        } else if v[idx::ECHO_PITCH].abs() > 0.01 {
            1.0
        } else {
            0.0
        };
        self.set.pitch_mix = if pitch.abs() > 0.01 { pmix } else { 0.0 };
        for c in self.ca.iter_mut().chain(self.cb.iter_mut()) {
            c.shift.set_semitones(pitch);
        }
        // times
        let t = (Self::time_ms(v, cx.bpm) / 1000.0 * sr).clamp(0.001 * sr, MAX_ECHO_S * sr);
        let sw = v[idx::ECHO_SWING] / 100.0 * 0.5;
        let feel = v[idx::ECHO_FEEL] / 1000.0 * sr;
        let ratio = v[idx::ECHO_RATIO] / 100.0;
        // the pitch shifter's own delay comes off the read time
        let pcomp = if self.set.pitch_mix > 0.0 { PITCH_WIN_MS * 0.5 / 1000.0 * sr * self.set.pitch_mix } else { 0.0 };
        let lim = |x: f32| (x - pcomp).round().clamp(2.0, MAX_ECHO_S * sr);
        for c in 0..2 {
            let tc = if self.layout == DUAL && c == 1 { t * ratio } else { t };
            self.ta[c] = lim(tc * (1.0 + sw) + feel);
            self.tb[c] = lim(tc * (1.0 - sw) - feel);
        }
        if cx.snap {
            for c in 0..2 {
                self.ha[c] = Head { cur: self.ta[c], ..Head::default() };
                self.hb[c] = Head { cur: self.tb[c], ..Head::default() };
            }
        }
        let g = TAP_GRID_BEATS[choice(v[idx::ECHO_TAP_DIV], TAP_GRID_BEATS.len())];
        self.grid_tgt = beats_to_samples(g, cx.bpm, sr) as f32;
        let span = 2.0 * MAX_ECHO_S * sr - 8.0;
        self.grid_tgt = self.grid_tgt.min(span / ECHO_TAPS as f32);
        if cx.snap {
            self.grid = self.grid_tgt;
        }
        self.last_tap = 0;
        for k in 0..ECHO_TAPS {
            let lvl = v[idx::ECHO_TAP0 + 2 * k] / 100.0;
            let pan = (v[idx::ECHO_TAP0 + 2 * k + 1] / 100.0).clamp(-1.0, 1.0);
            let a = (pan + 1.0) * PI * 0.25;
            self.taps[k] = (lvl, a.cos() * std::f32::consts::SQRT_2, a.sin() * std::f32::consts::SQRT_2);
            if lvl > 0.0 {
                self.last_tap = k + 1;
            }
        }
        // gains
        self.fb_tgt = (v[idx::ECHO_FB] / 100.0).clamp(0.0, 1.25);
        self.send = v[idx::ECHO_SEND] / 100.0;
        let acc = (v[idx::ECHO_ACCENT] / 100.0).clamp(-1.0, 1.0);
        self.ga = 1.0 - 0.7 * (-acc).max(0.0);
        self.gb = 1.0 - 0.7 * acc.max(0.0);
        let glide = v[idx::ECHO_GLIDE] / 100.0;
        self.k_glide = if glide <= 0.0 { 1.0 } else { 1.0 - (-1.0 / (0.002 * 750f32.powf(glide) * sr)).exp() };
        self.wob_tgt = if cx.freeze { 0.0 } else { (v[idx::ECHO_WOBBLE] / 100.0) * (vd.wob + 2.0 * age + if dub { 0.3 } else { 0.0 }) };
        // freeze
        self.frz_tgt = if cx.freeze { 1.0 } else { 0.0 };
        self.in_tgt = if cx.freeze {
            if cx.freeze_add {
                0.5
            } else {
                0.0
            }
        } else {
            1.0
        };
        self.k_in = 1.0 - (-1.0 / (cx.freeze_fade_s.max(0.001) * sr)).exp();
        let route_peak = if self.set.route == 1 { peak.powf(1.0 / 6.0).max(1.0) } else { peak };
        self.loop_bound = self.fb_tgt * route_peak;
        if cx.snap {
            self.fb = self.fb_tgt;
            self.frz = self.frz_tgt;
            self.wob_depth = self.wob_tgt;
            self.in_gain = self.in_tgt;
        }
    }

    /// The reversed voicing.
    fn reverse(&self) -> bool {
        VOICE_DEFS[self.voice.min(VOICE_DEFS.len() - 1)].reverse
    }

    #[inline]
    fn wobble(&mut self, c: usize) -> f32 {
        let w = &mut self.wob[c];
        let (a, b) = w.wow;
        let (rc, rs) = self.wow_rot;
        w.wow = (a * rc - b * rs, a * rs + b * rc);
        let (a, b) = w.flut;
        let (rc, rs) = self.flut_rot;
        w.flut = (a * rc - b * rs, a * rs + b * rc);
        if w.left == 0 {
            w.seed ^= w.seed << 13;
            w.seed ^= w.seed >> 17;
            w.seed ^= w.seed << 5;
            w.target = (w.seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
            w.left = (self.sr * 0.7) as u32;
        }
        w.left -= 1;
        w.wander += (w.target - w.wander) * 2e-4;
        let d = self.wob_depth;
        // wow 2.5 ms, flutter 0.12 ms, wander 1.5 ms at depth 1
        d * self.sr * (0.0025 * (1.0 + w.wow.1) + 0.000_12 * (1.0 + w.flut.1) + 0.0015 * (1.0 + w.wander))
    }

    #[inline]
    pub fn tick(&mut self, xl: f32, xr: f32) -> (f32, f32) {
        self.fb += (self.fb_tgt - self.fb) * self.k20;
        self.frz += (self.frz_tgt - self.frz) * self.k20;
        if (self.frz - self.frz_tgt).abs() < 1e-6 {
            self.frz = self.frz_tgt;
        }
        self.wob_depth += (self.wob_tgt - self.wob_depth) * self.k_wob;
        if self.wob_depth < 1e-7 && self.wob_tgt == 0.0 {
            self.wob_depth = 0.0;
        }
        self.in_gain += (self.in_tgt - self.in_gain) * self.k_in;
        let frz = self.frz;
        let fb = self.fb + (1.0 - self.fb) * frz;
        let g_in = self.send * self.in_gain;
        let (xl, xr) = if self.clearing > 0 {
            self.clearing -= 1;
            (0.0, 0.0)
        } else {
            (xl * g_in, xr * g_in)
        };
        if (self.wob_depth == 0.0) && frz > 0.0 {
            // keep the oscillators turning so they resume where they would be
        }
        let w = [self.wobble(0), self.wobble(1)];
        let rev = self.reverse();
        let set = self.set;
        let keep = self.keep;
        let (kg, xs) = (self.k_glide, self.xf_step);
        match self.layout {
            MULTITAP => {
                self.grid += (self.grid_tgt - self.grid) * self.k20 * 0.25;
                let mut out = [0.0f32; 2];
                let x = [xl, xr];
                for c in 0..2 {
                    let line = &self.a[c];
                    let mut tail = 0.0;
                    let mut o = 0.0;
                    for k in 0..self.last_tap {
                        let (lvl, gl, gr) = self.taps[k];
                        if lvl <= 0.0 && k + 1 != self.last_tap {
                            continue;
                        }
                        let y = line.read_cubic(self.grid * (k + 1) as f32 + w[c]);
                        o += y * lvl * if c == 0 { gl } else { gr };
                        if k + 1 == self.last_tap {
                            tail = y;
                        }
                    }
                    let t = self.ca[c].tick(tail, &set, c);
                    let t = t + (tail - t) * frz;
                    out[c] = o;
                    let wv = soft_limit(x[c] + fb * t);
                    self.a[c].push(if wv.is_finite() { wv } else { 0.0 });
                }
                (out[0], out[1])
            }
            PINGPONG => {
                let m = (xl + xr) * 0.5;
                let ya =
                    if rev { self.ra[0].read(&self.a[0], self.ta[0]) } else { self.ha[0].read(&self.a[0], self.ta[0], keep, kg, xs, w[0]) };
                let yb =
                    if rev { self.rb[1].read(&self.b[1], self.tb[1]) } else { self.hb[1].read(&self.b[1], self.tb[1], keep, kg, xs, w[1]) };
                let ca = self.ca[0].tick(ya, &set, 0);
                let ca = ca + (ya - ca) * frz;
                let cb = self.cb[1].tick(yb, &set, 1);
                let cb = cb + (yb - cb) * frz;
                let wa = soft_limit(m + fb * cb);
                let wb = soft_limit(fb * ca);
                self.a[0].push(if wa.is_finite() { wa } else { 0.0 });
                self.b[1].push(if wb.is_finite() { wb } else { 0.0 });
                (ca * self.ga, cb * self.gb)
            }
            _ => {
                let x = [xl, xr];
                let mut out = [0.0f32; 2];
                for c in 0..2 {
                    let ya = if rev {
                        self.ra[c].read(&self.a[c], self.ta[c])
                    } else {
                        self.ha[c].read(&self.a[c], self.ta[c], keep, kg, xs, w[c])
                    };
                    let yb = if rev {
                        self.rb[c].read(&self.b[c], self.tb[c])
                    } else {
                        self.hb[c].read(&self.b[c], self.tb[c], keep, kg, xs, w[c])
                    };
                    let ca = self.ca[c].tick(ya, &set, c);
                    let ca = ca + (ya - ca) * frz;
                    let cb = self.cb[c].tick(yb, &set, c);
                    let cb = cb + (yb - cb) * frz;
                    let wa = soft_limit(x[c] + fb * cb);
                    let wb = soft_limit(fb * ca);
                    self.a[c].push(if wa.is_finite() { wa } else { 0.0 });
                    self.b[c].push(if wb.is_finite() { wb } else { 0.0 });
                    out[c] = ca * self.ga + cb * self.gb;
                }
                (out[0], out[1])
            }
        }
    }

    pub fn start_clear(&mut self) {
        // one pass of the longest line, writing zeros
        let longest = self.ta.iter().chain(self.tb.iter()).fold(0.0f32, |m, v| m.max(*v));
        let taps = self.grid_tgt * ECHO_TAPS as f32;
        self.clearing = (longest.max(taps) * 2.0) as usize + 64;
        self.fb = 0.0;
        for c in self.ca.iter_mut().chain(self.cb.iter_mut()) {
            c.clear();
        }
    }

    pub fn clear(&mut self) {
        for l in self.a.iter_mut().chain(self.b.iter_mut()) {
            l.clear();
        }
        for c in self.ca.iter_mut().chain(self.cb.iter_mut()) {
            c.clear();
        }
        for c in 0..2 {
            self.ha[c] = Head { cur: self.ta[c], ..Head::default() };
            self.hb[c] = Head { cur: self.tb[c], ..Head::default() };
            self.ra[c] = RevHead::default();
            self.rb[c] = RevHead { phase: 0.25 };
        }
        self.grid = self.grid_tgt;
        self.fb = self.fb_tgt;
        self.frz = self.frz_tgt;
        self.wob_depth = self.wob_tgt;
        self.wob = wobbles();
        self.in_gain = self.in_tgt;
        self.clearing = 0;
    }

    pub fn tail_s(&self) -> Option<f32> {
        if self.frz_tgt > 0.0 || self.loop_bound >= 0.999 {
            return None;
        }
        let tmax = self.ta.iter().chain(self.tb.iter()).fold(0.0f32, |m, v| m.max(*v)) / self.sr;
        let g = self.loop_bound.max(1e-6);
        // repeats until −90 dB (each segment applies the feedback once)
        let n = (90.0 / (-20.0 * g.log10())).ceil().min(10_000.0);
        let extra =
            0.06 + if self.reverse() { 2.0 * tmax } else { 0.0 } + if self.set.pitch_mix > 0.0 { PITCH_WIN_MS / 1000.0 } else { 0.0 };
        let span = if self.layout == MULTITAP { self.grid_tgt * self.last_tap.max(1) as f32 / self.sr } else { tmax };
        Some(span * (n + 1.0) + extra)
    }
}
