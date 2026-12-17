//! Squash mode, at the base rate: 1–6 band dynamics in three phase modes.
//!
//! * Zero-latency: complementary split (bands sum to the input exactly, no delay).
//! * Minimum: Linkwitz-Riley coherent split (bands sum to an all-pass; the dry follows it).
//! * Linear: the FFT split of [`super::linear`] (bands sum to the input, delayed).
//!
//! Per band: a detector (Character: Clean RMS, Opto, Bus, Fast; on the band itself, the key's
//! band, the whole key or a free band-pass of the key; key high-pass), a gain computer (OTT,
//! Down, Up, Expand, Gate, Limit), attack and release (Time scales them; Auto release), stereo
//! link, stereo, mid or side, level, solo and mute. Lookahead delays the audio (0–20 ms,
//! reported). OTT is the engine Multiband's maths (`dsp/multiband.rs`: its knee, slopes, band
//! drive and make-up), so Squash at three bands sounds like the Classic OTT.
//!
//! The floor: below it, every band's gain (make-up included) fades to 0 dB, so silence and room
//! noise are never lifted.

use super::linear::{self, LinSplit};
use super::params::*;
use super::util::{db, Ctl, Line, Ramp};
use crate::dsp::multiband::{down_gain, up_gain, MAKEUP_DB};
use crate::dsp::shared::bands::{Bq, DryMatch, Ft, Splitter, Topology, MAX_BANDS};
use crate::dsp::shared::detector::{coef, Character, Curve, Detect, GainSmoother, GainType};

/// Engine Multiband's constants (copied: its own are private).
const OTT_DOWN_SLOPE: [f32; 3] = [1.0 / 66.7 - 1.0, 1.0 / 66.7 - 1.0, -1.0];
const OTT_BAND_IN_DB: f32 = 5.2;
const OTT_UP_CAP: f32 = 18.0;
/// Width of the floor's fade, dB.
pub const FLOOR_FADE: f32 = 6.0;

/// OTT slot (low, mid, high) of band `b` of `n`.
fn ott_slot(b: usize, n: usize) -> usize {
    if n == 1 {
        1
    } else if b == 0 {
        0
    } else if b == n - 1 {
        2
    } else {
        1
    }
}

/// 0 below `floor − FLOOR_FADE`, 1 at and above the floor, smooth between.
#[inline]
pub fn floor_weight(x: f32, floor: f32) -> f32 {
    let u = ((x - (floor - FLOOR_FADE)) / FLOOR_FADE).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// The static gain (dB) of band `b` of `n` at detector level `lvl` dB: what a steady tone gets
/// once the detector settles. `p` holds the band's settings.
pub fn static_gain(p: &BandSet, lvl: f32) -> f32 {
    let g = match p.ty {
        0 => {
            let lv = lvl + OTT_BAND_IN_DB;
            let dn = down_gain(lv, p.thr, OTT_DOWN_SLOPE[p.slot]) * p.down;
            let up = (up_gain(lv, p.uthr) * p.up).min(OTT_UP_CAP * p.up);
            dn + up + OTT_BAND_IN_DB + MAKEUP_DB[p.slot]
        }
        t => {
            let ty = [GainType::Down, GainType::Down, GainType::Up, GainType::Expand, GainType::Gate, GainType::Limit][t];
            let c = Curve { ty, thr: if ty == GainType::Up { p.uthr } else { p.thr }, ratio: p.ratio, knee: p.knee, range: p.range };
            let g = c.gain(lvl);
            if g > 0.0 {
                g * p.up
            } else {
                g * p.down
            }
        }
    };
    g * p.amount * floor_weight(lvl, p.floor)
}

/// One band's settings, at control rate.
#[derive(Clone, Copy, Debug, Default)]
pub struct BandSet {
    pub ty: usize,
    pub slot: usize,
    pub thr: f32,
    pub uthr: f32,
    pub ratio: f32,
    pub knee: f32,
    pub range: f32,
    pub up: f32,
    pub down: f32,
    pub amount: f32,
    pub floor: f32,
}

#[derive(Clone, Copy, Default)]
struct Band {
    set: BandSet,
    ms: [f32; 2],
    gs: [GainSmoother; 2],
    khp: [Bq; 2],
    kbp: Bq,
    level: Ramp,
    key: usize,
    stereo: usize,
    link: f32,
    reduction: f32,
}

pub struct Squash {
    split: [Splitter; 2],
    key_split: Splitter,
    dry: [DryMatch; 2],
    lin: LinSplit,
    key_delay: Line,
    look: [[Line; 2]; MAX_BANDS],
    dry_look: [Line; 2],
    bands: [Band; MAX_BANDS],
    n: usize,
    phase: usize,
    slope: usize,
    freqs: [f64; MAX_BANDS - 1],
    look_n: usize,
    depth: Ramp,
    gin: Ramp,
    gout: Ramp,
    det: Detect,
    win: f32,
    sr: f32,
    fresh: bool,
    pub reduction_db: f32,
}

impl Default for Squash {
    fn default() -> Self {
        Squash {
            split: [Splitter::default(); 2],
            key_split: Splitter::default(),
            dry: [DryMatch::default(); 2],
            lin: LinSplit::default(),
            key_delay: Line::default(),
            look: Default::default(),
            dry_look: Default::default(),
            bands: [Band::default(); MAX_BANDS],
            n: 0,
            phase: 1,
            slope: 3,
            freqs: [0.0; MAX_BANDS - 1],
            look_n: 0,
            depth: Ramp::default(),
            gin: Ramp::default(),
            gout: Ramp::default(),
            det: Detect::Rms,
            win: 0.0,
            sr: 48_000.0,
            fresh: true,
            reduction_db: 0.0,
        }
    }
}

/// Lookahead in samples for `v` at `sr`.
pub fn lookahead(v: &[f32; N], sr: f32) -> usize {
    (v[S_LOOK].clamp(0.0, 20.0) * 0.001 * sr).round() as usize
}

impl Squash {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.lin.prepare(sr);
        let la = (0.021 * sr) as usize + 4;
        for ch in self.look.iter_mut().flatten().chain(self.dry_look.iter_mut()) {
            ch.alloc(la);
        }
        self.key_delay.alloc(linear::latency(sr) + 4);
        self.n = 0;
        self.fresh = true;
    }

    pub fn reset(&mut self) {
        for s in self.split.iter_mut().chain(std::iter::once(&mut self.key_split)) {
            s.reset();
        }
        for d in &mut self.dry {
            d.reset();
        }
        self.lin.reset();
        self.key_delay.clear();
        for l in self.look.iter_mut().flatten().chain(self.dry_look.iter_mut()) {
            l.clear();
        }
        for b in &mut self.bands {
            b.ms = [0.0; 2];
            for g in &mut b.gs {
                g.reset();
            }
            for f in b.khp.iter_mut().chain(std::iter::once(&mut b.kbp)) {
                f.reset();
            }
        }
        self.fresh = true;
    }

    /// Latency for `v` at `sr` (phase mode and lookahead).
    pub fn latency(v: &[f32; N], sr: f32) -> usize {
        let lin = if crate::dsp::suite::kit::choice(v[S_PHASE], 3) == PHASE_LINEAR { linear::latency(sr) } else { 0 };
        lin + lookahead(v, sr)
    }

    /// Whether `v` changes the structure (bands, slope, phase mode, lookahead).
    pub fn structural(&self, v: &[f32; N]) -> bool {
        use crate::dsp::suite::kit::choice;
        self.n != 0
            && (super::drive::bands_of(v, S_BANDS) != self.n
                || choice(v[S_SLOPE], 8) != self.slope
                || choice(v[S_PHASE], 3) != self.phase
                || lookahead(v, self.sr) != self.look_n)
    }

    pub fn control(&mut self, c: &Ctl) {
        let sr = c.sr;
        let n = super::drive::bands_of(c.v, S_BANDS);
        let slope = c.pick(S_SLOPE, 8);
        let phase = c.pick(S_PHASE, 3);
        let mut fr = [0.0; MAX_BANDS - 1];
        super::drive::crossovers(c.v, S_X, n, sr, &mut fr);
        let structural = n != self.n || slope != self.slope || phase != self.phase;
        if structural || fr != self.freqs {
            let topo = if phase == PHASE_ZERO { Topology::Complementary } else { Topology::Coherent };
            for ch in 0..2 {
                self.split[ch].set(n, &fr, slope, topo, sr as f64);
                self.dry[ch].set(n, &fr, slope, topo, sr as f64);
            }
            self.key_split.set(n, &fr, slope, Topology::Coherent, sr as f64);
            if phase == PHASE_LINEAR {
                self.lin.set(n, &fr);
            }
            if structural {
                self.reset();
            }
            self.n = n;
            self.slope = slope;
            self.phase = phase;
            self.freqs = fr;
        }
        self.look_n = lookahead(c.v, sr);
        let fresh = self.fresh;
        let steps = c.n;
        let set_ramp = |r: &mut Ramp, t: f32| if fresh { r.snap(t) } else { r.set(t, steps) };
        set_ramp(&mut self.depth, c.pct(S_DEPTH));
        set_ramp(&mut self.gin, c.gain(S_IN));
        set_ramp(&mut self.gout, c.gain(S_OUT));
        let ch = Character::from_index(c.pick(S_CHAR, 4)).settings();
        self.det = ch.detect;
        self.win = coef(ch.window_ms, sr);
        let time = c.pct(S_TIME).max(0.1);
        let khp = c.get(S_KHP);
        let mut solo = false;
        for b in 0..n {
            solo |= c.on(sb(b, SB_SOLO));
        }
        let mut red = 0.0f32;
        for bi in 0..n {
            let b = &mut self.bands[bi];
            b.set = BandSet {
                ty: c.pick(sb(bi, SB_TYPE), SQ_TYPES.len()),
                slot: ott_slot(bi, n),
                thr: c.get(sb(bi, SB_THR)),
                uthr: c.get(sb(bi, SB_UTHR)),
                ratio: c.get(sb(bi, SB_RATIO)),
                knee: c.get(sb(bi, SB_KNEE)) + ch.knee_add,
                range: c.get(sb(bi, SB_RANGE)),
                up: c.pct(S_UP),
                down: c.pct(S_DOWN),
                amount: c.pct(S_AMOUNT),
                floor: c.get(S_FLOOR),
            };
            let att = c.get(sb(bi, SB_ATT)) * time * ch.attack_scale;
            let rel = c.get(sb(bi, SB_REL)) * time * ch.release_scale;
            let auto = c.on(sb(bi, SB_AUTO)) || ch.auto;
            for g in &mut b.gs {
                g.set(att, rel, auto, sr);
            }
            for f in &mut b.khp {
                f.set(Ft::Highpass, khp as f64, 0.707, 0.0, sr as f64);
            }
            b.kbp.set(Ft::Bandpass, c.get(sb(bi, SB_KFREQ)) as f64, 2.0, 0.0, sr as f64);
            b.key = c.pick(sb(bi, SB_KEY), 4);
            b.stereo = c.pick(sb(bi, SB_STEREO), 3);
            b.link = c.pct(sb(bi, SB_LINK));
            let mut lvl = c.gain(sb(bi, SB_GAIN));
            if c.on(sb(bi, SB_MUTE)) || (solo && !c.on(sb(bi, SB_SOLO))) {
                lvl = 0.0;
            }
            set_ramp(&mut b.level, lvl);
            red = red.min(b.reduction);
        }
        self.reduction_db = red;
        self.fresh = false;
    }

    /// One base-rate stereo sample and the key; returns the squashed pair and its
    /// phase-matched dry.
    #[inline]
    pub fn tick(&mut self, l: f32, r: f32, key: f32) -> (f32, f32, f32, f32) {
        let gi = self.gin.next();
        let go = self.gout.next();
        let depth = self.depth.next();
        let n = self.n.max(1);
        let (xl, xr) = (l * gi, r * gi);
        let mut bl = [0.0f64; MAX_BANDS];
        let mut br = [0.0f64; MAX_BANDS];
        let (dl, dr);
        if self.phase == PHASE_LINEAR {
            let mut o = [[0.0f32; MAX_BANDS]; 2];
            self.lin.tick(l, r, &mut o);
            for b in 0..n {
                bl[b] = (o[0][b] * gi) as f64;
                br[b] = (o[1][b] * gi) as f64;
            }
            let lat = linear::latency(self.sr);
            // the dry: the input, delayed like the FFT split (two lines: the lookahead lines reuse)
            self.key_delay.push(key);
            let k = self.key_delay.at(lat);
            let mut kb = [0.0f64; MAX_BANDS];
            self.key_split.split(k as f64, &mut kb);
            let s0: f64 = bl[..n].iter().sum::<f64>() / gi.max(1e-9) as f64;
            let s1: f64 = br[..n].iter().sum::<f64>() / gi.max(1e-9) as f64;
            dl = s0 as f32;
            dr = s1 as f32;
            return self.bands_out(&bl, &br, &kb, k, dl, dr, depth, go);
        }
        self.split[0].split(xl as f64, &mut bl);
        self.split[1].split(xr as f64, &mut br);
        dl = self.dry[0].run(l as f64) as f32;
        dr = self.dry[1].run(r as f64) as f32;
        let mut kb = [0.0f64; MAX_BANDS];
        if self.bands[..n].iter().any(|b| b.key == 1) {
            self.key_split.split(key as f64, &mut kb);
        }
        self.bands_out(&bl, &br, &kb, key, dl, dr, depth, go)
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn bands_out(
        &mut self,
        bl: &[f64; 6],
        br: &[f64; 6],
        kb: &[f64; 6],
        key: f32,
        dl: f32,
        dr: f32,
        depth: f32,
        go: f32,
    ) -> (f32, f32, f32, f32) {
        let n = self.n.max(1);
        let la = self.look_n;
        let (mut wl, mut wr) = (0.0f32, 0.0f32);
        let det = self.det;
        let win = self.win;
        for bi in 0..n {
            let b = &mut self.bands[bi];
            let (x0, x1) = (bl[bi] as f32, br[bi] as f32);
            // processed pair: L/R, or M/S
            let (p0, p1) = if b.stereo == 0 { (x0, x1) } else { (0.5 * (x0 + x1), 0.5 * (x0 - x1)) };
            // detector inputs
            let (k0, k1) = match b.key {
                0 => (p0, p1),
                1 => (kb[bi] as f32, kb[bi] as f32),
                2 => (key, key),
                _ => {
                    let k = b.kbp.tick(key as f64) as f32;
                    (k, k)
                }
            };
            let k0 = b.khp[0].tick(k0 as f64) as f32;
            let k1 = b.khp[1].tick(k1 as f64) as f32;
            let mut lv = [0.0f32; 2];
            for (ch, k) in [k0, k1].into_iter().enumerate() {
                let m = &mut b.ms[ch];
                match det {
                    Detect::Rms => {
                        *m += (k * k - *m) * win;
                        lv[ch] = 10.0 * (*m + 1e-24).log10();
                    }
                    Detect::Peak => {
                        let a = k.abs();
                        *m = if a > *m { a } else { *m + (a - *m) * win };
                        lv[ch] = 20.0 * (*m + 1e-12).log10();
                    }
                }
            }
            if b.stereo == 0 {
                let mx = lv[0].max(lv[1]);
                lv[0] += (mx - lv[0]) * b.link;
                lv[1] += (mx - lv[1]) * b.link;
            } else {
                // mid or side: one detector on the processed channel
                let i = if b.stereo == 1 { 0 } else { 1 };
                let v = if b.key == 0 { lv[i] } else { lv[0] };
                lv = [v, v];
            }
            let g0 = b.gs[0].tick(static_gain(&b.set, lv[0]));
            let g1 = b.gs[1].tick(static_gain(&b.set, lv[1]));
            b.reduction = g0.min(g1).min(0.0);
            let lvl = b.level.next();
            let (ga, gb) = (db(g0) * lvl, db(g1) * lvl);
            // lookahead: the audio waits for the detector
            let (q0, q1) = if la > 0 {
                self.look[bi][0].push(p0);
                self.look[bi][1].push(p1);
                (self.look[bi][0].at(la), self.look[bi][1].at(la))
            } else {
                (p0, p1)
            };
            let (o0, o1) = match b.stereo {
                0 => (q0 * ga, q1 * gb),
                1 => {
                    let m = q0 * ga;
                    (m + q1 * lvl, m - q1 * lvl)
                }
                _ => {
                    let s = q1 * gb;
                    (q0 * lvl + s, q0 * lvl - s)
                }
            };
            wl += o0;
            wr += o1;
        }
        let (dl, dr) = if la > 0 {
            self.dry_look[0].push(dl);
            self.dry_look[1].push(dr);
            (self.dry_look[0].at(la), self.dry_look[1].at(la))
        } else {
            (dl, dr)
        };
        // Depth blends with the dry (which carries no input gain)
        let ol = (dl + depth * (wl - dl)) * go;
        let or = (dr + depth * (wr - dr)) * go;
        (ol, or, dl, dr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ott_curve_is_the_multiband_curve() {
        // Squash's OTT gain at a level equals the engine Multiband's down + up + band drive +
        // make-up for the same thresholds
        let p = BandSet {
            ty: 0,
            slot: 0,
            thr: -33.8,
            uthr: -40.8,
            ratio: 4.0,
            knee: 6.0,
            range: 24.0,
            up: 1.0,
            down: 1.0,
            amount: 1.0,
            floor: -90.0,
        };
        for lvl in [-50.0f32, -40.0, -30.0, -20.0, -10.0, 0.0] {
            let lv = lvl + 5.2;
            let want = down_gain(lv, -33.8, 1.0 / 66.7 - 1.0) + up_gain(lv, -40.8).min(18.0) + 5.2 + MAKEUP_DB[0];
            assert!((static_gain(&p, lvl) - want).abs() < 1e-4);
        }
    }

    #[test]
    fn floor_fades_everything_out() {
        let p = BandSet {
            ty: 0,
            slot: 1,
            thr: -30.0,
            uthr: -40.0,
            ratio: 4.0,
            knee: 6.0,
            range: 24.0,
            up: 1.0,
            down: 1.0,
            amount: 1.0,
            floor: -60.0,
        };
        assert_eq!(static_gain(&p, -70.0), 0.0);
        assert!(static_gain(&p, -50.0) > 10.0);
    }
}
