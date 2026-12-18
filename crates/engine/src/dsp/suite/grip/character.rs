//! Character: the colour a compressor adds, as a bounded saturation stage run at 1–16× (the
//! shared half-band oversampler), before or after the gain. Five voices: Valve (even
//! harmonics, soft), Diode (harder, asymmetric), Air (saturates only the top and adds it back:
//! brightness), Tape (soft, rounded highs) and FET (the engine FET's colour curve). Every curve
//! has unit slope at zero (drive changes colour, not level) and a ceiling; a DC blocker follows
//! the asymmetric ones. Drift is a slow, tiny random wander of the wet level (±0.15 dB).

use crate::dsp::saturate_tanh;
use crate::dsp::shared::detector::{coef, from_db};
use crate::dsp::shared::oversample::{self, Downsampler, Frame, Upsampler};

pub const V_OFF: usize = 0;
pub const V_VALVE: usize = 1;
pub const V_DIODE: usize = 2;
pub const V_AIR: usize = 3;
pub const V_TAPE: usize = 4;
pub const V_FET: usize = 5;

#[derive(Clone, Copy, Default)]
struct Ch {
    up: Upsampler,
    down: Downsampler,
    hp: f32,
    hp_x: f32,
    lp: f32,
    dc_x: f32,
    dc_y: f32,
}

/// The stereo saturation stage.
#[derive(Clone, Copy, Default)]
pub struct Character {
    ch: [Ch; 2],
    /// The dry path's matching up/down pair and DC blocker (no curve), so a blend of dry and
    /// coloured signal has no comb.
    dry: [Ch; 2],
    voice: usize,
    factor: usize,
    /// Pre-gain into the curve (1 + 6·drive).
    k: f32,
    hp_c: f32,
    lp_c: f32,
    dc_c: f32,
    sr: f32,
}

impl Character {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.dc_c = 1.0 - coef(1000.0 / (std::f32::consts::TAU * 5.0), sr);
        self.set(self.voice, 0.0, self.factor.max(1));
    }

    /// Voice, drive 0..1, oversampling factor (applied structurally: change it only while the
    /// output is ducked).
    pub fn set(&mut self, voice: usize, drive: f32, factor: usize) {
        self.voice = voice;
        self.k = 1.0 + 6.0 * drive.clamp(0.0, 1.5);
        let f = oversample::normalize(factor.max(1));
        if f != self.factor {
            self.factor = f;
            for c in self.ch.iter_mut().chain(self.dry.iter_mut()) {
                c.up.set_factor(f);
                c.down.set_factor(f);
            }
        }
        let hsr = self.sr.max(8000.0) * self.factor as f32;
        // Air's top band from 3 kHz; Tape's rounded highs from 14 kHz
        self.hp_c = (-std::f32::consts::TAU * 3000.0 / hsr).exp();
        self.lp_c = 1.0 - (-std::f32::consts::TAU * 14_000.0f32.min(0.45 * hsr) / hsr).exp();
    }

    pub fn active(&self) -> bool {
        self.voice != V_OFF
    }

    pub fn factor(&self) -> usize {
        self.factor
    }

    /// Latency of the stage, base-rate samples (0 when off or at 1×).
    pub fn latency(&self) -> usize {
        if self.active() {
            oversample::latency_samples(self.factor)
        } else {
            0
        }
    }

    pub fn reset(&mut self) {
        for c in self.ch.iter_mut().chain(self.dry.iter_mut()) {
            c.up.reset();
            c.down.reset();
            c.hp = 0.0;
            c.hp_x = 0.0;
            c.lp = 0.0;
            c.dc_x = 0.0;
            c.dc_y = 0.0;
        }
    }

    #[inline]
    fn curve(&self, c: &mut Ch, x: f32) -> f32 {
        let k = self.k;
        let u = x * k;
        let y = match self.voice {
            V_VALVE => {
                // biased tanh: mostly even harmonics
                let b = 0.2;
                (saturate_tanh(u + b) - saturate_tanh(b)) / (1.0 - saturate_tanh(b) * saturate_tanh(b))
            }
            V_DIODE => {
                if u >= 0.0 {
                    u / (1.0 + u)
                } else {
                    saturate_tanh(u * 0.8) / 0.8
                }
            }
            V_AIR => {
                // a one-pole high-pass picks the top; only that is driven and added back
                let hp = self.hp_c * (c.hp + x - c.hp_x);
                c.hp = crate::dsp::flush(hp);
                c.hp_x = x;
                return x + 0.25 * saturate_tanh(hp * k * 2.0) * (k - 1.0) / k;
            }
            V_TAPE => {
                c.lp += (saturate_tanh(u) - c.lp) * self.lp_c;
                c.lp = crate::dsp::flush(c.lp);
                return c.lp / k;
            }
            V_FET => {
                // the engine FET's colour (even harmonics), bounded
                let d = 0.06 * (k - 1.0);
                let v = x + d * x * x - 0.5 * d * x * x * x;
                return v.clamp(-1.5, 1.5);
            }
            _ => return x,
        };
        y / k
    }

    /// One stereo sample.
    #[inline]
    pub fn tick(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.active() {
            return (l, r);
        }
        let mut out = [l, r];
        for (i, x) in [l, r].into_iter().enumerate() {
            let mut c = self.ch[i];
            let y = if self.factor > 1 {
                let mut fr: Frame = [0.0; oversample::MAX_FACTOR];
                c.up.process(x, &mut fr);
                for s in fr[..self.factor].iter_mut() {
                    *s = self.curve(&mut c, *s);
                }
                c.down.process(&fr)
            } else {
                self.curve(&mut c, x)
            };
            // DC blocker (asymmetric curves)
            let o = y - c.dc_x + self.dc_c * c.dc_y;
            c.dc_x = y;
            c.dc_y = crate::dsp::flush(o);
            self.ch[i] = c;
            out[i] = o;
        }
        (out[0], out[1])
    }
}

impl Character {
    /// The dry path's match: the same oversampler pair and DC blocker as [`Character::tick`],
    /// with no curve (a pass-through when the stage is off).
    #[inline]
    pub fn tick_dry(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.active() {
            return (l, r);
        }
        let mut out = [l, r];
        for (i, x) in [l, r].into_iter().enumerate() {
            let c = &mut self.dry[i];
            let y = if self.factor > 1 {
                let mut fr: Frame = [0.0; oversample::MAX_FACTOR];
                c.up.process(x, &mut fr);
                c.down.process(&fr)
            } else {
                x
            };
            let o = y - c.dc_x + self.dc_c * c.dc_y;
            c.dc_x = y;
            c.dc_y = crate::dsp::flush(o);
            out[i] = o;
        }
        (out[0], out[1])
    }
}

/// Drift: a slow random wander of the wet level, ±0.15 dB, deterministic from reset.
#[derive(Clone, Copy, Default)]
pub struct Drift {
    seed: u32,
    v: f32,
    w: f32,
    k: f32,
    n: u32,
}

impl Drift {
    pub fn prepare(&mut self, sr: f32) {
        self.k = coef(800.0, sr / 64.0);
        self.reset();
    }
    pub fn reset(&mut self) {
        self.seed = 0x1234_5678;
        self.v = 0.0;
        self.w = 0.0;
        self.n = 0;
    }
    /// One sample: the linear gain.
    #[inline]
    pub fn tick(&mut self) -> f32 {
        if self.n == 0 {
            self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let r = (self.seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0;
            self.w += (r - self.w) * self.k;
            self.v += (self.w - self.v) * self.k;
        }
        self.n = (self.n + 1) % 64;
        from_db((self.v * 4.0).clamp(-1.0, 1.0) * 0.15)
    }
}
