//! Chop's own voice engine (Slice and Vocal modes): each key plays a slice with its own
//! pitch, formant, envelope, filter, choke group and roll; Tape reads the slice at the pitch's
//! speed, Hold (and any formant shift) plays it through buffer PSOLA so time and pitch and
//! formant move apart.
//!
//! Everything is per sample and in voice-local time (control values every 16 samples of the
//! voice's own life), so the output does not depend on the host's block size.

use std::sync::Arc;

use crate::dsp::flush;
use crate::dsp::shared::modbank::{Env, EnvParams, Lfo};
use crate::dsp::shared::svf::{Svf, SvfCoefs};
use crate::sources::Audio;

use super::data::{ChopData, SliceDef};
use super::params as pr;
use super::read::{read, Grains, Sinc};

pub const MAX_VOICES: usize = 64;
/// Slots beyond the 64 for voices fading out after a steal.
pub const SLOTS: usize = MAX_VOICES + 16;
/// Steals fade over this.
pub const STEAL_S: f32 = 0.002;
/// Choke and cut groups silence over this ("within 5 ms").
pub const CHOKE_S: f32 = 0.003;
/// Declick at the head of a slice (and of each roll hit) and at its tail, raised-cosine. The
/// head is 1 ms (the old sampler's 0.4 ms linear ramp splashes above 8 kHz on a cut off zero;
/// 1 ms keeps that 60 dB down and still reads as instant; Snap adds punch back).
pub const HEAD_S: f32 = 0.001;
pub const TAIL_S: f32 = 0.005;
/// Roll retriggers dip over this.
pub const ROLL_DIP_S: f32 = 0.001;
/// Control step, samples of the voice's life.
const CTRL: u32 = 16;

/// Values the whole engine moves together, smoothed per sample by the caller.
#[derive(Clone, Copy, Debug, Default)]
pub struct Live {
    /// Semitones: Pitch knob + Tune + bend.
    pub pitch: f32,
    pub formant: f32,
    /// Vocal Character −1..1 (formant and pitch together).
    pub character: f32,
    pub cutoff: f32,
    pub reso: f32,
    pub fenv: f32,
    pub penv: f32,
    pub lfo_pitch: f32,
    pub lfo_cut: f32,
    pub lfo_amp: f32,
    pub lfo_pan: f32,
    pub mod_amt: f32,
    pub mod_ratio: f32,
    pub bpm: f64,
}

/// Settings read when a voice runs (not smoothed: choices and times).
#[derive(Clone, Copy, Debug, Default)]
pub struct Set {
    pub filter: u8,
    pub mod_type: u8,
    pub lfo_shape: u8,
    pub lfo_hz: f32,
    pub lfo_beats: f64,
    pub fenv_decay: f32,
    pub penv_decay: f32,
    pub interp: u8,
    pub roll_step: f64,
    pub ramp: f32,
}

/// Per-note choices made at the note-on.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoteSet {
    pub env: Option<EnvParams>,
    pub punch: f32,
    pub hold_mode: bool,
    /// Play through PSOLA (Hold, or any formant shift at the note-on).
    pub psola: bool,
    pub thru: bool,
    pub one_shot: bool,
    pub gain: f32,
    pub pan: f32,
    pub pitch: f32,
    pub formant: f32,
    pub glide_from: f32,
    pub glide_len: f32,
    pub start_frac: f32,
    pub tone: f32,
    pub throw: f32,
}

pub struct Voice {
    pub alive: bool,
    pub id: i32,
    pub key: u8,
    pub slice: usize,
    pub held: bool,
    pub sus: bool,
    pub age: u64,
    t: u32,
    delay: u32,
    pos: f64,
    dir: f64,
    lo: f64,
    hi: f64,
    start_pos: f64,
    psola: bool,
    grains: Grains,
    env: Env,
    envp: EnvParams,
    ns: NoteSet,
    note_ref: f32,
    speed: f32,
    cut_hz: f32,
    svf: [Svf; 2],
    coefs: SvfCoefs,
    lfo: Lfo,
    lfo_v: f32,
    penv_v: f32,
    mod_phase: f64,
    /// Fade-out gain and its step per sample (0 = not fading).
    fade: f32,
    fade_step: f32,
    /// Roll: beats since the note-on, the next hit, and the dip before a retrigger.
    beats: f64,
    next_hit: f64,
    dip: f32,
    dipping: bool,
    since_hit: u32,
}

impl Voice {
    fn new(sr: f32) -> Self {
        Voice {
            alive: false,
            id: 0,
            key: 0,
            slice: 0,
            held: false,
            sus: false,
            age: 0,
            t: 0,
            delay: 0,
            pos: 0.0,
            dir: 1.0,
            lo: 0.0,
            hi: 0.0,
            start_pos: 0.0,
            psola: false,
            grains: Grains::new(sr),
            env: Env::default(),
            envp: env_params(0.1, 0.0, 1000.0, 1.0, 20.0, sr),
            ns: NoteSet::default(),
            note_ref: 60.0,
            speed: 1.0,
            cut_hz: 0.0,
            svf: [Svf::default(); 2],
            coefs: SvfCoefs::default(),
            lfo: Lfo::new(1),
            lfo_v: 0.0,
            penv_v: 0.0,
            mod_phase: 0.0,
            fade: 1.0,
            fade_step: 0.0,
            beats: 0.0,
            next_hit: 0.0,
            dip: 1.0,
            dipping: false,
            since_hit: 0,
        }
    }

    /// Starts a fade to silence over `secs` (a cut, choke or steal).
    pub fn cut(&mut self, secs: f32, sr: f32) {
        let step = 1.0 / (secs * sr).max(1.0);
        if self.fade_step == 0.0 || step > self.fade_step {
            self.fade_step = step;
        }
        self.held = false;
    }

    pub fn release(&mut self) {
        self.held = false;
        self.sus = false;
        if !self.ns.one_shot && !self.ns.thru {
            self.env.release();
        }
    }

    pub fn fading(&self) -> bool {
        self.fade_step > 0.0
    }

    pub fn throw(&self) -> f32 {
        self.ns.throw
    }
}

/// Envelope settings from milliseconds.
pub fn env_params(attack: f32, hold: f32, decay: f32, sustain: f32, release: f32, sr: f32) -> EnvParams {
    let s = sr / 1000.0;
    EnvParams {
        delay: 0.0,
        attack: attack.max(0.0) * s,
        hold: hold.max(0.0) * s,
        decay: decay.max(1.0) * s,
        sustain: sustain.clamp(0.0, 1.0),
        release: release.max(1.0) * s,
        a_curve: 0.0,
        d_curve: 0.6,
        r_curve: 0.6,
    }
}

/// The amp envelope after Snap ↔ Swell (`s` −1..1) and a slice's own times: (params, punch).
pub fn shaped_env(v: &[f32], sl: Option<&SliceDef>, s: f32, sr: f32) -> (EnvParams, f32) {
    let mut a = v[pr::ATTACK];
    let mut d = v[pr::DECAY];
    let mut r = v[pr::RELEASE];
    if let Some(sl) = sl {
        if sl.attack_ms >= 0.0 {
            a = sl.attack_ms;
        }
        if sl.release_ms >= 0.0 {
            r = sl.release_ms;
        }
    }
    let mut punch = 0.0;
    if s < 0.0 {
        a *= 1.0 + s;
        r *= 1.0 + 0.8 * s;
        d *= 1.0 + 0.5 * s;
        punch = -s;
    } else if s > 0.0 {
        a += s * 400.0;
        r += s * 1500.0;
        d += s * 2000.0;
    }
    (env_params(a, v[pr::HOLD], d, v[pr::SUSTAIN] / 100.0, r, sr), punch)
}

/// The voice engine.
pub struct Pool {
    pub voices: Vec<Voice>,
    sr: f32,
    age: u64,
    /// The latest note's pitch (for glide) and whether it still sounds.
    last_pitch: Option<f32>,
}

impl Pool {
    pub fn new(sr: f32) -> Self {
        Pool { voices: (0..SLOTS).map(|_| Voice::new(sr)).collect(), sr, age: 0, last_pitch: None }
    }

    pub fn active(&self) -> bool {
        self.voices.iter().any(|v| v.alive)
    }

    pub fn kill_all(&mut self) {
        for v in &mut self.voices {
            v.alive = false;
        }
        self.last_pitch = None;
    }

    pub fn release_all(&mut self) {
        for v in self.voices.iter_mut().filter(|v| v.alive) {
            v.release();
        }
    }

    pub fn cut_all(&mut self, secs: f32) {
        let sr = self.sr;
        for v in self.voices.iter_mut().filter(|v| v.alive) {
            v.cut(secs, sr);
        }
    }

    /// A key went up (or, with the pedal down, is held on).
    pub fn note_off(&mut self, key: u8, id: i32, pedal: bool) {
        for v in self.voices.iter_mut().filter(|v| v.alive && v.held && v.key == key && v.id == id) {
            if pedal {
                v.sus = true;
                v.held = false;
            } else {
                v.release();
            }
        }
    }

    pub fn pedal_up(&mut self) {
        for v in self.voices.iter_mut().filter(|v| v.alive && v.sus) {
            v.release();
        }
    }

    fn free_slot(&mut self) -> usize {
        let sr = self.sr;
        let sounding = self.voices.iter().filter(|v| v.alive && !v.fading()).count();
        if sounding >= MAX_VOICES {
            if let Some(o) = self.voices.iter_mut().filter(|v| v.alive && !v.fading()).min_by_key(|v| v.age) {
                o.cut(STEAL_S, sr);
            }
        }
        if let Some(i) = self.voices.iter().position(|v| !v.alive) {
            return i;
        }
        // every slot taken: reuse the voice furthest into its fade
        self.voices
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.fade.partial_cmp(&b.1.fade).unwrap_or(std::cmp::Ordering::Equal))
            .map_or(0, |(i, _)| i)
    }

    /// Starts slice `si` of `d` for key `key`. `play` is the play mode.
    #[allow(clippy::too_many_arguments)]
    pub fn note_on(&mut self, d: &ChopData, si: usize, key: u8, id: i32, play: usize, ns: NoteSet, v: &[f32]) {
        let Some(a) = d.audio.as_ref() else { return };
        let Some(sl) = d.slices.get(si) else { return };
        let sr = self.sr;
        let (lo, hi) = (sl.start as f64, if ns.thru { a.frames as f64 } else { sl.end as f64 });
        // cut groups: this slice silences its choke group and the slices cut by it
        for o in self.voices.iter_mut().filter(|o| o.alive && !o.fading()) {
            let osl = d.slices.get(o.slice);
            let grp = sl.choke != 0 && osl.is_some_and(|x| x.choke == sl.choke || x.cut_by == sl.choke);
            let mono = matches!(play, pr::PLAY_CHOKE | pr::PLAY_THRU);
            if grp || mono {
                o.cut(CHOKE_S, sr);
            }
        }
        // Legato: a held voice moves to the new slice where it is
        if play == pr::PLAY_LEGATO {
            if let Some(o) = self.voices.iter_mut().filter(|o| o.alive && o.held && !o.fading()).max_by_key(|o| o.age) {
                let into = if o.dir > 0.0 { o.pos - o.lo } else { o.hi - o.pos };
                let from = o.ns.pitch + o.glide_now();
                o.slice = si;
                o.key = key;
                o.id = id;
                o.lo = lo;
                o.hi = hi;
                o.dir = if sl.reverse { -1.0 } else { 1.0 };
                o.pos = if o.dir > 0.0 { (lo + into).min(hi - 1.0) } else { (hi - into).max(lo) };
                let glide_len = ns.glide_len;
                o.ns = NoteSet { glide_from: if glide_len > 0.0 { from - ns.pitch } else { 0.0 }, ..ns };
                o.t = o.t.min(u32::MAX / 2);
                o.ns.glide_len = glide_len;
                o.since_hit = 0;
                self.last_pitch = Some(ns.pitch);
                return;
            }
        }
        let mono = play != pr::PLAY_POLY;
        let glide_from = match self.last_pitch {
            Some(p) if mono && ns.glide_len > 0.0 && self.voices.iter().any(|o| o.alive) => p - ns.pitch,
            _ => 0.0,
        };
        self.last_pitch = Some(ns.pitch);
        let i = self.free_slot();
        self.age += 1;
        let age = self.age;
        let o = &mut self.voices[i];
        o.alive = true;
        o.id = id;
        o.key = key;
        o.slice = si;
        o.held = true;
        o.sus = false;
        o.age = age;
        o.t = 0;
        o.delay = (sl.delay_ms.max(0.0) * 0.001 * sr) as u32;
        o.dir = if sl.reverse { -1.0 } else { 1.0 };
        o.lo = lo;
        o.hi = hi;
        let span = hi - lo;
        let off = ((sl.offset + ns.start_frac).clamp(0.0, 0.99)) as f64 * span;
        o.pos = if o.dir > 0.0 { lo + off } else { hi - 1.0 - off };
        o.start_pos = o.pos;
        o.psola = ns.hold_mode || ns.psola;
        if o.psola {
            o.grains.reset();
        }
        o.env.start();
        let (envp, punch) = match ns.env {
            Some(e) => (e, ns.punch),
            None => shaped_env(v, Some(sl), 0.0, sr),
        };
        o.envp = envp;
        o.ns = NoteSet { glide_from, punch, ..ns };
        o.note_ref = if sl.note.is_finite() { sl.note } else { d.root as f32 };
        o.speed = sl.speed;
        o.cut_hz = sl.cutoff;
        o.svf = [Svf::default(); 2];
        o.lfo = Lfo::new(id as u32 ^ 0x9e37);
        o.lfo.reset(0.0);
        o.lfo_v = 0.0;
        o.penv_v = 0.0;
        o.mod_phase = 0.0;
        o.fade = 1.0;
        o.fade_step = 0.0;
        o.beats = 0.0;
        o.next_hit = 0.0;
        o.dip = 1.0;
        o.dipping = false;
        o.since_hit = 0;
    }

    /// Adds one sample of every voice into `out` (and the throw send into `throw`).
    #[inline]
    pub fn tick(&mut self, d: &ChopData, live: &Live, set: &Set, sinc: &Sinc, out: &mut [f32; 2], throw: &mut [f32; 2]) {
        let Some(a) = d.audio.as_ref() else {
            for v in &mut self.voices {
                v.alive = false;
            }
            return;
        };
        let sr = self.sr;
        for v in self.voices.iter_mut().filter(|v| v.alive) {
            let y = v.tick(a, &d.marks, live, set, sinc, sr);
            out[0] += y[0];
            out[1] += y[1];
            if v.ns.throw > 0.0 {
                throw[0] += y[0] * v.ns.throw;
                throw[1] += y[1] * v.ns.throw;
            }
        }
    }
}

impl Voice {
    #[inline]
    fn glide_now(&self) -> f32 {
        if self.ns.glide_len <= 0.0 || self.ns.glide_from == 0.0 {
            return 0.0;
        }
        self.ns.glide_from * (1.0 - self.t as f32 / self.ns.glide_len).max(0.0)
    }

    /// One sample of this voice.
    #[inline]
    fn tick(&mut self, a: &Arc<Audio>, marks: &[f64], live: &Live, set: &Set, sinc: &Sinc, sr: f32) -> [f32; 2] {
        if self.delay > 0 {
            self.delay -= 1;
            return [0.0; 2];
        }
        // control rate: LFO, pitch envelope, filter
        if self.t % CTRL == 0 {
            let hz = if set.lfo_beats > 0.0 { (live.bpm / 60.0 / set.lfo_beats) as f32 } else { set.lfo_hz };
            self.lfo_v = self.lfo.advance(if self.t == 0 { 0 } else { CTRL }, hz, sr, set.lfo_shape, false, 0.0);
            let tt = self.t as f32 / sr * 1000.0;
            self.penv_v = (-tt / set.penv_decay.max(1.0)).exp();
            if set.filter != 0 {
                let fenv = live.fenv * (-tt / set.fenv_decay.max(1.0)).exp();
                let mut fc = live.cutoff * ((fenv + self.lfo_v * live.lfo_cut) / 12.0).exp2() * self.ns.tone;
                if self.cut_hz > 0.0 {
                    fc = fc.min(self.cut_hz);
                }
                let q = 0.5 + live.reso * 11.5;
                self.coefs = SvfCoefs::new(fc.clamp(20.0, 0.45 * sr), q, sr);
            }
        }
        let ssr = a.sr as f64;
        let semis =
            live.pitch + self.ns.pitch + self.glide_now() + live.penv * self.penv_v + self.lfo_v * live.lfo_pitch + live.character * 3.0;
        let form = live.formant + self.ns.formant + live.character * 4.0;
        let ratio = (semis / 12.0).exp2();
        let nat = ssr / sr as f64 * self.speed as f64;
        // the modulation oscillator follows the note
        let mut fm = 1.0f64;
        let mut modv = 0.0f32;
        if set.mod_type != 0 && live.mod_amt > 0.0 {
            let f = crate::synth::mtof(self.note_ref + semis) * live.mod_ratio;
            self.mod_phase = (self.mod_phase + f as f64 / sr as f64).fract();
            modv = (std::f64::consts::TAU * self.mod_phase).sin() as f32;
            if set.mod_type == 1 {
                fm = 1.0 + (live.mod_amt * 0.5 * modv) as f64;
            }
        }
        let (x, adv) = if self.psola {
            let (adv, rho, fr) = if self.ns.hold_mode {
                (nat * self.dir, ratio, (form / 12.0).exp2())
            } else {
                let rho = ratio * self.speed;
                (nat * ratio as f64 * self.dir, rho, rho * (form / 12.0).exp2())
            };
            (self.grains.tick(a, marks, self.pos, adv, rho * fm as f32, fr, set.interp, sinc, sr, self.lo, self.hi), adv)
        } else {
            let adv = nat * ratio as f64 * fm * self.dir;
            (read(a, self.pos, set.interp, sinc), adv)
        };
        let mut x = x;
        if set.filter != 0 {
            for (c, s) in x.iter_mut().zip(self.svf.iter_mut()) {
                let (lp, bp, hp) = s.tick(&self.coefs, *c);
                *c = match set.filter {
                    1 => lp,
                    2 => bp,
                    3 => hp,
                    4 => lp + hp,
                    _ => *c + 2.0 * bp,
                };
            }
        }
        let mut g = self.env.advance(1.0, &self.envp) * self.ns.gain * smooth01(self.fade);
        if self.ns.punch > 0.0 {
            g *= 1.0 + self.ns.punch * 1.5 * (-(self.since_hit as f32) / (0.008 * sr)).exp();
        }
        if live.lfo_amp > 0.0 {
            g *= 1.0 - live.lfo_amp * 0.5 * (1.0 - self.lfo_v);
        }
        match set.mod_type {
            2 => g *= 1.0 - live.mod_amt * 0.5 * (1.0 - modv),
            3 => g *= (1.0 - live.mod_amt) + live.mod_amt * modv,
            _ => {}
        }
        // declick the head (and each roll hit) and the tail of the slice
        // (raised-cosine curves: no corner where the fade starts, so no splash above 8 kHz)
        g *= smooth01(self.since_hit as f32 / (HEAD_S * sr));
        let left = if self.dir > 0.0 { self.hi - self.pos } else { self.pos - self.lo } / adv.abs().max(1e-9);
        g *= smooth01(left as f32 / (TAIL_S * sr));
        // roll: retrigger on the beat while the key is held
        if set.roll_step > 0.0 && self.held {
            let inc = live.bpm / 60.0 / sr as f64;
            self.beats += inc;
            // half a sample of slack: a hit due on a sample boundary lands on that sample, not
            // one late after rounding in the running sum
            if !self.dipping
                && self.beats + 0.5 * inc >= self.next_hit + roll_step(set.roll_step, set.ramp, self.beats)
                && self.since_hit > 0
            {
                self.next_hit += roll_step(set.roll_step, set.ramp, self.beats);
                self.dipping = true;
            }
        }
        if self.dipping {
            self.dip -= 1.0 / (ROLL_DIP_S * sr).max(1.0);
            if self.dip <= 0.0 {
                self.dip = 1.0;
                self.dipping = false;
                self.pos = self.start_pos;
                self.since_hit = 0;
                self.env.start();
                if self.psola {
                    self.grains.reset();
                }
                return [0.0; 2];
            }
        }
        g *= self.dip.max(0.0);
        let p = (live_pan(live, self.ns.pan, self.lfo_v)).clamp(-1.0, 1.0);
        let (pl, pr) = crate::synth::pan_gains(p);
        let y = [flush(x[0] * g * pl), flush(x[1] * g * pr)];
        // move on
        self.pos += adv;
        self.t = self.t.saturating_add(1);
        self.since_hit = self.since_hit.saturating_add(1);
        if self.fade_step > 0.0 {
            self.fade -= self.fade_step;
            if self.fade <= 0.0 {
                self.alive = false;
            }
        }
        let out_of = if self.dir > 0.0 { self.pos >= self.hi } else { self.pos < self.lo };
        if out_of || (self.env.idle() && self.t > 1) || !y[0].is_finite() || !y[1].is_finite() {
            self.alive = false;
            return [0.0; 2];
        }
        y
    }
}

/// 0..1 on a raised-cosine curve (zero slope at both ends); clamps outside.
#[inline]
fn smooth01(x: f32) -> f32 {
    if x >= 1.0 {
        1.0
    } else if x <= 0.0 {
        0.0
    } else {
        0.5 - 0.5 * (std::f32::consts::PI * x).cos()
    }
}

#[inline]
fn live_pan(live: &Live, pan: f32, lfo: f32) -> f32 {
    pan + lfo * live.lfo_pan
}

/// The roll's step (beats) `beats` into the hit: `ramp` −1..1 halves or doubles it twice over
/// the first bar.
#[inline]
pub fn roll_step(step: f64, ramp: f32, beats: f64) -> f64 {
    let k = (beats / 4.0).min(1.0) * 2.0 * ramp as f64;
    (step * (-k).exp2()).max(1.0 / 64.0)
}
