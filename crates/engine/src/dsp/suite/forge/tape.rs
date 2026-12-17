//! Tape mode, at the oversampled rate: a console, a tape machine and a clipper.
//!
//! ```text
//! input ─ console (voicing, crosstalk) ─ record EQ ─ tape saturation (formulation, bias)
//!       ─ tape compression ─ playback EQ ─ head bump ─ HF loss ─ wow and flutter ─ hiss ─ clipper
//! ```
//!
//! The record EQ (NAB or IEC pre-emphasis) is undone on playback exactly, so a clean pass is
//! flat apart from the head bump and the speed's HF loss. Wow and flutter read a delay line
//! around a fixed centre ([`CENTER_MS`], always in the reported latency, so moving Wow never
//! moves the latency). Hiss is scaled with the oversampling factor so its level in the audible
//! band does not change with Quality; it follows the transport (fades out when stopped).

use super::params::*;
use super::shapes::{ShapeChan, ShapeSetup};
use super::util::{chain, db, Ctl, Line, Noise, Ramp};
use crate::dsp::shared::bands::{Bq, Ft};
use crate::dsp::shared::detector::{coef, from_db, to_db};
use crate::dsp::shared::noise::Pink;
use crate::dsp::shared::shaper::{adaa_eq_taps, AdaaEq, Blend, Kind, Shaper};

/// Centre of the wow and flutter delay, ms (base-rate whole samples, see [`center`]).
pub const CENTER_MS: f32 = 3.0;

/// The delay centre in base-rate samples at `sr`.
pub fn center(sr: f32) -> usize {
    (CENTER_MS * 0.001 * sr).round() as usize
}

/// Console voicing → shape id.
const CONSOLE_SHAPE: [usize; 4] = [18, 17, 19, 27];
/// Formulation → (shape id, HF loss scale, saturation scale).
const FORM: [(usize, f32, f32); 5] = [(6, 1.0, 1.0), (7, 1.0, 1.35), (9, 0.8, 0.9), (8, 0.55, 1.2), (10, 0.7, 1.0)];
/// Speed → (head bump Hz, HF loss corner Hz, wow scale).
const SPEED: [(f32, f32, f32); 4] = [(35.0, 9_000.0, 1.6), (50.0, 14_000.0, 1.2), (70.0, 20_000.0, 1.0), (110.0, 26_000.0, 0.8)];

#[derive(Default)]
pub struct Tape {
    con: [ShapeChan; 2],
    con_setup: Option<ShapeSetup>,
    tape: [ShapeChan; 2],
    tape_setup: Option<ShapeSetup>,
    clip: [Shaper; 2],
    clip_lin: [f32; 2],
    con_lin: [f32; 2],
    eq: [[AdaaEq; 3]; 2],
    taps: [[f32; 3]; 5],
    rec: [[Bq; 2]; 2],
    play: [[Bq; 2]; 2],
    bump: [Bq; 2],
    hf: [Bq; 2],
    line: [Line; 2],
    hiss: [Pink; 2],
    rng: Noise,
    wow_ph: f64,
    flut_ph: f64,
    env: f32,
    tr_fast: [f32; 2],
    tr_slow: [f32; 2],
    // ramps
    gin: Ramp,
    con_amt: Ramp,
    con_g: Ramp,
    xt: Ramp,
    sat_g: Ramp,
    bias: Ramp,
    comp: Ramp,
    wow: Ramp,
    flut: Ramp,
    hiss_g: Ramp,
    clip_w: Ramp,
    clip_g: Ramp,
    ceil: Ramp,
    run: Ramp,
    ctype: usize,
    wow_hz: f32,
    set: (usize, usize, usize, f32),
    sr: f32,
    factor: usize,
    ck: (f32, f32, f32, f32),
    center: f32,
    fresh: bool,
}

impl Tape {
    pub fn prepare(&mut self, base_sr: f32) {
        for (i, f) in [1usize, 2, 4, 8, 16].iter().enumerate() {
            self.taps[i] = adaa_eq_taps(base_sr * *f as f32);
        }
        // centre plus the deepest wow at the highest factor
        let len = ((CENTER_MS * 2.2) * 0.001 * base_sr * 16.0) as usize + 16;
        for l in &mut self.line {
            l.alloc(len);
        }
        self.sr = 0.0;
        self.fresh = true;
    }

    pub fn reset(&mut self) {
        for c in self.con.iter_mut().chain(self.tape.iter_mut()) {
            c.reset();
        }
        for s in &mut self.clip {
            s.reset();
        }
        self.clip_lin = [0.0; 2];
        self.con_lin = [0.0; 2];
        for e in self.eq.iter_mut().flatten() {
            e.reset();
        }
        for f in self.rec.iter_mut().chain(self.play.iter_mut()).flatten() {
            f.reset();
        }
        for f in self.bump.iter_mut().chain(self.hf.iter_mut()) {
            f.reset();
        }
        for l in &mut self.line {
            l.clear();
        }
        self.hiss = [Pink::default(); 2];
        self.rng = Noise::new(0x7a9e_0001);
        self.wow_ph = 0.0;
        self.flut_ph = 0.0;
        self.env = 0.0;
        self.tr_fast = [0.0; 2];
        self.tr_slow = [0.0; 2];
        self.fresh = true;
    }

    /// Whether the hiss is on (the tail is then endless while playing).
    pub fn hissing(&self) -> bool {
        self.hiss_g.v > 0.0
    }

    pub fn control(&mut self, c: &Ctl) {
        let sr = c.sr;
        let rate_changed = sr != self.sr || c.factor != self.factor;
        self.sr = sr;
        self.factor = c.factor;
        self.center = (center(sr / c.factor as f32) * c.factor) as f32;
        let steps = c.n;
        let fresh = self.fresh || rate_changed;
        let set_ramp = |r: &mut Ramp, t: f32| if fresh { r.snap(t) } else { r.set(t, steps) };
        let cv = c.pick(T_CVOICE, 4);
        let form = c.pick(T_FORM, 5);
        let speed = c.pick(T_SPEED, 4);
        let eqm = c.pick(T_EQ, 2);
        let bumpv = c.pct(T_BUMP);
        let set = (cv, form, speed + 4 * eqm, bumpv);
        if set != self.set || rate_changed || self.con_setup.map(|s| s.adaa) != Some(c.adaa) {
            let cs = ShapeSetup::new(CONSOLE_SHAPE[cv], sr, c.adaa, 0.0, 1);
            let ts = ShapeSetup::new(FORM[form].0, sr, c.adaa, 0.0, 1);
            for ch in 0..2 {
                self.con[ch].configure(&cs);
                self.tape[ch].configure(&ts);
                // record EQ: NAB lifts the top earlier and more than IEC
                let (f, g) = if eqm == 0 { (3180.0, 6.0) } else { (4500.0, 5.0) };
                self.rec[ch][0].set(Ft::HighShelf, f, 0.7, g, sr as f64);
                self.rec[ch][1].set(Ft::LowShelf, 50.0, 0.7, if eqm == 0 { 3.0 } else { 0.0 }, sr as f64);
                self.play[ch][0].set(Ft::HighShelf, f, 0.7, -g, sr as f64);
                self.play[ch][1].set(Ft::LowShelf, 50.0, 0.7, if eqm == 0 { -3.0 } else { 0.0 }, sr as f64);
                let (bhz, hf, _) = SPEED[speed];
                self.bump[ch].set(Ft::Peak, bhz as f64, 1.2, (4.0 * bumpv) as f64, sr as f64);
                let hfc = (hf * FORM[form].1).min(0.45 * sr);
                self.hf[ch].set(Ft::Lowpass, hfc as f64, 0.6, 0.0, sr as f64);
            }
            self.con_setup = Some(cs);
            self.tape_setup = Some(ts);
            self.set = set;
        }
        if rate_changed {
            self.ck = (coef(20.0, sr), coef(200.0, sr), coef(0.3, sr), coef(30.0, sr));
        }
        let con = c.pct(T_CONSOLE);
        set_ramp(&mut self.gin, c.gain(T_INPUT));
        set_ramp(&mut self.con_amt, con);
        set_ramp(&mut self.con_g, db(12.0 * con));
        set_ramp(&mut self.xt, 0.1 * c.pct(T_XTALK));
        set_ramp(&mut self.sat_g, 0.5 * FORM[form].2);
        set_ramp(&mut self.bias, 0.2 * c.pct(T_BIAS));
        set_ramp(&mut self.comp, c.pct(T_COMP));
        let ws = SPEED[speed].2;
        set_ramp(&mut self.wow, c.pct(T_WOW) * ws * CENTER_MS * 0.9e-3 * sr);
        set_ramp(&mut self.flut, c.pct(T_FLUTTER) * 0.08e-3 * sr);
        self.wow_hz = 0.6 / ws;
        // −54 dBFS at 100 %, the same in-band level at every factor
        set_ramp(&mut self.hiss_g, c.pct(T_HISS) * from_db(-54.0) * (c.factor as f32).sqrt());
        let clip = c.pct(T_CLIP);
        set_ramp(&mut self.clip_w, if clip > 0.0 { 1.0 } else { 0.0 });
        set_ramp(&mut self.clip_g, db(18.0 * clip));
        set_ramp(&mut self.ceil, c.gain(T_CEIL));
        let run = if c.playing { 1.0 } else { 0.0 };
        if fresh {
            self.run.snap(run);
        } else {
            self.run.set(run, if c.playing { steps } else { steps * 8 });
        }
        self.ctype = c.pick(T_CTYPE, 4);
        self.fresh = false;
    }

    fn taps(&self) -> [f32; 3] {
        self.taps[crate::dsp::shared::oversample::stages(self.factor)]
    }

    #[inline]
    pub fn tick(&mut self, l: f32, r: f32, adaa: bool) -> (f32, f32) {
        let t = self.taps();
        let gin = self.gin.next();
        let ca = self.con_amt.next();
        let cg = self.con_g.next();
        let xt = self.xt.next();
        let sg = self.sat_g.next();
        let bias = self.bias.next();
        let comp = self.comp.next();
        let wow = self.wow.next();
        let flut = self.flut.next();
        let hg = self.hiss_g.next() * self.run.next();
        let cw = self.clip_w.next();
        let clg = self.clip_g.next();
        let ceil = self.ceil.next().max(1e-3);
        let x = [l * gin, r * gin];
        let x = [x[0] + xt * x[1], x[1] + xt * x[0]];
        let (Some(cs), Some(ts)) = (self.con_setup, self.tape_setup) else { return (l, r) };
        // tape compression: slow, level-dependent, on the linked level
        let a = x[0].abs().max(x[1].abs());
        self.env += (a - self.env) * if a > self.env { self.ck.0 } else { self.ck.1 };
        let red = if comp > 0.0 { from_db(-comp * 0.5 * (to_db(self.env) + 18.0).clamp(0.0, 18.0)) } else { 1.0 };
        let sr = self.sr / self.factor as f32;
        let wow_dt = self.wow_hz as f64 / (sr as f64 * self.factor as f64);
        self.wow_ph = (self.wow_ph + wow_dt).fract();
        self.flut_ph = (self.flut_ph + 6.3 / (sr as f64 * self.factor as f64)).fract();
        let mut out = [0.0f32; 2];
        for ch in 0..2 {
            // console: blend of clean and the voiced curve (linear part unchanged)
            let lin = |v: f32, prev: &mut f32| {
                let o = if adaa { 0.5 * (v + *prev) } else { v };
                *prev = v;
                o
            };
            let mut v = x[ch];
            let shaped = self.con[ch].tick(&cs, v * cg, 0.0, 0.0) / cg;
            // ShapeChan delays by half a sample under ADAA: the clean path does the same
            let clean = lin(v, &mut self.con_lin[ch]);
            v = clean + ca * (shaped - clean);
            if adaa {
                v = self.eq[ch][0].tick(&t, v);
            }
            // tape
            v = chain(&mut self.rec[ch], v as f64) as f32;
            let s = self.tape[ch].tick(&ts, v * sg * red, bias, 0.0) / (sg * red);
            let mut v2 = chain(&mut self.play[ch], s as f64) as f32;
            if adaa {
                v2 = self.eq[ch][1].tick(&t, v2);
            }
            v2 = self.hf[ch].tick(self.bump[ch].tick(v2 as f64)) as f32;
            // wow and flutter
            self.line[ch].push(v2);
            let side = if ch == 0 { 0.0 } else { 0.25 };
            let mo = wow * ((self.wow_ph + side) * std::f64::consts::TAU).sin() as f32
                + flut * ((self.flut_ph + side) * std::f64::consts::TAU).sin() as f32;
            v2 = self.line[ch].read(self.center + mo);
            if hg > 0.0 {
                let w = self.rng.white();
                v2 += hg * self.hiss[ch].next(w);
            }
            // clipper
            let u = v2 * clg / ceil;
            let ty = self.ctype;
            let ceil_eff = if ty == 3 {
                // transient pass: the ceiling lifts with the transient's excess
                let a = u.abs();
                self.tr_fast[ch] += (a - self.tr_fast[ch]) * self.ck.2;
                self.tr_slow[ch] += (a - self.tr_slow[ch]) * self.ck.3;
                1.0 + (self.tr_fast[ch] - self.tr_slow[ch]).max(0.0)
            } else {
                1.0
            };
            let blend = match ty {
                0 => Blend::one(Kind::Tanh),
                1 => Blend::one(Kind::Hard),
                _ => Blend::one(Kind::Knee(0.6)),
            };
            let y = self.clip[ch].tick(&blend, ty as u32 + 1, u / ceil_eff, 0.0, adaa) * ceil_eff * ceil / clg;
            let lin_y = lin(v2, &mut self.clip_lin[ch]);
            let mut o = lin_y + cw * (y - lin_y);
            if adaa {
                o = self.eq[ch][2].tick(&t, o);
            }
            out[ch] = o;
        }
        (out[0], out[1])
    }

    /// ADAA stages in series (each adds [`ADAA_DELAY`](crate::dsp::shared::shaper::ADAA_DELAY)).
    pub const ADAA_UNITS: usize = 3;
}
