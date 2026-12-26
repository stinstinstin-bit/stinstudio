//! Draw mode: ten drawn lanes on one clock, each on the whole sound or one of three bands.
//!
//! ```text
//! in ─ Time lane (full band, the time engine) ─ split (complementary LR4 ×2, parked when unused) ─┬─ Low:  lanes ─┐
//!                                                                                                ├─ Mid:  lanes ─┼─ sum ─ full-band lanes ─ Squash ─ out
//!                                                                                                └─ High: lanes ─┘
//! ```
//!
//! - **Lanes** (fixed safe order inside each band): Pitch, Filter, Drive, Crush, Noise,
//!   Liquid, Width, Pan, Volume. Each reads its curve in the selected pattern at its own phase
//!   (its own length: the pattern's, free Hz or a note length: polymeter on one playhead),
//!   scaled from its resting value by DEPTH (lane × global × velocity), plus Follow (the
//!   input's level, ±), smoothed by at least 1.5 ms (more with SMOOTH).
//! - A lane at depth 0 is off (it costs nothing and colours nothing); turning it on or moving
//!   it to another band crossfades over 10 ms. A pattern change crossfades the curves over 5 ms.
//! - **Time** runs the shared time engine ([`crate::dsp::shared::timefx`]): Warp's time-map
//!   law (`v` 1 = live, lower = up to 8 beats back per bar of length). It always runs (full
//!   band), so the mode's latency is a constant [`LAT`] samples.
//! - Stopped (Sync) or untriggered, every lane glides to rest (20 ms).

use super::clock::Tick;
use super::data::{self, Patterns, RES_CURVE};
use super::filters::{self, FilterCore};
use super::params::*;
use super::util::{balance, k_ms, width, Env, Liquid, Squash};
use crate::dsp::flush;
use crate::dsp::shared::bands::{Splitter, Topology, MAX_BANDS};
use crate::dsp::shared::noise::{Pink, Rng};
use crate::dsp::shared::pitch::PitchShifter;
use crate::dsp::shared::shaper::Kind;
use crate::dsp::shared::timefx::{self, TimeFx};
use crate::dsp::suite::kit::choice;

/// The mode's latency (the time engine's).
pub const LAT: usize = timefx::LATENCY;
/// History the Time lane can reach, seconds.
pub const TIME_LANE_S: f32 = 8.0;
/// Lane order inside a band (Time runs first, full band).
pub const ORDER: [usize; 9] = [L_PITCH, L_FILTER, L_DRIVE, L_CRUSH, L_NOISE, L_LIQUID, L_WIDTH, L_PAN, L_VOLUME];
const MIN_SMOOTH_MS: f32 = 1.5;
const BAND_XF_MS: f32 = 10.0;
const PATTERN_XF_MS: f32 = 5.0;
const REST_GLIDE_MS: f32 = 20.0;

/// A lane's length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Len {
    Beats(f64),
    Hz(f32),
}

/// Resolved Draw controls (control rate).
#[derive(Clone, Copy, Debug)]
pub struct DrawSet {
    pub depth: [f32; 10],
    pub len: [Len; 10],
    pub band: [usize; 10],
    pub smooth_ms: [f32; 10],
    pub follow: [f32; 10],
    pub ftype: usize,
    pub fres: f32,
    pub drive_kind: Kind,
    pub drive_db: f32,
    pub pitch_range: f32,
    pub pitch_snap: bool,
    pub noise_type: usize,
    pub noise_gain: f32,
    pub crush_bits: f32,
    pub crush_rate: f32,
    pub liquid_type: usize,
    pub liquid_fb: f32,
    pub liquid_mix: f32,
    pub xlo: f32,
    pub xhi: f32,
    pub tension: f32,
    pub oneshot: bool,
    pub vel_amt: f32,
    pub squash: f32,
    pub sq_thr: f32,
    pub sq_ratio: f32,
    pub sq_ka: f32,
    pub sq_kr: f32,
}

impl DrawSet {
    pub fn from(v: &[f32; N], sr: f32) -> Self {
        let g_depth = v[idx::DEPTH] / 100.0;
        let g_smooth = v[idx::SMOOTH] / 100.0;
        let pat_len = LEN_BEATS[choice(v[idx::LENGTH], LEN_BEATS.len())];
        let over = choice(v[idx::BAND], BAND_OVERRIDE.len());
        let hz = v[idx::DRAW_HZ];
        let mut s = DrawSet {
            depth: [0.0; 10],
            len: [Len::Beats(pat_len); 10],
            band: [0; 10],
            smooth_ms: [MIN_SMOOTH_MS; 10],
            follow: [0.0; 10],
            ftype: filters::LANE_TYPES[choice(v[idx::F_TYPE], LANE_FILTERS.len())],
            fres: v[idx::F_RES] / 100.0,
            drive_kind: match choice(v[idx::DRV_SHAPE], DRIVE_SHAPES.len()) {
                0 => Kind::Tanh,
                1 => Kind::Hard,
                2 => Kind::Fold,
                _ => Kind::Asym(2.0),
            },
            drive_db: v[idx::DRV_MAX],
            pitch_range: v[idx::P_RANGE],
            pitch_snap: v[idx::P_SNAP] >= 0.5,
            noise_type: choice(v[idx::N_TYPE], NOISE_TYPES.len()),
            noise_gain: crate::dsp::db_to_gain(v[idx::N_LEVEL]),
            crush_bits: v[idx::C_BITS],
            crush_rate: v[idx::C_RATE],
            liquid_type: choice(v[idx::LQ_TYPE], LIQUID_TYPES.len()),
            liquid_fb: v[idx::LQ_FB] / 100.0,
            liquid_mix: v[idx::LQ_MIX] / 100.0,
            xlo: v[idx::XLO],
            xhi: v[idx::XHI].max(v[idx::XLO] * 2.0),
            tension: v[idx::TENSION] / 100.0,
            oneshot: v[idx::ONESHOT] >= 0.5,
            vel_amt: v[idx::VEL] / 100.0,
            squash: v[idx::SQ] / 100.0,
            sq_thr: v[idx::SQ_THR],
            sq_ratio: v[idx::SQ_RATIO],
            sq_ka: k_ms(v[idx::SQ_ATT], sr),
            sq_kr: k_ms(v[idx::SQ_REL], sr),
        };
        for l in 0..10 {
            let f = lane_first(l);
            s.depth[l] = (v[f + LR_DEPTH] / 100.0 * g_depth).clamp(0.0, 1.0);
            let lc = choice(v[f + LR_LEN], LANE_LENS.len());
            s.len[l] = match lc {
                0 => Len::Beats(pat_len),
                1 => Len::Hz(hz),
                k => Len::Beats(LEN_BEATS[k - 2]),
            };
            s.band[l] = if over == 0 { choice(v[f + LR_BAND], BANDS.len()) } else { over - 1 };
            s.smooth_ms[l] = MIN_SMOOTH_MS + 100.0 * (v[f + LR_SMOOTH] / 100.0).max(g_smooth);
            s.follow[l] = v[f + LR_FOLLOW] / 100.0;
        }
        s
    }
}

/// One place a lane can run (Full, Low, Mid, High): the state its stateful lanes keep there.
#[derive(Clone, Default)]
struct Place {
    filt: [FilterCore; 2],
    pitch: PitchShifter,
    liquid: Liquid,
    crush: [f32; 2],
    crush_ph: f32,
    rng: Option<Rng>,
    pink: [Pink; 2],
    crackle: f32,
}

impl Place {
    fn prepare(&mut self, sr: f32, seed: u32) {
        for f in &mut self.filt {
            f.prepare(sr);
        }
        self.pitch.prepare(sr);
        self.liquid.prepare(sr);
        self.rng = Some(Rng::new(seed));
        self.reset();
    }
    fn reset_lane(&mut self, l: usize) {
        match l {
            L_FILTER => self.filt.iter_mut().for_each(|f| f.reset()),
            L_PITCH => self.pitch.reset(),
            L_LIQUID => self.liquid.reset(),
            L_CRUSH => {
                self.crush = [0.0; 2];
                self.crush_ph = 1.0;
            }
            L_NOISE => {
                self.pink = [Pink::default(); 2];
                self.crackle = 0.0;
            }
            _ => {}
        }
    }
    fn reset(&mut self) {
        for l in 0..10 {
            self.reset_lane(l);
        }
    }
}

pub struct Draw {
    sr: f32,
    pub time: TimeFx,
    /// The Time lane in one band: the input at the Time lane's fixed latency, and the split of
    /// what the lane changes, so only that band is warped.
    time_dry: TimeFx,
    tsplit: [Splitter; 2],
    split: [Splitter; 2],
    split_on: bool,
    split_f: (f32, f32),
    places: Vec<Place>,
    /// smoothed lane values
    u: [f32; 10],
    /// lane weight per place, smoothed (10 ms)
    w: [[f32; 4]; 10],
    w_step: f32,
    parked: [[bool; 4]; 10],
    k_rest: f32,
    k_smooth: [f32; 10],
    pat: usize,
    prev_pat: usize,
    pat_xf: f32,
    pat_step: f32,
    env: Env,
    squash: Squash,
    frames: u64,
    /// the song's scale for the Pitch lane's snap: root 0..11, 12-bit mask (bit 0 = root)
    pub scale: Option<(u8, u16)>,
    pub meter_u: [f32; 10],
}

impl Default for Draw {
    fn default() -> Self {
        Draw {
            sr: 48_000.0,
            time: TimeFx::default(),
            time_dry: TimeFx::default(),
            tsplit: [Splitter::default(); 2],
            split: [Splitter::default(); 2],
            split_on: false,
            split_f: (0.0, 0.0),
            places: Vec::new(),
            u: [0.0; 10],
            w: [[0.0; 4]; 10],
            w_step: 1.0,
            parked: [[true; 4]; 10],
            k_rest: 1.0,
            k_smooth: [1.0; 10],
            pat: 0,
            prev_pat: 0,
            pat_xf: 1.0,
            pat_step: 1.0,
            env: Env::default(),
            squash: Squash::default(),
            frames: 0,
            scale: None,
            meter_u: [0.0; 10],
        }
    }
}

/// Snap `st` semitones to the nearest note of `scale` (root, mask) or to a semitone.
fn snap(st: f32, scale: Option<(u8, u16)>) -> f32 {
    let r = st.round();
    let Some((root, mask)) = scale else { return r };
    if mask == 0 {
        return r;
    }
    let ok = |s: i32| mask >> ((s - root as i32).rem_euclid(12)) & 1 == 1;
    for d in 0..12 {
        for s in [r as i32 - d, r as i32 + d] {
            if ok(s) {
                return s as f32;
            }
        }
    }
    r
}

impl Draw {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.time.prepare(sr, TIME_LANE_S);
        self.time_dry.prepare(sr, TIME_LANE_S);
        self.places = (0..4).map(|_| Place::default()).collect();
        for (i, p) in self.places.iter_mut().enumerate() {
            p.prepare(sr, 0x9E37 + 17 * i as u32);
        }
        self.w_step = 1.0 / (BAND_XF_MS * 0.001 * sr);
        self.pat_step = 1.0 / (PATTERN_XF_MS * 0.001 * sr);
        self.k_rest = k_ms(REST_GLIDE_MS, sr);
        self.env.set(5.0, 120.0, sr);
        self.split_f = (0.0, 0.0);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.time.reset();
        self.time_dry.reset();
        for s in self.split.iter_mut().chain(self.tsplit.iter_mut()) {
            s.reset();
        }
        self.split_on = false;
        for p in &mut self.places {
            p.reset();
        }
        for l in 0..10 {
            self.u[l] = data::rest(l);
        }
        self.w = [[0.0; 4]; 10];
        self.parked = [[true; 4]; 10];
        self.pat_xf = 1.0;
        self.env.reset();
        self.squash.reset();
    }

    /// Control tick: smoothing constants and the crossovers.
    pub fn control(&mut self, s: &DrawSet) {
        for l in 0..10 {
            self.k_smooth[l] = k_ms(s.smooth_ms[l], self.sr);
        }
        if self.split_f != (s.xlo, s.xhi) {
            self.split_f = (s.xlo, s.xhi);
            let f = [s.xlo as f64, s.xhi as f64];
            for sp in self.split.iter_mut().chain(self.tsplit.iter_mut()) {
                sp.set(3, &f, 3, Topology::Complementary, self.sr as f64);
            }
        }
    }

    /// The pattern to read (a change crossfades the curves over 5 ms).
    pub fn set_pattern(&mut self, p: usize) {
        let p = p.min(data::PATTERNS - 1);
        if p != self.pat {
            self.prev_pat = self.pat;
            self.pat = p;
            self.pat_xf = 0.0;
        }
    }

    pub fn pattern(&self) -> usize {
        self.pat
    }

    #[inline]
    fn curve(&self, pats: &Patterns, c: usize, x: f64, tension: f32) -> f32 {
        let a = data::at(pats.lane(self.pat, c), x, tension);
        if self.pat_xf >= 1.0 {
            a
        } else {
            let b = data::at(pats.lane(self.prev_pat, c), x, tension);
            b + (a - b) * self.pat_xf
        }
    }

    #[inline]
    fn phase(&self, len: Len, t: f64, spb: f64) -> (f64, f64) {
        match len {
            Len::Beats(b) => ((t / b).rem_euclid(1.0), t / b),
            Len::Hz(hz) => {
                let x = self.frames as f64 / self.sr as f64 * hz as f64;
                let _ = spb;
                (x.rem_euclid(1.0), 0.0)
            }
        }
    }

    /// Length of lane `l` in beats (Free Hz: one cycle at the tempo).
    #[inline]
    fn len_beats(len: Len, spb: f64, sr: f32) -> f64 {
        match len {
            Len::Beats(b) => b,
            Len::Hz(hz) => sr as f64 / spb / hz.max(1e-3) as f64,
        }
    }

    /// One stereo frame.
    #[inline]
    pub fn tick(&mut self, x: [f32; 2], ck: &Tick, s: &DrawSet, pats: &Patterns) -> [f32; 2] {
        let sr = self.sr;
        let lvl = {
            self.env.tick(0.5 * (x[0] + x[1]));
            self.env.level()
        };
        let vel = 1.0 - s.vel_amt * (1.0 - ck.vel);
        let mut res_u = 1.0;
        // lane values
        for l in 0..10 {
            let rest = data::rest(l);
            let on = s.depth[l] > 0.0;
            let (ph, cycles) = self.phase(s.len[l], ck.t, ck.spb);
            let done = s.oneshot && matches!(s.len[l], Len::Beats(_)) && cycles >= 1.0 && !ck.fired;
            let (target, k) = if on && ck.active && !done {
                let c = self.curve(pats, l, ph, s.tension);
                let d = s.depth[l] * vel;
                ((rest + (c - rest) * d + s.follow[l] * lvl).clamp(0.0, 1.0), self.k_smooth[l])
            } else {
                (rest, self.k_rest.max(self.k_smooth[l]))
            };
            self.u[l] = flush(self.u[l] + (target - self.u[l]) * k) + 0.0;
            if l == L_FILTER && on {
                let (ph, _) = self.phase(s.len[l], ck.t, ck.spb);
                res_u = self.curve(pats, RES_CURVE, ph, s.tension);
            }
            // weights: on and in its band
            for p in 0..4 {
                let tw = if on && s.band[l] == p { 1.0 } else { 0.0 };
                self.w[l][p] = super::util::approach(self.w[l][p], tw, self.w_step);
            }
        }
        if self.pat_xf < 1.0 {
            self.pat_xf = (self.pat_xf + self.pat_step).min(1.0);
        }
        self.meter_u = self.u;
        self.frames += 1;
        // Time lane: always runs, so the latency stays constant
        let lb = Self::len_beats(s.len[L_TIME], ck.spb, sr);
        // its band: Full warps everything; Low, Mid or High warps that band alone (the rest
        // passes at the same fixed latency)
        let tb = s.band[L_TIME].min(3);
        let ut = 1.0 + (self.u[L_TIME] - 1.0) * self.w[L_TIME][tb];
        let delay = LAT as f64 + (1.0 - ut as f64) * crate::model::WARP_DEPTH * lb / crate::model::WARP_BAR * ck.spb;
        let mut y = self.time.tick(x, delay, false);
        let dry = self.time_dry.tick(x, LAT as f64, false);
        if tb > 0 {
            for c in 0..2 {
                let mut b = [0.0f64; MAX_BANDS];
                self.tsplit[c].split((y[c] - dry[c]) as f64, &mut b);
                y[c] = dry[c] + b[tb - 1] as f32;
            }
        }
        // banded lanes
        let banded = (0..10).any(|l| self.w[l][1] > 0.0 || self.w[l][2] > 0.0 || self.w[l][3] > 0.0);
        if banded {
            if !self.split_on {
                for sp in &mut self.split {
                    sp.reset();
                }
                self.split_on = true;
            }
            let mut b = [[0.0f64; MAX_BANDS]; 2];
            for c in 0..2 {
                self.split[c].split(y[c] as f64, &mut b[c]);
            }
            let mut sum = [0.0f32; 2];
            for p in 1..4 {
                let mut z = [b[0][p - 1] as f32, b[1][p - 1] as f32];
                z = self.place(p, z, s, res_u, lvl);
                sum[0] += z[0];
                sum[1] += z[1];
            }
            y = sum;
        } else {
            self.split_on = false;
        }
        y = self.place(0, y, s, res_u, lvl);
        if s.squash > 0.0 {
            y = self.squash.tick(y, s.squash, s.sq_thr, s.sq_ratio, s.sq_ka, s.sq_kr);
        }
        y
    }

    /// The lanes that run at place `p` (0 Full, 1 Low, 2 Mid, 3 High).
    #[inline]
    fn place(&mut self, p: usize, mut z: [f32; 2], s: &DrawSet, res_u: f32, lvl: f32) -> [f32; 2] {
        let sr = self.sr;
        for &l in &ORDER {
            let w = self.w[l][p];
            if w <= 0.0 {
                continue;
            }
            let u = self.u[l];
            let pl = &mut self.places[p];
            let f: [f32; 2] = match l {
                L_VOLUME => [z[0] * u, z[1] * u],
                L_PAN => balance(z, 2.0 * u - 1.0),
                L_WIDTH => width(z, 2.0 * u),
                L_FILTER => {
                    let hp = filters::is_highpass(s.ftype);
                    let e = if hp { 1.0 - u } else { u };
                    let fc = 20.0 * 1000f32.powf(e);
                    let r = (s.fres * res_u).clamp(0.0, 1.0);
                    let y = [pl.filt[0].tick(s.ftype, z[0], fc, r), pl.filt[1].tick(s.ftype, z[1], fc, r)];
                    // the top 5 % opens into the dry sound, so a lane at rest is transparent
                    let b = ((u - 0.95) * 20.0).clamp(0.0, 1.0);
                    [y[0] + (z[0] - y[0]) * b, y[1] + (z[1] - y[1]) * b]
                }
                L_PITCH => {
                    let mut st = (2.0 * u - 1.0) * s.pitch_range;
                    if s.pitch_snap {
                        st = snap(st, self.scale);
                    }
                    pl.pitch.tick(z, (st / 12.0).exp2())
                }
                L_DRIVE => {
                    let g = crate::dsp::db_to_gain(u * s.drive_db);
                    let comp = 1.0 / g.sqrt();
                    // at 0 the lane is clean; its character is in fully by a quarter of the way
                    let m = (u * 4.0).min(1.0);
                    let y = [s.drive_kind.f((z[0] * g) as f64) as f32 * comp, s.drive_kind.f((z[1] * g) as f64) as f32 * comp];
                    [z[0] + (y[0] - z[0]) * m, z[1] + (y[1] - z[1]) * m]
                }
                L_NOISE => {
                    let rng = pl.rng.get_or_insert(Rng::new(7));
                    let mut n = [0.0f32; 2];
                    for c in 0..2 {
                        let wv = rng.white();
                        n[c] = match s.noise_type {
                            0 => wv,
                            1 => pl.pink[c].next(wv),
                            _ => {
                                if c == 0 {
                                    pl.crackle = if wv > 0.995 { 1.0 } else { pl.crackle * 0.6 };
                                }
                                pl.crackle * rng.white().signum()
                            }
                        };
                    }
                    // rides the input's level, so silence stays silent
                    let g = s.noise_gain * u * lvl;
                    [z[0] + n[0] * g, z[1] + n[1] * g]
                }
                L_CRUSH => {
                    if u <= 1e-4 {
                        z
                    } else {
                        let rate = sr * (s.crush_rate / sr).powf(u);
                        pl.crush_ph += rate / sr;
                        if pl.crush_ph >= 1.0 {
                            pl.crush_ph -= pl.crush_ph.floor();
                            let bits = 24.0 - (24.0 - s.crush_bits) * u;
                            let q = (bits - 1.0).exp2();
                            pl.crush = [(z[0] * q).round() / q, (z[1] * q).round() / q];
                        }
                        pl.crush
                    }
                }
                L_LIQUID => pl.liquid.tick(z, s.liquid_type, u, s.liquid_fb, s.liquid_mix),
                _ => z,
            };
            if w >= 1.0 {
                z = f;
            } else {
                z = [z[0] + (f[0] - z[0]) * w, z[1] + (f[1] - z[1]) * w];
            }
            self.parked[l][p] = false;
        }
        z
    }

    /// Lanes whose weight is zero everywhere have their state reset (call at control rate).
    pub fn park_idle(&mut self) {
        for l in 0..10 {
            for p in 0..4 {
                if self.w[l][p] <= 0.0 && !self.parked[l][p] {
                    self.places[p].reset_lane(l);
                    self.parked[l][p] = true;
                }
            }
        }
    }
}
