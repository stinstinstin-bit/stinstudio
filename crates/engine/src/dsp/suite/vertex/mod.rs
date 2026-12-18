//! Vertex, StinStudio's flagship synth (design: the project's `stinstudio-suite/vertex.md`).
//! This is milestone M1: the voice core, the Classic engine, Wavetable / Analog / FM
//! oscillators with Sub and Noise, the Clean and Analog filter families, envelopes and LFOs,
//! the 64-slot modulation matrix, the arp, the Main bus and the first factory presets.
//!
//! # How it runs
//!
//! - **One parameter table** ([`params::params`]), the suite's way: the first 8 rows are the
//!   simple face's 8 big controls (Macros 1–8: Position, Warp, Cutoff, Resonance, Motion,
//!   Spread, Dirt, Space), wired to the sound through ordinary matrix rows so every patch can
//!   re-point them. Picks choose modes (engine, oscillator mode, filter family, …).
//! - **Two engines.** *Full* is Vertex's own voice engine ([`voice`]). *Classic* is the
//!   existing built-in synth, hosted unchanged ([`classic`]): a Synth or Hybrid channel's patch
//!   played through Vertex renders bit-identically. Switching engines crossfades (the old
//!   engine releases its notes and fades out over 30 ms while the new one takes the held keys).
//! - **Control rate.** Every 32 samples of absolute time the parameters are smoothed (20 ms,
//!   log-domain for log rows), the matrix is evaluated per voice and every continuous value
//!   ramps per sample to its new target. A note starting between two steps computes its own
//!   step at once. Discrete changes (oscillator mode, unison count, table, filter type, noise
//!   type, …) crossfade over 20 ms inside each voice; a matrix row whose source or destination
//!   changes fades its amount out and back in.
//! - **Block-size independence.** The voice engine and the arp are exact for any block size
//!   (control steps fall on absolute sample times). The Main bus reuses the built-in synth's
//!   effect chain, fed the same pieces of at most 32 samples; the tests check that the whole
//!   output agrees across block sizes below −90 dBFS.
//! - **Quality.** Wavetables are mip-mapped (a band-limited level pair crossfaded per half
//!   octave); Analog waves are read from band-limited single-frame tables (square and pulse
//!   as saw differences); the jumps and corners at a hard-sync or warp reset get a polyBLEP
//!   and polyBLAMP; FM, phase warps and hard sync run 2× oversampled at *Quality* and 4× at
//!   *High* (*Eco*: none). Measured: tables and Analog ≥ 60 dB alias SNR to C7, warps ≥ 55 /
//!   65 dB at 2× / 4× to C6 (in the band the decimators pass, to 0.4·rate).
//! - **Safety.** No allocation, lock or I/O in `process`; state is flushed of denormals under
//!   [`NoDenormals`]; filter feedback goes through a soft limiter; a voice that makes a
//!   non-finite sample is dropped; the output passes the suite's [`Guard`].
//!
//! # Not in M1 (designed for)
//!
//! The oscillator mode and filter family picks are the enums later waves extend: Sample,
//! Multisample, Granular, Spectral, Physical, Additive and Shape oscillators, the table
//! editor, the other filter families, the Acid module and voice, Steps, Clips, Chord, Strum,
//! Gesture, Buses A/B (M2); MPE, tuning tables, Layers/Morph, audio Input and note output
//! (M3). The arp here is Vertex's own classic one; the chord and progression engine is
//! Keystone's.
//!
//! # Plugging in
//!
//! Vertex is not yet visible in the studio. Plugging it in needs shared studio code this lane
//! does not own:
//! - **Catalog / registry**: an instrument entry (id `vertex`) built from [`Vertex::new`] with
//!   [`params::params`] as its plugin parameter list, plus the Classic patch's parameters at
//!   ids [`classic::CLASSIC_PARAM_BASE`]` + index` when a channel runs the Classic engine.
//! - **Data swap**: [`crate::processor::Instrument`] has no `swap_data`; the host needs one
//!   (or a typed hook) to call [`Vertex::swap_data`] with a values box, a
//!   [`classic::ClassicPatch`] or a [`classic::ClassicLayer`]. Until then
//!   [`Vertex::set_values`] (between blocks) and `set_plugin_param` work.
//! - **UI**: the face (8 macros and the preset browser with the Start-here tags) and the
//!   editor pages (oscillators, filters, mod sources, matrix, arp, bus).
//! - **Song data / migration**: saving a Vertex channel's values by row id, and the "open a
//!   Synth/Hybrid channel in Vertex" migration that sets Engine = Classic and hands over its
//!   patch and sample layer (which the engine side already loads as a `KeysBank`).
//! - **Playlist**: nothing beyond any instrument channel; per-note tuning from pattern notes
//!   reaches the Full engine (the Classic engine ignores it, as the built-in synth's live
//!   input does).

pub mod arp;
pub mod bus;
pub mod classic;
pub mod filter;
pub mod oscs;
pub mod params;
pub mod presets;
pub mod voice;

#[cfg(test)]
mod tests;

use crate::catalog::ParamDef;
use crate::dsp::shared::modbank::{EnvParams, Lfo};
use crate::dsp::shared::osc::{sine_table, Halfband, SINE_N};
use crate::dsp::shared::wavetable::{factory, Table};
use crate::processor::{FxData, InstEvent, InstMsg, Instrument, NoDenormals, ProcessCtx};

use super::kit::{self, Guard};
use arp::{Arp, ArpOut, ArpSet};
use bus::{Bus, BusMods};
use classic::{Classic, ClassicLayer, ClassicPatch, CLASSIC_PARAM_BASE};
use filter::FiltCfg;
use oscs::{OscCfg, Ramp};
use params::{self as pr, dst, src, COUNT, FADE_VOICES, MAX_VOICES, N_ENV, N_FILT, N_LFO, N_OSC, N_SLOTS};
use voice::{Frame, FrameData, Route, Voice, STEAL_S};

/// Samples per control step.
pub const TICK: usize = 32;
/// Parameter smoothing time.
const SMOOTH_S: f32 = 0.02;
/// A matrix row's amount fades out and in over this when its source or destination changes.
const ROUTE_FADE_S: f32 = 0.01;
/// Engine switch: the old engine fades out over this.
const ENGINE_FADE_S: f32 = 0.03;

const ENGINE_FULL: u8 = 0;
const ENGINE_CLASSIC: u8 = 1;

/// A held host key.
#[derive(Clone, Copy, Debug, Default)]
struct Key {
    down: bool,
    vel: f32,
    id: i32,
    tuning: f32,
}

/// Controllers, smoothed at control rate.
#[derive(Clone, Copy, Debug, Default)]
struct Ctl {
    /// Targets and smoothed values: wheel, CC2, CC4, CC11, CC74.
    t: [f32; 5],
    v: [f32; 5],
    /// Pitch bend 0..1 (0.5 centre).
    bend: f32,
    pedal: bool,
}

pub struct Vertex {
    defs: &'static [ParamDef],
    sr: f32,
    ready: bool,
    values: Box<[f32; COUNT]>,
    sm: Box<[f32; COUNT]>,
    /// Per row: copied, not smoothed (picks, counts); smoothed in the log domain.
    stepped: Box<[bool; COUNT]>,
    logrow: Box<[bool; COUNT]>,
    fd: Box<FrameData>,
    voices: Vec<Voice>,
    tables: &'static [Table],
    hb: Box<Halfband>,
    sine: &'static [f32; SINE_N + 1],
    clock: u64,
    glfo: [Lfo; N_LFO],
    ctl: Ctl,
    keys: [Key; 128],
    /// Mono/legato key stack (keys in press order).
    stack: [(u8, f32, i32, f32); 32],
    nstack: usize,
    last_pitch: Option<f32>,
    age: u64,
    seed: u32,
    alt: bool,
    /// Matrix rows as they sound: the slot's (src, aux, dst, pol) and the faded amount.
    route_key: [(u8, u8, u16, u8); N_SLOTS],
    route_amt: [f32; N_SLOTS],
    bus: Bus,
    trim: Ramp,
    arp: Arp,
    arp_on: bool,
    classic: Classic,
    engine: u8,
    /// The engine fading out after a switch, and its level.
    old_engine: Option<u8>,
    old_g: f32,
    guard: Guard,
    bpm: f64,
}

fn is_log(d: &ParamDef) -> bool {
    d.log && d.min > 0.0
}

impl Default for Vertex {
    fn default() -> Self {
        Self::new()
    }
}

impl Vertex {
    /// A new instance with the default patch (allocates the parameter set; the sound engine is
    /// allocated in `prepare`).
    pub fn new() -> Self {
        let defs = pr::params();
        let values: Box<[f32; COUNT]> = kit::values_box::<COUNT>(defs);
        let mut stepped = Box::new([false; COUNT]);
        let mut logrow = Box::new([false; COUNT]);
        for (i, d) in defs.iter().enumerate() {
            let count_row = i == pr::GLOBAL + pr::g::POLY
                || (pr::OSCS..pr::SUB).contains(&i) && matches!((i - pr::OSCS) % pr::o::LEN, pr::o::UNISON | pr::o::OCT | pr::o::SEMI);
            stepped[i] = d.options.is_some() || count_row;
            logrow[i] = is_log(d);
        }
        Vertex {
            defs,
            sr: 48_000.0,
            ready: false,
            sm: values.clone(),
            values,
            stepped,
            logrow,
            fd: Box::default(),
            voices: Vec::new(),
            tables: &[],
            hb: Box::new(Halfband::new()),
            sine: sine_table(),
            clock: 0,
            glfo: [Lfo::new(0x5EED); N_LFO],
            ctl: Ctl { bend: 0.5, ..Ctl::default() },
            keys: [Key::default(); 128],
            stack: [(0, 0.0, 0, 0.0); 32],
            nstack: 0,
            last_pitch: None,
            age: 0,
            seed: 0x1234_5678,
            alt: false,
            route_key: [(0, 0, 0, 0); N_SLOTS],
            route_amt: [0.0; N_SLOTS],
            bus: Bus::default(),
            trim: Ramp::default(),
            arp: Arp::default(),
            arp_on: false,
            classic: Classic::new(0x7E47E3),
            engine: ENGINE_FULL,
            old_engine: None,
            old_g: 0.0,
            guard: Guard::default(),
            bpm: 120.0,
        }
    }

    /// The parameter table.
    pub fn params() -> &'static [ParamDef] {
        pr::params()
    }

    /// The current values (targets).
    pub fn values(&self) -> &[f32] {
        &self.values[..]
    }

    /// A whole value set (row order), sanitized. Off the audio thread, or between blocks.
    pub fn set_values(&mut self, v: &[f32]) {
        let n = v.len().min(COUNT);
        self.values[..n].copy_from_slice(&v[..n]);
        kit::sanitize(self.defs, &mut self.values[..]);
    }

    /// The Classic engine's patch and sample layer, before `prepare` (or between blocks).
    pub fn set_classic(&mut self, patch: crate::poly::Patch, keys: Option<std::sync::Arc<crate::keys::KeysBank>>) {
        self.classic.set(patch, keys);
    }

    /// The channel this instance plays on (the Classic engine seeds from it, as the built-in
    /// synth does). Before `prepare`.
    pub fn set_channel(&mut self, chan: crate::model::Id) {
        self.classic.set_chan(chan);
    }

    /// Takes a values box (`[f32; COUNT]`), a [`ClassicPatch`] or a [`ClassicLayer`]; returns
    /// what it replaced (to drop off the audio thread), or `data` itself when it is none of
    /// these. Move only.
    pub fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        let (changed, back) = kit::swap_values::<COUNT>(&mut self.values, data);
        if changed {
            kit::sanitize(self.defs, &mut self.values[..]);
            return back;
        }
        let data = back?;
        let data = match data.downcast::<ClassicPatch>() {
            Ok(p) => return Some(self.classic.swap_patch(p)),
            Err(d) => d,
        };
        match data.downcast::<ClassicLayer>() {
            Ok(l) => Some(self.classic.swap_layer(l)),
            Err(d) => Some(d),
        }
    }

    /// Voices sounding in the Full engine (tests, meters).
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.on).count()
    }

    /// Faults the guard has caught (tests).
    pub fn faults(&self) -> u32 {
        self.guard.faults
    }

    // ------------------------------------------------------------------ control

    /// Smooths the parameters by `n` samples' worth.
    fn smooth(&mut self, n: usize) {
        let k = 1.0 - (-(n as f32) / (SMOOTH_S * self.sr)).exp();
        for i in 0..COUNT {
            let t = self.values[i];
            let v = self.sm[i];
            if v == t {
                continue;
            }
            if self.stepped[i] {
                self.sm[i] = t;
            } else if self.logrow[i] && v > 0.0 && t > 0.0 {
                let x = v.ln() + (t.ln() - v.ln()) * k;
                self.sm[i] = if (x - t.ln()).abs() < 1e-5 { t } else { x.exp() };
            } else {
                let x = v + (t - v) * k;
                self.sm[i] = if (x - t).abs() < 1e-6 * (1.0 + t.abs()) { t } else { x };
            }
        }
        let kc = 1.0 - (-(n as f32) / (0.01 * self.sr)).exp();
        for i in 0..5 {
            self.ctl.v[i] += (self.ctl.t[i] - self.ctl.v[i]) * kc;
        }
    }

    /// Derives this step's [`FrameData`] from the smoothed values (`n`: samples since the
    /// last step, for the global LFOs and the matrix fades).
    fn derive(&mut self, n: usize) {
        let p = &self.sm[..];
        let sr = self.sr;
        let fd = &mut *self.fd;
        fd.sr = sr;
        let ms = |v: f32| v * 0.001 * sr;
        for (i, env) in fd.env.iter_mut().enumerate().take(N_ENV + 1) {
            let b = pr::env(i);
            *env = EnvParams {
                delay: ms(p[b + pr::e::DELAY]),
                attack: ms(p[b + pr::e::ATTACK]),
                hold: ms(p[b + pr::e::HOLD]),
                decay: ms(p[b + pr::e::DECAY]),
                sustain: p[b + pr::e::SUSTAIN] * 0.01,
                release: ms(p[b + pr::e::RELEASE]),
                a_curve: p[b + pr::e::A_CURVE] * 0.01,
                d_curve: p[b + pr::e::D_CURVE] * 0.01,
                r_curve: p[b + pr::e::R_CURVE] * 0.01,
            };
        }
        let beat_hz = self.bpm.clamp(20.0, 999.0) as f32 / 60.0;
        for i in 0..N_LFO {
            let b = pr::lfo(i);
            let sync = kit::choice(p[b + pr::l::SYNC], pr::LFO_SYNC_BEATS.len());
            fd.lfo_hz[i] = if sync == 0 { p[b + pr::l::RATE] } else { beat_hz / pr::LFO_SYNC_BEATS[sync] };
            fd.lfo_shape[i] = p[b + pr::l::SHAPE] as u8;
            fd.lfo_mode[i] = p[b + pr::l::MODE] as u8;
            fd.lfo_phase[i] = p[b + pr::l::PHASE] / 360.0;
            fd.lfo_fade[i] = ms(p[b + pr::l::FADE]);
            fd.lfo_smooth[i] = p[b + pr::l::SMOOTH] * 0.01;
        }
        // instrument-wide sources
        let g = &mut fd.glob;
        *g = [0.0; src::COUNT];
        for i in 0..8 {
            g[src::MACRO1 + i] = p[pr::FACE + i] * 0.01;
            g[src::MACRO1 + 8 + i] = p[pr::GLOBAL + pr::g::MACRO9 + i] * 0.01;
        }
        g[src::WHEEL] = self.ctl.v[0];
        g[src::CC2] = self.ctl.v[1];
        g[src::CC4] = self.ctl.v[2];
        g[src::CC11] = self.ctl.v[3];
        g[src::CC74] = self.ctl.v[4];
        let bend = (self.ctl.bend - 0.5) * 2.0;
        g[src::BEND] = bend;
        for i in 0..N_LFO {
            if fd.lfo_mode[i] == 0 {
                g[src::LFO1 + i] = self.glfo[i].advance(n as u32, fd.lfo_hz[i], sr, fd.lfo_shape[i], false, fd.lfo_smooth[i]);
            }
        }
        fd.bend = if bend >= 0.0 { bend * p[pr::GLOBAL + pr::g::BEND_UP] } else { bend * p[pr::GLOBAL + pr::g::BEND_DOWN] };
        // the matrix: rows fade out and back in when their source or destination changes
        let step = n as f32 / (ROUTE_FADE_S * sr);
        let mut nr = 0;
        let mut env_used = 0u8;
        let mut lfo_used = 0u16;
        let mut sync_mod = [false; N_OSC];
        for i in 0..N_SLOTS {
            let b = pr::slot(i);
            let key = (p[b + pr::m::SRC] as u8, p[b + pr::m::AUX] as u8, p[b + pr::m::DST] as u16, p[b + pr::m::POL] as u8);
            let amt = p[b + pr::m::AMT] * 0.01;
            let cur = &mut self.route_amt[i];
            if key != self.route_key[i] {
                *cur = if *cur > 0.0 { (*cur - step).max(0.0) } else { (*cur + step).min(0.0) };
                if *cur == 0.0 {
                    self.route_key[i] = key;
                }
            } else {
                *cur = if amt > *cur { (*cur + step).min(amt) } else { (*cur - step).max(amt) };
            }
            let (s, a, d, pol) = self.route_key[i];
            if s == 0 || d == 0 || *cur == 0.0 || s as usize >= src::COUNT || d as usize >= dst::COUNT || a as usize >= src::COUNT {
                continue;
            }
            fd.routes[nr] = Route { src: s, aux: a, dst: d, pol, amt: *cur };
            nr += 1;
            for x in [s as usize, a as usize] {
                if (src::ENV1..src::ENV1 + N_ENV).contains(&x) {
                    env_used |= 1 << (x - src::ENV1);
                }
                if (src::LFO1..src::LFO1 + N_LFO).contains(&x) {
                    lfo_used |= 1 << (x - src::LFO1);
                }
            }
            let d = d as usize;
            if d >= dst::OSC && (d - dst::OSC) % dst::O_LEN == dst::O_SYNC {
                sync_mod[(d - dst::OSC) / dst::O_LEN] = true;
            }
        }
        fd.nroutes = nr;
        fd.env_used = env_used;
        fd.lfo_used = lfo_used;
        // discrete settings
        let quality = p[pr::GLOBAL + pr::g::QUALITY] as u8;
        for i in 0..N_OSC {
            let b = pr::osc(i);
            let mut c = OscCfg {
                on: p[b + pr::o::ON] >= 0.5,
                mode: p[b + pr::o::MODE] as u8,
                uni: p[b + pr::o::UNISON].round().clamp(1.0, pr::MAX_UNISON as f32) as u8,
                umode: p[b + pr::o::UMODE] as u8,
                table: p[b + pr::o::TABLE] as u8,
                stepped: p[b + pr::o::INTERP] >= 0.5,
                w1: p[b + pr::o::W1] as u8,
                w2: p[b + pr::o::W2] as u8,
                msrc: p[b + pr::o::MOD_SRC] as u8,
                wave: p[b + pr::o::WAVE] as u8,
                alg: p[b + pr::o::ALG] as u8,
                os: 1,
            };
            let wants = c.wants_os(p[b + pr::o::SYNC] > 1.0 || sync_mod[i]);
            c.os = match (quality, wants) {
                (2, true) => 4,
                (1, true) => 2,
                _ => 1,
            };
            fd.osc[i] = c;
        }
        for (i, filt) in fd.filt.iter_mut().enumerate().take(N_FILT) {
            let b = pr::filt(i);
            *filt = FiltCfg {
                on: p[b + pr::f::ON] >= 0.5,
                family: p[b + pr::f::FAMILY] as u8,
                ctype: p[b + pr::f::CTYPE] as u8,
                slope: p[b + pr::f::SLOPE] as u8,
                model: p[b + pr::f::MODEL] as u8,
                amode: p[b + pr::f::AMODE] as u8,
                scream: p[b + pr::f::SCREAM] >= 0.5,
            };
        }
        fd.sub = (p[pr::SUB + pr::s::ON] >= 0.5, p[pr::SUB + pr::s::WAVE] as u8, p[pr::SUB + pr::s::OCT] as u8);
        fd.noise = (p[pr::NOISE + pr::n::ON] >= 0.5, p[pr::NOISE + pr::n::TYPE] as u8);
    }

    /// One control step at the current clock (a multiple of [`TICK`]).
    fn tick(&mut self, n: usize) {
        self.smooth(n);
        self.derive(n);
        let fr = Frame { p: &self.sm[..], d: &self.fd, tables: self.tables };
        let mut newest: Option<(usize, u64)> = None;
        for (i, v) in self.voices.iter_mut().enumerate() {
            if !v.on {
                continue;
            }
            let dn = (self.clock - v.last) as u32;
            v.last = self.clock;
            v.control(&fr, dn, TICK as u32, false);
            if v.on && v.fade_step == 0.0 && newest.is_none_or(|(_, a)| a < v.age) {
                newest = Some((i, v.age));
            }
        }
        // instrument-wide destinations, from the newest voice's sources (or the global ones)
        let srcs = newest.map_or(&self.fd.glob, |(i, _)| &self.voices[i].srcs);
        let mut d = [0f32; 6];
        for r in &self.fd.routes[..self.fd.nroutes] {
            let di = r.dst as usize;
            if !pr::dst_global(di) {
                continue;
            }
            let si = r.src as usize;
            let mut v = srcs[si];
            match r.pol {
                1 if !pr::src_bipolar(si) => v = 2.0 * v - 1.0,
                2 if pr::src_bipolar(si) => v = 0.5 * v + 0.5,
                _ => {}
            }
            if r.aux != 0 {
                v *= srcs[r.aux as usize];
            }
            d[di - dst::BUS_DRIVE] += r.amt * v;
        }
        let mods = BusMods { drive: d[0], dim: d[1], chorus: d[2], delay: d[3], reverb: d[4], width: d[5] };
        self.bus.set(&self.sm[..], &mods, TICK as u32);
        self.trim.to(crate::dsp::db_to_gain(self.sm[pr::GLOBAL + pr::g::TRIM]), TICK as u32, false);
    }

    // ------------------------------------------------------------------ notes (Full engine)

    fn next_seed(&mut self) -> u32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.seed
    }

    /// A free voice slot, stealing if the voice limit is reached.
    fn alloc(&mut self) -> usize {
        let limit = (self.sm[pr::GLOBAL + pr::g::POLY].round() as usize).clamp(1, MAX_VOICES);
        let fade_step = 1.0 / (STEAL_S * self.sr);
        let live = self.voices.iter().filter(|v| v.on && v.fade_step == 0.0).count();
        if live >= limit {
            let quietest = self.sm[pr::GLOBAL + pr::g::STEAL] >= 0.5;
            let pick = self
                .voices
                .iter()
                .enumerate()
                .filter(|(_, v)| v.on && v.fade_step == 0.0)
                .min_by(|(_, a), (_, b)| {
                    let ka = if quietest { a.level() } else { a.age as f32 };
                    let kb = if quietest { b.level() } else { b.age as f32 };
                    (!a.released()).cmp(&!b.released()).then(ka.total_cmp(&kb))
                })
                .map(|(i, _)| i);
            if let Some(i) = pick {
                self.voices[i].fade_step = fade_step;
            }
        }
        if let Some(i) = self.voices.iter().position(|v| !v.on) {
            return i;
        }
        // every slot busy: cut the fading voice furthest gone (or the oldest)
        let i = match self.voices.iter().enumerate().filter(|(_, v)| v.fade_step > 0.0).min_by(|(_, a), (_, b)| a.fade.total_cmp(&b.fade)) {
            Some((i, _)) => i,
            None => self.voices.iter().enumerate().min_by_key(|(_, v)| v.age).map_or(0, |(i, _)| i),
        };
        self.voices[i].on = false;
        i
    }

    fn glide_on(&self, overlapping: bool) -> bool {
        self.sm[pr::GLOBAL + pr::g::GLIDE] > 0.0 && (self.sm[pr::GLOBAL + pr::g::GLIDE_MODE] < 0.5 || overlapping)
    }

    /// Starts a Full-engine note.
    fn voice_on(&mut self, key: u8, vel: f32, id: i32, tuning: f32) {
        let voicing = self.sm[pr::GLOBAL + pr::g::VOICING] as u8;
        let to_tick = (TICK - (self.clock as usize % TICK)) as u32;
        let seed = self.next_seed();
        self.alt = !self.alt;
        let alt = if self.alt { 1.0 } else { 0.0 };
        self.age += 1;
        if voicing == 0 {
            let overlapping = self.voices.iter().any(|v| v.on && v.held && v.fade_step == 0.0);
            let from = if self.glide_on(overlapping) { self.last_pitch } else { None };
            let i = self.alloc();
            let fr = Frame { p: &self.sm[..], d: &self.fd, tables: self.tables };
            let v = &mut self.voices[i];
            v.start(&fr, key, vel, id, tuning, self.age, seed, from, alt);
            v.last = self.clock;
            v.control(&fr, 0, to_tick, true);
            self.last_pitch = Some(v.goal());
            return;
        }
        // mono / legato
        if self.nstack == self.stack.len() {
            self.stack.copy_within(1.., 0);
            self.nstack -= 1;
        }
        self.stack[self.nstack] = (key, vel, id, tuning);
        self.nstack += 1;
        let lead = self.voices.iter().position(|v| v.on && v.fade_step == 0.0);
        let overlapping = lead.is_some_and(|i| self.voices[i].held);
        let glide = self.glide_on(overlapping);
        match lead {
            Some(i) if overlapping && voicing == 2 => {
                self.voices[i].retarget(key, id, tuning, glide);
                self.last_pitch = Some(self.voices[i].goal());
            }
            Some(i) => {
                let from = if glide { Some(self.voices[i].pitch()) } else { None };
                let fr = Frame { p: &self.sm[..], d: &self.fd, tables: self.tables };
                let v = &mut self.voices[i];
                v.retrigger(key, vel, id, tuning, from, &fr, seed);
                v.age = self.age;
                self.last_pitch = Some(v.goal());
            }
            None => {
                let from = if glide { self.last_pitch } else { None };
                let i = self.alloc();
                let fr = Frame { p: &self.sm[..], d: &self.fd, tables: self.tables };
                let v = &mut self.voices[i];
                v.start(&fr, key, vel, id, tuning, self.age, seed, from, alt);
                v.last = self.clock;
                v.control(&fr, 0, to_tick, true);
                self.last_pitch = Some(v.goal());
            }
        }
    }

    fn voice_off(&mut self, key: u8, id: i32) {
        let voicing = self.sm[pr::GLOBAL + pr::g::VOICING] as u8;
        let pedal = self.ctl.pedal;
        if voicing == 0 {
            for v in self.voices.iter_mut().filter(|v| v.on && v.held && !v.sustained && v.key == key && v.id == id) {
                if pedal {
                    v.sustained = true;
                } else {
                    v.release();
                }
            }
            return;
        }
        let Some(pos) = self.stack[..self.nstack].iter().position(|s| s.0 == key && s.2 == id) else { return };
        self.stack.copy_within(pos + 1..self.nstack, pos);
        self.nstack -= 1;
        let Some(i) = self.voices.iter().position(|v| v.on && v.fade_step == 0.0 && v.held && !v.sustained) else { return };
        if self.voices[i].key != key || self.voices[i].id != id {
            return;
        }
        if self.nstack > 0 {
            let (k, _, nid, t) = self.stack[self.nstack - 1];
            let glide = self.sm[pr::GLOBAL + pr::g::GLIDE] > 0.0;
            self.voices[i].retarget(k, nid, t, glide);
            self.last_pitch = Some(self.voices[i].goal());
        } else if pedal {
            self.voices[i].sustained = true;
        } else {
            self.voices[i].release();
        }
    }

    fn pedal(&mut self, down: bool) {
        self.ctl.pedal = down;
        if !down {
            for v in self.voices.iter_mut().filter(|v| v.on && v.sustained) {
                v.release();
            }
        }
    }

    fn release_all_voices(&mut self) {
        for v in self.voices.iter_mut().filter(|v| v.on && v.held) {
            v.release();
        }
        self.nstack = 0;
    }

    fn arp_set(&self) -> ArpSet {
        let p = &self.sm;
        ArpSet::new(
            p[pr::ARP + pr::a::MODE] as u8,
            p[pr::ARP + pr::a::RATE] as usize,
            p[pr::ARP + pr::a::OCT] as u8 + 1,
            p[pr::ARP + pr::a::GATE] * 0.01,
            p[pr::ARP + pr::a::SWING] * 0.01,
            self.bpm,
            self.sr,
        )
    }

    fn arp_out(&mut self, o: ArpOut) {
        match o {
            ArpOut::On { key, vel, tuning, id } => self.voice_on(key, vel, id, tuning),
            ArpOut::Off { key, id } => self.voice_off(key, id),
        }
    }

    /// The arp turned on or off: the held keys move over.
    fn arp_switch(&mut self, on: bool) {
        self.arp_on = on;
        if on {
            self.release_all_voices();
            for k in 0..128 {
                let h = self.keys[k];
                if h.down {
                    self.arp.key_down(k as u8, h.vel, h.tuning);
                }
            }
        } else {
            if let Some(o) = self.arp.stop() {
                self.arp_out(o);
            }
            for k in 0..128 {
                let h = self.keys[k];
                if h.down {
                    self.voice_on(k as u8, h.vel, h.id, h.tuning);
                }
            }
        }
    }

    /// A host message for the Full engine.
    fn full_msg(&mut self, msg: &InstMsg) {
        match *msg {
            InstMsg::NoteOn { key, vel, id, tuning } => {
                let key = key & 127;
                let tuning = if tuning.is_finite() { tuning.clamp(-1200.0, 1200.0) } else { 0.0 };
                if self.arp_on {
                    self.arp.key_down(key, vel, tuning);
                } else {
                    self.voice_on(key, vel, id, tuning);
                }
            }
            InstMsg::NoteOff { key, id } => {
                if self.arp_on {
                    self.arp.key_up(key & 127);
                } else {
                    self.voice_off(key & 127, id);
                }
            }
            InstMsg::Control { cc, value } => match cc {
                64 => self.pedal(value >= 0.5),
                120 | 123 => {
                    self.release_all_voices();
                    self.arp.clear();
                }
                _ => {}
            },
            InstMsg::Bend(_) => {}
        }
    }

    /// Bookkeeping every message gets, whatever the engine.
    fn track(&mut self, msg: &InstMsg) {
        match *msg {
            InstMsg::NoteOn { key, vel, id, tuning } => {
                self.keys[key as usize & 127] = Key { down: true, vel, id, tuning: if tuning.is_finite() { tuning } else { 0.0 } };
            }
            InstMsg::NoteOff { key, id } => {
                let k = &mut self.keys[key as usize & 127];
                if k.id == id {
                    k.down = false;
                }
            }
            InstMsg::Control { cc, value } => {
                let v = if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };
                match cc {
                    1 => self.ctl.t[0] = v,
                    2 => self.ctl.t[1] = v,
                    4 => self.ctl.t[2] = v,
                    11 => self.ctl.t[3] = v,
                    74 => self.ctl.t[4] = v,
                    120 | 123 => self.keys = [Key::default(); 128],
                    _ => {}
                }
            }
            InstMsg::Bend(v) => self.ctl.bend = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.5 },
        }
    }

    fn handle(&mut self, msg: &InstMsg) {
        let msg = match *msg {
            InstMsg::NoteOn { key, vel, id, .. } if vel <= 0.0 || !vel.is_finite() => InstMsg::NoteOff { key, id },
            m => m,
        };
        self.track(&msg);
        if self.engine == ENGINE_CLASSIC {
            self.classic.handle(&msg);
        } else {
            self.full_msg(&msg);
        }
    }

    /// The engine row changed: start the switch.
    fn switch_engine(&mut self, to: u8) {
        if to == self.engine {
            return;
        }
        let from = self.engine;
        self.engine = to;
        self.old_engine = Some(from);
        self.old_g = 1.0;
        if from == ENGINE_CLASSIC {
            self.classic.release_all();
            // the Full engine starts from the current values at once
            self.sm.copy_from_slice(&self.values[..]);
            self.derive(0);
            self.arp_on = self.sm[pr::ARP + pr::a::MODE] >= 0.5;
            self.arp.clear();
            let keys = self.keys;
            for (k, h) in keys.iter().enumerate() {
                if h.down {
                    if self.arp_on {
                        self.arp.key_down(k as u8, h.vel, h.tuning);
                    } else {
                        self.voice_on(k as u8, h.vel, h.id, h.tuning);
                    }
                }
            }
        } else {
            self.release_all_voices();
            if let Some(o) = self.arp.stop() {
                self.arp_out(o);
            }
            let keys = self.keys;
            for (k, h) in keys.iter().enumerate() {
                if h.down {
                    self.classic.handle(&InstMsg::NoteOn { key: k as u8, vel: h.vel, id: h.id, tuning: h.tuning });
                }
            }
            self.classic.handle(&InstMsg::Bend(self.ctl.bend));
            self.classic.handle(&InstMsg::Control { cc: 1, value: self.ctl.t[0] });
        }
    }

    /// Renders the Full engine (voices, then trim, bus and width), added into `l`/`r` (at
    /// most one control step).
    fn render_full(&mut self, l: &mut [f32], r: &mut [f32], bpm: f64) {
        let n = l.len();
        debug_assert!(n <= TICK);
        let mut sl = [0f32; TICK];
        let mut sr_ = [0f32; TICK];
        let mut scratch = [0f32; 2 * TICK];
        for v in self.voices.iter_mut() {
            if v.on {
                v.render(self.tables, &self.hb, self.sine, self.sr, &mut sl[..n], &mut sr_[..n], &mut scratch);
            }
        }
        for i in 0..n {
            let t = self.trim.step();
            sl[i] *= t;
            sr_[i] *= t;
        }
        let on = self.sm[pr::BUS + pr::b::ON] >= 0.5;
        self.bus.process(&mut sl[..n], &mut sr_[..n], on, bpm);
        for i in 0..n {
            l[i] += sl[i];
            r[i] += sr_[i];
        }
    }
}

impl Instrument for Vertex {
    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        let _ = max_block;
        self.sr = sample_rate.clamp(8_000.0, 384_000.0);
        self.tables = factory();
        self.sine = sine_table();
        self.voices = vec![Voice::default(); MAX_VOICES + FADE_VOICES];
        self.sm.copy_from_slice(&self.values[..]);
        for i in 0..N_SLOTS {
            let b = pr::slot(i);
            let p = &self.sm;
            self.route_key[i] = (p[b + pr::m::SRC] as u8, p[b + pr::m::AUX] as u8, p[b + pr::m::DST] as u16, p[b + pr::m::POL] as u8);
            self.route_amt[i] = p[b + pr::m::AMT] * 0.01;
        }
        self.clock = 0;
        let phases: [f32; N_LFO] = std::array::from_fn(|i| self.sm[pr::lfo(i) + pr::l::PHASE] / 360.0);
        self.glfo = std::array::from_fn(|i| {
            let mut l = Lfo::new(0x5EED_0000 ^ i as u32);
            l.reset(phases[i]);
            l
        });
        self.ctl = Ctl { bend: 0.5, ..Ctl::default() };
        self.derive(0);
        self.bus.prepare(self.sr, TICK, &self.sm[..]);
        self.bus.set(&self.sm[..], &BusMods::default(), 1);
        self.trim = Ramp { v: crate::dsp::db_to_gain(self.sm[pr::GLOBAL + pr::g::TRIM]), d: 0.0 };
        self.classic.prepare(self.sr);
        self.engine = if self.sm[pr::GLOBAL + pr::g::ENGINE] >= 0.5 { ENGINE_CLASSIC } else { ENGINE_FULL };
        self.old_engine = None;
        self.arp = Arp::default();
        self.arp_on = self.sm[pr::ARP + pr::a::MODE] >= 0.5;
        self.keys = [Key::default(); 128];
        self.nstack = 0;
        self.last_pitch = None;
        self.ready = true;
    }

    fn process(&mut self, events: &[InstEvent], l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        let _nd = NoDenormals::new();
        l.fill(0.0);
        r.fill(0.0);
        if !self.ready {
            return;
        }
        let n = l.len().min(r.len());
        self.bpm = if ctx.bpm.is_finite() && ctx.bpm > 0.0 { ctx.bpm } else { 120.0 };
        let bpm = self.bpm;
        let want = if self.values[pr::GLOBAL + pr::g::ENGINE] >= 0.5 { ENGINE_CLASSIC } else { ENGINE_FULL };
        if want != self.engine {
            self.switch_engine(want);
        }
        // Classic alone: exactly as the built-in synth is driven
        if self.engine == ENGINE_CLASSIC && self.old_engine.is_none() {
            for e in events {
                let msg = match e.msg {
                    InstMsg::NoteOn { key, id, vel, .. } if vel <= 0.0 || !vel.is_finite() => InstMsg::NoteOff { key, id },
                    m => m,
                };
                self.track(&msg);
            }
            self.classic.process(events, &mut l[..n], &mut r[..n], bpm);
            // the control clock keeps time, so a switch back lands on the grid
            let t0 = self.clock;
            self.clock += n as u64;
            let ticks = (self.clock / TICK as u64) - (t0 / TICK as u64);
            if ticks > 0 {
                self.smooth(ticks as usize * TICK);
            }
            for v in self.voices.iter_mut() {
                v.last = self.clock;
            }
            if self.guard.process(&mut l[..n], &mut r[..n]) == kit::GuardResult::Fault {
                self.classic.silence();
            }
            return;
        }
        let arp_want = self.values[pr::ARP + pr::a::MODE] >= 0.5;
        let mut at = 0;
        let mut k = 0;
        while at < n {
            while k < events.len() && (events[k].offset as usize) <= at {
                let m = events[k].msg;
                self.handle(&m);
                k += 1;
            }
            if self.clock.is_multiple_of(TICK as u64) {
                self.tick(TICK);
                if self.engine == ENGINE_FULL && arp_want != self.arp_on {
                    self.arp_switch(arp_want);
                }
            }
            if self.engine == ENGINE_FULL && self.arp.running {
                let set = self.arp_set();
                while let Some(o) = self.arp.poll(&set) {
                    self.arp_out(o);
                }
            }
            let to_tick = TICK - (self.clock as usize % TICK);
            let mut end = (at + to_tick).min(n);
            if let Some(e) = events.get(k) {
                end = end.min((e.offset as usize).max(at + 1));
            }
            if self.engine == ENGINE_FULL {
                if let Some(u) = self.arp.until_next() {
                    end = end.min(at + u as usize);
                }
            }
            let m = end - at;
            match self.old_engine {
                None => self.render_full(&mut l[at..end], &mut r[at..end], bpm),
                Some(old) => {
                    let step = 1.0 / (ENGINE_FADE_S * self.sr);
                    let mut ol = [0f32; TICK];
                    let mut or = [0f32; TICK];
                    if old == ENGINE_CLASSIC {
                        self.classic.render(&mut ol[..m], &mut or[..m], bpm);
                        self.render_full(&mut l[at..end], &mut r[at..end], bpm);
                    } else {
                        self.render_full(&mut ol[..m], &mut or[..m], bpm);
                        self.classic.render(&mut l[at..end], &mut r[at..end], bpm);
                    }
                    let mut g = self.old_g;
                    for i in 0..m {
                        g = (g - step).max(0.0);
                        l[at + i] += ol[i] * g;
                        r[at + i] += or[i] * g;
                    }
                    self.old_g = g;
                    if g == 0.0 {
                        self.old_engine = None;
                        if old == ENGINE_CLASSIC {
                            self.classic.silence();
                        } else {
                            for v in self.voices.iter_mut() {
                                v.on = false;
                            }
                            self.bus.reset();
                        }
                    }
                }
            }
            self.arp.advance(m as u32);
            self.clock += m as u64;
            at = end;
        }
        // offsets are < len by contract; anything past it still counts
        while k < events.len() {
            let m = events[k].msg;
            self.handle(&m);
            k += 1;
        }
        if self.guard.process(&mut l[..n], &mut r[..n]) == kit::GuardResult::Fault {
            for v in self.voices.iter_mut() {
                v.on = false;
            }
            self.bus.reset();
            self.classic.silence();
        }
    }

    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        Vertex::swap_data(self, data)
    }

    fn set_plugin_param(&mut self, param_id: u32, normalized: f32) {
        if param_id >= CLASSIC_PARAM_BASE {
            self.classic.set_param((param_id - CLASSIC_PARAM_BASE) as usize, normalized);
            return;
        }
        let i = param_id as usize;
        if let Some(d) = self.defs.get(i) {
            self.values[i] = kit::sanitize_one(d, kit::from_normalized(d, normalized));
        }
    }
}
