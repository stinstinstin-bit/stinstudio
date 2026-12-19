//! Rotary mode, and [`Rotary`]: the rotating-speaker engine (Vertex's rotary bus module runs
//! this struct).
//!
//! Like the real cabinet: the input (summed to mono, as an organ feeds its speaker) is driven
//! through a tube-like asymmetric soft clip, then split at 800 Hz (Linkwitz-Riley 24 dB/oct).
//! The **horn** (treble) and the **drum** (bass baffle) each spin at their own speed; for each of
//! two mics (SPREAD sets their angle, up to 180° apart) every rotor gives a Doppler delay (the
//! horn's mouth moves towards and away from the mic), an amplitude swing and a directional
//! low-pass (bright when the horn faces the mic, dull when it faces away). DISTANCE moves the
//! mics back: less swing, less filter movement, more of the other mic's signal. The cabinet
//! colours the sum (Open, Closed, Small or Off).
//!
//! **Inertia**: each rotor's speed follows its target on an exponential curve, the horn fast
//! and the drum about four times slower (ACCEL scales both); Brake slows both to a stop over
//! BRAKE TIME. [`Rotary::speeds`] reports the live speeds (the display, and the brake test).

use std::f32::consts::TAU;

use super::super::super::shared::bands::Crossover;
use super::super::super::{flush, saturate_tanh, Biquad, FilterType};
use super::super::kit::{choice, Smooth};
use super::params::{idx, ROT_CABS, SLOTS};
use super::util::{DcBlock, Line};
use super::Ctl;

const LR4: usize = 3;
const XOVER_HZ: f64 = 800.0;

/// Time constant (s) of the horn's speed change at ACCEL `a` (0..1): 1.6 s slow to 0.25 s fast.
pub fn horn_tau(accel: f32) -> f32 {
    1.6 + (0.25 - 1.6) * accel.clamp(0.0, 1.0)
}
/// The drum is heavier: four times the horn's time constant.
pub fn drum_tau(accel: f32) -> f32 {
    4.0 * horn_tau(accel)
}

/// Everything a [`Rotary`] needs (plain units).
#[derive(Clone, Copy, Debug)]
pub struct RotaryIn {
    /// 0 slow, 1 fast, 2 brake
    pub speed: usize,
    pub accel: f32,
    /// -1 drum only .. 1 horn only
    pub balance: f32,
    pub distance: f32,
    pub drive: f32,
    /// 0..1 mic angle (1 = 180° apart)
    pub spread: f32,
    /// 0 off, 1 open, 2 closed, 3 small
    pub cab: usize,
    pub horn_slow: f32,
    pub horn_fast: f32,
    pub drum_slow: f32,
    pub drum_fast: f32,
    pub brake_s: f32,
}

impl Default for RotaryIn {
    fn default() -> Self {
        RotaryIn {
            speed: 0,
            accel: 0.5,
            balance: 0.0,
            distance: 0.4,
            drive: 0.2,
            spread: 0.7,
            cab: 1,
            horn_slow: 0.83,
            horn_fast: 6.75,
            drum_slow: 0.67,
            drum_fast: 5.9,
            brake_s: 2.0,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Rotary {
    sr: f32,
    p: RotaryIn,
    split: Crossover,
    horn_line: Line,
    drum_line: Line,
    horn_hz: f32,
    drum_hz: f32,
    horn_ang: f64,
    drum_ang: f64,
    lp: [f32; 4],
    cab: [[Biquad; 2]; 2],
    cab_set: usize,
    dc: [DcBlock; 2],
    drive: Smooth,
    balance: Smooth,
    distance: Smooth,
    spread: Smooth,
}

impl Rotary {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.split.set(XOVER_HZ, LR4, sr as f64);
        self.horn_line = Line::new((0.004 * sr) as usize + 8);
        self.drum_line = Line::new((0.004 * sr) as usize + 8);
        for d in &mut self.dc {
            d.prepare(sr);
        }
        for s in [&mut self.drive, &mut self.balance, &mut self.distance, &mut self.spread] {
            *s = Smooth::new(20.0, sr);
        }
        self.cab_set = usize::MAX;
        self.set_cab(self.p.cab);
        self.reset();
    }

    fn set_cab(&mut self, cab: usize) {
        if cab == self.cab_set {
            return;
        }
        self.cab_set = cab;
        let sr = self.sr;
        for ch in &mut self.cab {
            match cab {
                1 => {
                    ch[0].set(FilterType::Peak, sr, 2500.0, 0.9, 2.0);
                    ch[1].set(FilterType::Lowpass, sr, 9000.0, 0.707, 0.0);
                }
                2 => {
                    ch[0].set(FilterType::Peak, sr, 900.0, 0.8, 3.0);
                    ch[1].set(FilterType::Lowpass, sr, 5500.0, 0.707, 0.0);
                }
                3 => {
                    ch[0].set(FilterType::Highpass, sr, 120.0, 0.707, 0.0);
                    ch[1].set(FilterType::Lowpass, sr, 4000.0, 0.8, 0.0);
                }
                _ => {
                    ch[0].bypass();
                    ch[1].bypass();
                }
            }
        }
    }

    /// New settings (targets; the cabinet changes only when `discrete_ok`).
    pub fn set(&mut self, p: &RotaryIn, discrete_ok: bool, snap: bool) {
        let cab = if discrete_ok { p.cab } else { self.p.cab };
        self.p = *p;
        self.p.cab = cab;
        self.set_cab(cab);
        self.drive.set(p.drive.clamp(0.0, 1.0));
        self.balance.set(p.balance.clamp(-1.0, 1.0));
        self.distance.set(p.distance.clamp(0.0, 1.0));
        self.spread.set(p.spread.clamp(0.0, 1.0));
        if snap {
            for s in [&mut self.drive, &mut self.balance, &mut self.distance, &mut self.spread] {
                s.snap(s.target());
            }
            let (h, d) = self.targets();
            self.horn_hz = h;
            self.drum_hz = d;
        }
    }

    fn targets(&self) -> (f32, f32) {
        match self.p.speed {
            0 => (self.p.horn_slow, self.p.drum_slow),
            1 => (self.p.horn_fast, self.p.drum_fast),
            _ => (0.0, 0.0),
        }
    }

    /// The live rotor speeds (horn, drum) in Hz.
    pub fn speeds(&self) -> (f32, f32) {
        (self.horn_hz, self.drum_hz)
    }

    /// One frame in, the two mics out.
    #[inline]
    pub fn tick(&mut self, xl: f32, xr: f32) -> (f32, f32) {
        let sr = self.sr;
        if sr <= 0.0 {
            return (0.0, 0.0);
        }
        // inertia: exponential approach to the target speed
        let (th, td) = self.targets();
        let (tau_h, tau_d) = if self.p.speed == 2 {
            (self.p.brake_s.max(0.05), self.p.brake_s.max(0.05) * 1.3)
        } else {
            let slow_down = |t: f32, up: bool| if up { t } else { t * 1.4 };
            (slow_down(horn_tau(self.p.accel), th > self.horn_hz), slow_down(drum_tau(self.p.accel), td > self.drum_hz))
        };
        self.horn_hz += (th - self.horn_hz) * (1.0 - (-1.0 / (tau_h * sr)).exp());
        self.drum_hz += (td - self.drum_hz) * (1.0 - (-1.0 / (tau_d * sr)).exp());
        self.horn_hz = flush(self.horn_hz);
        self.drum_hz = flush(self.drum_hz);
        self.horn_ang = (self.horn_ang + self.horn_hz as f64 / sr as f64).fract();
        self.drum_ang = (self.drum_ang + self.drum_hz as f64 / sr as f64).fract();

        let drive = self.drive.next();
        let bal = self.balance.next();
        let dist = self.distance.next();
        let spread = self.spread.next();
        // drive: an asymmetric soft clip (even harmonics, like the tube amp), level-matched
        let x = 0.5 * (xl + xr);
        let g = 1.0 + 7.0 * drive * drive;
        let bias = 0.25 * drive;
        let y = (saturate_tanh(x * g + bias) - saturate_tanh(bias)) / g.sqrt();
        let x = x + (y - x) * drive.min(1.0).sqrt();
        let (lo, hi) = self.split.split(x as f64);
        let (lo, hi) = (lo as f32, hi as f32);
        self.horn_line.push(hi);
        self.drum_line.push(lo);
        let am_h = 0.7 - 0.4 * dist;
        let am_d = 0.35 - 0.2 * dist;
        let hg = (1.0 + bal).min(1.0);
        let dg = (1.0 - bal).min(1.0);
        let mut out = [0.0f32; 2];
        for (c, o) in out.iter_mut().enumerate() {
            let mic = if c == 0 { -0.25 * spread } else { 0.25 * spread };
            // horn: facing the mic when rel = 0
            let rel_h = TAU * (self.horn_ang as f32 - mic);
            let face = rel_h.cos();
            let d_h = (1.3 + 0.42 * face) * 0.001 * sr;
            let h = self.horn_line.read_cubic(d_h.max(2.0));
            let amp_h = 1.0 - am_h * (0.5 - 0.5 * face);
            // directional low-pass: 2.5 kHz facing away, 16 kHz facing
            let fc = 2500.0 + (16_000.0 - 2500.0) * (0.5 + 0.5 * face) * (1.0 - 0.5 * dist) + 6000.0 * dist;
            let a = 1.0 - (-TAU * fc.min(0.45 * sr) / sr).exp();
            self.lp[c] += (h * amp_h - self.lp[c]) * a;
            let rel_d = TAU * (self.drum_ang as f32 - mic);
            let face_d = rel_d.cos();
            let d_d = (1.0 + 0.12 * face_d) * 0.001 * sr;
            let d = self.drum_line.read_cubic(d_d.max(2.0));
            let amp_d = 1.0 - am_d * (0.5 - 0.5 * face_d);
            let fd = 1800.0 + 2000.0 * (0.5 + 0.5 * face_d);
            let ad = 1.0 - (-TAU * fd / sr).exp();
            self.lp[2 + c] += (d * amp_d - self.lp[2 + c]) * ad;
            *o = self.lp[c] * hg + self.lp[2 + c] * dg;
            self.lp[c] = flush(self.lp[c]);
            self.lp[2 + c] = flush(self.lp[2 + c]);
        }
        // distance: the mics hear more of each other (and the room)
        let x = 0.4 * dist;
        let (l, r) = (out[0] + x * (out[1] - out[0]), out[1] + x * (out[0] - out[1]));
        let l = self.cab[0][0].tick(l);
        let l = self.cab[0][1].tick(l);
        let r = self.cab[1][0].tick(r);
        let r = self.cab[1][1].tick(r);
        (self.dc[0].tick(l), self.dc[1].tick(r))
    }

    pub fn reset(&mut self) {
        self.split.reset();
        self.horn_line.clear();
        self.drum_line.clear();
        self.lp = [0.0; 4];
        for ch in &mut self.cab {
            for b in ch.iter_mut() {
                b.reset();
            }
        }
        for d in &mut self.dc {
            d.reset();
        }
        let (h, d) = self.targets();
        self.horn_hz = h;
        self.drum_hz = d;
        self.horn_ang = 0.0;
        self.drum_ang = 0.25;
    }
}

/// Rotary mode's settings from the table.
pub fn rotary_in(v: &[f32; SLOTS]) -> RotaryIn {
    RotaryIn {
        speed: choice(v[idx::ROT_SPEED], 3),
        accel: v[idx::ROT_ACCEL] * 0.01,
        balance: v[idx::ROT_BALANCE] * 0.01,
        distance: v[idx::ROT_DISTANCE] * 0.01,
        drive: v[idx::ROT_DRIVE] * 0.01,
        spread: v[idx::ROT_SPREAD] * 0.01,
        cab: choice(v[idx::ROT_CAB], ROT_CABS.len()),
        horn_slow: v[idx::ROT_HORN_SLOW],
        horn_fast: v[idx::ROT_HORN_FAST],
        drum_slow: v[idx::ROT_DRUM_SLOW],
        drum_fast: v[idx::ROT_DRUM_FAST],
        brake_s: v[idx::ROT_BRAKE],
    }
}

/// Rotary mode (the engine plus its control hookup).
#[derive(Clone, Debug, Default)]
pub struct RotaryMode {
    pub rot: Rotary,
}

impl RotaryMode {
    pub fn prepare(&mut self, sr: f32) {
        self.rot.prepare(sr);
    }
    pub fn control(&mut self, v: &[f32; SLOTS], cx: &Ctl) {
        self.rot.set(&rotary_in(v), cx.discrete_ok, cx.snap);
    }
    #[inline]
    pub fn tick(&mut self, xl: f32, xr: f32) -> (f32, f32) {
        self.rot.tick(xl, xr)
    }
    pub fn reset(&mut self) {
        self.rot.reset();
    }
}
