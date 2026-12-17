//! Bass mode, at the oversampled rate: a guaranteed mono, phase-true sub under a driven,
//! squashed, talking top.
//!
//! ```text
//! in ─ sub split (LR, 6–48 dB) ─┬─ sub: mono ─ clean drive ─ Kick Room duck ─ sub level ─ all-passes ─┐
//!                               └─ top: (Throat pre) ─ 3 bands ─ shape ─ squash ─ level ─ (Throat post)
//!                                       ─ width ─ side guard ─ top level ──────────────────────────────┴─ +
//! ```
//!
//! The sub is the mean of both channels, so it is mono by construction; the side guard (a
//! 144 dB/oct high-pass on the top's side signal at the crossover, after every nonlinearity)
//! keeps distortion products of the top out of the stereo low end. The sub runs through the
//! top split's all-passes, so with everything clean the two halves sum to an all-pass (flat).
//!
//! Throat: three formant band-passes morphing A–E–I–O–U, and/or a feedback comb (≤ 95 %, soft
//! limited) whose pitch can follow the song key or the played note. Kick Room ducks only the
//! sub, from the key input or on a tempo-synced curve.

use super::params::*;
use super::shapes::{drive_db, ShapeChan, ShapeSetup, SHAPES};
use super::util::{db, follow_hz, soft2, Ctl, Fade, Line, Ramp};
use crate::dsp::shared::bands::{Crossover, CrossoverAllpass, Splitter, Topology};
use crate::dsp::shared::detector::{coef, from_db, to_db};
use crate::dsp::shared::shaper::{adaa_eq_taps, AdaaEq};
use crate::dsp::shared::svf::{Svf, SvfCoefs};

/// Formant centres (Hz) and gains of the vowels A, E, I, O, U (bass-voice formants).
const FORMANTS: [[(f32, f32); 3]; 5] = [
    [(650.0, 1.0), (1080.0, 0.5), (2650.0, 0.45)],
    [(400.0, 1.0), (1700.0, 0.35), (2600.0, 0.35)],
    [(290.0, 1.0), (1870.0, 0.15), (2800.0, 0.25)],
    [(400.0, 1.0), (800.0, 0.35), (2600.0, 0.1)],
    [(350.0, 1.0), (600.0, 0.1), (2700.0, 0.05)],
];

fn vowel(x: f32) -> [(f32, f32); 3] {
    let x = x.clamp(0.0, 4.0);
    let i = (x.floor() as usize).min(3);
    let t = x - i as f32;
    let mut o = [(0.0, 0.0); 3];
    for (k, f) in o.iter_mut().enumerate() {
        let (a, b) = (FORMANTS[i][k], FORMANTS[i + 1][k]);
        // glide the frequency on a log scale
        *f = ((a.0.ln() + (b.0.ln() - a.0.ln()) * t).exp(), a.1 + (b.1 - a.1) * t);
    }
    o
}

#[derive(Clone, Copy, Default)]
struct TopBand {
    sh: [[ShapeChan; 2]; 2],
    setup: [Option<ShapeSetup>; 2],
    cur: usize,
    fade: Fade,
    fading: bool,
    g: Ramp,
    comp: Ramp,
    lvl: Ramp,
    env: f32,
    sq_db: f32,
}

#[derive(Default)]
struct Throat {
    f: [[Svf; 3]; 2],
    c: [SvfCoefs; 3],
    gains: [Ramp; 3],
    line: [Line; 2],
    hz: f32,
    amt: Ramp,
    vmix: Ramp,
    cmix: Ramp,
    fb: Ramp,
    delay: Ramp,
    last: [f32; 2],
}

impl Throat {
    fn reset(&mut self) {
        self.f = Default::default();
        for l in &mut self.line {
            l.clear();
        }
        self.last = [0.0; 2];
    }

    #[inline]
    fn tick(&mut self, x: [f32; 2]) -> [f32; 2] {
        let a = self.amt.next();
        let vm = self.vmix.next();
        let cm = self.cmix.next();
        let fb = self.fb.next();
        let d = self.delay.next();
        let g = [self.gains[0].next(), self.gains[1].next(), self.gains[2].next()];
        if a <= 0.0 {
            return x;
        }
        let mut out = x;
        for ch in 0..2 {
            let mut y = x[ch];
            if vm > 0.0 {
                let mut v = 0.0;
                for k in 0..3 {
                    let (_, bp, _) = self.f[ch][k].tick(&self.c[k], y);
                    v += bp * g[k];
                }
                y += vm * (2.0 * v - y);
            }
            if cm > 0.0 {
                let r = self.line[ch].read(d);
                let w = y + fb * soft2(r);
                self.line[ch].push(w);
                // normalized so a held note at the comb's pitch stays near unity
                y += cm * (w * (1.0 - fb) - y);
            } else {
                self.line[ch].push(y);
            }
            out[ch] = x[ch] + a * (y - x[ch]);
        }
        out
    }
}

#[derive(Default)]
pub struct Bass {
    sub_x: [Crossover; 2],
    sub_ap: [CrossoverAllpass; 2],
    top: [Splitter; 2],
    bands: [TopBand; 3],
    sub_sh: ShapeChan,
    sub_setup: Option<ShapeSetup>,
    sub_g: Ramp,
    sub_comp: Ramp,
    sub_lvl: Ramp,
    duck: Ramp,
    duck_env: f32,
    top_lvl: Ramp,
    width: Ramp,
    guard: [Crossover; 3],
    throat: Throat,
    pre_throat: bool,
    eq: [AdaaEq; 2],
    taps: [[f32; 3]; 5],
    set: (f32, usize, f32, f32),
    sr: f32,
    factor: usize,
    gen: u32,
    satt: f32,
    srel: f32,
    sq_k: (f32, f32),
    fresh: bool,
    pub ducked_db: f32,
}

impl Bass {
    pub fn prepare(&mut self, base_sr: f32) {
        for (i, f) in [1usize, 2, 4, 8, 16].iter().enumerate() {
            self.taps[i] = adaa_eq_taps(base_sr * *f as f32);
        }
        // the comb reaches 30 Hz at 16 × the base rate
        let len = (base_sr * 16.0 / 30.0) as usize + 8;
        for l in &mut self.throat.line {
            l.alloc(len);
        }
        self.sr = 0.0;
        self.fresh = true;
    }

    pub fn reset(&mut self) {
        for x in self.sub_x.iter_mut().chain(self.guard.iter_mut()) {
            x.reset();
        }
        for a in &mut self.sub_ap {
            a.reset();
        }
        for s in &mut self.top {
            s.reset();
        }
        for b in &mut self.bands {
            for s in b.sh.iter_mut().flatten() {
                s.reset();
            }
            b.fading = false;
            b.env = 0.0;
        }
        self.sub_sh.reset();
        self.throat.reset();
        for e in &mut self.eq {
            e.reset();
        }
        self.duck_env = 0.0;
        self.fresh = true;
    }

    /// Whether `v` changes the split's slope (structural: Forge ducks around it).
    pub fn structural(&self, v: &[f32; N]) -> bool {
        self.sr != 0.0 && crate::dsp::suite::kit::choice(v[B_SLOPE], 8) != self.set.1
    }

    /// One control block. `key_peak` is the key input's peak over the block (0 without one).
    pub fn control(&mut self, c: &Ctl, key_peak: f32) {
        let sr = c.sr;
        let rate_changed = sr != self.sr || c.factor != self.factor;
        self.sr = sr;
        self.factor = c.factor;
        let steps = c.n;
        let xo = c.get(B_XOVER).clamp(20.0, 0.4 * sr);
        let slope = c.pick(B_SLOPE, 8);
        let x1 = c.get(B_X1).max(xo * 1.5).min(0.4 * sr);
        let x2 = c.get(B_X2).max(x1 * 1.5).min(0.45 * sr);
        let set = (xo, slope, x1, x2);
        if set != self.set || rate_changed {
            for ch in 0..2 {
                self.sub_x[ch].set(xo as f64, slope, sr as f64);
                self.top[ch].set(3, &[x1 as f64, x2 as f64], 3, Topology::Coherent, sr as f64);
                if slope != self.set.1 || rate_changed {
                    self.sub_x[ch].reset();
                }
            }
            for g in &mut self.guard {
                g.set(xo as f64, 7, sr as f64);
            }
            // the sub passes the top split's two all-passes (mono, one chain)
            self.sub_ap[0].set(x1 as f64, 3, sr as f64);
            self.sub_ap[1].set(x2 as f64, 3, sr as f64);
            self.set = set;
        }
        if rate_changed {
            self.satt = coef(5.0, sr);
            self.srel = coef(100.0, sr);
            self.sub_setup = None;
            for b in &mut self.bands {
                b.setup = [None; 2];
            }
            self.throat.hz = f32::NAN;
        }
        let fresh = self.fresh || rate_changed;
        let set_ramp = |r: &mut Ramp, t: f32| if fresh { r.snap(t) } else { r.set(t, steps) };
        // sub: clean drive on a soft curve
        let sub_drive = c.pct(B_SUBDRIVE);
        if self.sub_setup.map(|s| s.adaa) != Some(c.adaa) {
            let s = ShapeSetup::new(22, sr, c.adaa, 0.0, 0);
            self.sub_sh.configure(&s);
            self.sub_setup = Some(s);
        }
        let sg = db(18.0 * sub_drive * sub_drive);
        set_ramp(&mut self.sub_g, sg);
        set_ramp(&mut self.sub_comp, 1.0 / sg.sqrt());
        set_ramp(&mut self.sub_lvl, c.gain(BASS_SUB));
        // Kick Room: duck the sub
        let kick = c.pct(BASS_KICK);
        let rel = c.get(B_K_REL).max(5.0);
        let dt_ms = steps as f32 / c.factor as f32 / (sr / c.factor as f32) * 1000.0;
        let depth = if kick > 0.0 {
            if c.pick(B_K_SRC, 2) == 0 {
                let over = (to_db(key_peak) - c.get(B_K_THR)).max(0.0);
                let hit = (over / 12.0).min(1.0);
                self.duck_env = hit.max(self.duck_env * (-dt_ms / rel).exp());
                self.duck_env
            } else if c.playing && c.bpm > 0.0 {
                let beats = DIV_BEATS[c.pick(B_K_RATE, DIV_BEATS.len())];
                let end_beat = c.beat + steps as f64 / sr as f64 * c.bpm / 60.0;
                let t_ms = end_beat.rem_euclid(beats) * 60_000.0 / c.bpm;
                (-(t_ms as f32) / rel).exp()
            } else {
                0.0
            }
        } else {
            0.0
        };
        let duck_db = -36.0 * kick * depth;
        self.ducked_db = duck_db;
        set_ramp(&mut self.duck, from_db(duck_db));
        // top bands
        let shape = c.pick(BASS_SHAPE, SHAPES.len());
        let drive = c.get(BASS_DRIVE);
        let squash = c.pct(BASS_SQUASH);
        let time = c.pct(B_SQTIME).max(0.1);
        self.sq_k = (coef(4.0 * time, sr), coef(80.0 * time, sr));
        for bi in 0..3 {
            let want = ShapeSetup::new(shape, sr, c.adaa, drive, self.gen);
            let b = &mut self.bands[bi];
            let cur = b.setup[b.cur];
            if cur.is_none() || fresh {
                b.setup[b.cur] = Some(want);
                for ch in &mut b.sh[b.cur] {
                    ch.configure(&want);
                }
            } else if cur.map(|s| s.id != shape || s.blend != want.blend) == Some(true) && !b.fading {
                self.gen = self.gen.wrapping_add(1);
                let want = ShapeSetup { gen: self.gen, ..want };
                let nx = 1 - b.cur;
                for ch in &mut b.sh[nx] {
                    ch.reset();
                    ch.configure(&want);
                }
                b.setup[nx] = Some(want);
                b.cur = nx;
                b.fade.start(20.0, sr);
                b.fading = true;
            }
            let g = db(drive_db(drive, SHAPES[shape].max_db) + c.get(B_DRV + bi));
            set_ramp(&mut b.g, g);
            set_ramp(&mut b.comp, 1.0 / g.sqrt());
            set_ramp(&mut b.lvl, c.gain(B_LVL + bi));
            b.sq_db = squash;
        }
        set_ramp(&mut self.top_lvl, c.gain(B_TOP));
        set_ramp(&mut self.width, c.pct(BASS_WIDTH));
        // Throat
        let th = &mut self.throat;
        let mode = c.pick(B_TH_MODE, 3);
        self.pre_throat = c.pick(B_TH_POS, 2) == 0;
        let res = c.pct(B_TH_RES);
        let q = 2.0 + 14.0 * res;
        let vw = vowel(c.get(B_TH_VOWEL));
        for k in 0..3 {
            th.c[k] = SvfCoefs::new(vw[k].0.min(0.45 * sr), q, sr);
            // the band-pass peaks at `q`: normalize so each formant tops out at its own gain
            set_ramp(&mut th.gains[k], vw[k].1 / q);
        }
        let hz = follow_hz(c.pick(B_TH_FOLLOW, 3), c.pick(B_TH_OCT, 5) + 1, c.get(B_TH_HZ), c.song_root, c.note).clamp(20.0, 4000.0);
        th.hz = hz;
        // read before the push: the loop is one sample longer than the read
        let d = (sr / hz - 1.0).clamp(2.0, (th.line[0].capacity().max(4) - 3) as f32);
        set_ramp(&mut th.delay, d);
        set_ramp(&mut th.amt, c.pct(BASS_THROAT));
        set_ramp(&mut th.vmix, if mode == 1 { 0.0 } else { 1.0 });
        set_ramp(&mut th.cmix, if mode == 0 { 0.0 } else { 1.0 });
        set_ramp(&mut th.fb, c.pct(B_TH_FB).min(0.95));
        self.fresh = false;
    }

    fn taps(&self) -> [f32; 3] {
        self.taps[crate::dsp::shared::oversample::stages(self.factor)]
    }

    /// The comb's pitch now (Hz).
    pub fn comb_hz(&self) -> f32 {
        self.throat.hz
    }

    #[inline]
    pub fn tick(&mut self, l: f32, r: f32, adaa: bool) -> (f32, f32) {
        let (lo_l, hi_l) = self.sub_x[0].split(l as f64);
        let (lo_r, hi_r) = self.sub_x[1].split(r as f64);
        // sub: mono by construction
        let sub = 0.5 * (lo_l + lo_r) as f32;
        let sg = self.sub_g.next();
        let s = if let Some(setup) = self.sub_setup { self.sub_sh.tick(&setup, sub * sg, 0.0, 0.0) * self.sub_comp.next() } else { sub };
        let s = s * self.sub_lvl.next() * self.duck.next();
        let s = self.sub_ap[0].run(s as f64);
        let s = self.sub_ap[1].run(s) as f32;
        // top
        let mut top = [hi_l as f32, hi_r as f32];
        if self.pre_throat {
            top = self.throat.tick(top);
        }
        let mut bl = [0.0f64; 6];
        let mut br = [0.0f64; 6];
        self.top[0].split(top[0] as f64, &mut bl);
        self.top[1].split(top[1] as f64, &mut br);
        let (satt, srel) = self.sq_k;
        let mut sum = [0.0f32; 2];
        for (bi, b) in self.bands.iter_mut().enumerate() {
            let g = b.g.next();
            let comp = b.comp.next();
            let lvl = b.lvl.next();
            let w = if b.fading { b.fade.next() } else { 1.0 };
            let x = [bl[bi] as f32 * g, br[bi] as f32 * g];
            let mut y = [0.0f32; 2];
            for (slot, weight) in [(b.cur, w), (1 - b.cur, 1.0 - w)] {
                if weight <= 0.0 {
                    continue;
                }
                let Some(setup) = b.setup[slot] else { continue };
                for ch in 0..2 {
                    y[ch] += weight * b.sh[slot][ch].tick(&setup, x[ch], 0.0, 0.0);
                }
            }
            if b.fading && b.fade.done() {
                b.fading = false;
            }
            let mut gain = comp * lvl;
            if b.sq_db > 0.0 {
                let a = (y[0].abs().max(y[1].abs())) * comp;
                b.env += (a - b.env) * if a > b.env { satt } else { srel };
                let thr = -10.0 - 20.0 * b.sq_db;
                let over = to_db(b.env) - thr;
                let red = if over > 0.0 { -over * 0.8 } else { 0.0 };
                gain *= from_db(red + (-thr) * 0.4 * b.sq_db);
            }
            sum[0] += y[0] * gain;
            sum[1] += y[1] * gain;
        }
        if !self.pre_throat {
            sum = self.throat.tick(sum);
        }
        // width, then the side guard (after every nonlinearity), then the top level
        let w = self.width.next();
        let m = 0.5 * (sum[0] + sum[1]);
        let side = 0.5 * (sum[0] - sum[1]) * w;
        let mut side = side as f64;
        for g in &mut self.guard {
            side = g.split(side).1;
        }
        let side = side as f32;
        let tl = self.top_lvl.next();
        let (mut ol, mut or) = ((m + side) * tl + s, (m - side) * tl + s);
        if adaa {
            let t = self.taps();
            ol = self.eq[0].tick(&t, ol);
            or = self.eq[1].tick(&t, or);
        }
        (ol, or)
    }
}
