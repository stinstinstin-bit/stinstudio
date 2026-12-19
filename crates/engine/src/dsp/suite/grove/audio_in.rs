//! Audio in: any track becomes a texture. Two engines:
//!
//! - **Classic** is the engine's **Bloom** (`dsp/bloom.rs`), hosted untouched: the same calls
//!   in the same order (prepare, the parameter block, whole host blocks with the host's
//!   context), so a project's Bloom reopened as Grove Audio in renders bit for bit what it did
//!   (proved in `tests.rs` on Bloom's defaults and every factory preset).
//! - **Shared** routes the input to four corners blended on the Field: **Grains** (the suite's
//!   grain engine, `shared/grain.rs`, reading an 8 s circular record of the input, pitch steps
//!   in a chosen set of intervals), **Resonate** (Bloom's key-tuned resonator bank, reused),
//!   **Shimmer** (an embedded Expanse, Space "Halo" with shimmer) and **Through** (the input).
//!   Bloom's Pulse LFO and its leveler come along. The wet corners pass Tone's tilt and filter
//!   1; Through stays clean, so at 100 % Through Grove passes the input unchanged.

use crate::dsp::bloom::{self, Bloom, Resonate};
use crate::processor::{ParamBlock, ProcessCtx, Processor};

use super::super::super::flush;
use super::super::super::shared::grain::{GrainParams, GrainPool, GrainSource};
use super::super::super::shared::pitch::PitchShifter;
use super::super::super::shared::svf::{Svf, SvfCoefs};
use super::macros::{shimmer_values, Swell};
use super::params::{PULSE_BEATS, R};

/// Seconds of input the Grains corner keeps.
const RING_S: f32 = 8.0;
/// Most grains the Grains corner plays.
const GRAINS: usize = 32;

/// The circular record as a grain source.
struct Ring<'a>(&'a [f32]);

impl GrainSource for Ring<'_> {
    fn len(&self) -> f64 {
        self.0.len() as f64
    }
    #[inline]
    fn read(&self, pos: f64, _inc: f32) -> f32 {
        let n = self.0.len();
        let i = pos as usize;
        let f = (pos - i as f64) as f32;
        let w = |k: usize| self.0[(i + n + k - 1) % n];
        super::super::super::shared::delayline::hermite(f, w(0), w(1), w(2), w(3))
    }
}

/// The Shared engine's settings for one control step (Grove resolves them).
#[derive(Clone, Copy, Debug, Default)]
pub struct InCtl {
    pub gain: f32,
    /// Equal-power corner gains: Grains, Resonate, Shimmer, Through (targets; ramped here).
    pub w: [f32; 4],
    pub gsize_s: f32,
    pub gdens: f32,
    pub gspray_s: f32,
    pub gsteps: f32,
    pub gdir: u8,
    pub freeze: bool,
    pub step_mask: u16,
    pub tone_lo: f32,
    pub tone_hi: f32,
    pub f1_type: u8,
    pub f1_cut: f32,
    pub f1_q: f32,
    pub shimmer: f32,
    pub pulse_beats: f64,
    pub pulse_shape: u8,
    pub pulse_depth: f32,
    pub pulse_target: u8,
    pub level: bool,
    /// Drift's pitch wander (cents, ±).
    pub wander: f32,
}

pub struct AudioIn {
    sr: f32,
    pub classic: Bloom,
    classic_pb: Option<ParamBlock>,
    ring: Vec<f32>,
    w: usize,
    grains: GrainPool,
    res: Resonate,
    res_raw: [f32; bloom::idx::RAW],
    res_planned: bool,
    pub shim: Swell,
    scratch: [Vec<f32>; 2],
    w_now: [f32; 4],
    w_step: [f32; 4],
    tilt_s: [f32; 2],
    f1: [Svf; 2],
    c1: SvfCoefs,
    k1: f32,
    pulse_free: f64,
    pulse_cycle: i64,
    pulse_rand: f32,
    pulse_u: f32,
    dry_pow: f32,
    wet_pow: f32,
    lev: f32,
    lev_k: (f32, f32),
    shift: PitchShifter,
    drift_ph: f64,
}

impl AudioIn {
    pub fn new() -> Self {
        AudioIn {
            sr: 48_000.0,
            classic: Bloom::default(),
            classic_pb: None,
            ring: Vec::new(),
            w: 0,
            grains: GrainPool::default(),
            res: Resonate::new(),
            res_raw: [0.0; bloom::idx::RAW],
            res_planned: false,
            shim: Swell::with_map(shimmer_values),
            scratch: [Vec::new(), Vec::new()],
            w_now: [0.0; 4],
            w_step: [0.0; 4],
            tilt_s: [0.0; 2],
            f1: [Svf::default(); 2],
            c1: SvfCoefs::default(),
            k1: 1.0,
            pulse_free: 0.0,
            pulse_cycle: i64::MIN,
            pulse_rand: 0.5,
            pulse_u: 1.0,
            dry_pow: 0.0,
            wet_pow: 0.0,
            lev: 1.0,
            lev_k: (1e-4, 5e-5),
            shift: PitchShifter::default(),
            drift_ph: 0.0,
        }
    }

    pub fn prepare(&mut self, sr: f32, max_block: usize, shimmer: f32) {
        self.sr = sr;
        self.classic.prepare(sr, max_block);
        if let Some(pb) = self.classic_pb {
            self.classic.set_params(&pb);
        }
        self.ring = vec![0.0; ((RING_S * sr) as usize).next_power_of_two()];
        self.w = 0;
        self.grains.reset(0x00C0_FFEE);
        self.grains.set_ring(true);
        self.res.prepare(sr);
        self.res_planned = false;
        self.shim.prepare(sr, max_block, shimmer);
        self.scratch = [vec![0.0; max_block.max(1)], vec![0.0; max_block.max(1)]];
        self.shift.prepare(sr);
        self.lev_k = (1.0 - (-1.0 / (0.4 * sr)).exp(), 1.0 - (-1.0 / (0.8 * sr)).exp());
        self.reset_state();
    }

    fn reset_state(&mut self) {
        self.w_now = [0.0; 4];
        self.w_step = [0.0; 4];
        self.tilt_s = [0.0; 2];
        self.f1 = [Svf::default(); 2];
        self.pulse_cycle = i64::MIN;
        self.pulse_u = 1.0;
        self.dry_pow = 0.0;
        self.wet_pow = 0.0;
        self.lev = 1.0;
    }

    /// Off the audio thread too: clears the record (a few MB at high rates).
    pub fn reset(&mut self) {
        self.classic.reset();
        self.ring.iter_mut().for_each(|x| *x = 0.0);
        self.grains.reset(0x00C0_FFEE);
        self.res.reset();
        self.res_planned = false;
        self.shim.reset();
        self.shift.reset();
        self.reset_state();
    }

    /// A Bloom's parameter block for the Classic engine (copy only).
    pub fn set_classic(&mut self, pb: &ParamBlock) {
        self.classic_pb = Some(*pb);
        self.classic.set_params(pb);
    }

    pub fn classic_tail(&self) -> Option<usize> {
        self.classic.tail_samples()
    }

    /// The Resonate corner follows Grove's rows (Bloom's raw slots, the song key included).
    pub fn set_resonate(&mut self, v: &[f32], shape_k: f32) {
        use bloom::idx as b;
        let mut raw = [0.0f32; b::RAW];
        raw[b::R_MIX] = 100.0;
        raw[b::R_KEY] = v[R::AiKey as usize];
        raw[b::R_SCALE] = v[R::AiScale as usize];
        raw[b::R_VOICE] = v[R::AiVoice as usize];
        // quantized so a slow Shape move does not retune every step
        raw[b::R_DECAY] = ((v[R::AiDecay as usize] * shape_k).clamp(0.02, 12.0) * 50.0).round() / 50.0;
        raw[b::R_BRIGHT] = v[R::AiBright as usize].round();
        raw[b::R_INHARM] = v[R::AiInharm as usize].round();
        raw[b::SONG_KEY] = v[R::SongKey as usize];
        raw[b::SONG_SCALE] = v[R::SongScale as usize] + 1.0;
        raw[b::G_SIZE] = 120.0;
        raw[b::G_DENS] = 12.0;
        raw[b::S_TIME] = 180.0;
        raw[b::S_DAMP] = 8000.0;
        raw[b::LOWCUT] = 20.0;
        raw[b::HIGHCUT] = 20000.0;
        if !self.res_planned || raw != self.res_raw {
            self.res_raw = raw;
            let e = bloom::effective(&raw);
            self.res.retune(&e, self.sr);
            self.res_planned = true;
        }
    }

    /// The Pulse (Bloom's tempo-synced LFO) one sample on: 0..1.
    #[inline]
    fn pulse(&mut self, c: &InCtl, beat: Option<f64>, bps: f64) -> f32 {
        if c.pulse_beats <= 0.0 || c.pulse_depth <= 0.0 {
            self.pulse_u = 1.0;
            return 1.0;
        }
        let b = match beat {
            Some(b) => {
                self.pulse_free = b;
                b
            }
            None => {
                self.pulse_free += bps;
                self.pulse_free
            }
        };
        let pos = b / c.pulse_beats;
        let cycle = pos.floor() as i64;
        let ph = (pos - pos.floor()) as f32;
        if cycle != self.pulse_cycle {
            self.pulse_cycle = cycle;
            // a deterministic value per cycle
            let h = (cycle as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40;
            self.pulse_rand = h as f32 / (1u64 << 24) as f32;
        }
        let u = match c.pulse_shape {
            0 => 0.5 - 0.5 * (std::f32::consts::TAU * ph).cos(),
            1 => 1.0 - (2.0 * ph - 1.0).abs(),
            2 => 1.0 - ph,
            3 => {
                if ph < 0.5 {
                    1.0
                } else {
                    0.0
                }
            }
            _ => self.pulse_rand,
        };
        let t = if c.pulse_shape == 2 { 0.001 } else { 0.002 };
        self.pulse_u += (u - self.pulse_u) * (1.0 - (-1.0 / (t * self.sr)).exp());
        self.pulse_u
    }

    /// One control step's targets for the next `n` samples.
    pub fn control(&mut self, c: &InCtl, n: usize, snap: bool) {
        for k in 0..4 {
            if snap {
                self.w_now[k] = c.w[k];
                self.w_step[k] = 0.0;
            } else {
                self.w_step[k] = (c.w[k] - self.w_now[k]) / n.max(1) as f32;
            }
        }
        self.c1 = SvfCoefs::new(c.f1_cut.clamp(20.0, 0.45 * self.sr), c.f1_q, self.sr);
        self.k1 = 1.0 / c.f1_q.max(0.05);
        self.shim.set(c.shimmer);
    }

    /// The Shared engine over one chunk: `l`/`r` in; out: `wet` (the three wet corners) into
    /// `l`/`r`, the Through corner into `dl`/`dr`. `beat` is the chunk's first beat (None while
    /// stopped).
    #[allow(clippy::too_many_arguments)]
    pub fn process(&mut self, c: &InCtl, l: &mut [f32], r: &mut [f32], dl: &mut [f32], dr: &mut [f32], beat: Option<f64>, bpm: f64) {
        let n = l.len();
        let sr = self.sr;
        let bps = bpm / 60.0 / sr as f64;
        // the Shimmer corner runs on the chunk (Expanse is block-size independent)
        let shim_on = self.w_now[2] > 1e-5 || c.w[2] > 1e-5;
        {
            let [sl, srr] = &mut self.scratch;
            for i in 0..n {
                sl[i] = l[i] * c.gain;
                srr[i] = r[i] * c.gain;
            }
            let ctx = ProcessCtx { sample_rate: sr, bpm, beat: beat.unwrap_or(0.0), playing: beat.is_some() };
            if !self.shim.process(&mut sl[..n], &mut srr[..n], &ctx, shim_on, sr) {
                sl[..n].fill(0.0);
                srr[..n].fill(0.0);
            }
        }
        let len = self.ring.len();
        let size = (c.gsize_s * sr).max(16.0);
        let speed_max = (c.gsteps / 12.0).exp2().max(1.0);
        let spray = c.gspray_s * sr;
        let lookback = size * speed_max + 0.5 * spray + 64.0;
        self.grains.set_pitch_steps(c.step_mask);
        let tilt_c = 1.0 - (-std::f32::consts::TAU * 700.0 / sr).exp();
        let pow_a = 1.0 - (-1.0 / (0.8 * sr)).exp();
        for i in 0..n {
            let x = [l[i] * c.gain, r[i] * c.gain];
            let b = beat.map(|b| b + i as f64 * bps);
            let u = self.pulse(c, b, bps);
            if !c.freeze {
                self.ring[self.w] = 0.5 * (x[0] + x[1]);
                self.w = (self.w + 1) & (len - 1);
            }
            let w = self.w_now;
            for k in 0..4 {
                self.w_now[k] = (w[k] + self.w_step[k]).max(0.0);
            }
            let gate = if c.pulse_target == 2 { 1.0 - c.pulse_depth * (1.0 - u) } else { 1.0 };
            let g = if w[0] > 1e-5 {
                let p = GrainParams {
                    density: (c.gdens * gate).max(0.1),
                    size,
                    position: ((self.w as f32 - lookback).rem_euclid(len as f32)) / (len - 1) as f32,
                    spray: spray / len as f32,
                    speed: 1.0,
                    pitch_spread: c.gsteps,
                    width: 0.7,
                    window: 0,
                    dir: c.gdir,
                    max: GRAINS,
                    sr,
                };
                self.grains.tick(&p, &Ring(&self.ring))
            } else {
                (0.0, 0.0)
            };
            let rs = if w[1] > 1e-5 { self.res.process(x) } else { [0.0; 2] };
            let sh = (self.scratch[0][i], self.scratch[1][i]);
            let mut yl = g.0 * w[0] + rs[0] * w[1] + sh.0 * w[2];
            let mut yr = g.1 * w[0] + rs[1] * w[1] + sh.1 * w[2];
            // the wet's tone and filter 1 (moved by the Pulse on Filter)
            self.tilt_s[0] = flush(self.tilt_s[0] + tilt_c * (yl - self.tilt_s[0]));
            self.tilt_s[1] = flush(self.tilt_s[1] + tilt_c * (yr - self.tilt_s[1]));
            yl = self.tilt_s[0] * c.tone_lo + (yl - self.tilt_s[0]) * c.tone_hi;
            yr = self.tilt_s[1] * c.tone_lo + (yr - self.tilt_s[1]) * c.tone_hi;
            if c.f1_type != 0 || (c.pulse_target == 0 && c.pulse_beats > 0.0 && c.pulse_depth > 0.0) {
                let coefs = if c.pulse_target == 0 && c.pulse_beats > 0.0 {
                    let f = (c.f1_cut * (-4.0 * c.pulse_depth * (1.0 - u)).exp2()).clamp(20.0, 0.45 * sr);
                    SvfCoefs::new(f, c.f1_q, sr)
                } else {
                    self.c1
                };
                let t = if c.f1_type == 0 { 1 } else { c.f1_type };
                let mut o = [yl, yr];
                for (ch, v) in o.iter_mut().enumerate() {
                    let (lo, band, hi) = self.f1[ch].tick(&coefs, *v);
                    *v = match t {
                        1 => lo,
                        2 => band * self.k1,
                        3 => hi,
                        _ => lo + hi,
                    };
                }
                yl = o[0];
                yr = o[1];
            }
            // Drift: a slow pitch wander through the suite's shifter
            if c.wander > 0.0 {
                self.drift_ph += 0.11 / sr as f64;
                if self.drift_ph >= 1.0 {
                    self.drift_ph -= 1.0;
                }
                let cents = c.wander * (self.drift_ph * std::f64::consts::TAU).sin() as f32;
                let s = self.shift.tick([yl, yr], (cents / 1200.0).exp2());
                yl = s[0];
                yr = s[1];
            }
            // the leveler: holds the wet near the input's loudness (−12…+18 dB)
            self.dry_pow += (0.5 * (x[0] * x[0] + x[1] * x[1]) - self.dry_pow) * pow_a;
            self.wet_pow += (0.5 * (yl * yl + yr * yr) - self.wet_pow) * pow_a;
            // it learns only while there is input and a wet to match (silence leaves it be)
            if c.level && self.dry_pow > 1e-8 && self.wet_pow > 1e-9 && w[0] + w[1] + w[2] > 0.05 {
                // the wet fills what Through leaves, 2 dB under the input (room for Swell)
                let room = (1.0 - w[3] * w[3]).max(0.05) * 0.63;
                let want = (room * self.dry_pow / self.wet_pow.max(1e-10)).sqrt().clamp(0.25, 8.0);
                // Bloom's times: down in about 0.4 s, up in about 0.8 s
                let k = if want < self.lev { self.lev_k.0 } else { self.lev_k.1 };
                self.lev += (want - self.lev) * k;
            }
            let lev = if c.level { self.lev } else { 1.0 };
            let pump = if c.pulse_target == 1 && c.pulse_beats > 0.0 { 1.0 - c.pulse_depth * 0.9 * (1.0 - u) } else { 1.0 };
            l[i] = yl * lev * pump;
            r[i] = yr * lev * pump;
            dl[i] = x[0] * w[3];
            dr[i] = x[1] * w[3];
        }
    }

    pub fn latency(&self) -> usize {
        0
    }
}

impl Default for AudioIn {
    fn default() -> Self {
        Self::new()
    }
}

/// Pulse beats for a rate choice.
pub fn pulse_beats(i: usize) -> f64 {
    PULSE_BEATS[i.min(PULSE_BEATS.len() - 1)]
}
