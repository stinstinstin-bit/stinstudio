//! Shift mode, and the reusable engines Vertex's frequency shifter and ring mod run:
//! [`Hilbert`], [`FreqShifter`], [`RingMod`] and the shifting echo.
//!
//! **Hilbert**: two chains of second-order all-passes (in z⁻², the polyphase half-band design
//! of Valenzuela and Constantinides as hiir computes it, moved by a quarter of the sample rate)
//! whose outputs stay 90° apart. The coefficients are computed in `prepare` for the sample rate,
//! with the transition band put at 20 Hz and as many sections as it takes (up to 2 × 10) for
//! the phase error to stay small; Eco uses fewer. **Frequency shifting** (Bode style):
//! `I·cos − Q·sin` moves every partial up by the carrier, `I·cos + Q·sin` down; Both sends up
//! left and down right. **Ring mod** multiplies by a sine, triangle or (rounded) square carrier,
//! key- or MIDI-tracked if asked, then a DC blocker. **Shifting echo**: a delay (to 2 s, synced
//! or free) with the shifter inside the loop (each repeat moves further), feedback to 110 %
//! through a soft limiter, low and high cut in the loop, stereo or mono in.

use std::f64::consts::PI as PI64;

use super::super::super::flush;
use super::super::super::shared::svf::Svf;
use super::super::kit::{choice, Smooth};
use super::lfo::DIV_BEATS;
use super::params::{idx, SLOTS};
use super::util::{limit, Coefs, DcBlock, Line};
use super::{key_freq, Ctl};

/// Most all-pass sections per Hilbert path.
pub const MAX_SECTIONS: usize = 10;
/// Longest echo (s).
pub const ECHO_MAX_S: f32 = 2.0;

// ---------------------------------------------------------------- coefficient design

fn acc_num(q: f64, order: usize, c: usize) -> f64 {
    let mut acc = 0.0;
    let mut j = 1.0;
    let mut i = 0;
    loop {
        let t = q.powi((i * (i + 1)) as i32) * ((2 * i + 1) as f64 * c as f64 * PI64 / order as f64).sin() * j;
        acc += t;
        j = -j;
        i += 1;
        if t.abs() < 1e-100 || i > 60 {
            break;
        }
    }
    acc
}

fn acc_den(q: f64, order: usize, c: usize) -> f64 {
    let mut acc = 0.0;
    let mut j = -1.0;
    let mut i = 1;
    loop {
        let t = q.powi((i * i) as i32) * ((2 * i) as f64 * c as f64 * PI64 / order as f64).cos() * j;
        acc += t;
        j = -j;
        i += 1;
        if t.abs() < 1e-100 || i > 60 {
            break;
        }
    }
    acc
}

/// The `n` all-pass coefficients of a polyphase half-band with transition width `tbw` (relative
/// to the sample rate, 0 < tbw < 0.5), ascending.
pub fn design(n: usize, tbw: f64, out: &mut [f64; 2 * MAX_SECTIONS]) {
    let k = ((1.0 - 2.0 * tbw) * PI64 / 4.0).tan();
    let k = k * k;
    let kk = (1.0 - k * k).powf(0.25);
    let e = 0.5 * (1.0 - kk) / (1.0 + kk);
    let e4 = e.powi(4);
    let q = e * (1.0 + e4 * (2.0 + e4 * (15.0 + 150.0 * e4)));
    let order = 2 * n + 1;
    for (i, o) in out.iter_mut().enumerate().take(n) {
        let c = i + 1;
        let num = acc_num(q, order, c) * q.powf(0.25);
        let den = acc_den(q, order, c) + 0.5;
        let ww = num / den;
        let wwsq = ww * ww;
        let x = ((1.0 - wwsq * k) * (1.0 - wwsq / k)).sqrt() / (1.0 + wwsq);
        *o = (1.0 - x) / (1.0 + x);
    }
}

/// Coefficients needed for `att_db` of half-band rejection at transition `tbw` (odd order).
pub fn sections_for(att_db: f64, tbw: f64) -> usize {
    let k = ((1.0 - 2.0 * tbw) * PI64 / 4.0).tan();
    let k = k * k;
    let kk = (1.0 - k * k).powf(0.25);
    let e = 0.5 * (1.0 - kk) / (1.0 + kk);
    let e4 = e.powi(4);
    let q = e * (1.0 + e4 * (2.0 + e4 * (15.0 + 150.0 * e4)));
    let a = 10f64.powf(-att_db / 10.0);
    let a = a / (1.0 - a);
    let mut order = ((a * a / 16.0).ln() / q.ln()).ceil() as usize;
    if order % 2 == 0 {
        order += 1;
    }
    (order.max(3) - 1) / 2
}

// ---------------------------------------------------------------- Hilbert

/// A 90° phase-splitting pair (see the module docs).
#[derive(Clone, Copy, Debug)]
pub struct Hilbert {
    /// path A (even coefficients), path B (odd), each up to MAX_SECTIONS sections
    ca: [f32; MAX_SECTIONS],
    cb: [f32; MAX_SECTIONS],
    na: usize,
    nb: usize,
    xa: [[f32; 2]; MAX_SECTIONS],
    ya: [[f32; 2]; MAX_SECTIONS],
    xb: [[f32; 2]; MAX_SECTIONS],
    yb: [[f32; 2]; MAX_SECTIONS],
    prev: f32,
}

impl Default for Hilbert {
    fn default() -> Self {
        Hilbert {
            ca: [0.0; MAX_SECTIONS],
            cb: [0.0; MAX_SECTIONS],
            na: 0,
            nb: 0,
            xa: [[0.0; 2]; MAX_SECTIONS],
            ya: [[0.0; 2]; MAX_SECTIONS],
            xb: [[0.0; 2]; MAX_SECTIONS],
            yb: [[0.0; 2]; MAX_SECTIONS],
            prev: 0.0,
        }
    }
}

impl Hilbert {
    /// Designs for `sr` with the band's low edge at `low_hz`; `eco` uses fewer sections.
    pub fn prepare(&mut self, sr: f32, low_hz: f32, eco: bool) {
        let tbw = (low_hz as f64 / sr as f64).clamp(1e-5, 0.2);
        let att = if eco { 60.0 } else { 90.0 };
        let n = sections_for(att, tbw).clamp(2, 2 * MAX_SECTIONS);
        let mut c = [0.0f64; 2 * MAX_SECTIONS];
        design(n, tbw, &mut c);
        self.na = 0;
        self.nb = 0;
        for (i, v) in c.iter().take(n).enumerate() {
            if i % 2 == 0 {
                self.ca[self.na] = *v as f32;
                self.na += 1;
            } else {
                self.cb[self.nb] = *v as f32;
                self.nb += 1;
            }
        }
        self.reset();
    }

    /// Sections in use (both paths).
    pub fn sections(&self) -> usize {
        self.na + self.nb
    }

    #[inline]
    fn chain(c: &[f32], x: &mut [[f32; 2]], y: &mut [[f32; 2]], mut u: f32) -> f32 {
        // (c − z⁻²)/(1 − c·z⁻²): y = c·(u + y₂) − u₂
        for k in 0..c.len() {
            let out = flush(c[k] * (u + y[k][1]) - x[k][1]);
            x[k][1] = x[k][0];
            x[k][0] = u;
            y[k][1] = y[k][0];
            y[k][0] = out;
            u = out;
        }
        u
    }

    /// One sample in, (I, Q) out: Q lags I by 90°.
    #[inline]
    pub fn tick(&mut self, x: f32) -> (f32, f32) {
        let i = Self::chain(&self.ca[..self.na], &mut self.xa[..self.na], &mut self.ya[..self.na], x);
        let q = Self::chain(&self.cb[..self.nb], &mut self.xb[..self.nb], &mut self.yb[..self.nb], self.prev);
        self.prev = x;
        (i, q)
    }

    pub fn reset(&mut self) {
        self.xa = [[0.0; 2]; MAX_SECTIONS];
        self.ya = [[0.0; 2]; MAX_SECTIONS];
        self.xb = [[0.0; 2]; MAX_SECTIONS];
        self.yb = [[0.0; 2]; MAX_SECTIONS];
        self.prev = 0.0;
    }
}

/// A Bode-style frequency shifter (one channel).
#[derive(Clone, Copy, Debug, Default)]
pub struct FreqShifter {
    pub hil: Hilbert,
    phase: f64,
}

impl FreqShifter {
    pub fn prepare(&mut self, sr: f32, eco: bool) {
        self.hil.prepare(sr, 20.0, eco);
        self.phase = 0.0;
    }
    /// One sample shifted by `hz` (≥ 0): (up, down).
    #[inline]
    pub fn tick(&mut self, x: f32, hz: f32, sr: f32) -> (f32, f32) {
        let (i, q) = self.hil.tick(x);
        let (s, c) = (std::f64::consts::TAU * self.phase).sin_cos();
        self.phase = (self.phase + hz.max(0.0) as f64 / sr as f64).fract();
        let (a, b) = (i * c as f32, q * s as f32);
        (a - b, a + b)
    }
    pub fn reset(&mut self) {
        self.hil.reset();
        self.phase = 0.0;
    }
}

/// A ring modulator (one channel): sine, triangle or rounded square carrier.
#[derive(Clone, Copy, Debug, Default)]
pub struct RingMod {
    phase: f64,
    dc: DcBlock,
}

impl RingMod {
    pub fn prepare(&mut self, sr: f32) {
        self.dc.prepare(sr);
        self.phase = 0.0;
    }
    /// The carrier at `p` (0..1), bounded to ±1.
    #[inline]
    pub fn carrier(wave: usize, p: f64) -> f32 {
        let s = (std::f64::consts::TAU * p).sin() as f32;
        match wave {
            1 => {
                let p = p.fract() as f32;
                if p < 0.25 {
                    4.0 * p
                } else if p < 0.75 {
                    2.0 - 4.0 * p
                } else {
                    4.0 * p - 4.0
                }
            }
            2 => (4.0 * s).tanh() / 4f32.tanh(),
            _ => s,
        }
    }
    #[inline]
    pub fn tick(&mut self, x: f32, hz: f32, wave: usize, sr: f32) -> f32 {
        let c = Self::carrier(wave, self.phase);
        self.phase = (self.phase + hz.max(0.0) as f64 / sr as f64).fract();
        self.dc.tick(x * c)
    }
    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.dc.reset();
    }
}

// ---------------------------------------------------------------- Shift mode

#[derive(Clone, Debug, Default)]
pub struct Shift {
    sr: f32,
    kind: usize,
    dir: usize,
    key: usize,
    wave: usize,
    mono_in: bool,
    shifter: [FreqShifter; 2],
    loop_shift: [FreqShifter; 2],
    ring: [RingMod; 2],
    line: [Line; 2],
    lc: [Svf; 2],
    hc: [Svf; 2],
    tone: [Svf; 2],
    lc_c: Coefs,
    hc_c: Coefs,
    tone_c: Coefs,
    amount: Smooth,
    fb: Smooth,
    delay: Smooth,
    tone_hz: f32,
    eco: bool,
}

impl Shift {
    pub fn prepare(&mut self, sr: f32, eco: bool) {
        self.sr = sr;
        self.eco = eco;
        for s in self.shifter.iter_mut().chain(self.loop_shift.iter_mut()) {
            s.prepare(sr, eco);
        }
        for r in &mut self.ring {
            r.prepare(sr);
        }
        self.line = [Line::new((ECHO_MAX_S * sr) as usize + 8), Line::new((ECHO_MAX_S * sr) as usize + 8)];
        self.amount = Smooth::new(20.0, sr);
        self.fb = Smooth::new(20.0, sr);
        self.delay = Smooth::new(60.0, sr);
        self.reset();
    }

    pub fn control(&mut self, v: &[f32; SLOTS], cx: &Ctl) {
        let sr = self.sr;
        if cx.discrete_ok {
            self.kind = choice(v[idx::SH_TYPE], 3);
            self.dir = choice(v[idx::SH_DIR], 3);
            self.key = choice(v[idx::SH_KEY], 3);
            self.wave = choice(v[idx::SH_CARRIER], 3);
            self.mono_in = v[idx::SH_MONOIN] >= 0.5;
        }
        let hz = match key_freq(self.key, cx) {
            Some(f) => f * v[idx::SH_OCTAVE].round().exp2(),
            None => v[idx::SH_AMOUNT],
        };
        self.amount.set(hz.clamp(0.0, 0.45 * sr));
        self.fb.set((v[idx::SH_FB] * 0.01).clamp(-1.1, 1.1));
        let d = if v[idx::SH_SYNC] >= 0.5 {
            let beats = DIV_BEATS[choice(v[idx::SH_DIV], DIV_BEATS.len())];
            (beats * 60.0 / cx.bpm.max(1.0)) as f32
        } else {
            v[idx::SH_DELAY] * 0.001
        };
        self.delay.set((d * sr).clamp(2.0, ECHO_MAX_S * sr));
        if cx.snap {
            for s in [&mut self.amount, &mut self.fb, &mut self.delay] {
                s.snap(s.target());
            }
        }
        self.lc_c = Coefs::new(v[idx::SH_LOWCUT], 0.707, sr);
        self.hc_c = Coefs::new(v[idx::SH_HIGHCUT], 0.707, sr);
        self.tone_hz = v[idx::SH_TONE];
        self.tone_c = Coefs::new(self.tone_hz, 0.707, sr);
    }

    #[inline]
    pub fn tick(&mut self, xl: f32, xr: f32) -> (f32, f32) {
        let sr = self.sr;
        let hz = self.amount.next();
        let fb = self.fb.next();
        let d = self.delay.next();
        let (xl, xr) = if self.mono_in && self.kind == 2 { (0.5 * (xl + xr), 0.5 * (xl + xr)) } else { (xl, xr) };
        let x = [xl, xr];
        let mut y = [0.0f32; 2];
        for c in 0..2 {
            // which sideband this channel takes: Both = up left, down right
            let up = match self.dir {
                0 => true,
                1 => false,
                _ => c == 0,
            };
            y[c] = match self.kind {
                1 => self.ring[c].tick(x[c], hz, self.wave, sr),
                2 => {
                    let e = self.line[c].read_cubic(d);
                    let (u, dn) = self.loop_shift[c].tick(e, hz, sr);
                    let s = if up { u } else { dn };
                    let (_, _, hp) = self.lc[c].tick(&self.lc_c.0, s);
                    let (lp, _, _) = self.hc[c].tick(&self.hc_c.0, hp);
                    self.line[c].push(flush(x[c] + limit(fb * lp, 1.5)));
                    e
                }
                _ => {
                    let (u, dn) = self.shifter[c].tick(x[c], hz, sr);
                    if up {
                        u
                    } else {
                        dn
                    }
                }
            };
        }
        if self.tone_hz < 19_500.0 {
            let (a, _, _) = self.tone[0].tick(&self.tone_c.0, y[0]);
            let (b, _, _) = self.tone[1].tick(&self.tone_c.0, y[1]);
            (a, b)
        } else {
            (y[0], y[1])
        }
    }

    pub fn reset(&mut self) {
        for s in self.shifter.iter_mut().chain(self.loop_shift.iter_mut()) {
            s.reset();
        }
        for r in &mut self.ring {
            r.reset();
        }
        for l in &mut self.line {
            l.clear();
        }
        for f in self.lc.iter_mut().chain(self.hc.iter_mut()).chain(self.tone.iter_mut()) {
            f.reset();
        }
    }

    /// `None` at or past 100 % feedback in Echo (it may sustain).
    pub fn tail_s(&self) -> Option<f32> {
        if self.kind != 2 {
            return Some(0.02);
        }
        let fb = self.fb.target().abs().max(self.fb.value().abs());
        if fb >= 0.999 {
            return None;
        }
        let repeats = (140.0 / (-20.0 * fb.clamp(1e-3, 0.999).log10())).max(1.0);
        Some(self.delay.target().max(self.delay.value()) / self.sr.max(1.0) * repeats + 0.05)
    }
}
