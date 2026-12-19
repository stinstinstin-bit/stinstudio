//! The four macros, each a small view onto a suite engine (no private copies of their DSP):
//!
//! - **Swell**: an embedded [`Expanse`] in Space mode ("Long Drift" wash, shimmer above 60 %),
//!   run 100 % wet; Grove adds the wet under the dry.
//! - **Haze**: an embedded [`Forge`] in Wear mode, voiced as a phone mic (Small Speaker tone,
//!   noise, wobble, a lower rate and fewer bits, band-limited); Forge's own mix does the blend.
//! - **Pump**: the engine's pump curves (`dsp/pump.rs`, `pump_curves.json`), read on the song's
//!   beat; it ducks the wet tail (and in Layers the dry at half depth).
//! - **Drift**'s width: a light two-tap chorus. The modulation plugin (Gyre) owns chorus and
//!   width and is another lane's; this one is Grove's stand-in until Gyre plugs in.

use std::sync::OnceLock;

use crate::processor::{ProcessCtx, Processor};

use super::super::super::shared::delayline::DelayLine;
use super::super::expanse::{params as xp, Expanse};
use super::super::forge::{params as fp, Forge};
use super::super::kit;

/// An engine the macro feeds stays running this long after its macro reaches 0 (its tail).
const HANG_S: f32 = 12.0;

/// Expanse's values for Swell `s` (0..1), written into `v` (a full value set).
pub fn swell_values(s: f32, v: &mut [f32]) {
    let s = s.clamp(0.0, 1.0);
    v[xp::idx::MODE] = 0.0; // Space
    v[xp::idx::SPACE_SHAPE] = 4.0; // Long Drift
    v[xp::idx::SPACE_TIME] = 700.0;
    v[xp::idx::SPACE_DENSITY] = 75.0;
    v[xp::idx::SPACE_FB] = 45.0 + 40.0 * s;
    v[xp::idx::SPACE_MOTION] = 40.0;
    v[xp::idx::SPACE_SHIM] = ((s - 0.6) / 0.4).clamp(0.0, 1.0) * 70.0;
    v[xp::idx::MIX] = 100.0;
}

/// Expanse's values for the Audio in Shimmer corner at amount `a` (0..1).
pub fn shimmer_values(a: f32, v: &mut [f32]) {
    v[xp::idx::MODE] = 0.0;
    v[xp::idx::SPACE_SHAPE] = 14.0; // Halo
    v[xp::idx::SPACE_TIME] = 900.0;
    v[xp::idx::SPACE_DENSITY] = 80.0;
    v[xp::idx::SPACE_FB] = 70.0;
    v[xp::idx::SPACE_MOTION] = 35.0;
    v[xp::idx::SPACE_SHIM] = 100.0 * a.clamp(0.0, 1.0);
    v[xp::idx::MIX] = 100.0;
}

/// An embedded Expanse run 100 % wet, its values mapped from one amount: Swell (with
/// [`swell_values`]) and the Audio in Shimmer corner (with [`shimmer_values`]).
pub struct Swell {
    pub fx: Expanse,
    vals: Box<[f32; xp::SLOTS]>,
    set: f32,
    hang: usize,
    map: fn(f32, &mut [f32]),
}

impl Swell {
    pub fn new() -> Self {
        Self::with_map(swell_values)
    }

    pub fn with_map(map: fn(f32, &mut [f32])) -> Self {
        Swell { fx: Expanse::new(), vals: xp::defaults(), set: -1.0, hang: 0, map }
    }

    pub fn prepare(&mut self, sr: f32, max_block: usize, s: f32) {
        (self.map)(s, &mut self.vals[..]);
        self.fx.set_values(&self.vals[..]);
        self.set = s;
        self.fx.prepare(sr, max_block);
        self.hang = 0;
    }

    /// Moves the stage to `s` (copies only).
    pub fn set(&mut self, s: f32) {
        // a fresh value set only when the setting moved audibly (Expanse smooths the rest)
        if (s - self.set).abs() > 1e-3 {
            (self.map)(s, &mut self.vals[..]);
            self.fx.set_values(&self.vals[..]);
            self.set = s;
        }
    }

    /// Runs the wet over `l`/`r` in place. Returns false (and leaves the buffers alone) while
    /// the stage is idle: Swell at 0 and its tail long gone.
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx, active: bool, sr: f32) -> bool {
        if active {
            self.hang = (HANG_S * sr) as usize;
        } else if self.hang == 0 {
            return false;
        } else {
            self.hang = self.hang.saturating_sub(l.len());
        }
        self.fx.process(l, r, ctx);
        true
    }

    pub fn reset(&mut self) {
        self.fx.reset();
        self.hang = 0;
    }
}

impl Default for Swell {
    fn default() -> Self {
        Self::new()
    }
}

/// Row indices of Forge's table that Haze writes (found once, off the audio thread).
#[derive(Clone, Copy, Debug)]
struct HazeRows {
    mode: usize,
    mix: usize,
    os: usize,
    noise: usize,
    wobble: usize,
    drive: usize,
    digital: usize,
    ntype: usize,
    tmode: usize,
    srate: usize,
    bits: usize,
    lowcut: usize,
    highcut: usize,
    flutter: usize,
}

fn rows() -> &'static HazeRows {
    static R: OnceLock<HazeRows> = OnceLock::new();
    R.get_or_init(|| {
        let t = fp::table();
        let f = |id: &str| kit::index_of(t, id).unwrap_or_else(|| panic!("forge row {id}"));
        HazeRows {
            mode: f("mode"),
            mix: f("mix"),
            os: f("os"),
            noise: f("wear.noise"),
            wobble: f("wear.wobble"),
            drive: f("wear.drive"),
            digital: f("wear.digital"),
            ntype: f("wear.ntype"),
            tmode: f("wear.tmode"),
            srate: f("wear.srate"),
            bits: f("wear.bits"),
            lowcut: f("wear.lowcut"),
            highcut: f("wear.highcut"),
            flutter: f("wear.flutter"),
        }
    })
}

/// Forge's values for Haze `h` (0..1) on top of `v` (a full value set): a phone-mic lo-fi.
pub fn haze_values(h: f32, v: &mut [f32]) {
    let h = h.clamp(0.0, 1.0);
    let r = rows();
    v[r.mode] = 3.0; // Wear
    v[r.os] = 0.0; // 1×: lo-fi needs no oversampling
    v[r.mix] = (h * 200.0).min(100.0);
    v[r.noise] = 30.0 * h;
    v[r.wobble] = 45.0 * h;
    v[r.flutter] = 30.0;
    v[r.drive] = 25.0 * h;
    v[r.digital] = 40.0 * h;
    v[r.ntype] = 6.0; // Room
    v[r.tmode] = 2.0; // Small Speaker
    v[r.srate] = 22_000.0 * (0.35f32).powf(h);
    v[r.bits] = 16.0 - 6.0 * h;
    v[r.lowcut] = 20.0 * (15.0f32).powf(h);
    v[r.highcut] = 20_000.0 * (0.25f32).powf(h);
}

/// The Haze stage.
pub struct Haze {
    pub fx: Forge,
    vals: Box<[f32; fp::N]>,
    set: f32,
    /// 0 = bypassed, 1 = Forge's output; moves over [`XF_S`] when Haze turns on or off.
    xf: f32,
    xf_step: f32,
    scratch: [Vec<f32>; 2],
}

/// Haze's bypass crossfade (s): Forge Wear reports a few ms of latency, so going in and out
/// of it fades instead of jumping.
const XF_S: f32 = 0.03;

impl Haze {
    pub fn new() -> Self {
        let fx = Forge::new();
        let mut vals = Box::new([0.0f32; fp::N]);
        vals.copy_from_slice(fx.values());
        Haze { fx, vals, set: -1.0, xf: 0.0, xf_step: 1.0, scratch: [Vec::new(), Vec::new()] }
    }

    pub fn prepare(&mut self, sr: f32, max_block: usize, h: f32) {
        haze_values(h, &mut self.vals[..]);
        self.fx.set_values(&self.vals[..]);
        self.set = h;
        self.fx.prepare(sr, max_block);
        self.xf = if h > 0.0 { 1.0 } else { 0.0 };
        self.xf_step = 1.0 / (XF_S * sr).max(1.0);
        self.scratch = [vec![0.0; max_block.max(1)], vec![0.0; max_block.max(1)]];
    }

    pub fn set(&mut self, h: f32) {
        if (h - self.set).abs() > 1e-3 || (h == 0.0) != (self.set == 0.0) {
            haze_values(h, &mut self.vals[..]);
            self.fx.set_values(&self.vals[..]);
            self.set = h;
        }
    }

    /// The latency while Haze is in (samples).
    pub fn latency(&self) -> usize {
        if self.xf > 0.0 {
            self.fx.latency_samples()
        } else {
            0
        }
    }

    /// Runs in place over `l`/`r` (at most `max_block` frames).
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        let on = self.set > 0.0;
        if !on && self.xf <= 0.0 {
            return;
        }
        let n = l.len().min(self.scratch[0].len());
        let [sl, sr] = &mut self.scratch;
        sl[..n].copy_from_slice(&l[..n]);
        sr[..n].copy_from_slice(&r[..n]);
        self.fx.process(&mut sl[..n], &mut sr[..n], ctx);
        if self.xf >= 1.0 && on {
            l[..n].copy_from_slice(&sl[..n]);
            r[..n].copy_from_slice(&sr[..n]);
            return;
        }
        for i in 0..n {
            self.xf = if on { (self.xf + self.xf_step).min(1.0) } else { (self.xf - self.xf_step).max(0.0) };
            let a = (self.xf * std::f32::consts::FRAC_PI_2).sin();
            let b = (self.xf * std::f32::consts::FRAC_PI_2).cos();
            l[i] = l[i] * b + sl[i] * a;
            r[i] = r[i] * b + sr[i] * a;
        }
    }

    pub fn reset(&mut self) {
        self.fx.reset();
    }
}

impl Default for Haze {
    fn default() -> Self {
        Self::new()
    }
}

/// The four pump curves as 512-step gain tables (built once, off the audio thread).
pub fn pump_tables() -> &'static [[f32; 513]; 4] {
    static T: OnceLock<Box<[[f32; 513]; 4]>> = OnceLock::new();
    T.get_or_init(|| {
        let curves = crate::dsp::pump::curves();
        let mut t = Box::new([[1.0f32; 513]; 4]);
        for (k, name) in super::params::PUMP_CURVE_NAMES.iter().enumerate() {
            if let Some(c) = curves.iter().find(|c| c.name == *name) {
                let slot = crate::model::WarpSlot { name: c.name.clone(), points: c.points.clone() };
                for (i, v) in t[k].iter_mut().enumerate() {
                    *v = crate::dsp::pump::curve_gain(&slot, c.knee, i as f64 / 512.0, 0.0);
                }
            }
        }
        t
    })
}

/// The pump's gain at `phase` (0..1 through one cycle) for curve `c` and depth `d` (0..1).
#[inline]
pub fn pump_gain(tables: &[[f32; 513]; 4], c: usize, phase: f64, d: f32) -> f32 {
    let t = &tables[c.min(3)];
    let x = phase.rem_euclid(1.0) * 512.0;
    let i = (x as usize).min(511);
    let f = (x - i as f64) as f32;
    let g = t[i] + (t[i + 1] - t[i]) * f;
    1.0 - d.clamp(0.0, 1.0) * (1.0 - g)
}

/// Drift's width: two modulated taps, one per side, moving in opposite directions.
pub struct Chorus {
    lines: [DelayLine; 2],
    ph: f64,
    sr: f32,
}

impl Default for Chorus {
    fn default() -> Self {
        Chorus { lines: [DelayLine::empty(), DelayLine::empty()], ph: 0.0, sr: 48_000.0 }
    }
}

impl Chorus {
    pub fn prepare(&mut self, sr: f32) {
        let n = (0.03 * sr) as usize + 8;
        self.lines = [DelayLine::new(n), DelayLine::new(n)];
        self.sr = sr;
        self.ph = 0.0;
    }

    pub fn reset(&mut self) {
        for d in self.lines.iter_mut() {
            d.clear();
        }
        self.ph = 0.0;
    }

    /// One frame; `amt` 0..1 (the Drift macro). The phase runs on the frame clock.
    #[inline]
    pub fn tick(&mut self, x: (f32, f32), amt: f32) -> (f32, f32) {
        self.ph += 0.31 / self.sr as f64;
        if self.ph >= 1.0 {
            self.ph -= 1.0;
        }
        let s = (self.ph * std::f64::consts::TAU).sin() as f32;
        let base = 0.012 * self.sr;
        let dep = 0.003 * self.sr * amt;
        let wl = self.lines[0].read_cubic(base + dep * s);
        let wr = self.lines[1].read_cubic(base - dep * s);
        self.lines[0].push(x.0);
        self.lines[1].push(x.1);
        let m = 0.35 * amt;
        (x.0 + m * (wl - x.0), x.1 + m * (wr - x.1))
    }
}
