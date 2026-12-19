//! One Carve band at run time: its filter in the current engine (ZDF, Natural or Classic), its
//! placement in the stereo field, its dynamics, and the crossfades that keep every change
//! clean.
//!
//! - **Engines.** *Zdf* runs [`eqband`] sections (zero latency, clean while moving). *Natural*
//!   runs the same design as magnitude-matched biquads ([`super::natural`]). *Classic* runs the
//!   old `Eq`'s RBJ biquads with its exact coefficient recipe, for bands moved over from
//!   Legacy, so a converted project sounds the same.
//! - **Smoothing.** Frequency and Q glide in the log domain, gain and slope linearly, at the
//!   control rate (every [`super::CTL`] samples, ~20 ms), and land exactly on their targets.
//! - **Crossfades.** A change that alters a band's structure (shape, number of sections, place,
//!   engine) starts the new filter from rest and fades it in over the old one in 30 ms; turning
//!   a band on or off blends it with the dry signal over 30 ms.
//! - **Dynamics.** A peak follower on the band's own signal (by its placement), on the key, or
//!   neither (*Beat*: a tempo-locked curve that rises over the attack time from every beat and
//!   falls over the release, the same dip on the same sample every beat). The follower runs
//!   through the band's own band-pass (or wide). Every control tick the level goes through a
//!   soft-knee gain computer (threshold manual or auto, ratio, knee) and the signed range: a
//!   negative range cuts when loud, a positive one lifts, both on top of the static gain.

use crate::dsp::shared::detector::{coef, hinge, to_db};
use crate::dsp::shared::eqband::{self as eqband, BandSpec, Coefs, Design, Shape, State};
use crate::dsp::{Biquad, FilterType};

use super::natural::{NatCoefs, NatState};
use super::params::*;

/// Crossfade time for structure changes and on/off, seconds.
pub const XF_S: f32 = 0.03;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Engine {
    #[default]
    Zdf,
    Natural,
    Classic,
}

/// What forces a crossfade when it changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Key {
    pub shape: Shape,
    pub n_sos: u8,
    pub n_fo: u8,
    pub place: u8,
    pub engine: Engine,
}

/// The legacy shapes the old `Eq` had, as its band kind (0 lowcut … 7 tilt).
pub fn classic_kind(s: Shape) -> Option<u8> {
    Some(match s {
        Shape::LowCut => 0,
        Shape::LowShelf => 1,
        Shape::Bell => 2,
        Shape::HighShelf => 3,
        Shape::HighCut => 4,
        Shape::Notch => 5,
        Shape::BandPass => 6,
        Shape::TiltShelf => 7,
        _ => return None,
    })
}

/// One filter instance of a band.
#[derive(Clone, Copy)]
pub struct Core {
    pub key: Key,
    pub spec: BandSpec,
    pub design: Design,
    zdf: Coefs,
    st: [State; 2],
    nat: NatCoefs,
    nst: [NatState; 2],
    cls: [[Biquad; 4]; 2],
    cls_n: usize,
    cls_tilt: f32,
}

impl Default for Core {
    fn default() -> Self {
        Core {
            key: Key::default(),
            spec: BandSpec::default(),
            design: Design::default(),
            zdf: Coefs::default(),
            st: [State::default(); 2],
            nat: NatCoefs::default(),
            nst: [NatState::default(); 2],
            cls: [[Biquad::default(); 4]; 2],
            cls_n: 1,
            cls_tilt: 1.0,
        }
    }
}

impl Core {
    /// The structure `spec` would have in `engine` at `place`.
    pub fn key_for(spec: &BandSpec, engine: Engine, place: u8, sr: f32) -> (Key, Design) {
        let d = Design::new(spec, sr);
        let (n_sos, n_fo) = if engine == Engine::Classic {
            let n = match spec.shape {
                Shape::LowCut | Shape::HighCut => ((spec.slope / 12.0).round() as u8).clamp(1, 4),
                _ => 1,
            };
            (n, 0)
        } else {
            (d.n_sos as u8, d.n_fo as u8)
        };
        (Key { shape: spec.shape, n_sos, n_fo, place, engine }, d)
    }

    /// New structure: coefficients for `spec`, memory cleared.
    pub fn configure(&mut self, key: Key, design: Design, spec: &BandSpec, sr: f32) {
        self.key = key;
        self.st = [State::default(); 2];
        self.nst = [NatState::default(); 2];
        self.cls = [[Biquad::default(); 4]; 2];
        self.update(design, spec, sr);
    }

    /// Same structure, new values (memory kept).
    pub fn update(&mut self, design: Design, spec: &BandSpec, sr: f32) {
        self.spec = *spec;
        self.design = design;
        match self.key.engine {
            Engine::Zdf => self.zdf = Coefs::new(&self.design, sr),
            Engine::Natural => self.nat = NatCoefs::new(&self.design, sr, spec.shape.has_gain()),
            Engine::Classic => self.classic(sr),
        }
    }

    /// The old `Eq`'s design, step for step (`dsp.rs`, `Eq::design`).
    fn classic(&mut self, sr: f32) {
        let b = &self.spec;
        let g = b.gain_db;
        let n_cut = self.key.n_sos as usize;
        let (t, q, gain, n) = match classic_kind(b.shape).unwrap_or(2) {
            0 => (FilterType::Highpass, b.q, 0.0, n_cut),
            1 => (FilterType::LowShelf, b.q, g, 1),
            3 => (FilterType::HighShelf, b.q, g, 1),
            4 => (FilterType::Lowpass, b.q, 0.0, n_cut),
            5 => (FilterType::Notch, b.q, 0.0, 1),
            6 => (FilterType::Bandpass, b.q, 0.0, 1),
            7 => (FilterType::HighShelf, 0.5, g, 1),
            _ => (FilterType::Peak, b.q, g, 1),
        };
        for ch in self.cls.iter_mut() {
            for (k, x) in ch.iter_mut().enumerate() {
                if k < n {
                    x.set(t, sr, b.freq, q, gain);
                } else {
                    x.bypass();
                }
            }
            for x in ch.iter_mut().take(n).skip(1) {
                x.set(t, sr, b.freq, 0.707, 0.0);
            }
        }
        self.cls_n = n;
        self.cls_tilt = if b.shape == Shape::TiltShelf { crate::dsp::db_to_gain(-g / 2.0) } else { 1.0 };
    }

    #[inline]
    fn f(&mut self, ch: usize, x: f32) -> f32 {
        match self.key.engine {
            Engine::Zdf => self.st[ch].tick(&self.zdf, x),
            Engine::Natural => self.nst[ch].tick(&self.nat, x),
            Engine::Classic => {
                let mut y = x;
                for s in self.cls[ch].iter_mut().take(self.cls_n) {
                    y = s.tick(y);
                }
                y * self.cls_tilt
            }
        }
    }

    /// One stereo sample through the band at its placement (the old `Eq`'s order of operations).
    #[inline]
    pub fn run(&mut self, a: f32, b: f32) -> (f32, f32) {
        match self.key.place {
            1 => (self.f(0, a), b),
            2 => (a, self.f(1, b)),
            3 | 4 => {
                let (m, s) = ((a + b) * 0.5, (a - b) * 0.5);
                let (m, s) = if self.key.place == 3 { (self.f(0, m), s) } else { (m, self.f(0, s)) };
                (m + s, m - s)
            }
            _ => (self.f(0, a), self.f(1, b)),
        }
    }

    pub fn reset(&mut self) {
        self.st = [State::default(); 2];
        self.nst = [NatState::default(); 2];
        for ch in self.cls.iter_mut() {
            ch.iter_mut().for_each(Biquad::reset);
        }
    }

    /// Digital magnitude of this core at `f`, dB.
    pub fn response_db(&self, f: f32, sr: f32) -> f32 {
        match self.key.engine {
            Engine::Zdf => self.zdf.digital_db(&self.design, f, sr),
            Engine::Natural => self.nat.response_db(f, sr),
            Engine::Classic => {
                let mut m = 0.0;
                for s in self.cls[0].iter().take(self.cls_n) {
                    m += s.response_db(f, sr);
                }
                m + 20.0 * self.cls_tilt.log10()
            }
        }
    }
}

/// What a band reads from the value set at each control tick.
#[derive(Clone, Copy, Debug, Default)]
pub struct BandIn {
    pub on: bool,
    pub spec: BandSpec,
    pub moves: usize,
    pub place: u8,
    pub thr: f32,
    pub auto_thr: bool,
    pub ratio: f32,
    pub knee: f32,
    pub att: f32,
    pub rel: f32,
    pub auto_rel: bool,
    pub range: f32,
    pub source: usize,
    pub scf_wide: bool,
    pub classic: bool,
    pub follow: bool,
}

impl BandIn {
    pub fn read(v: &[f32], b: usize) -> BandIn {
        let g = |f: usize| v[row(b, f)];
        let c = |f: usize, n: usize| super::super::kit::choice(g(f), n);
        BandIn {
            on: c(F_ON, 2) == 1,
            spec: BandSpec::new(Shape::from_index(c(F_SHAPE, 10)), g(F_FREQ), g(F_GAIN), g(F_Q), g(F_SLOPE)),
            moves: c(F_MOVE, 3),
            place: c(F_PLACE, 5) as u8,
            thr: g(F_THR),
            auto_thr: c(F_AUTO_THR, 2) == 1,
            ratio: g(F_RATIO).max(1.0),
            knee: g(F_KNEE).max(0.0),
            att: g(F_ATT).max(0.1),
            rel: g(F_REL).max(5.0),
            auto_rel: c(F_AUTO_REL, 2) == 1,
            range: g(F_RANGE),
            source: c(F_SOURCE, 3),
            scf_wide: c(F_SCF, 2) == 1,
            classic: c(F_CLASSIC, 2) == 1,
            follow: c(F_FOLLOW, 2) == 1,
        }
    }
    /// Moves with its level (a dynamic band on a gain shape).
    pub fn dynamic(&self) -> bool {
        self.moves == MOVE_DYNAMIC && self.spec.shape.has_gain()
    }
    pub fn spectral(&self) -> bool {
        self.moves == MOVE_SPECTRAL
    }
}

/// Global context for a band's control tick.
#[derive(Clone, Copy, Debug)]
pub struct Ctl {
    pub sr: f32,
    pub engine: Engine,
    /// One-pole coefficient per control tick for parameter glides.
    pub k: f32,
    pub depth: f32,
    pub root_ratio: f32,
    /// Fade step per sample for crossfades.
    pub xstep: f32,
    /// Samples per control tick.
    pub ctl: usize,
    /// Where the song is (beats) at this tick, and its tempo.
    pub beat: f64,
    pub bpm: f64,
    /// Skip glides (first values, after a reset).
    pub snap: bool,
}

/// A band: two filter instances (current, fading out), glides and dynamics.
#[derive(Clone, Copy)]
pub struct Band {
    pub cur: Core,
    pub old: Core,
    /// Crossfade position, 1 = `cur` only.
    fade: f32,
    /// Blend with the dry signal (on/off), and its target.
    wet: f32,
    wet_to: f32,
    pub inp: BandIn,
    // glides
    f: f32,
    g: f32,
    q: f32,
    slope: f32,
    started: bool,
    // dynamics
    det: State,
    det_c: Coefs,
    env: f32,
    att_k: f32,
    rel_k: f32,
    avg_db: f32,
    hold: f32,
    pub dyn_db: f32,
    /// Its static part belongs in the linear-phase kernel (Linear phase only).
    pub in_kernel: bool,
}

impl Default for Band {
    fn default() -> Self {
        Band {
            cur: Core::default(),
            old: Core::default(),
            fade: 1.0,
            wet: 0.0,
            wet_to: 0.0,
            inp: BandIn::default(),
            f: 1000.0,
            g: 0.0,
            q: 1.0,
            slope: 12.0,
            started: false,
            det: State::default(),
            det_c: Coefs::default(),
            env: 0.0,
            att_k: 1.0,
            rel_k: 1.0,
            avg_db: -60.0,
            hold: 0.0,
            dyn_db: 0.0,
            in_kernel: false,
        }
    }
}

#[inline]
fn glide(cur: f32, to: f32, k: f32, eps: f32) -> f32 {
    let n = cur + (to - cur) * k;
    if (n - to).abs() <= eps {
        to
    } else {
        n
    }
}

/// The tempo-locked dip: 0 at the beat, up over `att` ms, then down over `rel` ms.
pub fn beat_curve(beat: f64, bpm: f64, att_ms: f32, rel_ms: f32) -> f32 {
    let ph = beat - beat.floor();
    let t_ms = (ph * 60_000.0 / bpm.max(1.0)) as f32;
    if t_ms < att_ms {
        t_ms / att_ms.max(0.01)
    } else {
        (-(t_ms - att_ms) / rel_ms.max(1.0)).exp()
    }
}

impl Band {
    /// Is it doing anything (on, or fading)?
    #[inline]
    pub fn live(&self) -> bool {
        self.wet > 0.0 || self.wet_to > 0.0
    }

    /// The spec it plays now (glided values, depth, dynamics, root follow).
    pub fn spec_now(&self, c: &Ctl) -> BandSpec {
        let mut s = self.inp.spec;
        s.freq = self.f;
        s.q = self.q;
        s.slope = self.slope;
        let stat = (self.g * c.depth).clamp(-30.0, 30.0);
        s.gain_db = (stat + if self.inp.dynamic() { self.dyn_db } else { 0.0 }).clamp(-30.0, 30.0);
        s
    }

    /// The static spec (no dynamics), for the linear-phase kernel.
    pub fn spec_static(&self, depth: f32) -> BandSpec {
        let mut s = self.inp.spec;
        s.gain_db = (s.gain_db * depth).clamp(-30.0, 30.0);
        s
    }

    pub fn engine_for(&self, c: &Ctl) -> Engine {
        if self.inp.classic && classic_kind(self.inp.spec.shape).is_some() {
            Engine::Classic
        } else {
            c.engine
        }
    }

    /// Every control tick: read values, glide, run the gain computer, redesign.
    pub fn control(&mut self, inp: BandIn, c: &Ctl) {
        let mut inp = inp;
        if inp.follow && c.root_ratio.is_finite() && c.root_ratio > 0.0 {
            inp.spec.freq = (inp.spec.freq * c.root_ratio).clamp(10.0, 0.49 * c.sr);
        }
        inp.spec = eqband::clamp_spec(&inp.spec, c.sr);
        let was_on = self.wet_to > 0.0;
        self.inp = inp;
        self.wet_to = if inp.on { 1.0 } else { 0.0 };
        let snap = c.snap || !self.started || (!was_on && self.wet <= 0.0);
        if snap {
            self.f = inp.spec.freq;
            self.g = inp.spec.gain_db;
            self.q = inp.spec.q;
            self.slope = inp.spec.slope;
        } else {
            self.f = glide(self.f.ln(), inp.spec.freq.ln(), c.k, 1e-5).exp();
            self.g = glide(self.g, inp.spec.gain_db, c.k, 1e-4);
            self.q = glide(self.q.ln(), inp.spec.q.ln(), c.k, 1e-5).exp();
            if (self.q.ln() - inp.spec.q.ln()).abs() < 1e-5 {
                self.q = inp.spec.q;
            }
            self.slope = glide(self.slope, inp.spec.slope, c.k, 1e-3);
        }
        if (self.f.ln() - inp.spec.freq.ln()).abs() < 1e-5 {
            self.f = inp.spec.freq;
        }
        if !self.live() && !inp.on {
            return;
        }

        // dynamics
        if inp.dynamic() {
            let rel_ms = if inp.auto_rel { inp.rel * (1.0 + 4.0 * self.hold) } else { inp.rel };
            self.att_k = coef(inp.att, c.sr);
            self.rel_k = coef(rel_ms, c.sr);
            let target = if inp.source == SRC_BEAT {
                inp.range * beat_curve(c.beat, c.bpm, inp.att, inp.rel)
            } else {
                let lvl = to_db(self.env);
                let tick_s = c.ctl as f32 / c.sr;
                if lvl > -90.0 {
                    self.avg_db += (lvl - self.avg_db) * (tick_s / 2.0).min(1.0);
                }
                let thr = if inp.auto_thr { (self.avg_db + 3.0).clamp(-80.0, 0.0) } else { inp.thr };
                let over = lvl - thr;
                let busy = if over > 0.0 { 1.0 } else { 0.0 };
                self.hold += (busy - self.hold) * (tick_s / 0.4).min(1.0);
                let amt = hinge(over, 1.0 - 1.0 / inp.ratio, inp.knee).min(inp.range.abs());
                amt * inp.range.signum()
            };
            self.dyn_db = target;
        } else {
            self.dyn_db = glide(self.dyn_db, 0.0, c.k, 1e-3);
        }

        let engine = self.engine_for(c);
        // a slope that changes the structure jumps (under the crossfade) instead of gliding
        // through every structure on the way
        let mut tspec = self.spec_now(c);
        tspec.slope = inp.spec.slope;
        let (tkey, _) = Core::key_for(&tspec, engine, inp.place, c.sr);
        if tkey != self.cur.key {
            self.slope = inp.spec.slope;
        }
        let spec = self.spec_now(c);
        let (key, design) = Core::key_for(&spec, engine, inp.place, c.sr);
        if snap && self.wet <= 0.0 {
            self.cur.configure(key, design, &spec, c.sr);
            self.fade = 1.0;
        } else if key != self.cur.key {
            // one crossfade at a time: a change during a fade waits for it to end
            if self.fade >= 1.0 {
                self.old = self.cur;
                self.cur.configure(key, design, &spec, c.sr);
                self.fade = 0.0;
            }
        } else if spec != self.cur.spec {
            self.cur.update(design, &spec, c.sr);
        }
        if inp.dynamic() && inp.source != SRC_BEAT && !inp.scf_wide {
            let dspec = BandSpec::new(Shape::BandPass, spec.freq, 0.0, spec.q.max(0.3), 12.0);
            let d = Design::new(&dspec, c.sr);
            self.det_c = Coefs::new(&d, c.sr);
        }
        self.started = true;
    }

    /// One sample. `key` is the sidechain (left/right or mono twice), if any.
    #[inline]
    pub fn tick(&mut self, a: f32, b: f32, key: Option<(f32, f32)>, xstep: f32) -> (f32, f32) {
        if self.wet <= 0.0 && self.wet_to <= 0.0 {
            return (a, b);
        }
        let inp = &self.inp;
        if inp.dynamic() && inp.source != SRC_BEAT {
            let (sa, sb) = if inp.source == SRC_KEY { key.unwrap_or((0.0, 0.0)) } else { (a, b) };
            let mut d = match inp.place {
                1 => sa,
                2 => sb,
                4 => (sa - sb) * 0.5,
                _ => (sa + sb) * 0.5,
            };
            if !d.is_finite() {
                d = 0.0;
            }
            if !inp.scf_wide {
                d = self.det.tick(&self.det_c, d);
            }
            let x = d.abs();
            let k = if x > self.env { self.att_k } else { self.rel_k };
            self.env += (x - self.env) * k;
            if self.env < 1e-24 {
                self.env = 0.0;
            }
        }
        let (mut ya, mut yb) = self.cur.run(a, b);
        if self.fade < 1.0 {
            let (oa, ob) = self.old.run(a, b);
            let t = self.fade;
            ya = oa + (ya - oa) * t;
            yb = ob + (yb - ob) * t;
            self.fade = (self.fade + xstep).min(1.0);
        }
        if self.wet < 1.0 || self.wet_to < 1.0 {
            let w = self.wet;
            ya = a + (ya - a) * w;
            yb = b + (yb - b) * w;
            self.wet = if self.wet_to > self.wet { (self.wet + xstep).min(1.0) } else { (self.wet - xstep).max(0.0) };
            if self.wet <= 0.0 && self.wet_to <= 0.0 {
                self.cur.reset();
                self.old.reset();
                self.det.reset();
                self.env = 0.0;
                self.fade = 1.0;
            }
        }
        (ya, yb)
    }

    pub fn reset(&mut self) {
        self.cur.reset();
        self.old.reset();
        self.det.reset();
        self.env = 0.0;
        self.hold = 0.0;
        self.dyn_db = 0.0;
        self.fade = 1.0;
        self.wet = self.wet_to;
        self.avg_db = -60.0;
    }

    /// Jump every glide and fade to its target (first values).
    pub fn settle(&mut self) {
        self.fade = 1.0;
        self.wet = self.wet_to;
    }

    /// The band's current gain movement (dB) for the curve's live dot.
    pub fn moving_db(&self) -> f32 {
        if self.inp.dynamic() {
            self.dyn_db
        } else {
            0.0
        }
    }
}
