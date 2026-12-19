//! Master mode's chain:
//!
//! ```text
//! in ─ Tone ─ Glue ─ Low End ─ Punch ─ Image ─ Leveller ─ drive (Loudness) ─ Clip ─ Limit ─ out
//! ```
//!
//! (Dither and level match follow in Crest's shared last stage.)
//!
//! The design runs other plugins' engines here: Tone is Carve's EQ, Glue is Grip's multiband
//! compressor, Punch is Grip's transient engine, Image is Gyre's Width code (with bass mono).
//! Each sits behind a small trait ([`ToneStage`], [`GlueStage`], [`PunchStage`], [`ImageStage`]):
//!
//! - [`CarveTone`]: the engine Master's five broad bands (shelf 70 Hz, bells 200 / 800 /
//!   3500 Hz, shelf 10 kHz) on Carve's band filters.
//! - [`GripGlue`]: three bands (complementary split), each on Grip's gain computer in its Rail
//!   model, stereo linked, 6 dB knee, the engine Master's per-band times (25/300, 12/200,
//!   6/120 ms).
//! - [`GyreImage`]: Gyre's Width code ([`WidthCore`]) for the width and Gyre's [`BassMono`] for
//!   the Low End's mono lock under its crossover; with both at zero the audio passes untouched.
//! - [`GripPunch`]: Grip's transient engine above the Low End crossover: Punch above 0 lifts the
//!   attacks, below 0 softens them, at most 4.5 dB either way, both sides linked.
//! - [`NoPunch`], [`NoImage`]: pass the audio unchanged and keep the settings (tests).
//!
//! Crest's own stages: **Low End** (the band under its crossover gets peak control: a fast
//! compressor above its own body level, 4:1, so kick spikes stop eating the limiter's headroom),
//! the **Leveller** (master_me's job, off by default: rides the drive slowly, at most ±6 dB at
//! 0.5 dB/s, so the output's 3 s loudness sits on the target), **Clip** (Crest's clip engine,
//! one band, its threshold set by Clip amount between 12 dB over the ceiling and the ceiling)
//! and **Limit** (Crest's limit engine with the Master's own style).
//!
//! The eight face controls are "more or less" of what the assistant set: Loudness adds to the
//! drive, Tone scales the five gains, Glue moves the thresholds (±6 dB), Clip scales the clip
//! amount, Low End scales the peak control, Width and Punch go to their stages.

use super::clip::{ClipCfg, ClipEngine, ClipLive};
use super::limit::{LimitCfg, LimitEngine, LimitLive};
use super::switch::Slot;
use crate::dsp::loudness::{k_weighting, Bq as KBq};
use crate::dsp::master::TONE_BANDS;
use crate::dsp::shared::bands::{slope, Crossover};
use crate::dsp::shared::detector::{coef, hinge};
use crate::dsp::shared::eqband::{BandSpec, EqBand, Shape};
use crate::dsp::suite::grip::core::{BandCore, BandSet, Shared, K_COMP, K_OFF, K_TRANS};
use crate::dsp::suite::grip::models::{self as grip_models, model as grip_model};
use crate::dsp::suite::gyre::width::{BassMono, WidthCore, WidthSettings};
use crate::dsp::suite::kit::Smooth;
use crate::dsp::{db_to_gain, flush, FilterType};

/// Carve's EQ, as Master's Tone stage.
pub trait ToneStage: Send {
    fn prepare(&mut self, sr: f32);
    /// Five gains in dB: sub shelf, low, mid, presence, air shelf.
    fn set(&mut self, gains_db: [f32; 5]);
    fn tick(&mut self, l: f64, r: f64) -> (f64, f64);
    fn reset(&mut self);
}

/// Grip's multiband compressor, as Master's Glue stage.
pub trait GlueStage: Send {
    fn prepare(&mut self, sr: f32);
    fn set(&mut self, xlo: f32, xhi: f32, thr_db: [f32; 3], ratio: f32);
    fn tick(&mut self, l: f64, r: f64) -> (f64, f64);
    fn reset(&mut self);
    /// Deepest band reduction now, dB (≤ 0).
    fn gr_db(&self) -> f32;
}

/// Grip's transient engine below the Low End crossover, as Master's Punch.
pub trait PunchStage: Send {
    fn prepare(&mut self, _sr: f32) {}
    /// −1..1: less or more attack.
    fn set(&mut self, amount: f32, low_hz: f32);
    fn tick(&mut self, l: f64, r: f64) -> (f64, f64);
    fn reset(&mut self) {}
}

/// Gyre's Width code (per band, bass mono), as Master's Image.
pub trait ImageStage: Send {
    fn prepare(&mut self, _sr: f32) {}
    /// Width −1..1 (more or less than the assistant set), bass mono crossover and amount 0..1.
    fn set(&mut self, width: f32, mono_hz: f32, mono: f32);
    fn tick(&mut self, l: f64, r: f64) -> (f64, f64);
    fn reset(&mut self) {}
}

/// Tone on Carve's EQ: the engine Master's five broad bands (shelf 70 Hz, bells 200 / 800 /
/// 3500 Hz, shelf 10 kHz) as Carve bands ([`EqBand`], the same filters as Carve's).
#[derive(Clone, Copy, Default)]
pub struct CarveTone {
    sr: f32,
    bands: [EqBand; 5],
    gains: [f32; 5],
}

impl CarveTone {
    fn design(&mut self) {
        for (k, (t, f, q)) in TONE_BANDS.iter().enumerate() {
            let shape = match t {
                FilterType::LowShelf => Shape::LowShelf,
                FilterType::HighShelf => Shape::HighShelf,
                _ => Shape::Bell,
            };
            self.bands[k].set(&BandSpec::new(shape, f.min(0.45 * self.sr), self.gains[k], *q, 12.0), self.sr);
        }
    }
}

impl ToneStage for CarveTone {
    fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.design();
    }
    fn set(&mut self, g: [f32; 5]) {
        if g != self.gains {
            self.gains = g;
            self.design();
        }
    }
    #[inline]
    fn tick(&mut self, l: f64, r: f64) -> (f64, f64) {
        if self.gains.iter().all(|g| *g == 0.0) {
            return (l, r);
        }
        let (mut a, mut b) = (l as f32, r as f32);
        for band in self.bands.iter_mut() {
            a = band.tick(0, a);
            b = band.tick(1, b);
        }
        (a as f64, b as f64)
    }
    fn reset(&mut self) {
        for b in self.bands.iter_mut() {
            b.reset();
        }
    }
}

/// Glue on Grip's compressor: three bands (complementary split), each run by Grip's gain
/// computer ([`BandCore`]) in its Rail model (the VCA bus: RMS, bus ratios, auto release by
/// crest factor), stereo linked, 6 dB knee, at most 12 dB, the engine Master's per-band times
/// (25/300, 12/200, 6/120 ms). A band whose threshold is 0 dB is off (its filters keep running).
#[derive(Clone, Copy, Default)]
pub struct GripGlue {
    sr: f32,
    xo: [[Crossover; 2]; 2],
    core: [BandCore; 3],
    set: [Shared; 3],
    on: [bool; 3],
    thr: [f32; 3],
    ratio: f32,
    x: [f32; 2],
    want_x: [f32; 2],
    gr: f32,
}

const GLUE_TIMES: [(f32, f32); 3] = [(25.0, 300.0), (12.0, 200.0), (6.0, 120.0)];

impl GripGlue {
    fn shared(&mut self) {
        let m = grip_model(grip_models::RAIL);
        for b in 0..3 {
            self.on[b] = self.thr[b] < 0.0;
            self.set[b] = Shared {
                sr: self.sr,
                model: m,
                thr: self.thr[b],
                ratio: self.ratio,
                knee: 6.0 - m.knee_add,
                range: 12.0,
                detect: m.detect,
                att_ms: GLUE_TIMES[b].0,
                rel_ms: GLUE_TIMES[b].1,
                release: m.release,
                link: 1.0,
                ..Shared::default()
            };
            self.core[b].control(&self.set[b]);
        }
    }
}

impl GlueStage for GripGlue {
    fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.x = [0.0; 2];
        let [lo, hi] = if self.want_x[0] > 0.0 { self.want_x } else { [120.0, 2500.0] };
        self.set(lo, hi, self.thr, self.ratio.max(1.0));
        self.shared();
        self.reset();
    }
    fn set(&mut self, xlo: f32, xhi: f32, thr: [f32; 3], ratio: f32) {
        let ratio = ratio.max(1.0);
        if thr != self.thr || ratio != self.ratio {
            self.thr = thr;
            self.ratio = ratio;
            if self.sr > 0.0 {
                self.shared();
            }
        }
        let xhi = xhi.max(xlo * 2.0);
        self.want_x = [xlo, xhi];
        if [xlo, xhi] != self.x && self.sr > 0.0 {
            self.x = [xlo, xhi];
            for c in 0..2 {
                self.xo[c][0].set(xlo as f64, slope(24.0), self.sr as f64);
                self.xo[c][1].set(xhi as f64, slope(24.0), self.sr as f64);
            }
        }
    }
    #[inline]
    fn tick(&mut self, l: f64, r: f64) -> (f64, f64) {
        let mut bands = [[0f64; 3]; 2];
        for (c, x) in [l, r].into_iter().enumerate() {
            let lo = self.xo[c][0].low(x);
            let rest = x - lo;
            let mid = self.xo[c][1].low(rest);
            bands[c] = [lo, mid, rest - mid];
        }
        if !self.on.iter().any(|o| *o) && self.core.iter().all(|c| c.gain == [0.0; 2]) {
            // all bands off and settled: the split sums back to the input
            self.gr = 0.0;
            return (l, r);
        }
        let mut gr = 0f32;
        let mut out = [0f64; 2];
        for b in 0..3 {
            let det = [bands[0][b] as f32, bands[1][b] as f32];
            let kind = if self.on[b] { K_COMP } else { K_OFF };
            let g = self.core[b].tick(&self.set[b], &BandSet { kind, thr_off: 0.0, amt: 1.0 }, det, 0.0, false);
            gr = gr.min(g[0]).min(g[1]);
            out[0] += bands[0][b] * db_to_gain(g[0]) as f64;
            out[1] += bands[1][b] * db_to_gain(g[1]) as f64;
        }
        self.gr = gr;
        (out[0], out[1])
    }
    fn reset(&mut self) {
        for c in self.xo.iter_mut() {
            for x in c.iter_mut() {
                x.reset();
            }
        }
        for c in self.core.iter_mut() {
            c.reset();
        }
        self.gr = 0.0;
    }
    fn gr_db(&self) -> f32 {
        self.gr
    }
}

/// Grip's transient engine as Master's Punch (see the module docs). At 0 it settles and then
/// passes the audio untouched (the split sums back to the input exactly).
#[derive(Clone, Copy, Default)]
pub struct GripPunch {
    sr: f32,
    xo: [Crossover; 2],
    core: BandCore,
    set: Shared,
    amount: f32,
    x: f32,
}

/// The most Punch lifts or softens an attack, as Grip's transient amount (dB per dB of attack).
const PUNCH_MAX: f32 = 0.25;

impl GripPunch {
    fn shared(&mut self) {
        self.set = Shared { sr: self.sr, t_att: PUNCH_MAX * self.amount, t_sus: 0.0, link: 1.0, ..Shared::default() };
        self.core.control(&self.set);
    }
}

impl PunchStage for GripPunch {
    fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        let x = if self.x > 0.0 { self.x } else { 120.0 };
        self.x = 0.0;
        self.set(self.amount, x);
        self.shared();
        self.reset();
    }
    fn set(&mut self, amount: f32, low_hz: f32) {
        let amount = if amount.is_finite() { amount.clamp(-1.0, 1.0) } else { 0.0 };
        if amount != self.amount {
            self.amount = amount;
            if self.sr > 0.0 {
                self.shared();
            }
        }
        let hz = if low_hz.is_finite() && low_hz > 0.0 { low_hz } else { 120.0 };
        if hz != self.x && self.sr > 0.0 {
            self.x = hz;
            for c in &mut self.xo {
                c.set(hz as f64, slope(24.0), self.sr as f64);
            }
        }
    }
    #[inline]
    fn tick(&mut self, l: f64, r: f64) -> (f64, f64) {
        if self.amount == 0.0 && self.core.gain == [0.0; 2] {
            return (l, r);
        }
        let lo = [self.xo[0].low(l), self.xo[1].low(r)];
        let hi = [l - lo[0], r - lo[1]];
        let g = self.core.tick(&self.set, &BandSet { kind: K_TRANS, thr_off: 0.0, amt: 1.0 }, [hi[0] as f32, hi[1] as f32], 0.0, false);
        (lo[0] + hi[0] * db_to_gain(g[0]) as f64, lo[1] + hi[1] * db_to_gain(g[1]) as f64)
    }
    fn reset(&mut self) {
        for c in &mut self.xo {
            c.reset();
        }
        self.core.reset();
    }
}

/// A Punch that passes the audio and keeps the setting (tests; Master runs [`GripPunch`]).
#[derive(Clone, Copy, Default)]
pub struct NoPunch {
    pub amount: f32,
    pub low_hz: f32,
}

impl PunchStage for NoPunch {
    fn set(&mut self, amount: f32, low_hz: f32) {
        self.amount = amount;
        self.low_hz = low_hz;
    }
    #[inline]
    fn tick(&mut self, l: f64, r: f64) -> (f64, f64) {
        (l, r)
    }
}

/// An Image that passes the audio and keeps the settings (tests; Master runs [`GyreImage`]).
#[derive(Clone, Copy, Default)]
pub struct NoImage {
    pub width: f32,
    pub mono_hz: f32,
    pub mono: f32,
}

impl ImageStage for NoImage {
    fn set(&mut self, width: f32, mono_hz: f32, mono: f32) {
        self.width = width;
        self.mono_hz = mono_hz;
        self.mono = mono;
    }
    #[inline]
    fn tick(&mut self, l: f64, r: f64) -> (f64, f64) {
        (l, r)
    }
}

/// Gyre's Width code as Master's Image: the width (−1..1 over 0..2 on [`WidthCore`]) and the lows
/// under the Low End crossover folded to mono by `mono` (0..1, on Gyre's [`BassMono`]). With both
/// at zero the stage fades out and then passes the audio untouched.
#[derive(Clone, Debug, Default)]
pub struct GyreImage {
    core: WidthCore,
    bass: BassMono,
    on: Smooth,
    mono: Smooth,
    width: f32,
    mono_hz: f32,
    amount: f32,
}

impl ImageStage for GyreImage {
    fn prepare(&mut self, sr: f32) {
        self.core.prepare(sr);
        self.bass.prepare(sr);
        self.on = Smooth::new(20.0, sr);
        self.mono = Smooth::new(20.0, sr);
        let (w, hz, m) = (self.width, self.mono_hz, self.amount);
        self.set(w, hz, m);
        self.core.snap();
        self.bass.snap();
        self.reset();
    }
    fn set(&mut self, width: f32, mono_hz: f32, mono: f32) {
        let (width, mono) =
            (if width.is_finite() { width.clamp(-1.0, 1.0) } else { 0.0 }, if mono.is_finite() { mono.clamp(0.0, 1.0) } else { 0.0 });
        self.width = width;
        self.mono_hz = mono_hz;
        self.amount = mono;
        self.core.set(&WidthSettings { width: 1.0 + width, ..WidthSettings::neutral() });
        self.bass.set(if mono > 0.0 { mono_hz.clamp(40.0, 300.0) } else { 0.0 });
        self.mono.set(mono);
        self.on.set(if width != 0.0 || mono > 0.0 { 1.0 } else { 0.0 });
    }
    #[inline]
    fn tick(&mut self, l: f64, r: f64) -> (f64, f64) {
        let on = self.on.next();
        let m = self.mono.next();
        // both keep running, so a change fades in from a settled state
        let (wl, wr) = self.core.tick(l as f32, r as f32);
        let (bl, br) = self.bass.tick(wl, wr);
        if on <= 0.0 {
            return (l, r);
        }
        let (yl, yr) = (f64::from(wl + (bl - wl) * m), f64::from(wr + (br - wr) * m));
        let on = f64::from(on);
        (l + (yl - l) * on, r + (yr - r) * on)
    }
    fn reset(&mut self) {
        self.core.reset();
        self.bass.reset();
        self.on.snap(self.on.target());
        self.mono.snap(self.mono.target());
    }
}

/// Crest's Low End peak control.
#[derive(Clone, Copy, Default)]
struct LowEnd {
    xo: [Crossover; 2],
    hz: f32,
    sr: f32,
    body: f32,
    pk: f32,
    g: f32,
    k_body: f32,
    k_att: f32,
    k_rel: f32,
}

impl LowEnd {
    fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.k_body = coef(300.0, sr);
        self.k_att = coef(1.0, sr);
        self.k_rel = coef(80.0, sr);
        let hz = if self.hz > 0.0 { self.hz } else { 100.0 };
        self.hz = 0.0;
        self.set_hz(hz);
        self.reset();
    }
    fn set_hz(&mut self, hz: f32) {
        if hz != self.hz && self.sr > 0.0 {
            self.hz = hz;
            for x in self.xo.iter_mut() {
                x.set(hz as f64, slope(24.0), self.sr as f64);
            }
        }
    }
    fn reset(&mut self) {
        for x in self.xo.iter_mut() {
            x.reset();
        }
        self.body = 0.0;
        self.pk = 0.0;
        self.g = 0.0;
    }
    #[inline]
    fn tick(&mut self, l: f64, r: f64, amount: f32) -> (f64, f64) {
        let lo = [self.xo[0].low(l), self.xo[1].low(r)];
        let m = lo[0].abs().max(lo[1].abs()) as f32;
        self.body = flush(self.body + (m * m - self.body) * self.k_body);
        self.pk = if m > self.pk { self.pk + (m - self.pk) * self.k_att } else { flush(self.pk + (m - self.pk) * self.k_rel) };
        let want = if amount > 1e-4 {
            let thr = 10.0 * self.body.max(1e-12).log10() + 3.0 + 12.0 - 9.0 * amount;
            let lvl = 20.0 * self.pk.max(1e-9).log10();
            hinge(lvl - thr, -0.75, 3.0).max(-9.0)
        } else {
            0.0
        };
        let k = if want < self.g { self.k_att } else { self.k_rel };
        self.g += (want - self.g) * k;
        if self.g.abs() < 1e-7 {
            self.g = 0.0;
        }
        let d = (db_to_gain(self.g) - 1.0) as f64;
        (l + lo[0] * d, r + lo[1] * d)
    }
}

/// What needs a duck (Crest fades out, applies, fades back in).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MasterCfg {
    pub limit: LimitCfg,
    pub clip_shape: usize,
    pub clip_factor: usize,
}

/// What glides.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct MasterLive {
    pub drive_db: f32,
    pub tone_db: [f32; 5],
    pub xlo: f32,
    pub xhi: f32,
    pub thr_db: [f32; 3],
    pub ratio: f32,
    pub low_hz: f32,
    pub low_ctl: f32,
    pub punch: f32,
    pub width: f32,
    pub clip: f32,
    pub leveler: bool,
    pub target: f32,
    pub limit: LimitLive,
}

pub struct MasterChain {
    sr: f32,
    pub tone: Box<dyn ToneStage>,
    pub glue: Box<dyn GlueStage>,
    pub punch: Box<dyn PunchStage>,
    pub image: Box<dyn ImageStage>,
    low: LowEnd,
    live: MasterLive,
    cfg: MasterCfg,
    drive: Smooth,
    low_ctl: Smooth,
    level_db: f32,
    lvl_kw: [(KBq, KBq); 2],
    lvl_p: f64,
    lvl_k: f64,
    pub clip: ClipEngine,
    pub limit: LimitEngine,
}

impl Default for MasterChain {
    fn default() -> Self {
        let kw = k_weighting(48_000.0);
        MasterChain {
            sr: 48_000.0,
            tone: Box::new(CarveTone::default()),
            glue: Box::new(GripGlue::default()),
            punch: Box::new(GripPunch::default()),
            image: Box::new(GyreImage::default()),
            low: LowEnd::default(),
            live: MasterLive::default(),
            cfg: MasterCfg { limit: LimitCfg { style: 1, ..LimitCfg::default() }, clip_shape: 0, clip_factor: 4 },
            drive: Smooth::default(),
            low_ctl: Smooth::default(),
            level_db: 0.0,
            lvl_kw: [kw; 2],
            lvl_p: 0.0,
            lvl_k: 0.0,
            clip: ClipEngine::default(),
            limit: LimitEngine::default(),
        }
    }
}

impl MasterChain {
    pub fn prepare(&mut self, sr: f32, max_block: usize) {
        self.sr = sr;
        self.tone.prepare(sr);
        self.glue.prepare(sr);
        self.punch.prepare(sr);
        self.image.prepare(sr);
        self.low.prepare(sr);
        self.drive.set_time(30.0, sr);
        self.low_ctl.set_time(30.0, sr);
        self.lvl_kw = [k_weighting(sr as f64); 2];
        self.lvl_k = 1.0 - (-1.0 / (3.0 * sr as f64)).exp();
        self.clip.prepare(sr);
        self.limit.prepare(sr, max_block);
        let c = self.cfg;
        self.configure(c);
        let v = self.live;
        self.set_live(&v);
        self.reset();
    }

    pub fn cfg(&self) -> MasterCfg {
        self.cfg
    }

    pub fn configure(&mut self, c: MasterCfg) {
        self.cfg = c;
        self.limit.configure(c.limit);
        self.clip.configure(ClipCfg { shape: c.clip_shape, bands: 1, wher: 0, factor: c.clip_factor, band_shapes: [0; 4], delta: false });
    }

    pub fn set_live(&mut self, v: &MasterLive) {
        self.live = *v;
        self.tone.set(v.tone_db);
        self.glue.set(v.xlo, v.xhi, v.thr_db, v.ratio);
        self.punch.set(v.punch, v.low_hz);
        self.image.set(v.width, v.low_hz, v.low_ctl.clamp(0.0, 1.0));
        self.low.set_hz(v.low_hz.clamp(40.0, 300.0));
        self.low_ctl.set(v.low_ctl.clamp(0.0, 1.0));
        self.drive.set(v.drive_db.clamp(-6.0, 30.0));
        let thr = v.limit.ceil_db + 12.0 * (1.0 - v.clip.clamp(0.0, 1.0));
        self.clip.set_live(&ClipLive {
            drive_db: 0.0,
            ceil_db: thr,
            soft: 0.5,
            out_db: 0.0,
            trims_db: [0.0; 4],
            xovers: [120.0, 1000.0, 6000.0],
        });
        self.limit.set_live(&LimitLive { gain_db: 0.0, clip: 0.0, ..v.limit });
    }

    pub fn reset(&mut self) {
        self.tone.reset();
        self.glue.reset();
        self.punch.reset();
        self.image.reset();
        self.low.reset();
        for s in [&mut self.drive, &mut self.low_ctl] {
            let t = s.target();
            s.snap(t);
        }
        self.level_db = 0.0;
        for k in self.lvl_kw.iter_mut() {
            k.0.z = [0.0; 2];
            k.1.z = [0.0; 2];
        }
        self.lvl_p = 0.0;
        self.clip.reset();
        self.limit.reset();
    }

    pub fn latency(&self) -> usize {
        let os = crate::dsp::shared::oversample::latency;
        let c = self.cfg;
        crate::dsp::limiter_v2::latency_samples(c.limit.look_ms, self.sr) + (os(c.limit.factor) + os(c.clip_factor)).round() as usize
    }

    pub fn tail(&self) -> usize {
        self.clip.latency() + self.limit.tail() + (0.6 * self.sr) as usize
    }

    pub fn glue_gr_db(&self) -> f32 {
        self.glue.gr_db()
    }

    pub fn leveler_db(&self) -> f32 {
        self.level_db
    }

    pub fn run(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len();
        let lev_on = self.live.leveler;
        let dt = 1.0 / self.sr;
        for i in 0..n {
            let (a, b) = self.tone.tick(l[i] as f64, r[i] as f64);
            let (a, b) = self.glue.tick(a, b);
            let amt = self.low_ctl.next();
            let (a, b) = self.low.tick(a, b, amt);
            let (a, b) = self.punch.tick(a, b);
            let (a, b) = self.image.tick(a, b);
            let g = db_to_gain(self.drive.next() + self.level_db);
            l[i] = a as f32 * g;
            r[i] = b as f32 * g;
        }
        self.clip.run(l, r);
        self.limit.run(l, r);
        if lev_on || self.level_db != 0.0 {
            // leveller: the output's 3 s K-weighted loudness toward the target
            for i in 0..n {
                let mut p = 0.0;
                for (c, x) in [l[i], r[i]].into_iter().enumerate() {
                    let (a, b) = &mut self.lvl_kw[c];
                    let y = b.run(a.run(x as f64));
                    p += y * y;
                }
                self.lvl_p += (p - self.lvl_p) * self.lvl_k;
                let lufs = if self.lvl_p > 1e-12 { -0.691 + 10.0 * self.lvl_p.log10() } else { -70.0 };
                let want = if lev_on && lufs > -50.0 {
                    (self.live.target as f64 - lufs).clamp(-1.0, 1.0) as f32
                } else {
                    -self.level_db.signum().min(1.0) * self.level_db.abs().min(1.0)
                };
                self.level_db = (self.level_db + want * 0.5 * dt).clamp(-6.0, 6.0);
                if !lev_on && self.level_db.abs() < 1e-4 {
                    self.level_db = 0.0;
                }
            }
        }
    }
}
