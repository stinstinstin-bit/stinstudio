//! Drive mode: 1–6 bands at the oversampled rate, each with its own tone, shape (bias,
//! rectify), resonant feedback, level-following drive, squash, width, pan, mix and level, solo
//! and mute, on stereo, mid or side.
//!
//! Per band: `tone (bass, mid, treble) ─ drive ─ shape ⟲ feedback (band-pass at a note, soft
//! limited) ─ squash ─ mix with the band's dry ─ width, pan, level`. Bands sum coherently, then
//! one ADAA correction (the shapes' half-sample average undone) and the main Tone tilt.
//!
//! A shape or stereo-mode change in a band crossfades two copies of that band's shape stage
//! (20 ms). The band count and slope are structural: Forge ducks around them.

use super::params::*;
use super::shapes::{drive_db, ShapeChan, ShapeSetup, SHAPES};
use super::util::{chain, db as db_gain, follow_hz, soft2, Ctl, Fade, Ramp};
use crate::dsp::shared::bands::{Bq, Ft, Splitter, Topology, MAX_BANDS};
use crate::dsp::shared::detector::{coef, from_db, to_db};
use crate::dsp::shared::shaper::{adaa_eq_taps, AdaaEq};
use crate::dsp::shared::svf::{Svf, SvfCoefs};

/// One copy of a band's shape stage (two exist to crossfade changes).
/// The feedback band-pass's Q.
const FB_Q: f32 = 4.0;

#[derive(Clone, Copy, Default)]
struct Slot {
    setup: Option<ShapeSetup>,
    stereo: usize,
    sh: [ShapeChan; 2],
    fb: [Svf; 2],
    last: [f32; 2],
}

impl Slot {
    fn reset(&mut self) {
        for c in &mut self.sh {
            c.reset();
        }
        self.fb = [Svf::default(); 2];
        self.last = [0.0; 2];
    }
}

#[derive(Clone, Copy, Default)]
struct Band {
    slots: [Slot; 2],
    cur: usize,
    fade: Fade,
    fading: bool,
    tone: [[Bq; 3]; 2],
    tone_set: [f32; 3],
    tone_on: bool,
    fbc: SvfCoefs,
    fb_hz: f32,
    env: f32,
    comp_env: f32,
    comp_g: f32,
    prev_dry: [f32; 2],
    // ramps
    g: Ramp,
    comp: Ramp,
    fba: Ramp,
    bias: Ramp,
    rect: Ramp,
    mix: Ramp,
    gl: Ramp,
    gr: Ramp,
    width: Ramp,
    // control values
    dyn_amt: f32,
    sq: f32,
    heat: f32,
}

pub struct Drive {
    split: [Splitter; 2],
    bands: [Band; MAX_BANDS],
    n: usize,
    freqs: [f64; MAX_BANDS - 1],
    slope: usize,
    eq: [AdaaEq; 2],
    taps: [[f32; 3]; 5],
    tilt: [[Bq; 2]; 2],
    tilt_set: f32,
    sr: f32,
    factor: usize,
    gen: u32,
    att: f32,
    rel: f32,
    catt: f32,
    crel: f32,
    fresh: bool,
}

impl Default for Drive {
    fn default() -> Self {
        Drive {
            split: [Splitter::default(); 2],
            bands: [Band::default(); MAX_BANDS],
            n: 0,
            freqs: [0.0; MAX_BANDS - 1],
            slope: 3,
            eq: [AdaaEq::default(); 2],
            taps: [[0.0; 3]; 5],
            tilt: [[Bq::default(); 2]; 2],
            tilt_set: f32::NAN,
            sr: 48_000.0,
            factor: 1,
            gen: 1,
            att: 0.0,
            rel: 0.0,
            catt: 0.0,
            crel: 0.0,
            fresh: true,
        }
    }
}

/// Bands the Bands row asks for.
pub fn bands_of(v: &[f32; N], row: usize) -> usize {
    crate::dsp::suite::kit::choice(v[row], 6) + 1
}

/// Ascending crossover frequencies from `first` rows on, kept apart by a third of an octave
/// and below 0.45 × `sr`.
pub fn crossovers(v: &[f32; N], first: usize, bands: usize, sr: f32, out: &mut [f64; MAX_BANDS - 1]) {
    let top = (0.45 * sr as f64).min(20_000.0);
    let mut lo = 15.0f64;
    for (k, o) in out.iter_mut().enumerate().take(bands.saturating_sub(1)) {
        // not `clamp`: with every band packed against the top the two limits meet, and rounding can
        // leave the lower one a hair above the upper one, which `clamp` panics on
        let f = (v[first + k] as f64).max(lo * 1.26).min(top / 1.26f64.powi((bands - 2 - k) as i32 + 1));
        *o = f;
        lo = f;
    }
}

impl Drive {
    /// Precomputes everything that depends on the base rate (ADAA corrections per factor).
    pub fn prepare(&mut self, base_sr: f32) {
        for (i, f) in [1usize, 2, 4, 8, 16].iter().enumerate() {
            self.taps[i] = adaa_eq_taps(base_sr * *f as f32);
        }
        self.fresh = true;
        self.n = 0;
    }

    pub fn reset(&mut self) {
        for s in &mut self.split {
            s.reset();
        }
        for b in &mut self.bands {
            for s in &mut b.slots {
                s.reset();
            }
            b.fading = false;
            b.fade.finish();
            for ch in &mut b.tone {
                for f in ch {
                    f.reset();
                }
            }
            b.env = 0.0;
            b.comp_env = 0.0;
            b.comp_g = 1.0;
            b.prev_dry = [0.0; 2];
        }
        for e in &mut self.eq {
            e.reset();
        }
        for ch in &mut self.tilt {
            for f in ch {
                f.reset();
            }
        }
        self.fresh = true;
    }

    /// Whether `v` changes the band structure (count or slope) from what is running.
    pub fn structural(&self, v: &[f32; N]) -> bool {
        self.n != 0 && (bands_of(v, D_BANDS) != self.n || crate::dsp::suite::kit::choice(v[D_SLOPE], 8) != self.slope)
    }

    fn taps(&self) -> &[f32; 3] {
        &self.taps[super::super::super::shared::oversample::stages(self.factor)]
    }

    /// One control block: new targets for every band.
    pub fn control(&mut self, c: &Ctl) {
        let v = c.v;
        let sr = c.sr;
        let rate_changed = sr != self.sr || c.factor != self.factor;
        self.sr = sr;
        self.factor = c.factor;
        let n = bands_of(v, D_BANDS);
        let slope = c.pick(D_SLOPE, 8);
        let mut fr = [0.0; MAX_BANDS - 1];
        crossovers(v, D_X, n, sr, &mut fr);
        if n != self.n || slope != self.slope || rate_changed || fr != self.freqs {
            let restructure = n != self.n || slope != self.slope || rate_changed;
            for s in &mut self.split {
                s.set(n, &fr, slope, Topology::Coherent, sr as f64);
                if restructure {
                    s.reset();
                }
            }
            self.n = n;
            self.slope = slope;
            self.freqs = fr;
        }
        if rate_changed {
            self.att = coef(5.0, sr);
            self.rel = coef(100.0, sr);
            self.catt = coef(3.0, sr);
            self.crel = coef(90.0, sr);
            self.tilt_set = f32::NAN;
            for b in &mut self.bands {
                b.tone_set = [f32::NAN; 3];
                b.fb_hz = f32::NAN;
                for s in &mut b.slots {
                    s.setup = None;
                }
            }
        }
        // main tone: a tilt around 800 Hz, ±9 dB
        let t = c.get(D_TONE) * 0.01;
        if t != self.tilt_set {
            for ch in &mut self.tilt {
                ch[0].set(Ft::LowShelf, 800.0, 0.6, -9.0 * t as f64, sr as f64);
                ch[1].set(Ft::HighShelf, 800.0, 0.6, 9.0 * t as f64, sr as f64);
            }
            self.tilt_set = t;
        }
        let main_shape = c.pick(D_SHAPE, SHAPES.len());
        let main_drive = c.get(D_DRIVE);
        let main_fb = c.pct(D_FEEDBACK);
        let main_dyn = c.pct(D_DYN);
        let main_sq = c.pct(D_SQUASH);
        let follow = c.pick(D_FOLLOW, 3);
        let mut solo = false;
        for b in 0..n {
            solo |= c.on(db(b, DB_SOLO));
        }
        let steps = c.n;
        for bi in 0..MAX_BANDS {
            let gen = self.gen;
            let band = &mut self.bands[bi];
            if bi >= n {
                band.heat = 0.0;
                continue;
            }
            let pick = c.pick(db(bi, DB_SHAPE), SHAPES.len() + 1);
            let id = if pick == 0 { main_shape } else { pick - 1 };
            let stereo = c.pick(db(bi, DB_STEREO), 3);
            let def = &SHAPES[id];
            let want = ShapeSetup::new(id, sr, c.adaa, main_drive, gen);
            let s = &band.slots[band.cur];
            let same = s.setup.map(|o| o.id == id && o.adaa == want.adaa && o.blend == want.blend) == Some(true) && s.stereo == stereo;
            if s.setup.is_none() || self.fresh {
                let s = &mut band.slots[band.cur];
                s.setup = Some(want);
                s.stereo = stereo;
                for ch in &mut s.sh {
                    ch.configure(&want);
                }
            } else if !same && !band.fading {
                // crossfade to the other slot
                self.gen = self.gen.wrapping_add(1);
                let nx = 1 - band.cur;
                let s = &mut band.slots[nx];
                s.reset();
                let want = ShapeSetup { gen: self.gen, ..want };
                s.setup = Some(want);
                s.stereo = stereo;
                for ch in &mut s.sh {
                    ch.configure(&want);
                }
                band.cur = nx;
                band.fade.start(20.0, sr);
                band.fading = true;
            }
            // tone (pre-shape): bass shelf 150 Hz, mid peak 1 kHz, treble shelf 5 kHz
            let tv = [c.get(db(bi, DB_LO)), c.get(db(bi, DB_MID)), c.get(db(bi, DB_HI))];
            if tv != band.tone_set {
                for ch in &mut band.tone {
                    ch[0].set(Ft::LowShelf, 150.0, 0.7, tv[0] as f64, sr as f64);
                    ch[1].set(Ft::Peak, 1000.0, 0.8, tv[1] as f64, sr as f64);
                    ch[2].set(Ft::HighShelf, 5000.0, 0.7, tv[2] as f64, sr as f64);
                }
                band.tone_set = tv;
                band.tone_on = tv.iter().any(|x| x.abs() > 1e-4);
            }
            // feedback
            let free = c.get(db(bi, DB_FBHZ));
            let mut hz = follow_hz(follow, 0, free, c.song_root, c.note);
            if follow == 1 && c.song_root.is_some() {
                // the key's root in the octave nearest the band's own frequency
                while hz < free / 1.414 {
                    hz *= 2.0;
                }
                while hz > free * 1.414 {
                    hz *= 0.5;
                }
            }
            let hz = hz.clamp(20.0, 0.45 * sr);
            if hz != band.fb_hz {
                band.fbc = SvfCoefs::new(hz, FB_Q, sr);
                band.fb_hz = hz;
            }
            let norm = band.slots[band.cur].setup.map_or(1.0, |s| s.norm).max(1.0);
            let fba = (main_fb * c.pct(db(bi, DB_FB))).min(0.95) / norm;
            // drive
            let ddb = drive_db(main_drive, def.max_db) + c.get(db(bi, DB_DRIVE));
            let g = db_gain(ddb);
            let comp = 1.0 / g.sqrt();
            band.heat = ddb.max(0.0);
            band.dyn_amt = (main_dyn + c.pct(db(bi, DB_DYN))).clamp(-1.0, 1.0);
            band.sq = main_sq * c.pct(db(bi, DB_SQUASH));
            // output gains: level, pan, solo/mute
            let mut lvl = c.gain(db(bi, DB_LEVEL));
            if c.on(db(bi, DB_MUTE)) || (solo && !c.on(db(bi, DB_SOLO))) {
                lvl = 0.0;
            }
            let p = c.pct(db(bi, DB_PAN)).clamp(-1.0, 1.0);
            let (pl, pr) = ((1.0 - p).min(1.0), (1.0 + p).min(1.0));
            let targets = [
                (&mut band.g, g),
                (&mut band.comp, comp),
                (&mut band.fba, fba),
                (&mut band.bias, c.pct(db(bi, DB_BIAS)) * 0.5),
                (&mut band.rect, c.pct(db(bi, DB_RECT))),
                (&mut band.mix, c.pct(db(bi, DB_MIX))),
                (&mut band.gl, lvl * pl),
                (&mut band.gr, lvl * pr),
                (&mut band.width, c.pct(db(bi, DB_WIDTH))),
            ];
            for (r, t) in targets {
                if self.fresh {
                    r.snap(t);
                } else {
                    r.set(t, steps);
                }
            }
        }
        self.fresh = false;
    }

    /// One oversampled stereo sample.
    #[inline]
    pub fn tick(&mut self, l: f32, r: f32, adaa: bool) -> (f32, f32) {
        let mut bl = [0.0f64; MAX_BANDS];
        let mut br = [0.0f64; MAX_BANDS];
        self.split[0].split(l as f64, &mut bl);
        self.split[1].split(r as f64, &mut br);
        let (mut ol, mut or) = (0.0f32, 0.0f32);
        let (att, rel, catt, crel) = (self.att, self.rel, self.catt, self.crel);
        for bi in 0..self.n {
            let band = &mut self.bands[bi];
            let g = band.g.next();
            let comp = band.comp.next();
            let fba = band.fba.next();
            let bias = band.bias.next();
            let rect = band.rect.next();
            let mix = band.mix.next();
            let gl = band.gl.next();
            let gr = band.gr.next();
            let width = band.width.next();
            let (mut xl, mut xr) = (bl[bi] as f32, br[bi] as f32);
            // dry of the band, through the linear part of ADAA (half a sample)
            let (dl, dr) = if adaa {
                let d = (0.5 * (xl + band.prev_dry[0]), 0.5 * (xr + band.prev_dry[1]));
                band.prev_dry = [xl, xr];
                d
            } else {
                (xl, xr)
            };
            if band.tone_on {
                for k in 0..3 {
                    xl = band.tone[0][k].tick(xl as f64) as f32;
                    xr = band.tone[1][k].tick(xr as f64) as f32;
                }
            }
            // level-following drive
            let a = xl.abs().max(xr.abs());
            band.env += (a - band.env) * if a > band.env { att } else { rel };
            let gd = if band.dyn_amt != 0.0 {
                let e = (to_db(band.env) + 18.0).clamp(-24.0, 24.0);
                g * from_db(band.dyn_amt * 0.75 * e)
            } else {
                g
            };
            let w = if band.fading { band.fade.next() } else { 1.0 };
            let mut yl = 0.0;
            let mut yr = 0.0;
            for (si, weight) in [(band.cur, w), (1 - band.cur, 1.0 - w)] {
                if weight <= 0.0 {
                    continue;
                }
                let slot = &mut band.slots[si];
                let Some(setup) = slot.setup else { continue };
                // into the slot's channels (L/R, or M/S with one of them left clean)
                let (u0, u1) = if slot.stereo == 0 { (xl, xr) } else { (0.5 * (xl + xr), 0.5 * (xl - xr)) };
                let mut out = [u0, u1];
                for ch in 0..2 {
                    let process = slot.stereo == 0 || (slot.stereo == 1 && ch == 0) || (slot.stereo == 2 && ch == 1);
                    let x = out[ch];
                    if !process {
                        // the clean channel still takes the ADAA half-sample delay
                        let lin = if adaa { 0.5 * (x + slot.last[ch]) } else { x };
                        slot.last[ch] = x;
                        out[ch] = lin;
                        continue;
                    }
                    let fbv = if fba > 0.0 {
                        // the band-pass peaks at Q: normalized, the loop gain stays ≤ 95 %
                        let (_, bp, _) = slot.fb[ch].tick(&band.fbc, slot.last[ch]);
                        fba * soft2(bp * (1.0 / FB_Q))
                    } else {
                        0.0
                    };
                    let y = slot.sh[ch].tick(&setup, gd * x + fbv, bias, rect);
                    slot.last[ch] = y;
                    out[ch] = y * comp;
                }
                let (o0, o1) = if slot.stereo == 0 { (out[0], out[1]) } else { (out[0] + out[1], out[0] - out[1]) };
                yl += weight * o0;
                yr += weight * o1;
            }
            if band.fading && band.fade.done() {
                band.fading = false;
            }
            // squash
            if band.sq > 0.0 {
                let a = yl.abs().max(yr.abs());
                band.comp_env += (a - band.comp_env) * if a > band.comp_env { catt } else { crel };
                let thr = -6.0 - 24.0 * band.sq;
                let ratio = 1.0 + 7.0 * band.sq;
                let over = to_db(band.comp_env) - thr;
                let gdb = if over > 0.0 { -over * (1.0 - 1.0 / ratio) } else { 0.0 };
                let mk = -thr * (1.0 - 1.0 / ratio) * 0.35;
                band.comp_g = from_db(gdb + mk);
                yl *= band.comp_g;
                yr *= band.comp_g;
            }
            // mix, width, pan, level
            let wl = dl + mix * (yl - dl);
            let wr = dr + mix * (yr - dr);
            let m = 0.5 * (wl + wr);
            let s = 0.5 * (wl - wr) * width;
            ol += (m + s) * gl;
            or += (m - s) * gr;
        }
        if adaa {
            let t = *self.taps();
            ol = self.eq[0].tick(&t, ol);
            or = self.eq[1].tick(&t, or);
        }
        if self.tilt_set != 0.0 {
            ol = chain(&mut self.tilt[0], ol as f64) as f32;
            or = chain(&mut self.tilt[1], or as f64) as f32;
        }
        (ol, or)
    }

    /// Drive per band in dB (0 for unused bands): the heat view.
    pub fn heat(&self, out: &mut [f32]) {
        for (o, b) in out.iter_mut().zip(&self.bands) {
            *o = b.heat;
        }
    }
}
