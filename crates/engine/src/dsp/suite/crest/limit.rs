//! Limit mode: a true-peak brickwall limiter with ten styles.
//!
//! **Signal path** (one [`LimitEngine`]):
//!
//! ```text
//! in × Gain ─ DC filter ─ style pre-stage (Dense: slow leveller; Sub: low band held back) ─
//!   Clip before (oversampled, Crest's clip curves) ─ limiter core ─ out
//! ```
//!
//! **Core** (every style but Steady), built like the engine's Limiter v2 (`dsp::limiter_v2`):
//! true-peak detection, required gain `min(1, ceiling / peak)` (or a soft knee: Bond), a
//! sliding minimum, a release, and a moving average whose window is the Attack share of the
//! look-ahead. The required gain is delayed by the rest of the look-ahead first, so the gain
//! ramp starts just before the peak and lands exactly on it: a short Attack does not duck the
//! audio ahead of a kick (less smear), a long one ramps more gently (less distortion). Audio is
//! delayed by look-ahead + 24 samples, the same latency as Limiter v2, so every style lines up
//! and styles can be switched while playing.
//!
//! **True peak** reuses Limiter v2's 8× detector (its 384-tap interpolator, made `pub(crate)`
//! for this) rather than a second filter. The loudness meter's shorter 4× kernel was tried
//! first: with heavy limiting of material that has energy near Nyquist it read up to 0.5 dB
//! low (its own roll-off, not only the sampling phase), which breaks a ceiling guarantee. The
//! detector aims 0.05 dB under the ceiling and a last clamp guards rounding (the tests measure
//! the true peak with the engine's 16× reference, `mastering::true_peak`).
//!
//! **Release** is exponential with the style's law: Auto (sustained reduction slows it up to
//! 4×, Limiter v2's law, on a fixed 64-sample window so the buffer size never matters), Hold
//! (Thump keeps the gain still for 40 ms after each new reduction, about a kick's body, so the
//! kick is turned down as a whole instead of being reshaped), crest following (Open releases
//! fast on spiky material and slowly on dense material), release in dB (Clear, Guard: the gain
//! eases back evenly instead of stalling near unity).
//!
//! **Link** is split: Link (transients) blends each channel's peak with the louder channel's
//! before the gain is computed, Link (release) blends each channel's finished gain with the
//! deeper of the two.
//!
//! **Styles** (our own; see [`STYLE_SETS`]): Clear (transparent), Thump (kick-friendly: short
//! ramp, hold), Open (crest-following release), Even (all-round), Bite (short ramp, fast
//! release, clips first), Dense (a slow 2:1 leveller of at most 3 dB, then the fast stage),
//! Guard (slow, smooth, extra margin), Bond (3 dB soft knee, slow release: bus glue), Steady
//! (Limiter v2's own code, unchanged) and Sub (the band under 120 Hz is held back by a slow
//! stage of its own first, so bass is not modulated by the top).

use super::clip::{knee, Clipper, SHAPE_DEFS};
use super::switch::Slot;
use super::CHUNK;
use crate::dsp::limiter_v2::{self, design_fir, LimiterV2, OS as V2_OS, TAPS as V2_TAPS};
use crate::dsp::shared::bands::{slope, Crossover};
use crate::dsp::shared::oversample::{self, Downsampler, Frame, Upsampler};
use crate::dsp::suite::kit::Smooth;
use crate::dsp::{db_to_gain, flush, gain_to_db};
use crate::processor::{ParamBlock, ProcessCtx, Processor};

/// Detector delay: Limiter v2's (half its interpolator), so every style has its latency.
pub const DET_DELAY: usize = V2_TAPS / 2;
pub const MIN_LOOK_MS: f32 = limiter_v2::MIN_LOOK_MS;
pub const MAX_LOOK_MS: f32 = limiter_v2::MAX_LOOK_MS;
const MARGIN_DB: f32 = 0.05;
const AUTO_WIN: usize = 64;
pub const STEADY: usize = 8;

/// Look-ahead in samples (Limiter v2's rule).
pub fn look_samples(ms: f32, sr: f32) -> usize {
    ((ms.clamp(MIN_LOOK_MS, MAX_LOOK_MS) / 1000.0 * sr).round() as usize).max(4)
}

/// What a style changes in the core.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StyleSet {
    /// × the Attack row (share of the look-ahead the gain ramps over)
    pub attack: f32,
    /// × the Release row
    pub release: f32,
    /// how much sustained reduction slows the release (Auto), 0..1
    pub auto: f32,
    pub hold_ms: f32,
    pub knee_db: f32,
    /// added to Clip before, %
    pub clip: f32,
    pub level_stage: bool,
    pub sub: bool,
    pub crest: bool,
    pub db_release: bool,
    pub margin_db: f32,
}

const fn st(attack: f32, release: f32, auto: f32) -> StyleSet {
    StyleSet {
        attack,
        release,
        auto,
        hold_ms: 0.0,
        knee_db: 0.0,
        clip: 0.0,
        level_stage: false,
        sub: false,
        crest: false,
        db_release: false,
        margin_db: 0.0,
    }
}

pub const STYLE_SETS: [StyleSet; 10] = [
    // Clear
    StyleSet { db_release: true, ..st(1.0, 1.5, 1.0) },
    // Thump
    StyleSet { hold_ms: 40.0, clip: 10.0, ..st(0.3, 1.0, 0.5) },
    // Open
    StyleSet { crest: true, ..st(1.0, 1.0, 0.0) },
    // Even
    st(1.0, 1.0, 1.0),
    // Bite
    StyleSet { clip: 35.0, ..st(0.4, 0.6, 0.3) },
    // Dense
    StyleSet { level_stage: true, ..st(0.8, 0.8, 1.0) },
    // Guard
    StyleSet { db_release: true, margin_db: 0.1, ..st(1.0, 2.5, 1.0) },
    // Bond
    StyleSet { knee_db: 3.0, ..st(1.0, 2.0, 1.0) },
    // Steady (Limiter v2 runs instead of the core)
    st(1.0, 1.0, 1.0),
    // Sub
    StyleSet { sub: true, ..st(1.0, 0.7, 1.0) },
];

/// True-peak detector: Limiter v2's 8× polyphase interpolator (384-tap Kaiser sinc, the odd
/// phases only near the ceiling), the same code path as Steady, so every style has the same
/// detector as the engine's tested limiter.
#[derive(Clone, Copy)]
struct TpDet {
    x: [f32; 2 * V2_TAPS],
    xw: usize,
}

impl TpDet {
    fn new() -> Self {
        TpDet { x: [0.0; 2 * V2_TAPS], xw: 0 }
    }
    fn clear(&mut self) {
        self.x = [0.0; 2 * V2_TAPS];
        self.xw = 0;
    }
    /// Peak (linear) of the sample `DET_DELAY` back and its neighbourhood.
    #[inline]
    fn feed(&mut self, fir: &[[f32; V2_TAPS]; V2_OS - 1], x: f32, near: f32) -> f32 {
        self.x[self.xw] = x;
        self.x[self.xw + V2_TAPS] = x;
        self.xw = (self.xw + 1) % V2_TAPS;
        let lin = &self.x[self.xw..self.xw + V2_TAPS];
        let phase = |p: usize| -> f32 {
            let mut acc = [0f32; 8];
            for (h, x) in fir[p - 1].as_chunks::<8>().0.iter().zip(lin.as_chunks::<8>().0) {
                for k in 0..8 {
                    acc[k] += h[k] * x[k];
                }
            }
            acc.iter().sum::<f32>().abs()
        };
        let mut pk = lin[V2_TAPS - 1 - DET_DELAY].abs();
        for p in [2, 4, 6] {
            pk = pk.max(phase(p));
        }
        if pk > near {
            for p in [1, 3, 5, 7] {
                pk = pk.max(phase(p));
            }
        }
        pk
    }
}

/// Sliding minimum over a fixed ring (Limiter v2's structure).
struct MinHold {
    val: Vec<f32>,
    at: Vec<u64>,
    head: usize,
    len: usize,
}

impl MinHold {
    fn new(cap: usize) -> Self {
        MinHold { val: vec![1.0; cap], at: vec![0; cap], head: 0, len: 0 }
    }
    #[inline]
    fn push(&mut self, n: u64, x: f32, window: usize) -> f32 {
        let cap = self.val.len();
        while self.len > 0 {
            let tail = (self.head + self.len - 1) % cap;
            if self.val[tail] >= x {
                self.len -= 1;
            } else {
                break;
            }
        }
        let t = (self.head + self.len) % cap;
        self.val[t] = x;
        self.at[t] = n;
        self.len += 1;
        while self.at[self.head] + window as u64 <= n {
            self.head = (self.head + 1) % cap;
            self.len -= 1;
        }
        self.val[self.head]
    }
    fn clear(&mut self) {
        self.len = 0;
        self.head = 0;
    }
}

struct Path {
    req: Vec<f32>,
    hold: MinHold,
    rel: f64,
    held_n: usize,
    hist: Vec<f32>,
    sum: f64,
}

/// The settings that need a switch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LimitCfg {
    pub style: usize,
    pub look_ms: f32,
    pub factor: usize,
    pub dc: bool,
    pub delta: bool,
}

impl Default for LimitCfg {
    fn default() -> Self {
        LimitCfg { style: 3, look_ms: 3.0, factor: 4, dc: false, delta: false }
    }
}

/// The settings that glide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LimitLive {
    pub gain_db: f32,
    pub ceil_db: f32,
    pub release_ms: f32,
    pub attack: f32,
    pub auto: bool,
    pub link_t: f32,
    pub link_r: f32,
    pub clip: f32,
}

impl Default for LimitLive {
    fn default() -> Self {
        LimitLive { gain_db: 0.0, ceil_db: -1.0, release_ms: 80.0, attack: 1.0, auto: true, link_t: 1.0, link_r: 1.0, clip: 0.0 }
    }
}

/// The limiter core of every style but Steady.
struct Core {
    sr: f32,
    fir: [[f32; V2_TAPS]; V2_OS - 1],
    det: [TpDet; 2],
    paths: [Path; 2],
    delay: [Vec<f32>; 2],
    dw: usize,
    n: u64,
    look: usize,
    att: usize,
    gr_avg: f32,
    win_min: f32,
    win_n: usize,
    k_rel: f64,
    crest_pk: f32,
    crest_ms: f32,
    gr: f32,
    /// release settings changed: recompute at the next block (else only on 64-sample windows,
    /// so the buffer size never matters)
    rel_dirty: bool,
    pub clamped: u64,
}

impl Core {
    fn new() -> Self {
        let path = || Path { req: vec![1.0; 8], hold: MinHold::new(8), rel: 1.0, held_n: 0, hist: vec![1.0; 8], sum: 4.0 };
        Core {
            sr: 48_000.0,
            fir: design_fir(),
            det: [TpDet::new(); 2],
            paths: [path(), path()],
            delay: [vec![0.0; 8], vec![0.0; 8]],
            dw: 0,
            n: 0,
            look: 4,
            att: 4,
            gr_avg: 0.0,
            win_min: 1.0,
            win_n: 0,
            k_rel: 0.0,
            crest_pk: 0.0,
            crest_ms: 0.0,
            gr: 0.0,
            rel_dirty: true,
            clamped: 0,
        }
    }

    fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        let cap = look_samples(MAX_LOOK_MS, sr) + DET_DELAY + 8;
        for p in self.paths.iter_mut() {
            p.req = vec![1.0; cap];
            p.hold = MinHold::new(cap + 4);
            p.hist = vec![1.0; cap];
        }
        self.delay = [vec![0.0; cap], vec![0.0; cap]];
    }

    fn set_look(&mut self, look: usize, attack: f32) {
        self.look = look.min(self.delay[0].len() - DET_DELAY - 4);
        let att = ((self.look as f32 * attack.clamp(0.0, 1.0)).round() as usize).clamp(2, self.look);
        if att != self.att {
            // keep the running sum consistent with the new window
            self.att = att;
            for p in self.paths.iter_mut() {
                let hl = p.hist.len();
                let n = self.n;
                p.sum = (0..att).map(|k| p.hist[(n as usize + hl - 1 - k) % hl] as f64).sum();
            }
        }
    }

    fn reset(&mut self) {
        for d in self.det.iter_mut() {
            d.clear();
        }
        for p in self.paths.iter_mut() {
            p.req.fill(1.0);
            p.hold.clear();
            p.rel = 1.0;
            p.held_n = 0;
            p.hist.fill(1.0);
            p.sum = self.att as f64;
        }
        for d in self.delay.iter_mut() {
            d.fill(0.0);
        }
        self.dw = 0;
        self.n = 0;
        self.gr_avg = 0.0;
        self.win_min = 1.0;
        self.win_n = 0;
        self.crest_pk = 0.0;
        self.crest_ms = 0.0;
        self.gr = 0.0;
        self.rel_dirty = true;
    }

    fn update_release(&mut self, s: &StyleSet, live: &LimitLive) {
        let sustain = if live.auto { (-self.gr_avg / 6.0).clamp(0.0, 1.0) * s.auto } else { 0.0 };
        let mut rel = live.release_ms.clamp(1.0, 1000.0) * s.release * (1.0 + 3.0 * sustain);
        if s.crest {
            // crest factor of the input, dB: spiky (≥ 14 dB) → half the release, dense (≤ 6) → 2.5×
            let cf = 10.0 * (self.crest_pk * self.crest_pk / self.crest_ms.max(1e-12)).max(1.0).log10();
            let t = ((cf - 6.0) / 8.0).clamp(0.0, 1.0);
            rel *= 2.5 + (0.5 - 2.5) * t;
        }
        self.k_rel = 1.0 - (-1.0 / (self.sr as f64 * rel as f64 / 1000.0)).exp();
    }

    /// One block in place; `ceil` per sample comes from `ceil_s`.
    fn run(&mut self, l: &mut [f32], r: &mut [f32], s: &StyleSet, live: &LimitLive, ceil_s: &mut Smooth) {
        let w = self.look;
        let a = self.att;
        let hold_w = a + 2;
        let dl = self.delay[0].len();
        let rl = self.paths[0].req.len();
        let hl = self.paths[0].hist.len();
        let inv_a = 1.0 / a as f64;
        let req_delay = w - a;
        let hold_n = (s.hold_ms * 0.001 * self.sr) as usize;
        let margin = db_to_gain(-(MARGIN_DB + s.margin_db));
        let k_crest_pk = 1.0 - (-1.0 / (0.15 * self.sr)).exp();
        let k_crest_ms = 1.0 - (-1.0 / (0.4 * self.sr)).exp();
        let k_avg = 1.0 - (-1.0 / (self.sr * 0.4)).exp();
        let k_win = 1.0 - (1.0 - k_avg).powi(AUTO_WIN as i32);
        let db_rel = s.db_release;
        let mut g_min = 1f32;
        if self.rel_dirty {
            self.rel_dirty = false;
            self.update_release(s, live);
        }
        for i in 0..l.len() {
            let ceil = db_to_gain(ceil_s.next());
            let ceil_det = ceil * margin;
            let x = [l[i], r[i]];
            let near = ceil_det * 0.85;
            let pk = [self.det[0].feed(&self.fir, x[0], near), self.det[1].feed(&self.fir, x[1], near)];
            if s.crest {
                let m = x[0].abs().max(x[1].abs());
                self.crest_pk = if m > self.crest_pk { m } else { flush(self.crest_pk + (m - self.crest_pk) * k_crest_pk) };
                self.crest_ms = flush(self.crest_ms + (m * m - self.crest_ms) * k_crest_ms);
            }
            let mx = pk[0].max(pk[1]);
            let n = self.n;
            self.n += 1;
            let mut gains = [1f32; 2];
            for (c, p) in self.paths.iter_mut().enumerate() {
                let pe = live.link_t * mx + (1.0 - live.link_t) * pk[c];
                let req = if s.knee_db > 0.0 {
                    let over = gain_to_db(pe.max(1e-9)) - gain_to_db(ceil_det);
                    let kk = s.knee_db;
                    let gr = if over <= -kk {
                        0.0
                    } else if over < kk {
                        -(over + kk) * (over + kk) / (4.0 * kk)
                    } else {
                        -over
                    };
                    db_to_gain(gr).min(1.0)
                } else if pe > ceil_det {
                    ceil_det / pe
                } else {
                    1.0
                };
                // delay the request so the ramp lands on the peak
                let slot = (n % rl as u64) as usize;
                p.req[slot] = req;
                let rd = p.req[(slot + rl - req_delay) % rl];
                let held = p.hold.push(n, rd, hold_w) as f64;
                if held < p.rel {
                    p.rel = held;
                    p.held_n = 0;
                } else if p.held_n < hold_n {
                    p.held_n += 1;
                } else if db_rel {
                    // release in dB: equal steps of gain change in dB
                    let gd = p.rel.max(1e-6).ln();
                    let ht = held.max(1e-6).ln();
                    p.rel = (ht + (gd - ht) * (1.0 - self.k_rel)).exp();
                } else {
                    p.rel = held + (p.rel - held) * (1.0 - self.k_rel);
                }
                if held - p.rel < 1e-7 {
                    p.rel = held;
                }
                let hs = (n % hl as u64) as usize;
                let old = p.hist[(hs + hl - a) % hl];
                let g = p.rel as f32;
                p.hist[hs] = g;
                p.sum += g as f64 - old as f64;
                gains[c] = (p.sum * inv_a) as f32;
            }
            let gm = gains[0].min(gains[1]);
            for g in gains.iter_mut() {
                *g += (gm - *g) * live.link_r;
            }
            for c in 0..2 {
                self.delay[c][self.dw] = x[c];
            }
            let rd = (self.dw + dl - (DET_DELAY + w)) % dl;
            self.dw = (self.dw + 1) % dl;
            let (oa, ob) = (self.delay[0][rd] * gains[0], self.delay[1][rd] * gains[1]);
            if oa.abs() > ceil || ob.abs() > ceil {
                self.clamped += 1;
            }
            l[i] = oa.clamp(-ceil, ceil);
            r[i] = ob.clamp(-ceil, ceil);
            g_min = g_min.min(gm);
            self.win_min = self.win_min.min(gm);
            self.win_n += 1;
            if self.win_n == AUTO_WIN {
                let gr_win = gain_to_db(self.win_min).min(0.0);
                self.gr_avg += (gr_win - self.gr_avg) * k_win;
                if self.gr_avg > -1e-4 {
                    self.gr_avg = 0.0;
                }
                self.win_min = 1.0;
                self.win_n = 0;
                self.update_release(s, live);
            }
        }
        self.gr = gain_to_db(g_min).min(0.0);
    }
}

/// One copy of the whole Limit path.
pub struct LimitEngine {
    sr: f32,
    cfg: LimitCfg,
    live: LimitLive,
    core: Core,
    v2: LimiterV2,
    v2_vals: [f32; 7],
    gain: Smooth,
    ceil: Smooth,
    clip: Smooth,
    up: [Upsampler; 2],
    down: [Downsampler; 2],
    dry_up: [Upsampler; 2],
    dry_down: [Downsampler; 2],
    clipper: [[Clipper; 1]; 2],
    dc: [[f64; 2]; 2],
    dc_k: f64,
    dry: [Vec<f32>; 2],
    dry_w: usize,
    // Dense: slow leveller
    lv_env: f32,
    lv_gain: f32,
    // Sub: the low band held back
    sub_xo: [Crossover; 2],
    sub_env: f32,
    sub_gain: f32,
    pub gr_db: f32,
}

impl Default for LimitEngine {
    fn default() -> Self {
        LimitEngine {
            sr: 48_000.0,
            cfg: LimitCfg::default(),
            live: LimitLive::default(),
            core: Core::new(),
            v2: LimiterV2::default(),
            v2_vals: [f32::NAN; 7],
            gain: Smooth::default(),
            ceil: Smooth::default(),
            clip: Smooth::default(),
            up: [Upsampler::default(); 2],
            down: [Downsampler::default(); 2],
            dry_up: [Upsampler::default(); 2],
            dry_down: [Downsampler::default(); 2],
            clipper: [[Clipper::default(); 1]; 2],
            dc: [[0.0; 2]; 2],
            dc_k: 0.0,
            dry: [vec![0.0; 8], vec![0.0; 8]],
            dry_w: 0,
            lv_env: 0.0,
            lv_gain: 1.0,
            sub_xo: [Crossover::default(); 2],
            sub_env: 0.0,
            sub_gain: 1.0,
            gr_db: 0.0,
        }
    }
}

impl LimitEngine {
    pub fn prepare(&mut self, sr: f32, max_block: usize) {
        self.sr = sr;
        self.core.prepare(sr);
        self.v2.prepare(sr, max_block);
        self.v2_vals = [f32::NAN; 7];
        for s in [&mut self.gain, &mut self.ceil, &mut self.clip] {
            s.set_time(20.0, sr);
        }
        self.dc_k = (-std::f64::consts::TAU * 5.0 / sr as f64).exp();
        let cap = look_samples(MAX_LOOK_MS, sr) + DET_DELAY + 8;
        self.dry = [vec![0.0; cap], vec![0.0; cap]];
        for x in self.sub_xo.iter_mut() {
            x.set(120.0, slope(24.0), sr as f64);
        }
        let c = self.cfg;
        self.configure(c);
        self.reset();
    }

    pub fn set_live(&mut self, v: &LimitLive) {
        self.live = *v;
        self.gain.set(v.gain_db.clamp(0.0, 36.0));
        self.ceil.set(v.ceil_db.clamp(-24.0, 0.0));
        let extra = STYLE_SETS[self.cfg.style.min(9)].clip;
        self.clip.set(((v.clip * 100.0 + extra) / 100.0).clamp(0.0, 1.0));
        self.core.set_look(self.core.look, v.attack * STYLE_SETS[self.cfg.style.min(9)].attack);
        self.core.rel_dirty = true;
        self.sync_v2();
    }

    /// Limiter v2's parameters when they change (it applies them at once, as in the old device).
    fn sync_v2(&mut self) {
        if self.cfg.style != STEADY {
            return;
        }
        let vals = [
            0.0,
            self.live.ceil_db.clamp(-12.0, 0.0),
            self.live.release_ms.clamp(10.0, 1000.0),
            if self.live.auto { 1.0 } else { 0.0 },
            self.cfg.look_ms,
            self.live.link_t * 100.0,
            0.0,
        ];
        if vals != self.v2_vals {
            self.v2_vals = vals;
            let mut pb = ParamBlock::default();
            use limiter_v2::idx;
            pb.values[idx::GAIN] = vals[0];
            pb.values[idx::CEIL] = vals[1];
            pb.values[idx::REL] = vals[2];
            pb.values[idx::AUTO] = vals[3];
            pb.values[idx::LOOK] = vals[4];
            pb.values[idx::LINK] = vals[5];
            pb.values[idx::OUT] = vals[6];
            self.v2.set_params(&pb);
        }
    }

    pub fn gain_reduction_db(&self) -> f32 {
        self.gr_db
    }

    /// Samples the core's safety clamp touched (should stay 0 on real material).
    pub fn clamped(&self) -> u64 {
        self.core.clamped
    }

    fn base_latency(&self) -> usize {
        limiter_v2::latency_samples(self.cfg.look_ms, self.sr)
    }
}

impl Slot for LimitEngine {
    type Cfg = LimitCfg;

    fn cfg(&self) -> LimitCfg {
        self.cfg
    }

    fn configure(&mut self, c: LimitCfg) {
        let mut c = c;
        c.factor = oversample::normalize(c.factor);
        c.style = c.style.min(9);
        c.look_ms = c.look_ms.clamp(MIN_LOOK_MS, MAX_LOOK_MS);
        self.cfg = c;
        for k in 0..2 {
            self.up[k].set_factor(c.factor);
            self.down[k].set_factor(c.factor);
            self.dry_up[k].set_factor(c.factor);
            self.dry_down[k].set_factor(c.factor);
        }
        let look = look_samples(c.look_ms, self.sr);
        self.core.set_look(look, self.live.attack * STYLE_SETS[c.style].attack);
        self.core.rel_dirty = true;
        self.v2_vals = [f32::NAN; 7];
        self.sync_v2();
        let extra = STYLE_SETS[c.style].clip;
        self.clip.set(((self.live.clip * 100.0 + extra) / 100.0).clamp(0.0, 1.0));
    }

    fn run(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len();
        let s = STYLE_SETS[self.cfg.style];
        let f = self.cfg.factor;
        let round = &SHAPE_DEFS[0];
        let k = knee(0.5);
        let lv_att = 1.0 - (-1.0 / (0.05 * self.sr)).exp();
        let lv_rel = 1.0 - (-1.0 / (0.4 * self.sr)).exp();
        let sub_att = 1.0 - (-1.0 / (0.005 * self.sr)).exp();
        let sub_rel = 1.0 - (-1.0 / ((self.live.release_ms * 4.0).max(200.0) * 0.001 * self.sr)).exp();
        let g_k = 1.0 - (-1.0 / (0.002 * self.sr)).exp();
        let dl = self.dry[0].len();
        let lat = self.base_latency();
        let mut dry_l = [0f32; CHUNK];
        let mut dry_r = [0f32; CHUNK];
        for i in 0..n {
            let g = db_to_gain(self.gain.next());
            let ceil = db_to_gain(self.ceil.value());
            let mut x = [l[i] * g, r[i] * g];
            if self.cfg.dc {
                for c in 0..2 {
                    let xx = x[c] as f64;
                    let y = xx - self.dc[c][0] + self.dc_k * self.dc[c][1];
                    self.dc[c][0] = xx;
                    self.dc[c][1] = if y.abs() < 1e-30 { 0.0 } else { y };
                    x[c] = y as f32;
                }
            }
            if self.cfg.delta {
                dry_l[i] = x[0];
                dry_r[i] = x[1];
            }
            if s.level_stage {
                // 2:1 above 4 dB under the ceiling, at most 3 dB, slow
                let p = 0.5 * (x[0] * x[0] + x[1] * x[1]);
                self.lv_env = flush(self.lv_env + (p - self.lv_env) * lv_att);
                let lvl = 10.0 * self.lv_env.max(1e-12).log10();
                let over = lvl - (gain_to_db(ceil) - 4.0);
                let want = db_to_gain((-over * 0.5).clamp(-3.0, 0.0));
                let kk = if want < self.lv_gain { lv_att } else { lv_rel };
                self.lv_gain += (want - self.lv_gain) * kk;
                x[0] *= self.lv_gain;
                x[1] *= self.lv_gain;
            }
            if s.sub {
                let lo = [self.sub_xo[0].low(x[0] as f64) as f32, self.sub_xo[1].low(x[1] as f64) as f32];
                let m = lo[0].abs().max(lo[1].abs());
                let kk = if m > self.sub_env { sub_att } else { sub_rel };
                self.sub_env = flush(self.sub_env + (m - self.sub_env) * kk);
                let thr = ceil * 0.8;
                let want = if self.sub_env > thr { thr / self.sub_env } else { 1.0 };
                self.sub_gain += (want - self.sub_gain) * g_k;
                for c in 0..2 {
                    x[c] += lo[c] * (self.sub_gain - 1.0);
                }
            }
            // clip before: off at 0 %, at the ceiling at 100 %
            let cv = self.clip.next();
            let clip_on = cv > 1e-4;
            let t = (ceil * db_to_gain(12.0 * (1.0 - cv))) as f64;
            for c in 0..2 {
                let mut fr: Frame = [0.0; oversample::MAX_FACTOR];
                self.up[c].process(x[c], &mut fr);
                if clip_on {
                    for v in fr[..f].iter_mut() {
                        *v = self.clipper[c][0].tick(round, k, t, *v as f64) as f32;
                    }
                } else {
                    for v in fr[..f].iter() {
                        self.clipper[c][0].tick(round, k, t, *v as f64);
                    }
                }
                x[c] = self.down[c].process(&fr);
            }
            l[i] = x[0];
            r[i] = x[1];
        }
        if self.cfg.style == STEADY {
            let ctx = ProcessCtx { sample_rate: self.sr, bpm: 120.0, beat: 0.0, playing: true };
            for _ in 0..n {
                self.ceil.next();
            }
            self.v2.process(l, r, &ctx);
            self.gr_db = self.v2.gain_reduction_db();
        } else {
            self.core.run(l, r, &s, &self.live, &mut self.ceil);
            self.gr_db = self.core.gr;
        }
        if self.cfg.delta {
            for i in 0..n {
                let mut fr: Frame = [0.0; oversample::MAX_FACTOR];
                self.dry_up[0].process(dry_l[i], &mut fr);
                let a = self.dry_down[0].process(&fr);
                self.dry_up[1].process(dry_r[i], &mut fr);
                let b = self.dry_down[1].process(&fr);
                self.dry[0][self.dry_w] = a;
                self.dry[1][self.dry_w] = b;
                let rd = (self.dry_w + dl - lat) % dl;
                self.dry_w = (self.dry_w + 1) % dl;
                l[i] = self.dry[0][rd] - l[i];
                r[i] = self.dry[1][rd] - r[i];
            }
        }
    }

    fn reset(&mut self) {
        self.core.reset();
        self.v2.reset();
        for k in 0..2 {
            self.up[k].reset();
            self.down[k].reset();
            self.dry_up[k].reset();
            self.dry_down[k].reset();
            self.clipper[k][0].reset();
            self.sub_xo[k].reset();
        }
        self.dc = [[0.0; 2]; 2];
        for d in self.dry.iter_mut() {
            d.fill(0.0);
        }
        self.dry_w = 0;
        self.lv_env = 0.0;
        self.lv_gain = 1.0;
        self.sub_env = 0.0;
        self.sub_gain = 1.0;
        for s in [&mut self.gain, &mut self.ceil, &mut self.clip] {
            let t = s.target();
            s.snap(t);
        }
        self.gr_db = 0.0;
    }

    fn latency(&self) -> usize {
        self.base_latency() + oversample::latency_samples(self.cfg.factor)
    }

    // (tail is reported by Crest from the release settings)
}

impl LimitEngine {
    /// Samples the gain needs to recover after the input stops, plus the delay.
    pub fn tail(&self) -> usize {
        let rel = self.live.release_ms * STYLE_SETS[self.cfg.style].release * 4.0;
        let hold = STYLE_SETS[self.cfg.style].hold_ms;
        Slot::latency(self) + ((17.0 * rel + hold) * 0.001 * self.sr) as usize
    }
}
