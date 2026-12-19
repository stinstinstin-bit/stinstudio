//! One Grove note: four layers (Found, Live, Synth or Sample, each in Sample or Grains play),
//! the Field's equal-power blend, two filters, three envelopes, per-note LFOs, the matrix and
//! Drift's per-note wander.
//!
//! The voice is driven at two rates: [`Voice::control`] at every control tick (every
//! [`super::CTL`] frames of absolute time, and at a note's start) computes every gain, pitch
//! and filter coefficient from the shared [`Ctl`] and the note's own modulation, and
//! [`Voice::render`] runs per sample, ramping gains linearly to the targets of the tick, so
//! the output does not depend on the host's block size.

use crate::resonator::{Params as LiveParams, ResVoice};

use super::super::super::flush;
use super::super::super::shared::grain::{dir, GrainParams, GrainPool};
use super::super::super::shared::modbank::{Env, EnvParams, Lfo};
use super::super::super::shared::osc::{fast_sin, poly_blep, Drift, SINE_N};
use super::super::super::shared::svf::{Svf, SvfCoefs};
use super::found::SourceBuf;
use super::params::{KIND_FOUND, KIND_LIVE, KIND_SAMPLE, KIND_SYNTH, LAYERS};
use super::sampler::{LayerSampler, PlaySpec, Sampler};

/// A layer quiet this long (s) stops computing.
const SKIP_S: f32 = 0.05;
/// A stolen voice fades over this (s).
const STEAL_S: f32 = 0.005;
/// Level of each synth wave so a unison stack sits with the Found sources (−18 dBFS RMS).
const WAVE_GAIN: [f32; 5] = [0.18, 0.22, 0.22, 0.13, 0.25];
/// Live models ring hotter than the Found sources: brought to the same level.
const LIVE_GAIN: f32 = 0.5;

/// Matrix sources.
pub mod src {
    pub const ENV2: u8 = 1;
    pub const ENV3: u8 = 2;
    pub const LFO1: u8 = 3;
    pub const LFO2: u8 = 4;
    pub const STEP1: u8 = 5;
    pub const STEP2: u8 = 6;
    pub const VEL: u8 = 7;
    pub const KEY: u8 = 8;
    pub const X: u8 = 9;
    pub const Y: u8 = 10;
    pub const RANDOM: u8 = 11;
    pub const WHEEL: u8 = 12;
    pub const AMP: u8 = 13;
}

/// Matrix destinations.
pub mod dst {
    pub const X: u8 = 1;
    pub const Y: u8 = 2;
    pub const TONE: u8 = 3;
    pub const F1: u8 = 4;
    pub const F2: u8 = 5;
    pub const LEVEL: u8 = 6;
    pub const PAN: u8 = 7;
    pub const PITCH: u8 = 8;
    pub const LAYER0: u8 = 9;
    pub const GPOS: u8 = 13;
    pub const GDENS: u8 = 14;
    pub const COUNT: usize = 15;
}

/// One layer's settings for a control tick (resolved by Grove from the smoothed values).
#[derive(Clone, Copy, Debug, Default)]
pub struct LayerCtl {
    pub kind: u8,
    pub grains: bool,
    pub route: u8,
    /// Linear level (row dB, swap dip and a silent floor below −59.5 dB).
    pub level: f32,
    pub pan: f32,
    /// Semitones (pitch + fine).
    pub pitch: f32,
    pub tone: f32,
    pub keytrack: f32,
    pub vel: f32,
    pub start: f32,
    pub rev: bool,
    pub looped: bool,
    pub live: LiveParams,
    pub wave: u8,
    pub voices: u8,
    pub detune: f32,
    pub gsize_s: f32,
    pub gdens: f32,
    pub gspray: f32,
    pub gscan: f32,
    pub gfreeze: bool,
    pub gsteps: f32,
    pub gwin: u8,
    pub gwidth: f32,
}

/// What every voice reads at a control tick.
#[derive(Clone, Copy, Debug)]
pub struct Ctl {
    pub sr: f32,
    pub layers: [LayerCtl; LAYERS],
    /// The Field (0..1), with Path and Drift's wobble already in.
    pub x: f32,
    pub y: f32,
    pub tone: f32,
    pub amp: EnvParams,
    pub e2: EnvParams,
    pub e3: EnvParams,
    pub f1_type: u8,
    pub f1_cut: f32,
    pub f1_q: f32,
    pub f1_env: f32,
    pub f2_type: u8,
    pub f2_cut: f32,
    pub f2_q: f32,
    pub parallel: bool,
    /// Global LFO values (used when a LFO is not retriggered) and their settings.
    pub lfo: [f32; 2],
    pub lfo_retrig: [bool; 2],
    pub lfo_hz: [f32; 2],
    pub lfo_shape: [u8; 2],
    pub lfo_offset: [f32; 2],
    pub step: [f32; 2],
    pub wheel: f32,
    /// Pitch bend, semitones.
    pub bend: f32,
    pub matrix: [(u8, u8, f32); super::params::SLOTS],
    pub drift: f32,
    pub max_grains: usize,
    pub step_mask: u16,
}

impl Default for Ctl {
    fn default() -> Self {
        Ctl {
            sr: 48_000.0,
            layers: [LayerCtl::default(); LAYERS],
            x: 0.5,
            y: 0.5,
            tone: 0.0,
            amp: EnvParams::default(),
            e2: EnvParams::default(),
            e3: EnvParams::default(),
            f1_type: 0,
            f1_cut: 20_000.0,
            f1_q: 0.7,
            f1_env: 0.0,
            f2_type: 0,
            f2_cut: 20_000.0,
            f2_q: 0.7,
            parallel: false,
            lfo: [0.0; 2],
            lfo_retrig: [false; 2],
            lfo_hz: [1.0; 2],
            lfo_shape: [0; 2],
            lfo_offset: [0.0; 2],
            step: [0.0; 2],
            wheel: 0.0,
            bend: 0.0,
            matrix: [(0, 0, 0.0); super::params::SLOTS],
            drift: 0.0,
            max_grains: 16,
            step_mask: 0,
        }
    }
}

/// A Live layer's model for one note: velocity moves the material (a hard hit is harder and
/// brighter, a soft one rounder), as much as the layer's velocity row asks.
#[inline]
fn live_for(lc: &LayerCtl, vel: f32) -> LiveParams {
    let mut p = lc.live;
    let k = lc.vel;
    p.brightness = (p.brightness + k * (vel - 0.6) * 0.9).clamp(0.0, 1.0);
    p.hardness = (p.hardness + k * (vel - 0.5) * 1.0).clamp(0.0, 1.0);
    p.dynamics = 0.8;
    p
}

/// Equal-power bilinear Field gains for corners A (top left), B (top right), C (bottom left)
/// and D (bottom right): their squares add to one anywhere on the Field.
#[inline]
pub fn field_gains(x: f32, y: f32) -> [f32; 4] {
    let x = x.clamp(0.0, 1.0);
    let y = y.clamp(0.0, 1.0);
    [((1.0 - x) * y).sqrt(), (x * y).sqrt(), ((1.0 - x) * (1.0 - y)).sqrt(), (x * (1.0 - y)).sqrt()]
}

/// Equal-power pan gains (1, 1 at the centre).
#[inline]
fn pan_gains(p: f32) -> (f32, f32) {
    let a = (p.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    (a.cos() * std::f32::consts::SQRT_2, a.sin() * std::f32::consts::SQRT_2)
}

/// Tilt gains (low, high) for ±100 %: ±6 dB around 700 Hz.
#[inline]
fn tilt(t: f32) -> (f32, f32) {
    let db = t.clamp(-100.0, 100.0) * 0.06;
    (10f32.powf(-db / 20.0), 10f32.powf(db / 20.0))
}

/// One layer of one note.
pub struct LayerVoice {
    smp: Sampler,
    grains: GrainPool,
    gpos: f64,
    live: ResVoice,
    live_bend: f32,
    ph: [f32; 5],
    /// Sample read speed (source frames per output frame) or synth frequency (Hz).
    inc: f64,
    hz: f32,
    tilt_s: [f32; 2],
    tilt_g: (f32, f32),
    gl: f32,
    gr: f32,
    /// Samples in a row at (near) zero gain.
    quiet: u32,
    gp: GrainParams,
    live_p: LiveParams,
}

impl LayerVoice {
    fn new(sr: f32) -> Self {
        LayerVoice {
            smp: Sampler::default(),
            grains: GrainPool::default(),
            gpos: 0.0,
            live: ResVoice::new(sr),
            live_bend: 1.0,
            ph: [0.0; 5],
            inc: 1.0,
            hz: 261.6,
            tilt_s: [0.0; 2],
            tilt_g: (1.0, 1.0),
            gl: 1.0,
            gr: 1.0,
            quiet: 0,
            gp: GrainParams::default(),
            live_p: LiveParams::default(),
        }
    }
}

/// One note.
pub struct Voice {
    pub on: bool,
    pub key: u8,
    pub id: i32,
    pub vel: f32,
    /// Start order (oldest goes first when stealing).
    pub order: u64,
    /// The key is up (or the note is only held by the pedal: `sustained`).
    pub released: bool,
    pub sustained: bool,
    pub stolen: bool,
    seed: u32,
    rand: f32,
    amp: Env,
    e2: Env,
    e3: Env,
    lfo: [Lfo; 2],
    drift: Drift,
    wander: f32,
    layers: [LayerVoice; LAYERS],
    f1: [Svf; 2],
    f2: [Svf; 2],
    c1: SvfCoefs,
    c2: SvfCoefs,
    k1: f32,
    k2: f32,
    ft: (u8, u8),
    parallel: bool,
    g_now: [f32; LAYERS],
    g_step: [f32; LAYERS],
    v_now: (f32, f32),
    v_step: (f32, f32),
    route: [u8; LAYERS],
    kill: f32,
    kill_step: f32,
    tilt_lo: f32,
    tilt_hi: f32,
    vt_s: [f32; 2],
}

impl Voice {
    /// Off the audio thread (each Live layer's resonator allocates its delay lines).
    pub fn new(sr: f32) -> Self {
        Voice {
            on: false,
            key: 60,
            id: 0,
            vel: 0.8,
            order: 0,
            released: false,
            sustained: false,
            stolen: false,
            seed: 1,
            rand: 0.0,
            amp: Env::default(),
            e2: Env::default(),
            e3: Env::default(),
            lfo: [Lfo::new(1), Lfo::new(2)],
            drift: Drift::new(3),
            wander: 0.0,
            layers: [LayerVoice::new(sr), LayerVoice::new(sr), LayerVoice::new(sr), LayerVoice::new(sr)],
            f1: [Svf::default(); 2],
            f2: [Svf::default(); 2],
            c1: SvfCoefs::default(),
            c2: SvfCoefs::default(),
            k1: 1.0,
            k2: 1.0,
            ft: (0, 0),
            parallel: false,
            g_now: [0.0; LAYERS],
            g_step: [0.0; LAYERS],
            v_now: (0.0, 0.0),
            v_step: (0.0, 0.0),
            route: [0; LAYERS],
            kill: 1.0,
            kill_step: 0.0,
            tilt_lo: 1.0,
            tilt_hi: 1.0,
            vt_s: [0.0; 2],
        }
    }

    pub fn amp_level(&self) -> f32 {
        self.amp.value()
    }

    /// Starts a note (all layers), its first control step computed at once.
    #[allow(clippy::too_many_arguments)]
    pub fn start(&mut self, key: u8, vel: f32, id: i32, order: u64, seed: u32, c: &Ctl, srcs: &[Option<&SourceBuf>; LAYERS]) {
        self.on = true;
        self.key = key;
        self.vel = vel.clamp(0.0, 1.0);
        self.id = id;
        self.order = order;
        self.released = false;
        self.sustained = false;
        self.stolen = false;
        self.kill = 1.0;
        self.kill_step = 0.0;
        self.seed = seed | 1;
        self.rand = ((seed.wrapping_mul(0x9E37_79B9) >> 8) as f32 / (1u32 << 24) as f32) * 2.0 - 1.0;
        self.amp.start();
        self.e2.start();
        self.e3.start();
        for k in 0..2 {
            self.lfo[k] = Lfo::new(seed.wrapping_add(17 * k as u32 + 5));
            self.lfo[k].reset(c.lfo_offset[k]);
        }
        self.drift = Drift::new(seed ^ 0x5bd1_e995);
        self.wander = (self.rand * 0.5 + 0.5) * std::f32::consts::TAU;
        self.f1 = [Svf::default(); 2];
        self.f2 = [Svf::default(); 2];
        self.vt_s = [0.0; 2];
        for k in 0..LAYERS {
            self.restart_layer(k, c, srcs[k]);
        }
        self.control(c, 0, true);
    }

    /// (Re)starts one layer for a new note or a source swap.
    pub fn restart_layer(&mut self, k: usize, c: &Ctl, src: Option<&SourceBuf>) {
        let lc = &c.layers[k];
        let seed = self.seed.wrapping_add(0x1000 * (k as u32 + 1));
        let lv = &mut self.layers[k];
        lv.quiet = 0;
        lv.tilt_s = [0.0; 2];
        match lc.kind {
            KIND_FOUND | KIND_SAMPLE => {
                if let Some(s) = src {
                    lv.smp.start(s, PlaySpec { start: lc.start, reverse: lc.rev, looped: lc.looped && s.held });
                }
                lv.grains.reset(seed);
                lv.grains.set_pitch_steps(c.step_mask);
                lv.gpos = lc.start as f64;
            }
            KIND_LIVE => {
                let key = (self.key as f32 + lc.pitch.round()).clamp(0.0, 127.0) as u8;
                lv.live_p = live_for(lc, self.vel);
                lv.live.note_on(key, self.vel, &lv.live_p, seed);
            }
            _ => {
                let mut s = seed;
                for p in lv.ph.iter_mut() {
                    s ^= s << 13;
                    s ^= s >> 17;
                    s ^= s << 5;
                    *p = (s >> 8) as f32 / (1u32 << 24) as f32;
                }
            }
        }
    }

    pub fn release(&mut self) {
        self.released = true;
        self.amp.release();
        self.e2.release();
        self.e3.release();
        for lv in self.layers.iter_mut() {
            lv.live.release();
        }
    }

    /// A quick fade (voice stolen or mode switch).
    pub fn steal(&mut self, sr: f32) {
        self.stolen = true;
        self.kill_step = 1.0 / (STEAL_S * sr).max(1.0);
    }

    /// A fade over `s` seconds (a mode change hands over to Audio in).
    pub fn fade_out(&mut self, s: f32, sr: f32) {
        self.stolen = true;
        self.kill_step = self.kill_step.max(1.0 / (s * sr).max(1.0));
    }

    fn src_value(&self, s: u8, c: &Ctl) -> f32 {
        match s {
            src::ENV2 => self.e2.value(),
            src::ENV3 => self.e3.value(),
            src::LFO1 => {
                if c.lfo_retrig[0] {
                    self.lfo[0].value()
                } else {
                    c.lfo[0]
                }
            }
            src::LFO2 => {
                if c.lfo_retrig[1] {
                    self.lfo[1].value()
                } else {
                    c.lfo[1]
                }
            }
            src::STEP1 => c.step[0],
            src::STEP2 => c.step[1],
            src::VEL => self.vel,
            src::KEY => (self.key as f32 - 60.0) / 24.0,
            src::X => c.x * 2.0 - 1.0,
            src::Y => c.y * 2.0 - 1.0,
            src::RANDOM => self.rand,
            src::WHEEL => c.wheel,
            src::AMP => self.amp.value(),
            _ => 0.0,
        }
    }

    /// One control step: targets for the next `n` samples (`snap`: a new note jumps there).
    pub fn control(&mut self, c: &Ctl, n: usize, snap: bool) {
        let sr = c.sr;
        let steps = n.max(1) as f32;
        // per-note LFOs (retriggered) and Drift move at control rate
        for k in 0..2 {
            if c.lfo_retrig[k] {
                self.lfo[k].advance(n as u32, c.lfo_hz[k], sr, c.lfo_shape[k], false, 0.0);
            }
        }
        let dr = self.drift.advance(n.max(1) as u32, sr);
        self.wander += std::f32::consts::TAU * (0.07 + 0.03 * self.rand) * n as f32 / sr;
        if self.wander > std::f32::consts::TAU {
            self.wander -= std::f32::consts::TAU;
        }
        let mut m = [0.0f32; dst::COUNT];
        for &(s, d, a) in c.matrix.iter() {
            if s != 0 && d != 0 && a != 0.0 && (d as usize) < dst::COUNT {
                m[d as usize] += a * self.src_value(s, c);
            }
        }
        let w = field_gains(c.x + 0.5 * m[dst::X as usize], c.y + 0.5 * m[dst::Y as usize]);
        let tone = c.tone + 100.0 * m[dst::TONE as usize];
        let lvl = 10f32.powf((24.0 * m[dst::LEVEL as usize]).min(12.0) / 20.0);
        let pitch_mod = 12.0 * m[dst::PITCH as usize] + c.bend + c.drift * 0.12 * dr;
        let e2 = self.e2.value();
        // filters
        let oct1 = tone * 0.02 + 4.0 * c.f1_env * e2 + 4.0 * m[dst::F1 as usize];
        let fc1 = (c.f1_cut * oct1.exp2()).clamp(20.0, 0.45 * sr);
        let fc2 = (c.f2_cut * (4.0 * m[dst::F2 as usize]).exp2()).clamp(20.0, 0.45 * sr);
        self.c1 = SvfCoefs::new(fc1, c.f1_q, sr);
        self.c2 = SvfCoefs::new(fc2, c.f2_q, sr);
        self.k1 = 1.0 / c.f1_q.max(0.05);
        self.k2 = 1.0 / c.f2_q.max(0.05);
        self.ft = (c.f1_type, c.f2_type);
        self.parallel = c.parallel;
        let (tl, th) = tilt(tone);
        self.tilt_lo = tl;
        self.tilt_hi = th;
        // the voice's pan: matrix and Drift's wander
        let vp = m[dst::PAN as usize] + c.drift * 0.4 * self.wander.sin();
        let (pl, pr) = pan_gains(vp);
        let vt = (pl * lvl, pr * lvl);
        if snap {
            self.v_now = vt;
            self.v_step = (0.0, 0.0);
        } else {
            self.v_step = ((vt.0 - self.v_now.0) / steps, (vt.1 - self.v_now.1) / steps);
        }
        for (k, lc) in c.layers.iter().enumerate() {
            let vel_g = (1.0 - lc.vel) + lc.vel * self.vel * self.vel;
            let layer_db = (24.0 * m[dst::LAYER0 as usize + k]).min(12.0);
            let tgt = w[k] * lc.level * vel_g * 10f32.powf(layer_db / 20.0);
            if snap {
                self.g_now[k] = tgt;
                self.g_step[k] = 0.0;
            } else {
                self.g_step[k] = (tgt - self.g_now[k]) / steps;
            }
            self.route[k] = lc.route;
            let lv = &mut self.layers[k];
            let (gl, gr) = pan_gains(lc.pan);
            lv.gl = gl;
            lv.gr = gr;
            // velocity also brightens a played source: a hard tap is a different sound
            let vt = if matches!(lc.kind, KIND_FOUND | KIND_SAMPLE) { lc.vel * (self.vel - 0.7) * 60.0 } else { 0.0 };
            lv.tilt_g = tilt(lc.tone + vt);
            let semis = (self.key as f32 - 60.0) * lc.keytrack + lc.pitch + pitch_mod;
            match lc.kind {
                KIND_SYNTH => lv.hz = 261.625_58 * (semis / 12.0).exp2(),
                KIND_LIVE => {
                    lv.live_bend = ((lc.pitch - lc.pitch.round() + pitch_mod) / 12.0).exp2();
                    lv.live_p = live_for(lc, self.vel);
                }
                _ => {
                    lv.inc = (semis as f64 / 12.0).exp2();
                    lv.gp = GrainParams {
                        density: (lc.gdens * (3.0 * m[dst::GDENS as usize]).exp2()).clamp(0.5, 400.0),
                        size: (lc.gsize_s * sr).max(16.0),
                        position: (lv.gpos as f32 + 0.5 * m[dst::GPOS as usize]).rem_euclid(1.0),
                        spray: lc.gspray,
                        speed: 1.0,
                        pitch_spread: lc.gsteps,
                        width: lc.gwidth,
                        window: lc.gwin,
                        dir: if lc.rev { dir::REVERSE } else { dir::FORWARD },
                        max: c.max_grains,
                        sr,
                    };
                }
            }
        }
    }

    /// One stereo sample, added into `out`. `srcs` are the layers' sources.
    #[inline]
    pub fn render(&mut self, c: &Ctl, srcs: &[Option<&SourceBuf>; LAYERS], out: &mut (f32, f32)) {
        if !self.on {
            return;
        }
        let sr = c.sr;
        let a = self.amp.advance(1.0, &c.amp);
        self.e2.advance(1.0, &c.e2);
        self.e3.advance(1.0, &c.e3);
        if self.amp.idle() || (self.stolen && self.kill <= 0.0) {
            self.on = false;
            return;
        }
        let skip_after = (SKIP_S * sr) as u32;
        let tilt_c = 1.0 - (-std::f32::consts::TAU * 700.0 / sr).exp();
        let table = super::super::super::shared::osc::sine_table();
        let mut bus = [(0.0f32, 0.0f32); 3];
        for k in 0..LAYERS {
            let g = self.g_now[k];
            self.g_now[k] = (g + self.g_step[k]).max(0.0);
            let lc = &c.layers[k];
            let lv = &mut self.layers[k];
            if g < 1e-5 && self.g_step[k] <= 0.0 {
                lv.quiet = lv.quiet.saturating_add(1);
            } else {
                lv.quiet = 0;
            }
            let (yl, yr) = match lc.kind {
                KIND_FOUND | KIND_SAMPLE => {
                    let Some(s) = srcs[k] else { continue };
                    let inc = lv.inc * (s.sr / sr) as f64;
                    if lc.grains {
                        if !lc.gfreeze {
                            lv.gpos = (lv.gpos + lc.gscan as f64 / sr as f64).rem_euclid(1.0);
                        }
                        if lv.quiet > skip_after {
                            continue;
                        }
                        let mut p = lv.gp;
                        p.speed = inc as f32;
                        lv.grains.tick(&p, s)
                    } else {
                        if lv.quiet > skip_after {
                            lv.smp.skip(s, inc, 1);
                            continue;
                        }
                        let y = lv.smp.next(s, inc);
                        (y, y)
                    }
                }
                KIND_LIVE => {
                    if lv.quiet > skip_after {
                        continue;
                    }
                    let y = lv.live.sample(&lv.live_p, lv.live_bend) * LIVE_GAIN;
                    (y, y)
                }
                KIND_SYNTH => {
                    if lv.quiet > skip_after {
                        continue;
                    }
                    let n = (lc.voices as usize).clamp(1, 5);
                    let (mut l, mut r) = (0.0, 0.0);
                    for u in 0..n {
                        let off = if n == 1 { 0.0 } else { u as f32 / (n - 1) as f32 * 2.0 - 1.0 };
                        let f = lv.hz * (off * lc.detune / 1200.0).exp2();
                        let dt = (f / sr).min(0.45);
                        let p = lv.ph[u];
                        let y = wave(lc.wave, p, dt, table);
                        let np = p + dt;
                        lv.ph[u] = np - np.floor();
                        let pan = off * 0.7;
                        l += y * (1.0 - pan);
                        r += y * (1.0 + pan);
                    }
                    let gn = WAVE_GAIN[(lc.wave as usize).min(4)] / (n as f32).sqrt();
                    (l * gn, r * gn)
                }
                _ => continue,
            };
            // the layer's own tilt
            let (lo, hi) = lv.tilt_g;
            lv.tilt_s[0] = flush(lv.tilt_s[0] + tilt_c * (yl - lv.tilt_s[0]));
            lv.tilt_s[1] = flush(lv.tilt_s[1] + tilt_c * (yr - lv.tilt_s[1]));
            let yl = lv.tilt_s[0] * lo + (yl - lv.tilt_s[0]) * hi;
            let yr = lv.tilt_s[1] * lo + (yr - lv.tilt_s[1]) * hi;
            let b = &mut bus[(self.route[k] as usize).min(2)];
            b.0 += yl * g * lv.gl;
            b.1 += yr * g * lv.gr;
        }
        // filters: series (F1 into F2, Filter 2 layers join at F2) or parallel
        let y1 = filt(self.ft.0, &mut self.f1, &self.c1, self.k1, bus[0]);
        let (ol, or) = if self.parallel {
            let y2 = filt(self.ft.1, &mut self.f2, &self.c2, self.k2, bus[1]);
            (y1.0 + y2.0 + bus[2].0, y1.1 + y2.1 + bus[2].1)
        } else {
            let y2 = filt(self.ft.1, &mut self.f2, &self.c2, self.k2, (y1.0 + bus[1].0, y1.1 + bus[1].1));
            (y2.0 + bus[2].0, y2.1 + bus[2].1)
        };
        // the face's Tone (and the matrix's): a tilt on the whole note
        self.vt_s[0] = flush(self.vt_s[0] + tilt_c * (ol - self.vt_s[0]));
        self.vt_s[1] = flush(self.vt_s[1] + tilt_c * (or - self.vt_s[1]));
        let ol = self.vt_s[0] * self.tilt_lo + (ol - self.vt_s[0]) * self.tilt_hi;
        let or = self.vt_s[1] * self.tilt_lo + (or - self.vt_s[1]) * self.tilt_hi;
        if self.stolen {
            self.kill = (self.kill - self.kill_step).max(0.0);
        }
        let g = a * self.kill;
        let (vl, vr) = self.v_now;
        self.v_now = (vl + self.v_step.0, vr + self.v_step.1);
        out.0 += ol * g * vl;
        out.1 += or * g * vr;
        if !ol.is_finite() || !or.is_finite() {
            // a broken voice goes quiet at once (the guard catches the block)
            self.on = false;
        }
    }
}

#[inline]
fn filt(t: u8, f: &mut [Svf; 2], c: &SvfCoefs, k: f32, x: (f32, f32)) -> (f32, f32) {
    if t == 0 {
        return x;
    }
    let mut y = [0.0f32; 2];
    for (ch, v) in [x.0, x.1].into_iter().enumerate() {
        let (lo, band, hi) = f[ch].tick(c, v);
        y[ch] = match t {
            1 => lo,
            2 => band * k,
            3 => hi,
            _ => lo + hi,
        };
    }
    (y[0], y[1])
}

#[inline]
fn wave(w: u8, p: f32, dt: f32, table: &[f32; SINE_N + 1]) -> f32 {
    let saw = || 2.0 * p - 1.0 - poly_blep(p, dt);
    let tri = || 1.0 - 4.0 * (p - 0.5).abs();
    match w {
        0 => fast_sin(table, p),
        1 => tri(),
        2 => saw(),
        3 => {
            let q = (p + 0.5).fract();
            let sq = if p < 0.5 { 1.0 } else { -1.0 };
            sq + poly_blep(p, dt) - poly_blep(q, dt)
        }
        _ => 0.5 * saw() + 0.5 * tri(),
    }
}
