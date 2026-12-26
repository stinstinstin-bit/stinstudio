//! Grove: warm organic layers, morphs and audio textures (design:
//! `stinstudio-suite/grove.md`). An instrument (Layers, Morph) and an effect (Audio in) on
//! one Field.
//!
//! ```text
//! Layers:   Layer A–D (Found | Live | Synth | Sample) → Sample or Grains play → tilt → level·pan·vel
//!           × Field gains → Filter 1 / Filter 2 (series | parallel) → amp env → tone tilt → pan
//!           sum → Haze (Forge Wear) → Swell (Expanse wet) → Pump → Drift width → trim → limiter → guard
//! Morph:    four Layers snapshots; the Field interpolates every setting between them
//! Audio in: input → Classic (Bloom, untouched) | Shared: [Grains | Resonate | Shimmer | Through]
//!           × Field gains → tone, filter 1, Pulse, leveler → Haze → Swell → Pump (wet only) → Drift → mix
//! ```
//!
//! # How it runs
//!
//! - **One table** ([`params::table`]): the face's 8 controls first (Field X, Field Y, Tone,
//!   Shape, Haze, Swell, Pump, Drift), then the globals, then 29 rows per layer. Values arrive
//!   by [`Grove::swap_data`] (`Box<[f32; COUNT]>`), [`Grove::set_values`] or
//!   [`Grove::set_plugin_param`]. The same `swap_data` takes a [`morph::MorphSet`] (Morph
//!   mode's snapshots), a [`GroveSamples`] (Sample layers' recordings), a [`GrovePath`] (a drawn
//!   Field path) and hands the old box back to be dropped off the audio thread.
//! - **Control rate.** Every [`CTL`] frames of absolute time the values are smoothed (20 ms),
//!   Morph is applied, and every voice computes its gains, pitches and filter coefficients;
//!   gains ramp per sample between steps. Events land on their exact frame. Path and steps
//!   follow the song's beat. So the output does not depend on the host's block size (to float
//!   rounding in the beat; the tests hold every split within −100 dB of a 16-frame render).
//! - **Discrete changes** (a layer's type, source, play mode, wave, filter route …) dip that
//!   layer 15 ms down, switch, and come back up: no clicks, and Morph's source swaps at a corner
//!   crossing are this dip. Mode changes hand over over 30 ms.
//! - **Voices**: 16 plus 4 fade slots; a stolen voice fades over 5 ms. A layer that stays
//!   silent 50 ms stops computing. Found sources render once per process (see [`found`]);
//!   Live layers' resonators, grain pools, Expanse, Forge and Bloom are built in `prepare`,
//!   sized for the rate. `process` never allocates, locks or waits.
//! - **Safety**: denormals flushed (filters, tilts, and [`NoDenormals`] around `process`), a
//!   broken voice is dropped, the instrument passes a peak limiter at −1.4 dBFS, Audio in a soft
//!   safety above −1 dBFS, both then the suite's [`Guard`] (a fault resets the state).
//!
//! # Overlaps (what Grove uses but does not own)
//!
//! - Swell and the Shimmer corner run an embedded **Expanse**; Haze runs an embedded
//!   **Forge** (Wear); Pump reads `dsp/pump.rs`'s curves; Drift's pitch wander in Audio in uses
//!   the suite's one shifter (`shared/pitch`). Drift's width is a light private chorus
//!   ([`macros::Chorus`]) standing in for **Gyre**, another lane: swap it at plug-in time.
//! - Sample playback goes through [`sampler::LayerSampler`]; **Chop**'s voice core implements it
//!   at plug-in time (Loop play, Multi, import, root and loop detection are Chop's).
//! - Granular playback is the shared grain engine (`shared/grain.rs`, Vertex's lane), extended
//!   here with pitch steps and a ring mode (both off by default, Vertex unchanged).
//! - Arpeggios and chords are **Keystone**'s, in front of the channel. No chord engine here.
//!
//! # Plugging in
//!
//! - **Catalog and registry**: a `grove` channel kind (Layers, Morph) and an `FxKind::Grove`
//!   insert (Audio in only); presets from [`presets::PRESETS`]; "Bloom" in the browser opens
//!   Grove in Audio in.
//! - **Project migration**: a saved `FxKind::Bloom` opens as Grove, mode Audio in, engine
//!   Classic, its parameter block handed to [`Grove::set_classic_bloom`] unchanged; Bloom's
//!   presets appear under their old names the same way. Hybrid channels stay Hybrid; "Open as
//!   Grove" (copying a Hybrid into Layers) needs the channel model.
//! - **Song data**: the song's key and scale into the `song_key` / `song_scale` rows; Pump's
//!   kick from Pulse's `NoteTaps` (Pump follows the beat grid until then).
//! - **Audio in on a channel** needs the `Sidechain to →` feed: the engine calls the
//!   [`Processor`] side with that audio.
//! - **Sources**: Sample layers' recordings arrive as [`GroveSamples`] (Chop import, Capture
//!   from a clip, Record); **Grow from audio** (root, tempo and loop detection on a worker, then
//!   four layers and their Variations) needs Chop's detection; the optional CC0 pack download.
//! - **UI**: the Terrarium face, deep pages, the Variations buttons (they load
//!   [`morph::variation`] sets), Roll's undo (the browser keeps the old set), drawing a Path
//!   into a [`GrovePath`].

pub mod audio_in;
pub mod found;
pub mod macros;
pub mod morph;
pub mod params;
pub mod presets;
pub mod sampler;
pub mod voice;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use crate::processor::{FxData, InstEvent, InstMsg, Instrument, NoDenormals, ParamBlock, ProcessCtx, Processor};
use crate::resonator::Params as LiveParams;

use super::super::shared::modbank::{EnvParams, Lfo};
use super::kit::{self, choice, from_normalized, sanitize, sanitize_one, Guard, GuardResult};
use audio_in::{AudioIn, InCtl};
use found::SourceBuf;
use macros::{pump_gain, pump_tables, Chorus, Haze, Swell};
use morph::MorphSet;
use params::{l, r, table, COUNT, KIND_FOUND, KIND_SAMPLE, L, LAYERS, MODE_AUDIO_IN, MODE_MORPH, NG, NL, R};
use voice::{field_gains, Ctl, LayerCtl, Voice};

/// Control period (frames of absolute time).
pub const CTL: usize = 32;
const SMOOTH_MS: f32 = 20.0;
pub const POLY: usize = 16;
pub const MAX_VOICES: usize = POLY + 4;
/// A layer's switch dip, each way (s).
const DIP_S: f32 = 0.015;
/// Mode and engine handovers (s).
const XF_S: f32 = 0.03;
/// The voice sum's headroom.
const VOICE_GAIN: f32 = 0.7;
/// The instrument's limiter ceiling (linear, −1.4 dBFS) and release (s).
const LIM_CEIL: f32 = 0.85;
const LIM_REL_S: f32 = 0.15;
const SAFE: f32 = 0.891;

/// The Sample layers' recordings (`swap_data`).
#[derive(Clone, Debug, Default)]
pub struct GroveSamples {
    pub layers: [Option<Arc<SourceBuf>>; LAYERS],
}

/// A drawn Field path: `len` points (x, y in 0..1) spread evenly over the Path length, looped
/// (`swap_data`).
#[derive(Clone, Copy, Debug)]
pub struct GrovePath {
    pub points: [(f32, f32); 64],
    pub len: usize,
}

/// One layer's discrete settings in use.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
struct Switches {
    kind: u8,
    src: u8,
    play: u8,
    rev: bool,
    looped: bool,
    route: u8,
    exc: u8,
    wave: u8,
    voices: u8,
    gwin: u8,
    freeze: bool,
}

fn switches(v: &[f32], k: usize) -> Switches {
    let c = |row: L, n: usize| choice(v[l(k, row)], n) as u8;
    Switches {
        kind: c(L::Kind, 4),
        src: c(L::Src, found::FOUND.len()),
        play: c(L::Play, 2),
        rev: c(L::Rev, 2) == 1,
        looped: c(L::Loop, 2) == 1,
        route: c(L::Route, 3),
        exc: c(L::Exc, 4),
        wave: c(L::Wave, 5),
        voices: c(L::Voices, 5) + 1,
        gwin: c(L::GWin, 5),
        freeze: c(L::GFreeze, 2) == 1,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Dip {
    Idle,
    Down,
    Up,
}

pub struct Grove {
    sr: f32,
    max_block: usize,
    prepared: bool,
    values: Box<[f32; COUNT]>,
    eff: Box<[f32; COUNT]>,
    sm: Box<[f32; COUNT]>,
    first: bool,
    morph: Option<Box<MorphSet>>,
    live_field: [f32; 2],
    path: Option<Box<GrovePath>>,
    samples: Box<GroveSamples>,
    sw: [Switches; LAYERS],
    dip: [Dip; LAYERS],
    dip_g: [f32; LAYERS],
    voices: Vec<Voice>,
    order: u64,
    frames: u64,
    ctl: Ctl,
    inctl: InCtl,
    wheel: f32,
    bend: f32,
    sustain: bool,
    lfo: [Lfo; 2],
    k_sm: f32,
    haze: Haze,
    swell: Swell,
    chorus: Chorus,
    ain: AudioIn,
    /// 1 = the instrument (Layers/Morph) sounds, 0 = Audio in; moves over [`XF_S`].
    inst_g: f32,
    /// 1 = Classic (Bloom), 0 = Shared; moves over [`XF_S`].
    eng_g: f32,
    lim_g: f32,
    k_lim: f32,
    guard: Guard,
    tmp: [Vec<f32>; 4],
    /// Audio in on a channel: the insert it listens to, this block (`set_channel_input`), and
    /// how many frames of it arrived.
    chan_in: [Vec<f32>; 2],
    chan_in_n: usize,
    bpm: f64,
}

impl Default for Grove {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
fn safety(x: f32) -> f32 {
    let a = x.abs();
    if a <= SAFE {
        x
    } else {
        let k = 1.0 - SAFE;
        x.signum() * (SAFE + k * ((a - SAFE) / k).tanh())
    }
}

impl Grove {
    /// A new instance with the table's defaults (off the audio thread; `prepare` allocates).
    pub fn new() -> Self {
        let defs = table();
        let values = kit::values_box::<COUNT>(defs);
        let sw = [switches(&values[..], 0), switches(&values[..], 1), switches(&values[..], 2), switches(&values[..], 3)];
        Grove {
            sr: 48_000.0,
            max_block: 0,
            prepared: false,
            eff: values.clone(),
            sm: values.clone(),
            values,
            first: true,
            morph: None,
            live_field: [50.0; 2],
            path: None,
            samples: Box::default(),
            sw,
            dip: [Dip::Idle; LAYERS],
            dip_g: [1.0; LAYERS],
            voices: Vec::new(),
            order: 0,
            frames: 0,
            ctl: Ctl::default(),
            inctl: InCtl::default(),
            wheel: 0.0,
            bend: 0.0,
            sustain: false,
            lfo: [Lfo::new(0x1F0), Lfo::new(0x2F0)],
            k_sm: 1.0,
            haze: Haze::new(),
            swell: Swell::new(),
            chorus: Chorus::default(),
            ain: AudioIn::new(),
            inst_g: 1.0,
            eng_g: 0.0,
            lim_g: 1.0,
            k_lim: 0.0,
            guard: Guard::default(),
            tmp: [Vec::new(), Vec::new(), Vec::new(), Vec::new()],
            chan_in: [Vec::new(), Vec::new()],
            chan_in_n: 0,
            bpm: 120.0,
        }
    }

    /// Allocates everything for `sr` and blocks of at most `max_block` (off the audio thread).
    pub fn prepare(&mut self, sr: f32, max_block: usize) {
        let _ = (table(), found::library(), pump_tables(), super::super::shared::osc::sine_table());
        self.sr = sr;
        self.max_block = max_block.max(1);
        self.voices = (0..MAX_VOICES).map(|_| Voice::new(sr)).collect();
        // the embedded engines start where the first step will put them (Morph included)
        let mut v = self.values.clone();
        if self.mode() == MODE_MORPH {
            if let Some(m) = &self.morph {
                let (x, y) = (self.values[r(R::FieldX)] / 100.0, self.values[r(R::FieldY)] / 100.0);
                morph::morph_into(table(), m, x, y, &self.values[..], &mut v[..]);
            }
        }
        self.haze.prepare(sr, self.max_block, v[r(R::Haze)] / 100.0);
        self.swell.prepare(sr, self.max_block, v[r(R::Swell)] / 100.0);
        self.chorus.prepare(sr);
        self.ain.prepare(sr, self.max_block, v[r(R::AiShimmer)] / 100.0);
        self.tmp = [vec![0.0; self.max_block], vec![0.0; self.max_block], vec![0.0; self.max_block], vec![0.0; self.max_block]];
        self.chan_in = [vec![0.0; self.max_block], vec![0.0; self.max_block]];
        self.chan_in_n = 0;
        self.k_sm = 1.0 - (-(CTL as f32) / (SMOOTH_MS * 0.001 * sr)).exp();
        self.k_lim = 1.0 - (-1.0 / (LIM_REL_S * sr)).exp();
        self.prepared = true;
        self.reset_state();
    }

    fn reset_state(&mut self) {
        for v in self.voices.iter_mut() {
            v.on = false;
        }
        // the layers start on the switches the first step will want (Morph included)
        self.eff.copy_from_slice(&self.values[..]);
        if self.mode() == MODE_MORPH {
            if let Some(m) = &self.morph {
                let (x, y) = (self.values[r(R::FieldX)] / 100.0, self.values[r(R::FieldY)] / 100.0);
                morph::morph_into(table(), m, x, y, &self.values[..], &mut self.eff[..]);
            }
        }
        self.first = true;
        self.frames = 0;
        self.order = 0;
        self.lim_g = 1.0;
        self.dip = [Dip::Idle; LAYERS];
        self.dip_g = [1.0; LAYERS];
        let mode = choice(self.values[r(R::Mode)], 3);
        self.inst_g = if mode == MODE_AUDIO_IN { 0.0 } else { 1.0 };
        self.eng_g = if choice(self.values[r(R::AiEngine)], 2) == 1 { 1.0 } else { 0.0 };
        self.lfo = [Lfo::new(0x1F0), Lfo::new(0x2F0)];
        for k in 0..LAYERS {
            self.sw[k] = switches(&self.eff[..], k);
        }
    }

    /// Every value at once (sanitized; extra entries ignored). Audio-thread safe (copies).
    pub fn set_values(&mut self, v: &[f32]) {
        let n = v.len().min(COUNT);
        self.values[..n].copy_from_slice(&v[..n]);
        sanitize(table(), &mut self.values[..]);
    }

    pub fn values(&self) -> &[f32; COUNT] {
        &self.values
    }

    /// Row `i` to knob travel `normalized` (automation; audio-thread safe).
    pub fn set_plugin_param(&mut self, i: u32, normalized: f32) {
        let i = i as usize;
        if i < COUNT && normalized.is_finite() {
            let d = &table()[i];
            self.values[i] = sanitize_one(d, from_normalized(d, normalized));
        }
    }

    /// Value sets, Morph snapshots, Sample layers' recordings or a drawn Path; the old box comes
    /// back to be dropped off the audio thread. Moves only.
    pub fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        let (changed, back) = kit::swap_values::<COUNT>(&mut self.values, data);
        if changed {
            sanitize(table(), &mut self.values[..]);
            return back;
        }
        let data = back?;
        let data = match data.downcast::<MorphSet>() {
            Ok(m) => return self.morph.replace(m).map(|o| o as FxData),
            Err(d) => d,
        };
        let data = match data.downcast::<GroveSamples>() {
            Ok(mut s) => {
                std::mem::swap(&mut s, &mut self.samples);
                // a layer whose recording changed restarts through its dip
                for k in 0..LAYERS {
                    let same = match (&s.layers[k], &self.samples.layers[k]) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        (None, None) => true,
                        _ => false,
                    };
                    if !same && self.sw[k].kind == KIND_SAMPLE {
                        self.dip[k] = Dip::Down;
                        self.sw[k].src = u8::MAX;
                    }
                }
                return Some(s);
            }
            Err(d) => d,
        };
        match data.downcast::<GrovePath>() {
            Ok(p) => self.path.replace(p).map(|o| o as FxData),
            Err(d) => Some(d),
        }
    }

    /// A Bloom's parameter block for Audio in's Classic engine (a migrated project's Bloom).
    pub fn set_classic_bloom(&mut self, pb: &ParamBlock) {
        self.ain.set_classic(pb);
    }

    /// The song tempo before the first block (Path and Pump's free-running clock).
    pub fn set_tempo(&mut self, bpm: f64) {
        if bpm.is_finite() && bpm > 1.0 {
            self.bpm = bpm;
        }
    }

    /// Voices sounding (meters, tests).
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.on).count()
    }

    fn mode(&self) -> usize {
        choice(self.values[r(R::Mode)], 3)
    }

    // ---------------------------------------------------------------- control

    /// The Field (0..1) at this step from its smoothed rows (`fx`, `fy` in %), with the Path
    /// and Drift's slow wobble.
    /// `v` holds the Path and Drift rows to use; `wobble` adds Drift's slow wobble.
    fn field(&self, fx: f32, fy: f32, beat: f64, v: &[f32], wobble: bool) -> (f32, f32) {
        let sm = v;
        let mut x = fx / 100.0;
        let mut y = fy / 100.0;
        let shape = choice(sm[r(R::PathShape)], params::PATHS.len());
        if shape != 0 {
            let bars = params::PATH_BAR_N[choice(sm[r(R::PathBars)], params::PATH_BAR_N.len())];
            let ph = (beat / (bars * 4.0)).rem_euclid(1.0);
            let t = (ph * std::f64::consts::TAU) as f32;
            let (px, py) = match shape {
                1 => (0.5 + 0.5 * t.cos(), 0.5 + 0.5 * t.sin()),
                2 => (0.5 + 0.5 * t.sin(), 0.5 + 0.5 * (2.0 * t).sin()),
                3 => (0.5 - 0.5 * t.cos(), 0.5),
                4 => (0.5, 0.5 - 0.5 * t.cos()),
                5 => (0.5 + 0.3 * t.sin() + 0.2 * (3.0 * t + 1.0).sin(), 0.5 + 0.3 * (2.0 * t).cos() + 0.2 * (5.0 * t).sin()),
                _ => match &self.path {
                    Some(p) if p.len >= 2 => {
                        let n = p.len.min(64);
                        let f = ph as f32 * n as f32;
                        let i = (f as usize).min(n - 1);
                        let a = p.points[i];
                        let b = p.points[(i + 1) % n];
                        let u = f - i as f32;
                        (a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u)
                    }
                    _ => (0.5, 0.5),
                },
            };
            let d = sm[r(R::PathDepth)] / 100.0;
            x += d * (px - 0.5);
            y += d * (py - 0.5);
        }
        let drift = sm[r(R::Drift)] / 100.0;
        if wobble && drift > 0.0 {
            let t = self.frames as f64 / self.sr as f64;
            x += 0.08 * drift * (std::f64::consts::TAU * 0.071 * t).sin() as f32;
            y += 0.08 * drift * (std::f64::consts::TAU * 0.053 * t + 1.0).sin() as f32;
        }
        (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))
    }

    /// One control step at the current frame; `beat` is the song's beat there (free-running
    /// while stopped).
    fn control(&mut self, beat: f64, playing: bool) {
        let defs = table();
        let snap = self.first;
        // effective values: Morph's snapshots at the Field, else the values as they are
        let morphing = self.mode() == MODE_MORPH && self.morph.is_some();
        // the live Field, smoothed on its own (in Morph it is the morph position, while the
        // snapshots' Field rows are the layer blend)
        for (k, i) in [r(R::FieldX), r(R::FieldY)].into_iter().enumerate() {
            self.live_field[k] =
                if self.first { self.values[i] } else { self.live_field[k] + (self.values[i] - self.live_field[k]) * self.k_sm };
        }
        if morphing {
            // the morph position: the live Field and the live Path (no wobble: Drift lives in
            // the snapshots)
            let (x, y) = self.field(self.live_field[0], self.live_field[1], beat, &self.values[..], false);
            if let Some(m) = &self.morph {
                morph::morph_into(defs, m, x, y, &self.values[..], &mut self.eff[..]);
            }
        } else {
            self.eff.copy_from_slice(&self.values[..]);
        }
        let k = if self.first { 1.0 } else { self.k_sm };
        for (i, d) in defs.iter().enumerate() {
            let e = self.eff[i];
            if d.options.is_some() {
                self.sm[i] = e;
            } else if d.log && d.min > 0.0 && !self.first {
                // log rows glide in the log domain (a cutoff sweeps evenly)
                let a = self.sm[i].max(d.min as f32).ln();
                self.sm[i] = (a + (e.max(d.min as f32).ln() - a) * k).exp();
            } else {
                self.sm[i] += (e - self.sm[i]) * k;
                if self.first {
                    self.sm[i] = e;
                }
            }
        }
        self.first = false;
        // layer switches: dip, switch at the bottom, come back up
        let step = CTL as f32 / (DIP_S * self.sr);
        let mut restart = [false; LAYERS];
        for kk in 0..LAYERS {
            let want = switches(&self.sm[..], kk);
            match self.dip[kk] {
                Dip::Idle if want != self.sw[kk] => self.dip[kk] = Dip::Down,
                Dip::Down => {
                    if self.dip_g[kk] > 0.0 {
                        self.dip_g[kk] = (self.dip_g[kk] - step).max(0.0);
                    } else {
                        // the voices reached silence over the last step: switch now
                        self.sw[kk] = want;
                        restart[kk] = true;
                        self.dip[kk] = Dip::Up;
                    }
                }
                Dip::Up => {
                    self.dip_g[kk] += step;
                    if self.dip_g[kk] >= 1.0 {
                        self.dip_g[kk] = 1.0;
                        self.dip[kk] = if want != self.sw[kk] { Dip::Down } else { Dip::Idle };
                    }
                }
                _ => {}
            }
        }
        self.build_ctl(beat, playing);
        let held = self.samples.layers.clone();
        let srcs = src_refs(&self.sw, &held);
        let ctl = self.ctl;
        for v in self.voices.iter_mut().filter(|v| v.on) {
            for (kk, rs) in restart.iter().enumerate() {
                if *rs {
                    v.restart_layer(kk, &ctl, srcs[kk]);
                }
            }
            v.control(&ctl, CTL, false);
        }
        self.build_inctl();
        let ic = self.inctl;
        self.ain.control(&ic, CTL, snap);
        self.ain.set_resonate(&self.sm[..], shape_k(self.sm[r(R::Shape)]));
        self.haze.set(self.sm[r(R::Haze)] / 100.0);
        self.swell.set(self.sm[r(R::Swell)] / 100.0);
    }

    fn build_ctl(&mut self, beat: f64, playing: bool) {
        let sm = &self.sm;
        let sr = self.sr;
        let mut c = Ctl { sr, ..Ctl::default() };
        let ms = |ms: f32| ms * 0.001 * sr;
        let sk = shape_k(sm[r(R::Shape)]);
        c.amp = EnvParams {
            delay: 0.0,
            attack: ms(sm[r(R::AmpA)]) * sk,
            hold: ms(sm[r(R::AmpH)]),
            decay: ms(sm[r(R::AmpD)]) * sk,
            sustain: sm[r(R::AmpS)] / 100.0,
            release: ms(sm[r(R::AmpR)]) * sk,
            a_curve: 0.0,
            d_curve: 0.6,
            r_curve: 0.6,
        };
        let env = |a: R, d: R, s: R, rr: R| EnvParams {
            delay: 0.0,
            attack: ms(sm[r(a)]) * sk,
            hold: 0.0,
            decay: ms(sm[r(d)]),
            sustain: sm[r(s)] / 100.0,
            release: ms(sm[r(rr)]) * sk,
            a_curve: 0.0,
            d_curve: 0.6,
            r_curve: 0.6,
        };
        c.e2 = env(R::E2A, R::E2D, R::E2S, R::E2R);
        c.e3 = env(R::E3A, R::E3D, R::E3S, R::E3R);
        // the layer blend: in Morph the snapshots' Field (with their Path and Drift), so a
        // corner sounds exactly like its snapshot played in Layers
        let (x, y) = if self.mode() == MODE_MORPH && self.morph.is_some() {
            self.field(sm[r(R::FieldX)], sm[r(R::FieldY)], beat, &sm[..], true)
        } else {
            self.field(self.live_field[0], self.live_field[1], beat, &sm[..], true)
        };
        c.x = x;
        c.y = y;
        c.tone = sm[r(R::Tone)];
        c.f1_type = choice(sm[r(R::F1Type)], 5) as u8;
        c.f1_cut = sm[r(R::F1Cut)];
        c.f1_q = 0.5 + 0.12 * sm[r(R::F1Res)];
        c.f1_env = sm[r(R::F1Env)] / 100.0;
        c.f2_type = choice(sm[r(R::F2Type)], 5) as u8;
        c.f2_cut = sm[r(R::F2Cut)];
        c.f2_q = 0.5 + 0.12 * sm[r(R::F2Res)];
        c.parallel = choice(sm[r(R::FRoute)], 2) == 1;
        let bpm = self.bpm;
        for k in 0..2 {
            let base = if k == 0 { r(R::L1Rate) } else { r(R::L2Rate) };
            let sync = choice(sm[base + 1], params::SYNCS.len());
            let hz = if sync == 0 { sm[base] } else { (bpm / 60.0 / params::SYNC_BEATS[sync]) as f32 };
            let shape = choice(sm[base + 2], params::LFO_SHAPES.len()) as u8;
            c.lfo_hz[k] = hz;
            c.lfo_shape[k] = shape;
            c.lfo_retrig[k] = choice(sm[base + 3], 2) == 1;
            c.lfo_offset[k] = sm[base + 4] / 100.0;
            c.lfo[k] = if sync != 0 && playing {
                // synced and not retriggered: locked to the song's beat
                let ph = (beat / params::SYNC_BEATS[sync]).rem_euclid(1.0) as f32;
                self.lfo[k].reset((ph + c.lfo_offset[k]).fract());
                self.lfo[k].advance(0, hz, sr, shape, false, 0.0)
            } else {
                self.lfo[k].advance(CTL as u32, hz, sr, shape, false, 0.0)
            };
        }
        for k in 0..2 {
            let base = if k == 0 { r(R::S1Rate) } else { r(R::S2Rate) };
            let rate = params::STEP_BEATS[choice(sm[base], params::STEP_BEATS.len())];
            let glide = sm[base + 1] / 100.0;
            let pos = beat / rate;
            let i = pos.floor().rem_euclid(8.0) as usize;
            let f = (pos - pos.floor()) as f32;
            let a = sm[base + 2 + i] / 100.0;
            let b = sm[base + 2 + (i + 1) % 8] / 100.0;
            let t = if glide > 0.0 { ((f - (1.0 - glide)) / glide).clamp(0.0, 1.0) } else { 0.0 };
            c.step[k] = a + (b - a) * t;
        }
        c.wheel = self.wheel;
        c.bend = self.bend;
        for k in 0..params::SLOTS {
            let b = r(R::M0Src) + 3 * k;
            c.matrix[k] = (choice(sm[b], params::SOURCES.len()) as u8, choice(sm[b + 1], params::DESTS.len()) as u8, sm[b + 2] / 100.0);
        }
        c.drift = sm[r(R::Drift)] / 100.0;
        let eco = choice(sm[r(R::Eco)], 2) == 1;
        c.max_grains = if eco { 6 } else { 16 };
        c.step_mask = step_mask(&sm[..]);
        for k in 0..LAYERS {
            let s = &self.sw[k];
            let v = |row: L| sm[l(k, row)];
            let db = v(L::Level);
            let lvl = if db <= -59.5 { 0.0 } else { 10f32.powf(db / 20.0) };
            let mut live = LiveParams {
                exciter: s.exc,
                material: v(L::Mat) / 100.0,
                decay: (v(L::Decay) * sk).clamp(0.05, 20.0),
                brightness: v(L::Bright) / 100.0,
                ..LiveParams::default()
            };
            live.sustain = if s.exc >= 2 { 1.0 } else { live.sustain };
            live.ensemble = 0.0;
            live.space = 0.0;
            c.layers[k] = LayerCtl {
                kind: s.kind,
                grains: s.play == 1,
                route: s.route,
                level: lvl * self.dip_g[k],
                pan: v(L::Pan) / 100.0,
                pitch: v(L::Pitch) + v(L::Fine) / 100.0,
                tone: v(L::Tone),
                keytrack: v(L::KeyTrack) / 100.0,
                vel: v(L::Vel) / 100.0,
                start: v(L::Start) / 100.0,
                rev: s.rev,
                looped: s.looped,
                live,
                wave: s.wave,
                voices: s.voices,
                detune: v(L::Detune),
                gsize_s: v(L::GSize) * 0.001,
                gdens: v(L::GDens),
                gspray: v(L::GSpray) / 100.0,
                gscan: v(L::GScan) / 100.0,
                gfreeze: s.freeze,
                gsteps: v(L::GSteps),
                gwin: s.gwin,
                gwidth: v(L::GWidth) / 100.0,
            };
        }
        self.ctl = c;
    }

    fn build_inctl(&mut self) {
        let sm = &self.sm;
        let sk = shape_k(sm[r(R::Shape)]);
        let (lo, hi) = {
            let db = sm[r(R::Tone)].clamp(-100.0, 100.0) * 0.06;
            (10f32.powf(-db / 20.0), 10f32.powf(db / 20.0))
        };
        let mut x = self.ctl.x;
        let pulse_target = choice(sm[r(R::AiPulseTarget)], 4) as u8;
        let pulse_depth = sm[r(R::AiPulseDepth)] / 100.0;
        if pulse_target == 3 {
            // the Pulse on the Field: a sway along X, half the Field at full depth
            let u = 0.5
                + 0.5
                    * (std::f64::consts::TAU * self.frames as f64 / self.sr as f64 * self.bpm
                        / 60.0
                        / audio_in::pulse_beats(choice(sm[r(R::AiPulseRate)], 7)).max(0.25))
                    .sin() as f32;
            if choice(sm[r(R::AiPulseRate)], 7) != 0 {
                x = (x + pulse_depth * 0.5 * (u - 0.5)).clamp(0.0, 1.0);
            }
        }
        self.inctl = InCtl {
            gain: 10f32.powf(sm[r(R::AiGain)] / 20.0),
            w: field_gains(x, self.ctl.y),
            gsize_s: (sm[r(R::AiGSize)] * 0.001 * sk).clamp(0.01, 0.8),
            gdens: sm[r(R::AiGDens)],
            gspray_s: sm[r(R::AiGSpray)] / 100.0 * 1.5,
            gsteps: sm[r(R::AiGSteps)],
            gdir: choice(sm[r(R::AiGDir)], 3) as u8,
            freeze: choice(sm[r(R::AiFreeze)], 2) == 1,
            step_mask: step_mask(&sm[..]),
            tone_lo: lo,
            tone_hi: hi,
            f1_type: choice(sm[r(R::F1Type)], 5) as u8,
            f1_cut: (sm[r(R::F1Cut)] * (sm[r(R::Tone)] * 0.02).exp2()).clamp(20.0, 20_000.0),
            f1_q: 0.5 + 0.12 * sm[r(R::F1Res)],
            shimmer: sm[r(R::AiShimmer)] / 100.0,
            pulse_beats: audio_in::pulse_beats(choice(sm[r(R::AiPulseRate)], 7)),
            pulse_shape: choice(sm[r(R::AiPulseShape)], 5) as u8,
            pulse_depth,
            pulse_target,
            level: choice(sm[r(R::AiLevel)], 2) == 1,
            wander: sm[r(R::Drift)] / 100.0 * 15.0,
        };
    }

    // ---------------------------------------------------------------- events

    fn note_on(&mut self, key: u8, vel: f32, id: i32) {
        if self.mode() == MODE_AUDIO_IN || vel <= 0.0 {
            if vel <= 0.0 {
                self.note_off(key, id);
            }
            return;
        }
        let sr = self.sr;
        let busy = self.voices.iter().filter(|v| v.on && !v.stolen).count();
        if busy >= POLY {
            // the oldest released voice goes, else the oldest
            let victim = self
                .voices
                .iter()
                .enumerate()
                .filter(|(_, v)| v.on && !v.stolen)
                .min_by_key(|(_, v)| (!v.released, v.order))
                .map(|(i, _)| i);
            if let Some(i) = victim {
                self.voices[i].steal(sr);
            }
        }
        let slot = match self.voices.iter().position(|v| !v.on) {
            Some(i) => i,
            None => match self.voices.iter().enumerate().min_by(|a, b| a.1.amp_level().total_cmp(&b.1.amp_level())).map(|(i, _)| i) {
                Some(i) => i,
                None => return,
            },
        };
        self.order += 1;
        let seed = (self.order as u32).wrapping_mul(0x9E37_79B9) ^ (key as u32).wrapping_mul(0x85EB_CA6B);
        let ctl = self.ctl;
        let held = self.samples.layers.clone();
        let srcs = src_refs(&self.sw, &held);
        let order = self.order;
        self.voices[slot].start(key, vel, id, order, seed, &ctl, &srcs);
    }

    fn note_off(&mut self, key: u8, id: i32) {
        let sustain = self.sustain;
        for v in self.voices.iter_mut().filter(|v| v.on && !v.released && v.key == key && v.id == id) {
            if sustain {
                v.sustained = true;
            } else {
                v.release();
            }
        }
    }

    fn event(&mut self, m: InstMsg) {
        match m {
            InstMsg::NoteOn { key, vel, id, .. } => self.note_on(key, vel, id),
            InstMsg::NoteOff { key, id } => self.note_off(key, id),
            InstMsg::Control { cc: 1, value } => self.wheel = value.clamp(0.0, 1.0),
            InstMsg::Control { cc: 64, value } => {
                self.sustain = value >= 0.5;
                if !self.sustain {
                    for v in self.voices.iter_mut().filter(|v| v.on && v.sustained && !v.released) {
                        v.sustained = false;
                        v.release();
                    }
                }
            }
            InstMsg::Bend(b) => self.bend = ((b.clamp(0.0, 1.0) - 0.5) * 4.0).clamp(-2.0, 2.0),
            _ => {}
        }
    }

    // ---------------------------------------------------------------- audio

    fn beat_at(&self, ctx: &ProcessCtx, off: usize) -> f64 {
        let bpm = if ctx.bpm > 1.0 { ctx.bpm } else { self.bpm };
        if ctx.playing {
            ctx.beat + off as f64 * bpm / 60.0 / self.sr as f64
        } else {
            self.frames as f64 * bpm / 60.0 / self.sr as f64
        }
    }

    /// Audio in on a channel: the next [`Grove::process_inst`] call's input (the post-fader output
    /// of the insert the channel listens to), as many frames as that call renders. Copies only.
    pub fn set_channel_input(&mut self, l: &[f32], r: &[f32]) {
        let n = l.len().min(r.len()).min(self.chan_in[0].len()).min(self.chan_in[1].len());
        self.chan_in[0][..n].copy_from_slice(&l[..n]);
        self.chan_in[1][..n].copy_from_slice(&r[..n]);
        self.chan_in_n = n;
    }

    /// The instrument side: renders `l.len()` frames into `l`/`r`.
    pub fn process_inst(&mut self, events: &[InstEvent], l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        let _nd = NoDenormals::new();
        let n = l.len().min(r.len());
        if !self.prepared || n == 0 {
            l.fill(0.0);
            r.fill(0.0);
            return;
        }
        if ctx.bpm > 1.0 {
            self.bpm = ctx.bpm;
        }
        let audio_in = self.mode() == MODE_AUDIO_IN;
        if audio_in {
            for v in self.voices.iter_mut().filter(|v| v.on && !v.stolen) {
                v.fade_out(XF_S, self.sr);
            }
        }
        let xf = 1.0 / (XF_S * self.sr);
        // Audio in on a channel: the input (zeros past what arrived, silence with no source),
        // and Bloom's Classic engine run over it in whole blocks, as on an insert
        let n = n.min(self.max_block);
        let want_classic = choice(self.values[r_(R::AiEngine)], 2) == 1;
        let listening = audio_in || self.inst_g < 1.0;
        if listening {
            let got = self.chan_in_n.min(n);
            let [il, ir, cl, cr] = &mut self.tmp;
            il[..got].copy_from_slice(&self.chan_in[0][..got]);
            ir[..got].copy_from_slice(&self.chan_in[1][..got]);
            il[got..n].fill(0.0);
            ir[got..n].fill(0.0);
            if want_classic || self.eng_g > 0.0 {
                cl[..n].copy_from_slice(&il[..n]);
                cr[..n].copy_from_slice(&ir[..n]);
                self.ain.classic.process(&mut cl[..n], &mut cr[..n], ctx);
            }
        }
        self.chan_in_n = 0;
        let mut ev = 0;
        let mut i = 0;
        while i < n {
            if self.frames % CTL as u64 == 0 {
                let b = self.beat_at(ctx, i);
                self.control(b, ctx.playing);
            }
            let left = CTL - (self.frames % CTL as u64) as usize;
            let end = (i + left).min(n);
            let m = end - i;
            let mut core = [[0.0f32; CTL]; 2];
            let mut thru = [[0.0f32; CTL]; 2];
            let mut gi = [1.0f32; CTL];
            // the layers' sources for this chunk: library buffers live for the process, the
            // Sample layers' recordings are held here by a refcount (no allocation)
            let held: [Option<Arc<SourceBuf>>; LAYERS] = self.samples.layers.clone();
            let srcs = src_refs(&self.sw, &held);
            for j in i..end {
                while ev < events.len() && events[ev].offset as usize <= j {
                    let msg = events[ev].msg;
                    self.event(msg);
                    ev += 1;
                }
                let ctl = &self.ctl;
                let mut o = (0.0f32, 0.0f32);
                for v in self.voices.iter_mut() {
                    if v.on {
                        v.render(ctl, &srcs, &mut o);
                    }
                }
                core[0][j - i] = o.0 * VOICE_GAIN;
                core[1][j - i] = o.1 * VOICE_GAIN;
            }
            drop(held);
            let b = self.beat_at(ctx, i);
            let sub = ProcessCtx { sample_rate: self.sr, bpm: self.bpm, beat: b, playing: ctx.playing };
            if listening {
                // Audio in on a channel: the insert it listens to through the Shared corners,
                // crossfaded with the Classic engine's output by the engine choice
                let mut wl = [0.0f32; CTL];
                let mut wr = [0.0f32; CTL];
                wl[..m].copy_from_slice(&self.tmp[0][i..end]);
                wr[..m].copy_from_slice(&self.tmp[1][i..end]);
                let (tl, tr) = thru.split_at_mut(1);
                let ic = self.inctl;
                let beat = ctx.playing.then_some(b);
                self.ain.process(&ic, &mut wl[..m], &mut wr[..m], &mut tl[0][..m], &mut tr[0][..m], beat, self.bpm);
                if want_classic || self.eng_g > 0.0 {
                    for k in 0..m {
                        self.eng_g = if want_classic { (self.eng_g + xf).min(1.0) } else { (self.eng_g - xf).max(0.0) };
                        let a = (self.eng_g * std::f32::consts::FRAC_PI_2).sin();
                        let c = (self.eng_g * std::f32::consts::FRAC_PI_2).cos();
                        wl[k] = wl[k] * c + self.tmp[2][i + k] * a;
                        wr[k] = wr[k] * c + self.tmp[3][i + k] * a;
                        tl[0][k] *= c;
                        tr[0][k] *= c;
                    }
                }
                for k in 0..m {
                    self.inst_g = if audio_in { (self.inst_g - xf).max(0.0) } else { (self.inst_g + xf).min(1.0) };
                    let g = self.inst_g;
                    gi[k] = g;
                    core[0][k] = core[0][k] * g + wl[k] * (1.0 - g);
                    core[1][k] = core[1][k] * g + wr[k] * (1.0 - g);
                    thru[0][k] *= 1.0 - g;
                    thru[1][k] *= 1.0 - g;
                }
            }
            let zero = [0.0f32; CTL];
            let (cl, cr) = core.split_at_mut(1);
            self.chain(&mut cl[0][..m], &mut cr[0][..m], &thru[0][..m], &thru[1][..m], &zero[..m], &zero[..m], &gi[..m], &sub);
            l[i..end].copy_from_slice(&cl[0][..m]);
            r[i..end].copy_from_slice(&cr[0][..m]);
            self.frames += m as u64;
            i = end;
        }
        while ev < events.len() {
            let msg = events[ev].msg;
            self.event(msg);
            ev += 1;
        }
        if self.guard.process(&mut l[..n], &mut r[..n]) == GuardResult::Fault {
            self.fault();
        }
    }

    /// The macro chain over one chunk, in place in `l`/`r`: `l`/`r` hold the core (the voices,
    /// or Audio in's wet corners), `tl`/`tr` the Through corner, `il`/`ir` the effect's input
    /// (for Mix), `gi` the instrument's share per frame (1 = instrument, 0 = Audio in).
    /// Haze → Swell → Pump (full on the wet; half on the instrument's dry) → Drift width →
    /// trim → the instrument's limiter or Audio in's mix and safety.
    #[allow(clippy::too_many_arguments)]
    fn chain(&mut self, l: &mut [f32], r: &mut [f32], tl: &[f32], tr: &[f32], il: &[f32], ir: &[f32], gi: &[f32], ctx: &ProcessCtx) {
        let m = l.len();
        let sr = self.sr;
        self.haze.process(l, r, ctx);
        let swell = self.sm[r_(R::Swell)] / 100.0;
        let mut wl = [0.0f32; CTL];
        let mut wr = [0.0f32; CTL];
        for i in 0..m {
            wl[i] = l[i] + tl[i];
            wr[i] = r[i] + tr[i];
        }
        let have_wet = self.swell.process(&mut wl[..m], &mut wr[..m], ctx, swell > 0.0, sr);
        let pump = self.sm[r_(R::Pump)] / 100.0;
        let curve = choice(self.sm[r_(R::PumpCurve)], 4);
        let len = params::PUMP_BEATS[choice(self.sm[r_(R::PumpRate)], 4)];
        let tables = pump_tables();
        let bps = ctx.bpm / 60.0 / sr as f64;
        let drift = self.sm[r_(R::Drift)] / 100.0;
        let out = 10f32.powf(self.sm[r_(R::Out)] / 20.0);
        let mix = self.sm[r_(R::AiMix)] / 100.0;
        for i in 0..m {
            let g = gi[i];
            let gw = if pump > 0.0 { pump_gain(tables, curve, (ctx.beat + i as f64 * bps) / len, pump) } else { 1.0 };
            // the instrument's own sound ducks at half depth, a texture's wet at full
            let gc = 1.0 - (1.0 - 0.5 * g) * (1.0 - gw);
            let mut yl = tl[i] + l[i] * gc;
            let mut yr = tr[i] + r[i] * gc;
            if have_wet {
                yl += wl[i] * swell * gw;
                yr += wr[i] * swell * gw;
            }
            let (yl, yr) = self.chorus.tick((yl, yr), drift);
            let (yl, yr) = (yl * out, yr * out);
            let fx = (safety(il[i] * (1.0 - mix) + yl * mix), safety(ir[i] * (1.0 - mix) + yr * mix));
            if g <= 0.0 {
                l[i] = fx.0;
                r[i] = fx.1;
                continue;
            }
            // the limiter: instant down, a smooth way back
            let pk = yl.abs().max(yr.abs());
            let want = if pk > LIM_CEIL { LIM_CEIL / pk } else { 1.0 };
            self.lim_g = if want < self.lim_g { want } else { self.lim_g + (1.0 - self.lim_g) * self.k_lim };
            let inst = (safety(yl * self.lim_g), safety(yr * self.lim_g));
            if g >= 1.0 {
                l[i] = inst.0;
                r[i] = inst.1;
            } else {
                l[i] = inst.0 * g + fx.0 * (1.0 - g);
                r[i] = inst.1 * g + fx.1 * (1.0 - g);
            }
        }
    }

    /// Audio in (Shared engine) over one chunk of `l`/`r`, in place.
    fn audio_in_chunk(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        let m = l.len();
        let mut inl = [0.0f32; CTL];
        let mut inr = [0.0f32; CTL];
        inl[..m].copy_from_slice(l);
        inr[..m].copy_from_slice(r);
        let mut dl = [0.0f32; CTL];
        let mut dr = [0.0f32; CTL];
        let ic = self.inctl;
        let beat = ctx.playing.then_some(ctx.beat);
        self.ain.process(&ic, l, r, &mut dl[..m], &mut dr[..m], beat, ctx.bpm);
        let gi = [0.0f32; CTL];
        self.chain(l, r, &dl[..m], &dr[..m], &inl[..m], &inr[..m], &gi[..m], ctx);
    }

    /// The effect side (Audio in), in place.
    pub fn process_fx(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        let _nd = NoDenormals::new();
        let n = l.len().min(r.len());
        if !self.prepared || n == 0 {
            return;
        }
        if ctx.bpm > 1.0 {
            self.bpm = ctx.bpm;
        }
        let want_classic = choice(self.values[r_(R::AiEngine)], 2) == 1;
        let xf = 1.0 / (XF_S * self.sr);
        let n = n.min(self.max_block);
        if want_classic && self.eng_g >= 1.0 {
            // Classic: Bloom, whole host blocks, exactly as the engine ran it
            self.ain.classic.process(&mut l[..n], &mut r[..n], ctx);
            self.frames += n as u64;
        } else {
            let fading = self.eng_g > 0.0 || want_classic;
            if fading {
                let [cl, cr, _, _] = &mut self.tmp;
                cl[..n].copy_from_slice(&l[..n]);
                cr[..n].copy_from_slice(&r[..n]);
                self.ain.classic.process(&mut cl[..n], &mut cr[..n], ctx);
            }
            let mut i = 0;
            while i < n {
                if self.frames % CTL as u64 == 0 {
                    let b = self.beat_at(ctx, i);
                    self.control(b, ctx.playing);
                }
                let left = CTL - (self.frames % CTL as u64) as usize;
                let end = (i + left).min(n);
                let b = self.beat_at(ctx, i);
                let sub = ProcessCtx { sample_rate: self.sr, bpm: self.bpm, beat: b, playing: ctx.playing };
                self.audio_in_chunk(&mut l[i..end], &mut r[i..end], &sub);
                self.frames += (end - i) as u64;
                i = end;
            }
            if fading {
                for i in 0..n {
                    self.eng_g = if want_classic { (self.eng_g + xf).min(1.0) } else { (self.eng_g - xf).max(0.0) };
                    let a = (self.eng_g * std::f32::consts::FRAC_PI_2).sin();
                    let b = (self.eng_g * std::f32::consts::FRAC_PI_2).cos();
                    l[i] = safety(l[i] * b + self.tmp[0][i] * a);
                    r[i] = safety(r[i] * b + self.tmp[1][i] * a);
                }
            }
        }
        if self.guard.process(&mut l[..n], &mut r[..n]) == GuardResult::Fault {
            self.fault();
        }
    }

    fn fault(&mut self) {
        for v in self.voices.iter_mut() {
            v.on = false;
        }
        self.lim_g = 1.0;
    }

    /// Clears every tail (off the audio thread: the reverbs and records are megabytes).
    pub fn reset(&mut self) {
        self.haze.reset();
        self.swell.reset();
        self.chorus.reset();
        self.ain.reset();
        self.reset_state();
    }

    pub fn latency(&self) -> usize {
        self.haze.latency()
    }

    pub fn tail(&self) -> Option<usize> {
        if choice(self.values[r(R::AiEngine)], 2) == 1 && self.eng_g >= 1.0 {
            return self.ain.classic_tail();
        }
        if choice(self.values[r(R::AiFreeze)], 2) == 1 {
            return None;
        }
        Some((14.0 * self.sr) as usize)
    }
}

/// The layers' sources: library buffers (alive for the process) or the Sample layers'
/// recordings, from `held` (a refcounted copy of the samples box: no allocation).
fn src_refs<'a>(sw: &[Switches; LAYERS], held: &'a [Option<Arc<SourceBuf>>; LAYERS]) -> [Option<&'a SourceBuf>; LAYERS] {
    let lib = found::library();
    let mut s: [Option<&SourceBuf>; LAYERS] = [None; LAYERS];
    for k in 0..LAYERS {
        s[k] = match sw[k].kind {
            KIND_FOUND => lib.get(sw[k].src as usize),
            KIND_SAMPLE => held[k].as_deref(),
            _ => None,
        };
    }
    s
}

#[inline]
const fn r_(x: R) -> usize {
    x as usize
}

/// Shape's time scale: ×2^±2 across its travel.
#[inline]
pub fn shape_k(shape: f32) -> f32 {
    (shape.clamp(-100.0, 100.0) / 50.0).exp2()
}

/// The grain pitch steps' interval mask.
fn step_mask(sm: &[f32]) -> u16 {
    match choice(sm[r(R::GrainSteps)], 4) {
        1 => 0b1,
        2 => 0b1000_0001,
        3 => crate::pitch::scale_mask(choice(sm[r(R::SongScale)], 12) as u32),
        _ => 0,
    }
}

impl Instrument for Grove {
    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        Grove::prepare(self, sample_rate, max_block);
    }
    fn process(&mut self, events: &[InstEvent], l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        self.process_inst(events, l, r, ctx);
    }
    fn set_audio_in(&mut self, l: &[f32], r: &[f32]) {
        self.set_channel_input(l, r);
    }
    fn set_plugin_param(&mut self, param_id: u32, normalized: f32) {
        Grove::set_plugin_param(self, param_id, normalized);
    }
}

impl Processor for Grove {
    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        Grove::prepare(self, sample_rate, max_block);
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        let mut at = 0;
        let n = l.len().min(r.len());
        while at < n {
            let end = (at + self.max_block.max(1)).min(n);
            let beat = if ctx.playing { ctx.beat + at as f64 * ctx.bpm / 60.0 / self.sr as f64 } else { ctx.beat };
            let sub = ProcessCtx { beat, ..*ctx };
            self.process_fx(&mut l[at..end], &mut r[at..end], &sub);
            at = end;
        }
    }
    /// A Bloom parameter block (a migrated project's Bloom, for the Classic engine).
    fn set_params(&mut self, p: &ParamBlock) {
        self.set_classic_bloom(p);
    }
    fn set_plugin_param(&mut self, param_id: u32, normalized: f32) {
        Grove::set_plugin_param(self, param_id, normalized);
    }
    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        Grove::swap_data(self, data)
    }
    fn reset(&mut self) {
        Grove::reset(self);
    }
    fn latency_samples(&self) -> usize {
        self.latency()
    }
    fn tail_samples(&self) -> Option<usize> {
        self.tail()
    }
}

/// The library and value-table sizes, for the studio's registry.
pub const VALUES: usize = COUNT;
pub const _LAYOUT: (usize, usize) = (NG, NL);
