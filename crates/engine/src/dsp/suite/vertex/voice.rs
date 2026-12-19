//! One Vertex voice (the Full engine): oscillators A–F, Sub and Noise, two filters in one of
//! four routings, the amp envelope, six mod envelopes, twelve LFOs (the per-voice ones), glide,
//! and the modulation matrix evaluated for this voice.
//!
//! Control runs every 32 samples of absolute time (plus once at a note's start): envelopes and
//! LFOs step, the matrix sums its routes, and every continuous value sets a ramp to its new
//! target over the 32 samples to come. Audio runs per sample along those ramps. Since control
//! steps fall at the same absolute samples whatever the host's block size, a voice renders the
//! same samples for any block size.

use crate::dsp::shared::modbank::{Env, EnvParams, Lfo};
use crate::dsp::shared::noise::{Pink, Rng};
use crate::dsp::shared::osc::{Drift, Halfband, SINE_N};
use crate::dsp::shared::svf::{Svf, SvfCoefs};
use crate::dsp::shared::wavetable::{tables as tb, Table};
use crate::dsp::{flush, saturate_tanh};

use super::filter::{bands_for, g_of, FiltCfg, FiltIn, FilterUnit};
use super::modes::{self, is_m2, ModeEnv, ModeSet, ModeState, SampleBuf, VertexSamples, MAX_PARTIALS};
use super::oscs::{hash01, umode, OscCfg, OscCtl, OscEnv, OscUnit, Ramp};
use super::params::{self as pr, dst, dst_scale, src, MAX_UNISON, N_ENV, N_FILT, N_LFO, N_OPS, N_OSC};
use crate::resonator::ResVoice;

/// A routed matrix slot as it sounds (amount already faded for source/destination changes).
#[derive(Clone, Copy, Debug, Default)]
pub struct Route {
    pub src: u8,
    pub aux: u8,
    pub dst: u16,
    pub pol: u8,
    /// −1..1
    pub amt: f32,
}

/// What every voice's control step derives once per step from the smoothed parameters.
#[derive(Clone, Copy)]
pub struct FrameData {
    pub sr: f32,
    pub env: [EnvParams; N_ENV + 1],
    pub lfo_hz: [f32; N_LFO],
    pub lfo_shape: [u8; N_LFO],
    /// 0 global, 1 voice (free), 2 retrigger, 3 one shot.
    pub lfo_mode: [u8; N_LFO],
    pub lfo_phase: [f32; N_LFO],
    /// Fade-in in samples.
    pub lfo_fade: [f32; N_LFO],
    pub lfo_smooth: [f32; N_LFO],
    /// Sources that are the same for every voice (macros, wheel, bend, controllers, global LFOs).
    pub glob: [f32; src::COUNT],
    pub routes: [Route; pr::N_SLOTS],
    pub nroutes: usize,
    pub osc: [OscCfg; N_OSC],
    pub filt: [FiltCfg; N_FILT],
    pub sub: (bool, u8, u8),
    pub noise: (bool, u8),
    /// Mod envelopes and per-voice LFOs some route reads (bit masks).
    pub env_used: u8,
    pub lfo_used: u16,
    /// Pitch bend in semitones (already through the up/down ranges).
    pub bend: f32,
    /// The Acid voice's settings.
    pub acid: AcidCfg,
    /// Voice sub split: on, and its frequency (Hz).
    pub vsplit: (bool, f32),
}

/// The Acid voice (doc §4 "Acid line voice"): gate-shaped amp, its own filter envelope,
/// accent and slide. Times in samples.
#[derive(Clone, Copy, Debug, Default)]
pub struct AcidCfg {
    pub on: bool,
    /// 0..1
    pub accent: f32,
    pub decay: f32,
    pub acc_decay: f32,
    /// 0..1 (up to 5 octaves of filter envelope)
    pub envmod: f32,
    /// 0..1
    pub sweep: f32,
    pub tail: f32,
    pub muffler: f32,
    pub ffm: f32,
}

impl Default for FrameData {
    fn default() -> Self {
        FrameData {
            sr: 48_000.0,
            env: [EnvParams::default(); N_ENV + 1],
            lfo_hz: [1.0; N_LFO],
            lfo_shape: [0; N_LFO],
            lfo_mode: [2; N_LFO],
            lfo_phase: [0.0; N_LFO],
            lfo_fade: [0.0; N_LFO],
            lfo_smooth: [0.0; N_LFO],
            glob: [0.0; src::COUNT],
            routes: [Route::default(); pr::N_SLOTS],
            nroutes: 0,
            osc: [OscCfg::default(); N_OSC],
            filt: [FiltCfg::default(); N_FILT],
            sub: (false, 0, 1),
            noise: (false, 0),
            env_used: 0,
            lfo_used: 0,
            bend: 0.0,
            acid: AcidCfg::default(),
            vsplit: (false, 120.0),
        }
    }
}

/// What a voice reads at a control step: the smoothed parameters, the derived data and the
/// shared tables.
pub struct Frame<'a> {
    pub p: &'a [f32],
    pub d: &'a FrameData,
    pub tables: &'a [Table],
    pub user: &'a [Table],
}

impl std::ops::Deref for Frame<'_> {
    type Target = FrameData;
    fn deref(&self) -> &FrameData {
        self.d
    }
}

/// Voice level before the output trim: a single full-level note of the Init patch peaks
/// around −9 dBFS.
pub const VOICE_GAIN: f32 = 0.35;
/// A stolen voice's fade-out.
pub const STEAL_S: f32 = 0.004;
const XFADE_S: f32 = 0.02;

/// Sub-oscillator state.
#[derive(Clone, Copy, Debug, Default)]
struct Sub {
    p: f32,
    wave: u8,
    prev_wave: u8,
    xf: f32,
    gl: Ramp,
    gr: Ramp,
    inc: Ramp,
}

/// Noise state.
#[derive(Clone, Copy, Debug)]
struct Noise {
    a: Rng,
    b: Rng,
    pink: [Pink; 2],
    brown: [f32; 2],
    tone: [f32; 2],
    hold: [f32; 2],
    hold_t: f32,
    kind: u8,
    prev_kind: u8,
    xf: f32,
    gl: Ramp,
    gr: Ramp,
    color: Ramp,
    stereo: f32,
}

impl Default for Noise {
    fn default() -> Self {
        Noise {
            a: Rng::new(1),
            b: Rng::new(2),
            pink: [Pink::default(); 2],
            brown: [0.0; 2],
            tone: [0.0; 2],
            hold: [0.0; 2],
            hold_t: 0.0,
            kind: 0,
            prev_kind: 0,
            xf: 1.0,
            gl: Ramp::default(),
            gr: Ramp::default(),
            color: Ramp::default(),
            stereo: 0.5,
        }
    }
}

impl Noise {
    /// One raw sample of `kind` on channel `ch` from white `w`.
    #[inline]
    fn gen(&mut self, kind: u8, ch: usize, w: f32, hold_tick: bool) -> f32 {
        match kind {
            1 => self.pink[ch].next(w),
            2 => {
                self.brown[ch] = flush(self.brown[ch] * 0.995 + w * 0.06);
                self.brown[ch] * 2.0
            }
            3 => {
                // crackle: sparse random clicks of random height
                if w.abs() > 0.995 {
                    w * 4.0
                } else {
                    0.0
                }
            }
            4 => {
                if hold_tick {
                    self.hold[ch] = if w >= 0.0 { 0.7 } else { -0.7 };
                }
                self.hold[ch]
            }
            _ => w,
        }
    }
}

/// Filter controls glided per sample.
#[derive(Clone, Copy, Debug, Default)]
struct FiltRamp {
    g: Ramp,
    g2: Ramp,
    res: Ramp,
    drive: Ramp,
    mix: Ramp,
    pl: Ramp,
    pr: Ramp,
    peak: f32,
    x: Ramp,
    y: Ramp,
    w: Ramp,
}

#[derive(Clone, Copy)]
pub struct Voice {
    /// Per-note expression (MPE or poly aftertouch): pressure, timbre, bend (−1..1 and in
    /// semitones) and release velocity.
    pub xpress: f32,
    pub xtimb: f32,
    pub xbend: f32,
    pub xbend_st: f32,
    pub xrel: f32,
    pub on: bool,
    pub key: u8,
    pub id: i32,
    pub vel: f32,
    pub age: u64,
    /// The key is down (a sustained note counts as down until the pedal lifts).
    pub held: bool,
    pub sustained: bool,
    /// Steal fade: gain and step (0 = not fading).
    pub fade: f32,
    pub fade_step: f32,
    tuning: f32,
    /// Pitch in semitones (with glide) and where it glides to.
    pitch: f32,
    target: f32,
    glide_from: f32,
    glide_t: f32,
    /// Samples since the note started.
    t: u64,
    pub amp: Env,
    envs: [Env; N_ENV],
    lfos: [Lfo; N_LFO],
    lfo_rate_mod: [f32; N_LFO],
    rnd: f32,
    alt: f32,
    oscs: [OscUnit; N_OSC],
    ctl: [OscCtl; N_OSC],
    drift: Drift,
    sub: Sub,
    noise: Noise,
    filt: [FilterUnit; N_FILT],
    fr: [FiltRamp; N_FILT],
    fb: Ramp,
    fb_z: [f32; 2],
    gain: Ramp,
    pl: Ramp,
    pr_: Ramp,
    sub_lvl: f32,
    noise_lvl: f32,
    mods: [f32; 8],
    route: [u8; N_OSC + 2],
    froute: u8,
    /// Sources as of the last control step (for the instrument-wide destinations).
    pub srcs: [f32; src::COUNT],
    /// The absolute time of this voice's last control step.
    pub last: u64,
    /// Acid voice: this note's accent (0/1), the filter and accent envelopes, the gate-shaped
    /// amp, the share of the Acid behaviour (0..1, crossfaded on a switch), the slide time
    /// (samples, 0 = the ordinary glide), and the per-sample filter FM and muffler amounts.
    pub acc: f32,
    aenv: f32,
    aacc: f32,
    agate: f32,
    amix: f32,
    slide_gs: f32,
    ffm: f32,
    muff: f32,
    /// The Acid voice's last cutoff offset (octaves), for the squelch meter and tests.
    pub acid_oct: f32,
    /// The matrix's Acid destinations as of the last step (env mod, decay, accent).
    acid_mod: [f32; 3],
    /// Voice sub split: on (1) or off (0); the crossover frequency as it glides (a switch
    /// sweeps it in from or out to 5 Hz, so it never clicks), its coefficients, the states (a
    /// mono LR4 low pass on the sum; an LR4 high pass per route bus and channel).
    vmix: f32,
    vfc: f32,
    vc: SvfCoefs,
    vlp: [Svf; 2],
    vhp: [[[Svf; 2]; 2]; 3],
    /// M2 oscillator modes: notes started (a change restarts a slot's mode state), control
    /// steps taken, each slot's settings and its share of the M2 path (crossfaded on a switch).
    note_count: u32,
    step_count: u32,
    mset: [ModeSet; N_OSC],
    mix_h: [f32; N_OSC],
    /// Each oscillator's position (0..1) as of the last control step (the Rings face).
    pub pos01: [f32; N_OSC],
}

/// What every voice's M2 oscillators share (the Vertex instance owns it).
pub struct ModeShared<'a> {
    pub samples: &'a VertexSamples,
    pub factory: &'a [SampleBuf],
    pub spectra: &'a [Vec<[f32; MAX_PARTIALS]>],
    pub multi_fallback: Option<&'a crate::keys::KeysBank>,
    pub user: &'a [Table],
    pub user_spectra: &'a [Vec<[f32; MAX_PARTIALS]>],
    /// The audio input for this piece of the block (Input mode; empty = silence).
    pub input: &'a [[f32; 2]],
}

impl Default for Voice {
    fn default() -> Self {
        Voice {
            xpress: 0.0,
            xtimb: 0.0,
            xbend: 0.0,
            xbend_st: 0.0,
            xrel: 0.0,
            on: false,
            key: 60,
            id: 0,
            vel: 0.0,
            age: 0,
            held: false,
            sustained: false,
            fade: 1.0,
            fade_step: 0.0,
            tuning: 0.0,
            pitch: 60.0,
            target: 60.0,
            glide_from: 60.0,
            glide_t: 0.0,
            t: 0,
            amp: Env::default(),
            envs: [Env::default(); N_ENV],
            lfos: [Lfo::new(1); N_LFO],
            lfo_rate_mod: [0.0; N_LFO],
            rnd: 0.0,
            alt: 0.0,
            oscs: [OscUnit::default(); N_OSC],
            ctl: [OscCtl::default(); N_OSC],
            drift: Drift::new(1),
            sub: Sub::default(),
            noise: Noise::default(),
            filt: [FilterUnit::default(); N_FILT],
            fr: [FiltRamp::default(); N_FILT],
            fb: Ramp::default(),
            fb_z: [0.0; 2],
            gain: Ramp::default(),
            pl: Ramp::default(),
            pr_: Ramp::default(),
            sub_lvl: 0.0,
            noise_lvl: 0.0,
            mods: [0.0; 8],
            route: [0; N_OSC + 2],
            froute: 0,
            srcs: [0.0; src::COUNT],
            last: 0,
            acc: 0.0,
            aenv: 0.0,
            aacc: 0.0,
            agate: 0.0,
            amix: 0.0,
            slide_gs: 0.0,
            ffm: 0.0,
            muff: 0.0,
            acid_oct: 0.0,
            acid_mod: [0.0; 3],
            vmix: 0.0,
            vfc: 0.0,
            vc: SvfCoefs::default(),
            vlp: [Svf::default(); 2],
            vhp: [[[Svf::default(); 2]; 2]; 3],
            note_count: 0,
            step_count: 0,
            mset: [ModeSet::default(); N_OSC],
            mix_h: [0.0; N_OSC],
            pos01: [0.0; N_OSC],
        }
    }
}

/// Unison spread position of voice `i` of `n` (−1..1), the interval it adds (semitones) and
/// how far the detune reaches it, for unison mode `m`.
fn unison_shape(m: u8, i: usize, n: usize) -> (f32, f32) {
    let t = if n <= 1 { 0.0 } else { -1.0 + 2.0 * i as f32 / (n - 1) as f32 };
    const STACK: [f32; 4] = [0.0, 12.0, -12.0, 24.0];
    const FIFTHS: [f32; 4] = [0.0, 7.0, 12.0, -12.0];
    const CHORD: [f32; 8] = [0.0, 4.0, 7.0, 12.0, 16.0, 19.0, 24.0, -12.0];
    match m {
        umode::SUPER => (t.signum() * t.abs().powf(1.6), 0.0),
        umode::STACK => (t, STACK[i % 4]),
        umode::FIFTHS => (t, FIFTHS[i % 4]),
        umode::CHORD => (t, CHORD[i % 8]),
        _ => (t, 0.0),
    }
}

#[inline]
fn balance(pan: f32) -> (f32, f32) {
    let p = pan.clamp(-1.0, 1.0);
    ((1.0 - p).min(1.0), (1.0 + p).min(1.0))
}

#[inline]
fn hz(semis: f32) -> f32 {
    440.0 * ((semis - 69.0) / 12.0).exp2()
}

impl Voice {
    pub fn released(&self) -> bool {
        self.amp.released()
    }

    /// The level the voice sounds at now (for quietest-steal).
    pub fn level(&self) -> f32 {
        self.gain.v * self.fade
    }

    /// Starts a note. `from`: the pitch to glide from (None = no glide).
    #[allow(clippy::too_many_arguments)]
    pub fn start(&mut self, fr: &Frame, key: u8, vel: f32, id: i32, tuning: f32, age: u64, seed: u32, from: Option<f32>, alt: f32) {
        let p = fr.p;
        self.on = true;
        self.key = key;
        self.id = id;
        self.vel = vel.clamp(0.0, 1.0);
        self.age = age;
        self.xpress = 0.0;
        self.xtimb = 0.0;
        self.xbend = 0.0;
        self.xbend_st = 0.0;
        self.xrel = 0.0;
        self.held = true;
        self.sustained = false;
        self.fade = 1.0;
        self.fade_step = 0.0;
        self.tuning = tuning;
        self.target = key as f32 + tuning * 0.01;
        self.pitch = from.unwrap_or(self.target);
        self.glide_from = self.pitch;
        self.glide_t = 0.0;
        self.t = 0;
        self.amp.start();
        for e in self.envs.iter_mut() {
            e.start();
        }
        for (i, l) in self.lfos.iter_mut().enumerate() {
            *l = Lfo::new(seed ^ (i as u32 + 1).wrapping_mul(0x9E37_79B9));
            let start = if fr.lfo_mode[i] == 1 { hash01(seed.wrapping_add(i as u32 * 31)) } else { 0.0 };
            l.reset(fr.lfo_phase[i] + start);
        }
        self.lfo_rate_mod = [0.0; N_LFO];
        self.rnd = hash01(seed ^ 0xABCD_1234);
        self.alt = alt;
        self.note_count = self.note_count.wrapping_add(1);
        for i in 0..N_OSC {
            let b = pr::osc(i);
            // an M2 mode plays from its own state; the M1 unit stays silent under it
            let mut c = fr.osc[i];
            self.mix_h[i] = if is_m2(c.mode) && c.on { 1.0 } else { 0.0 };
            self.mset[i].mode = if c.on { c.mode } else { 0 };
            if is_m2(c.mode) {
                c.on = false;
            }
            self.oscs[i].start(c, p[b + pr::o::PHASE] / 360.0, p[b + pr::o::RAND] * 0.01, seed.wrapping_add(i as u32 * 104_729));
        }
        self.drift = Drift::new(seed ^ 0x5151_5151);
        self.sub = Sub { p: 0.0, wave: fr.sub.1, prev_wave: fr.sub.1, xf: 1.0, ..Sub::default() };
        self.noise = Noise {
            a: Rng::new(seed | 1),
            b: Rng::new(seed.rotate_left(13) | 1),
            kind: fr.noise.1,
            prev_kind: fr.noise.1,
            ..Noise::default()
        };
        for i in 0..N_FILT {
            self.filt[i].start(fr.filt[i]);
        }
        self.fb_z = [0.0; 2];
        self.mods = [0.0; 8];
        self.acid_start(fr, 0.0);
        self.agate = 0.0;
        self.amix = if fr.acid.on { 1.0 } else { 0.0 };
        self.vmix = if fr.vsplit.0 { 1.0 } else { 0.0 };
        self.vfc = if fr.vsplit.0 { fr.vsplit.1 } else { 0.0 };
        self.vlp = [Svf::default(); 2];
        self.vhp = [[[Svf::default(); 2]; 2]; 3];
    }

    /// The Acid envelopes start (a new or retriggered note, not a slide).
    fn acid_start(&mut self, _fr: &Frame, acc: f32) {
        self.acc = acc;
        self.aenv = 1.0;
        self.aacc = acc;
        self.slide_gs = 0.0;
    }

    /// Sets this note's accent (the envelopes restart unless the note slid in).
    pub fn set_accent(&mut self, acc: f32, restart: bool) {
        self.acc = acc;
        if restart {
            self.aenv = 1.0;
            self.aacc = acc;
        }
    }

    /// Acid slide: a new key, gate held, envelopes carried on, the pitch glides there over
    /// `slide` samples on an exponential curve.
    pub fn slide_to(&mut self, key: u8, id: i32, tuning: f32, slide: f32) {
        self.retarget(key, id, tuning, true);
        self.slide_gs = slide.max(1.0);
    }

    /// Retriggers the envelopes of a sounding mono voice from their levels.
    #[allow(clippy::too_many_arguments)]
    pub fn retrigger(&mut self, key: u8, vel: f32, id: i32, tuning: f32, glide_from: Option<f32>, fr: &Frame, seed: u32) {
        self.key = key;
        self.id = id;
        self.vel = vel.clamp(0.0, 1.0);
        self.held = true;
        self.sustained = false;
        self.tuning = tuning;
        self.target = key as f32 + tuning * 0.01;
        if glide_from.is_none() {
            self.pitch = self.target;
        }
        self.glide_from = self.pitch;
        self.glide_t = 0.0;
        self.amp.trigger();
        for e in self.envs.iter_mut() {
            e.trigger();
        }
        for (i, l) in self.lfos.iter_mut().enumerate() {
            if fr.lfo_mode[i] >= 2 {
                l.reset(fr.lfo_phase[i]);
            }
        }
        self.rnd = hash01(seed ^ 0xABCD_1234);
        self.t = 0;
        self.note_count = self.note_count.wrapping_add(1);
        self.aenv = 1.0;
        self.slide_gs = 0.0;
    }

    /// Legato: a new key without retriggering; the pitch glides (or jumps) there.
    pub fn retarget(&mut self, key: u8, id: i32, tuning: f32, glide: bool) {
        self.slide_gs = 0.0;
        self.key = key;
        self.id = id;
        self.tuning = tuning;
        self.target = key as f32 + tuning * 0.01;
        if !glide {
            self.pitch = self.target;
        }
        self.glide_from = self.pitch;
        self.glide_t = 0.0;
    }

    pub fn release(&mut self) {
        self.held = false;
        self.sustained = false;
        self.amp.release();
        for e in self.envs.iter_mut() {
            e.release();
        }
    }

    /// The pitch this voice is heading for (for the next note's glide).
    pub fn goal(&self) -> f32 {
        self.target
    }

    pub fn pitch(&self) -> f32 {
        self.pitch
    }

    /// The Acid filter envelope and the gate-shaped amp level (the squelch meter, tests).
    pub fn acid_levels(&self) -> (f32, f32) {
        (self.aenv, self.agate)
    }

    /// One control step: `n` samples since the last one, ramps over `len` samples to the
    /// next. `snap`: jump to the targets (a note's start).
    pub fn control(&mut self, fr: &Frame, n: u32, len: u32, snap: bool) {
        let p = fr.p;
        let sr = fr.sr;
        let nf = n as f32;
        self.t += n as u64;
        // glide (an Acid slide glides exponentially over its own time)
        let gms = if self.slide_gs > 0.0 { 1.0 } else { p[pr::GLOBAL + pr::g::GLIDE] };
        if (self.pitch - self.target).abs() > 1e-4 && gms > 0.0 {
            let gs = if self.slide_gs > 0.0 { self.slide_gs } else { gms * 0.001 * sr };
            self.glide_t += nf;
            if self.slide_gs == 0.0 && p[pr::GLOBAL + pr::g::GLIDE_CURVE] >= 0.5 {
                let x = (self.glide_t / gs).min(1.0);
                self.pitch = self.glide_from + (self.target - self.glide_from) * x;
            } else {
                // exponential: within 1 % of the distance after the glide time
                let k = (-4.6 * nf / gs).exp();
                self.pitch = self.target + (self.pitch - self.target) * k;
            }
            if (self.pitch - self.target).abs() < 1e-3 {
                self.pitch = self.target;
            }
        } else {
            self.pitch = self.target;
        }
        // envelopes and LFOs
        let a = self.amp.advance(nf, &fr.env[0]);
        let mut s = fr.glob;
        s[src::AMP_ENV] = a;
        for i in 0..N_ENV {
            if fr.env_used & (1 << i) != 0 {
                s[src::ENV1 + i] = self.envs[i].advance(nf, &fr.env[i + 1]);
            }
        }
        for i in 0..N_LFO {
            if fr.lfo_mode[i] != 0 && fr.lfo_used & (1 << i) != 0 {
                let hz = fr.lfo_hz[i] * self.lfo_rate_mod[i].exp2();
                let mut v = self.lfos[i].advance(n, hz, sr, fr.lfo_shape[i], fr.lfo_mode[i] == 3, fr.lfo_smooth[i]);
                if fr.lfo_fade[i] > 0.0 {
                    v *= (self.t as f32 / fr.lfo_fade[i]).min(1.0);
                }
                s[src::LFO1 + i] = v;
            }
        }
        s[src::VELOCITY] = self.vel;
        s[src::NOTE] = self.key as f32 / 127.0;
        s[src::RANDOM] = self.rnd;
        s[src::ALTERNATE] = self.alt;
        s[src::GATE] = if self.held { 1.0 } else { 0.0 };
        s[src::PRESSURE] = self.xpress;
        s[src::TIMBRE] = self.xtimb;
        s[src::NOTE_BEND] = self.xbend;
        s[src::REL_VEL] = self.xrel;
        // the Acid voice's envelopes
        let ac = &fr.acid;
        let want_mix = if ac.on { 1.0 } else { 0.0 };
        if self.amix != want_mix {
            let st = nf / (0.02 * sr);
            self.amix = if want_mix > self.amix { (self.amix + st).min(1.0) } else { (self.amix - st).max(0.0) };
        }
        // the envelopes run whether or not the Acid voice is on, so switching it on mid-note
        // finds them where they would be
        let dm = 8f32.powf(self.acid_mod[1].clamp(-1.0, 1.0));
        let dec = if self.acc > 0.5 { ac.acc_decay } else { ac.decay * dm };
        self.aenv *= (-nf / dec.max(1.0)).exp();
        self.aacc *= (-nf / ac.acc_decay.max(1.0)).exp();
        if self.amix > 0.0 {
            if self.held {
                self.agate = (self.agate + nf / (0.003 * sr)).min(1.0);
            } else {
                self.agate *= (-nf / ac.tail.max(1.0)).exp();
            }
        } else {
            self.agate = a;
        }
        s[src::ACID_ENV] = self.aenv;
        s[src::ACCENT] = self.acc;
        self.srcs = s;
        // the matrix
        let mut d = [0f32; dst::COUNT];
        for r in &fr.routes[..fr.nroutes] {
            let si = r.src as usize;
            let mut v = s[si];
            match r.pol {
                1 if !pr::src_bipolar(si) => v = 2.0 * v - 1.0,
                2 if pr::src_bipolar(si) => v = 0.5 * v + 0.5,
                _ => {}
            }
            if r.aux != 0 {
                v *= s[r.aux as usize];
            }
            d[r.dst as usize] += r.amt * v;
        }
        for (i, v) in d.iter_mut().enumerate() {
            *v *= dst_scale(i);
        }
        self.lfo_rate_mod.copy_from_slice(&d[dst::LFO_RATE..dst::LFO_RATE + N_LFO]);
        let g = |i: usize| p[pr::GLOBAL + i];
        // pitch common to every oscillator
        let common = d[dst::PITCH] + d[dst::FINE] + fr.bend + g(pr::g::TRANSPOSE) + g(pr::g::TUNE) * 0.01 + self.xbend_st;
        let vdrift = self.drift.advance(n, sr) * g(pr::g::DRIFT) * 0.01 * 0.12;
        // oscillators
        let mut udrift = [0f32; MAX_UNISON];
        self.step_count = self.step_count.wrapping_add(1);
        for i in 0..N_OSC {
            let cfg = fr.osc[i];
            let heavy = is_m2(cfg.mode) && cfg.on;
            // an M2 mode: the M1 unit fades out (its last M1 setting, off) while the mode state
            // plays
            let ucfg = if is_m2(cfg.mode) { OscCfg { on: false, ..self.oscs[i].cfg() } } else { cfg };
            self.oscs[i].set_cfg(ucfg);
            self.mset[i].mode = if heavy { cfg.mode } else { 0 };
            self.route[i] = p[pr::osc(i) + pr::o::ROUTE] as u8;
            if !self.oscs[i].active() && !heavy && self.mix_h[i] == 0.0 {
                continue;
            }
            let b = pr::osc(i);
            let od = |k: usize| d[dst::osc(i, k)];
            let key = if p[b + pr::o::KEYTRACK] >= 0.5 { self.pitch } else { 60.0 };
            let semis = key
                + common
                + vdrift
                + 12.0 * p[b + pr::o::OCT].round()
                + p[b + pr::o::SEMI].round()
                + p[b + pr::o::FINE] * 0.01
                + od(dst::O_PITCH)
                + od(dst::O_FINE);
            let f0 = hz(semis);
            let inc0 = f0 / sr;
            let n_uni = (cfg.uni as usize).clamp(1, MAX_UNISON);
            let detune = (p[b + pr::o::DETUNE] + od(dst::O_DETUNE)).clamp(0.0, 100.0);
            let width = (p[b + pr::o::WIDTH] * 0.01 + od(dst::O_WIDTH)).clamp(0.0, 1.0);
            let blend = p[b + pr::o::BLEND] * 0.01;
            let level = (p[b + pr::o::LEVEL] * 0.01 + od(dst::O_LEVEL)).clamp(0.0, 1.0);
            let pan = p[b + pr::o::PAN] * 0.01 + od(dst::O_PAN);
            let odrift = p[b + pr::o::DRIFT] * 0.01 * 0.15;
            self.oscs[i].drift(n, sr, &mut udrift);
            let mut gains = [0f32; MAX_UNISON];
            let mut norm = 0.0;
            let mut max_inc = 0f32;
            let k = &mut self.ctl[i];
            for u in 0..n_uni {
                let (t, interval) = unison_shape(cfg.umode, u, n_uni);
                let off = interval + detune * 0.01 * t + udrift[u] * odrift;
                let inc = inc0 * (off / 12.0).exp2();
                max_inc = max_inc.max(inc);
                k.inc[u].to(inc, len, snap);
                let gu = 1.0 + (blend - 1.0) * t.abs();
                gains[u] = gu;
                norm += gu * gu;
            }
            let norm = if norm > 0.0 { level / norm.sqrt() } else { 0.0 };
            for u in 0..n_uni {
                let (t, _) = unison_shape(cfg.umode, u, n_uni);
                let (l, r) = balance(pan + t * width);
                k.gl[u].to(gains[u] * norm * l, len, snap);
                k.gr[u].to(gains[u] * norm * r, len, snap);
            }
            for u in n_uni..MAX_UNISON {
                k.gl[u].to(0.0, len, true);
                k.gr[u].to(0.0, len, true);
                k.inc[u].to(inc0, len, true);
            }
            let tab = super::oscs::pick_table(fr.tables, fr.user, cfg.table);
            let last = (tab.frames() - 1) as f32;
            let pos = (p[b + pr::o::POS] * 0.01 + od(dst::O_POS)).clamp(0.0, 1.0) * last;
            k.pos.to(pos, len, snap);
            self.pos01[i] = if last > 0.0 { pos / last } else { 0.0 };
            let spread = p[b + pr::o::POS_SPREAD] * 0.01 * last * 0.5;
            for (u, off) in k.pos_off.iter_mut().enumerate().take(MAX_UNISON) {
                *off = if u < n_uni { unison_shape(cfg.umode, u, n_uni).0 * spread } else { 0.0 };
            }
            let w1 = (p[b + pr::o::W1_AMT] * 0.01 + od(dst::O_WARP1)).clamp(0.0, 1.0);
            let w2 = (p[b + pr::o::W2_AMT] * 0.01 + od(dst::O_WARP2)).clamp(0.0, 1.0);
            k.w1.to(w1, len, snap);
            k.w2.to(w2, len, snap);
            k.m1 = p[b + pr::o::W1_MIX] * 0.01;
            k.m2 = p[b + pr::o::W2_MIX] * 0.01;
            k.pw.to((p[b + pr::o::PW] * 0.01 + 0.5 * od(dst::O_PW)).clamp(0.01, 0.99), len, snap);
            let sync = (p[b + pr::o::SYNC] + od(dst::O_SYNC)).clamp(1.0, 16.0);
            k.sync.to(sync, len, snap);
            let fm = 1.0 + od(dst::O_FM);
            for op in 0..N_OPS {
                k.ratio[op] = p[b + pr::o::RATIO + op];
                let dec_ms = p[b + pr::o::OP_DECAY + op];
                let env = if dec_ms >= 19_999.0 { 1.0 } else { (-(self.t as f32) / (dec_ms * 0.001 * sr)).exp() };
                let lvl = p[b + pr::o::OP_LEVEL + op] * 0.01 * if op > 0 { fm.max(0.0) } else { 1.0 };
                k.op[op].to((lvl * env).clamp(0.0, 2.0), len, snap);
            }
            k.fb.to((p[b + pr::o::FM_FB] * 0.01 + od(dst::O_FB)).clamp(0.0, 1.5), len, snap);
            k.mip = Table::levels_for(max_inc);
            if heavy || self.mix_h[i] > 0.0 {
                let b2 = pr::osc2(i);
                let m = |j: usize| (p[b2 + pr::o2::M1 + j] * 0.01 + d[dst::osc2(i, j)]).clamp(0.0, 1.0);
                self.mset[i] = ModeSet {
                    mode: self.mset[i].mode,
                    pos: (p[b + pr::o::POS] * 0.01 + od(dst::O_POS)).clamp(0.0, 1.0),
                    warp: w1,
                    m: [m(0), m(1), m(2)],
                    shape: p[b2 + pr::o2::SHAPE] as u8,
                    phys: p[b2 + pr::o2::PHYS] as u8,
                    spec: p[b2 + pr::o2::SPEC] as u8,
                    source: p[b2 + pr::o2::SOURCE] as u8,
                    looping: p[b2 + pr::o2::LOOP] as u8,
                    slices: p[b2 + pr::o2::SLICES].round().clamp(1.0, 64.0) as u8,
                    window: p[b2 + pr::o2::WINDOW] as u8,
                    dir: p[b2 + pr::o2::DIR] as u8,
                    table: cfg.table,
                    width,
                    len,
                    step: self.step_count,
                };
            }
            let wm = super::oscs::warp_mult(cfg.w1, w1).max(super::oscs::warp_mult(cfg.w2, w2));
            let sm = if cfg.mode == super::oscs::mode::ANALOG { sync } else { 1.0 };
            k.mip_w = Table::levels_for(max_inc * wm * sm);
        }
        // sub and noise
        let (sub_on, sub_wave, sub_oct) = fr.sub;
        if sub_wave != self.sub.wave {
            self.sub.prev_wave = self.sub.wave;
            self.sub.wave = sub_wave;
            self.sub.xf = 0.0;
        }
        self.sub_lvl = if sub_on { (p[pr::SUB + pr::s::LEVEL] * 0.01 + d[dst::SUB_LEVEL]).clamp(0.0, 1.0) } else { 0.0 };
        {
            let semis = self.pitch + common + vdrift + 12.0 * (sub_oct as f32 - 2.0);
            self.sub.inc.to(hz(semis) / sr, len, snap);
            let (l, r) = balance(p[pr::SUB + pr::s::PAN] * 0.01);
            self.sub.gl.to(self.sub_lvl * l, len, snap);
            self.sub.gr.to(self.sub_lvl * r, len, snap);
        }
        self.route[N_OSC] = p[pr::SUB + pr::s::ROUTE] as u8;
        let (noise_on, noise_kind) = fr.noise;
        if noise_kind != self.noise.kind {
            self.noise.prev_kind = self.noise.kind;
            self.noise.kind = noise_kind;
            self.noise.xf = 0.0;
        }
        self.noise_lvl = if noise_on { (p[pr::NOISE + pr::n::LEVEL] * 0.01 + d[dst::NOISE_LEVEL]).clamp(0.0, 1.0) } else { 0.0 };
        {
            let (l, r) = balance(p[pr::NOISE + pr::n::PAN] * 0.01);
            self.noise.gl.to(self.noise_lvl * l, len, snap);
            self.noise.gr.to(self.noise_lvl * r, len, snap);
            self.noise.color.to((p[pr::NOISE + pr::n::COLOR] * 0.01 + d[dst::NOISE_COLOR]).clamp(-1.0, 1.0), len, snap);
            self.noise.stereo = p[pr::NOISE + pr::n::STEREO] * 0.01;
        }
        self.route[N_OSC + 1] = p[pr::NOISE + pr::n::ROUTE] as u8;
        // filters
        self.froute = g(pr::g::FROUTE) as u8;
        let link = g(pr::g::FLINK) >= 0.5;
        // the Acid filter envelope, accent and accent sweep (octaves on Filter 1, and Filter 2
        // when linked)
        self.acid_mod = [d[dst::ACID_ENVMOD], d[dst::ACID_DECAY], d[dst::ACID_ACCENT]];
        let accent = (ac.accent + self.acid_mod[2]).clamp(0.0, 1.0);
        let acid_oct = if self.amix > 0.0 {
            let acc = self.acc * accent;
            let envmod = (ac.envmod + self.acid_mod[0]).clamp(0.0, 1.0);
            self.amix * (envmod * 5.0 * self.aenv * (1.0 + 0.5 * acc) + acc * (2.0 * self.aacc + 2.5 * ac.sweep * s[src::SWEEP]))
        } else {
            0.0
        };
        self.acid_oct = acid_oct;
        const VS_FLOOR: f32 = 5.0;
        let (vs_on, vs_hz) = fr.vsplit;
        if vs_on || self.vfc > 0.0 {
            let target = if vs_on { vs_hz } else { VS_FLOOR };
            let cur = self.vfc.max(VS_FLOOR);
            let k = 1.0 - (-nf / (0.03 * sr)).exp();
            let f = (cur.ln() + (target.ln() - cur.ln()) * if snap { 1.0 } else { k }).exp();
            if !vs_on && f < VS_FLOOR * 1.05 {
                self.vfc = 0.0;
                self.vmix = 0.0;
            } else {
                self.vfc = f;
                self.vmix = 1.0;
                self.vc = SvfCoefs::new(f, std::f32::consts::FRAC_1_SQRT_2, sr);
            }
        }
        self.ffm = self.amix * ac.ffm;
        self.muff = self.amix * ac.muffler;
        for i in 0..N_FILT {
            self.filt[i].set_cfg(fr.filt[i]);
            let b = pr::filt(i);
            let fd = |k: usize| d[dst::filt(i, k)];
            let mut oct = fd(dst::FCUT) + p[b + pr::f::KEYTRACK] * 0.01 * (self.pitch - 60.0) / 12.0;
            if link && i == 1 {
                oct += d[dst::filt(0, dst::FCUT)];
            }
            if acid_oct != 0.0 && (i == 0 || link) {
                oct += acid_oct;
            }
            let fc = (p[b + pr::f::CUTOFF] * oct.exp2()).clamp(8.0, 40_000.0);
            let r = &mut self.fr[i];
            r.g.to(g_of(fc, sr), len, snap);
            r.g2.to(g_of(fc, 2.0 * sr), len, snap);
            r.res.to((p[b + pr::f::RES] * 0.01 + fd(dst::FRES)).clamp(0.0, 1.0), len, snap);
            r.drive.to((p[b + pr::f::DRIVE] * 0.01 + fd(dst::FDRIVE)).clamp(0.0, 1.0), len, snap);
            r.mix.to((p[b + pr::f::MIX] * 0.01 + fd(dst::FMIX)).clamp(0.0, 1.0), len, snap);
            let (l, rr) = balance(p[b + pr::f::PAN] * 0.01 + fd(dst::FPAN));
            r.pl.to(l, len, snap);
            r.pr.to(rr, len, snap);
            r.peak = 10f32.powf(p[b + pr::f::GAIN] / 20.0);
            // the M2 families: X, Y, the cutoff as a fraction of the rate, the band coefficients
            let b2 = pr::filt2(i);
            let xv = (p[b2 + pr::f2::X] * 0.01 + d[dst::F1X + i]).clamp(0.0, 1.0);
            let yv = p[b2 + pr::f2::Y] * 0.01;
            r.x.to(xv, len, snap);
            r.y.to(yv, len, snap);
            r.w.to((fc / sr).min(0.45), len, snap);
            if fr.filt[i].family >= super::filter::family::MORPH {
                self.filt[i].bands = bands_for(&fr.filt[i], fc, sr, xv, yv, &p[b2 + pr::f2::DRAW..b2 + pr::f2::DRAW + pr::DRAW_BANDS]);
            }
        }
        self.fb.to((g(pr::g::FFEEDBACK) * 0.01 + d[dst::FFEEDBACK]).clamp(0.0, 1.0), len, snap);
        // amp
        let vc = g(pr::g::VEL_CURVE) * 0.01;
        let vel = self.vel.clamp(0.0, 1.0).powf((1.5 * vc).exp2());
        let va = g(pr::g::VEL_AMT) * 0.01;
        let velg = 1.0 - va * (1.0 - vel);
        let amp = if self.amix == 0.0 {
            (a * velg * (1.0 + d[dst::AMP])).clamp(0.0, 2.0) * VOICE_GAIN
        } else {
            // the Acid voice: gate-shaped, velocity only through accent
            let m = self.amix;
            let ae = a + (self.agate - a) * m;
            let vg = velg + (1.0 - velg) * m;
            let boost = 1.0 + m * self.acc * accent * (0.5 + 0.8 * self.aacc);
            (ae * vg * boost * (1.0 + d[dst::AMP])).clamp(0.0, 3.0) * VOICE_GAIN
        };
        self.gain.to(amp, len, snap && a > 0.0);
        let (l, r) = balance(g(pr::g::PAN) * 0.01 + d[dst::PAN]);
        self.pl.to(l, len, snap);
        self.pr_.to(r, len, snap);
        let ended =
            if self.amix == 0.0 { self.amp.idle() } else { !self.held && self.agate < 1e-5 && (self.amix >= 1.0 || self.amp.idle()) };
        if ended && self.gain.v < 1e-6 {
            self.on = false;
        }
    }

    /// Adds `l.len()` samples of this voice into `l`/`r`. Returns false when the voice made a
    /// non-finite sample (it is then silenced; nothing of it was added).
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        fr_tables: &[Table],
        hb: &Halfband,
        sine: &[f32; SINE_N + 1],
        sr: f32,
        l: &mut [f32],
        r: &mut [f32],
        low: &mut [f32],
        scratch: &mut [f32],
        ext: &mut [ModeState],
        phys: &mut [ResVoice],
        shared: &ModeShared,
    ) -> bool {
        let n = l.len();
        // the M2 modes' view of this note, and which Physical oscillator gets which resonator
        let mut menv = ModeEnv {
            tables: fr_tables,
            sine,
            sr,
            samples: shared.samples,
            factory: shared.factory,
            spectra: shared.spectra,
            multi_fallback: shared.multi_fallback,
            user: shared.user,
            user_spectra: shared.user_spectra,
            key: self.key,
            vel: self.vel,
            held: self.held,
            note: self.note_count,
            seed: (self.rnd * 16_777_216.0) as u32 ^ self.note_count.wrapping_mul(0x9E37_79B9),
            input: [0.0; 2],
        };
        let mut pslot = [usize::MAX; N_OSC];
        let mut np = 0;
        for k in 0..N_OSC {
            if self.mset[k].mode == modes::mode::PHYSICAL && np < phys.len() {
                pslot[k] = np;
                np += 1;
            }
        }
        let hstep = 1.0 / (0.02 * sr);
        let mut lows = [0f32; 64];
        let (sl, sr_) = scratch.split_at_mut(scratch.len() / 2);
        let (sl, sr_) = (&mut sl[..n], &mut sr_[..n]);
        let mut fin = true;
        for i in 0..n {
            menv.input = shared.input.get(i).copied().unwrap_or([0.0; 2]);
            let env = OscEnv { tables: fr_tables, user: shared.user, hb, sine, mods: &self.mods, sr };
            let mut bus = [[0f32; 2]; 3];
            let mut mods = [0f32; 8];
            for k in 0..N_OSC {
                let heavy = self.mset[k].mode != 0;
                let unit = self.oscs[k].active();
                if !unit && !heavy && self.mix_h[k] == 0.0 {
                    continue;
                }
                let ctl = &mut self.ctl[k];
                let (inc0, gl0, gr0) = (ctl.inc[0].v, ctl.gl[0].v, ctl.gr[0].v);
                let (mut a, mut b, mut raw) = if unit { self.oscs[k].tick(ctl, &env) } else { (0.0, 0.0, 0.0) };
                if heavy || self.mix_h[k] > 0.0 {
                    if !unit {
                        ctl.step_all();
                    }
                    let want = if heavy { 1.0 } else { 0.0 };
                    let mh = &mut self.mix_h[k];
                    *mh = if want > *mh { (*mh + hstep).min(1.0) } else { (*mh - hstep).max(0.0) };
                    let mh = *mh;
                    let ph = phys.get_mut(pslot[k]);
                    let (hl, hr, hraw) = ext[k].tick(&self.mset[k], inc0, &menv, ph);
                    a += hl * gl0 * mh;
                    b += hr * gr0 * mh;
                    raw += hraw * mh;
                }
                mods[k] = raw;
                route_add(&mut bus, self.route[k], a, b);
            }
            // sub
            {
                let su = &mut self.sub;
                let inc = su.inc.step();
                su.p += inc;
                su.p -= su.p.floor();
                let m = Table::levels_for(inc);
                let wave_at = |w: u8, p: f32| match w {
                    0 => fr_tables[tb::SINE].read(0, m, p),
                    1 => fr_tables[tb::TRI].read(0, m, p),
                    2 => fr_tables[tb::SAW].read(0, m, p) - fr_tables[tb::SAW].read(0, m, p + 0.5),
                    _ => fr_tables[tb::SAW].read(0, m, p),
                };
                let (gl, gr) = (su.gl.step(), su.gr.step());
                if gl > 0.0 || gr > 0.0 || su.gl.d != 0.0 {
                    let mut y = wave_at(su.wave, su.p);
                    if su.xf < 1.0 {
                        let o = wave_at(su.prev_wave, su.p);
                        su.xf = (su.xf + 1.0 / (XFADE_S * sr)).min(1.0);
                        y = o + (y - o) * su.xf;
                    }
                    mods[6] = y;
                    route_add(&mut bus, self.route[N_OSC], y * gl, y * gr);
                }
            }
            // noise
            {
                let no = &mut self.noise;
                let (gl, gr) = (no.gl.step(), no.gr.step());
                let color = no.color.step();
                if gl > 0.0 || gr > 0.0 || no.gl.d != 0.0 {
                    let wa = no.a.white();
                    let wb = no.b.white();
                    no.hold_t += 1.0;
                    let hold_tick = no.hold_t >= (sr / 4000.0);
                    if hold_tick {
                        no.hold_t = 0.0;
                    }
                    let st = no.stereo;
                    let (k, pk, xf) = (no.kind, no.prev_kind, no.xf);
                    let mut ch = [0f32; 2];
                    for (c, w) in [(0usize, wa), (1, wa + (wb - wa) * st)] {
                        let mut y = no.gen(k, c, w, hold_tick);
                        if xf < 1.0 {
                            let o = no.gen(pk, c, w, false);
                            y = o + (y - o) * xf;
                        }
                        // tilt around 1 kHz
                        let a = 1.0 - (-std::f32::consts::TAU * 1000.0 / sr).exp();
                        no.tone[c] = flush(no.tone[c] + (y - no.tone[c]) * a);
                        let lo = no.tone[c];
                        let hi = y - lo;
                        ch[c] = lo * (1.0 - color.max(0.0)) + hi * (1.0 + color.min(0.0));
                    }
                    if no.xf < 1.0 {
                        no.xf = (no.xf + 1.0 / (XFADE_S * sr)).min(1.0);
                    }
                    mods[7] = ch[0];
                    route_add(&mut bus, self.route[N_OSC + 1], ch[0] * gl * 0.5, ch[1] * gr * 0.5);
                }
            }
            self.mods = mods;
            // filters
            let mut fins = [FiltIn::default(); N_FILT];
            let mut fmix = [0f32; N_FILT];
            let mut fpan = [(1f32, 1f32); N_FILT];
            for f in 0..N_FILT {
                let r = &mut self.fr[f];
                fins[f] = FiltIn {
                    g: r.g.step(),
                    g2: r.g2.step(),
                    res: r.res.step(),
                    drive: r.drive.step(),
                    peak: r.peak,
                    x: r.x.step(),
                    y: r.y.step(),
                    w: r.w.step(),
                };
                fmix[f] = r.mix.step();
                fpan[f] = (r.pl.step(), r.pr.step());
            }
            if self.ffm > 0.0 {
                // Acid filter FM: Osc A's last sample sweeps the cutoffs (±2 octaves at full)
                let k = (2.0 * self.ffm * self.mods[0].clamp(-1.0, 1.0)).exp2();
                for fi in fins.iter_mut() {
                    fi.g = (fi.g * k).min(30.0);
                    fi.g2 = (fi.g2 * k).min(30.0);
                }
            }
            let fbk = self.fb.step();
            let mut lo_sum = 0.0;
            if self.vmix > 0.0 {
                // voice sub split: everything below the split leaves the filter path here and
                // comes out clean and mono (each band's low part and its complement sum back
                // to the input exactly)
                let c = &self.vc;
                let m = self.vmix;
                let mut mono = 0.0;
                for (k, b) in bus.iter_mut().enumerate() {
                    for ch in 0..2 {
                        mono += b[ch];
                        let h = &mut self.vhp[k][ch];
                        let y = h[0].tick(c, b[ch]).2;
                        let y = h[1].tick(c, y).2;
                        b[ch] += (y - b[ch]) * m;
                    }
                }
                let y = self.vlp[0].tick(c, 0.5 * mono).0;
                lo_sum = 2.0 * self.vlp[1].tick(c, y).0 * m;
            }
            let [b1, b2, bd] = bus;
            let run = |u: &mut FilterUnit, x: [f32; 2], fi: &FiltIn, mix: f32, pan: (f32, f32)| -> [f32; 2] {
                let (a, b) = u.tick(x[0], x[1], fi, hb, sr);
                [(x[0] + (a - x[0]) * mix) * pan.0, (x[1] + (b - x[1]) * mix) * pan.1]
            };
            let out = match self.froute {
                1 => {
                    let y1 = run(&mut self.filt[0], b1, &fins[0], fmix[0], fpan[0]);
                    let y2 = run(&mut self.filt[1], b2, &fins[1], fmix[1], fpan[1]);
                    [y1[0] + y2[0], y1[1] + y2[1]]
                }
                2 => {
                    // split: Filter 1 takes the left, Filter 2 the right
                    let x = [b1[0] + b2[0], b1[1] + b2[1]];
                    let y1 = run(&mut self.filt[0], [x[0], x[0]], &fins[0], fmix[0], fpan[0]);
                    let y2 = run(&mut self.filt[1], [x[1], x[1]], &fins[1], fmix[1], fpan[1]);
                    [y1[0], y2[1]]
                }
                3 => {
                    // feedback: serial, with Filter 2's output fed back through a soft limiter
                    let x = [b1[0] + fbk * saturate_tanh(self.fb_z[0]), b1[1] + fbk * saturate_tanh(self.fb_z[1])];
                    let y1 = run(&mut self.filt[0], x, &fins[0], fmix[0], fpan[0]);
                    let y2 = run(&mut self.filt[1], [y1[0] + b2[0], y1[1] + b2[1]], &fins[1], fmix[1], fpan[1]);
                    self.fb_z = [flush(y2[0]), flush(y2[1])];
                    y2
                }
                _ => {
                    let y1 = run(&mut self.filt[0], b1, &fins[0], fmix[0], fpan[0]);
                    run(&mut self.filt[1], [y1[0] + b2[0], y1[1] + b2[1]], &fins[1], fmix[1], fpan[1])
                }
            };
            let gain = self.gain.step();
            let (pl, pr) = (self.pl.step(), self.pr_.step());
            let fade = if self.fade_step > 0.0 {
                self.fade = (self.fade - self.fade_step).max(0.0);
                self.fade
            } else {
                1.0
            };
            let gl = gain * fade * pl;
            let gr = gain * fade * pr;
            let mut a = (out[0] + bd[0]) * gl;
            let mut b = (out[1] + bd[1]) * gr;
            if self.muff > 0.0 {
                // the Acid voice's soft-clipping "muffler" after the amp
                let m = self.muff;
                a += (saturate_tanh(a * 2.0) * 0.5 - a) * m;
                b += (saturate_tanh(b * 2.0) * 0.5 - b) * m;
            }
            if !(a.is_finite() && b.is_finite()) {
                fin = false;
            }
            sl[i] = a;
            sr_[i] = b;
            if i < lows.len() {
                lows[i] = 0.5 * lo_sum * gain * fade;
            }
        }
        for f in self.filt.iter_mut() {
            f.guard();
        }
        if self.fade_step > 0.0 && self.fade <= 0.0 {
            self.on = false;
        }
        if !fin {
            self.on = false;
            return false;
        }
        for i in 0..n {
            l[i] += sl[i];
            r[i] += sr_[i];
        }
        if self.vmix > 0.0 {
            for i in 0..n.min(low.len()).min(lows.len()) {
                low[i] += lows[i];
            }
        }
        true
    }
}

#[inline]
fn route_add(bus: &mut [[f32; 2]; 3], route: u8, l: f32, r: f32) {
    match route {
        1 => {
            bus[1][0] += l;
            bus[1][1] += r;
        }
        2 => {
            bus[0][0] += l;
            bus[0][1] += r;
            bus[1][0] += l;
            bus[1][1] += r;
        }
        3 => {
            bus[2][0] += l;
            bus[2][1] += r;
        }
        _ => {
            bus[0][0] += l;
            bus[0][1] += r;
        }
    }
}
