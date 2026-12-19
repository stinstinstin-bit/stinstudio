//! Crest: limit, clip and master (design: the suite's `crest.md`). An effect, the last insert
//! on the master, and a ceiling or a clipper on any track or bus.
//!
//! **Modes** (row `mode`):
//! - **Limit** ([`limit`]): true-peak brickwall limiter with ten styles, split link, DC filter,
//!   Clip before (oversampled), loudness target readout, level match, Delta, dither.
//! - **Clip** ([`clip`]): eight shapes with antiderivative antialiasing, softness, 1–4 bands with
//!   a shape and drive per band, Stereo / Mid / Side / M+S, 1–16× oversampling, ceiling,
//!   output, Delta, and Set Output ([`set_output_db`]).
//! - **Master** ([`chain`]): Tone → Glue → Low End → Punch → Image → Leveller → drive → Clip →
//!   Limit, the eight "more or less" controls, and the whole-song assistant ([`assistant`]).
//! - **Legacy** ([`legacy`]): Engine Limiter and Engine Master, the old code unchanged.
//!
//! **Last stage** (Limit, Clip, Master): level match ([`finish`]) → Output (Limit, Master) →
//! loudness meter (the engine's `dsp::loudness::Loudness`, so Crest and Lens never disagree) →
//! platform turn-down preview → dither (Limit, Master) → [`kit::Guard`].
//!
//! **Changes that cannot glide** (style, look-ahead, Quality, DC, Delta, clip shape, bands,
//! Where) switch between two copies of the engine with a time-aligned crossfade
//! ([`switch::Xfade`]). Mode changes, Master's style / clip shape / clip quality and Legacy's
//! device duck: 5 ms out, the new engine fed silently for its latency, 5 ms in.
//!
//! **Meters** (`meters`): 0 gain reduction dB, 1 momentary, 2 short-term, 3 integrated LUFS,
//! 4 loudness range LU, 5 true-peak max dBTP, 6 true peak now, 7 gain to reach the target (LU,
//! `target − integrated`), 8 level-match gain dB, 9 platform preview gain dB, 10 mode playing,
//! 11 Glue reduction dB, 12 Leveller dB, 13 K-meter (short-term + the K scale's offset), 14
//! samples the limiter's last clamp touched. Legacy passes the old device's meters.
//!
//! Latency: Limit = look-ahead + 24 samples (Limiter v2's) + the Quality pair's; Clip = the
//! oversampling pair's; Master = both; Legacy = the old device's.
//!
//! ## Plugging in
//! - Catalog / FxKind / device registry, the face (Summit ridge display, strata, target flags),
//!   K-scale meter strip, deep pages: not here.
//! - Project migration: an old `Limit` or `Master` becomes Crest with `mode` = Legacy and
//!   `legacy` = Engine Limiter / Engine Master, keeps sending its old parameter block through
//!   `set_params` (catalog LIMIT / MASTER order), and Crest reports `catalog::latency`'s value
//!   (it does: [`legacy::Legacy::latency`]). Engine Master's Listen calls
//!   [`legacy::engine_master_listen`] (`mastering::listen`, unchanged).
//! - Master's stages behind traits, to swap when their owners land: [`chain::ToneStage`] →
//!   Carve's EQ (also its Dynamic EQ, Match, Stem EQ modules), [`chain::GlueStage`] → Grip's
//!   multiband compressor (and Valve / Glow for Colour), [`chain::PunchStage`] → Grip's
//!   transient engine (Low End punch, Impact), [`chain::ImageStage`] → Gyre's Width code
//!   ([`chain::GyreImage`] runs Width and the Low End's mono lock on it; per-band width and
//!   Spread are still to come).
//! - Lens: the loudest-8-bars region for Set Output, the reference for Match, target flags;
//!   song sections for the assistant's drop-aware loudness ([`assistant::AssistOptions::drops`]).
//! - Export: when Crest's dither is on and Crest is last on the master, skip export's own
//!   dither; call [`Crest::set_offline`] during renders (no platform preview).
//! - Later or out of scope here: Rebalance / Stem EQ (HTDemucs stems on a worker), Repair
//!   (declipper), Steady Tone, Clarity, Impact, Exciter, Colour, codec preview (MP3 on a
//!   worker), the club + streaming dual render, oversampling past 16×, linear-phase
//!   oversampling filters, surround.

pub mod assistant;
pub mod chain;
pub mod clip;
pub mod finish;
pub mod legacy;
pub mod limit;
pub mod params;
pub mod presets;
pub mod switch;
#[cfg(test)]
mod tests;

use super::kit::{self, from_normalized, Guard, Smooth};
use crate::dsp::loudness::{Loudness, FLOOR};
use crate::dsp::shared::oversample;
use crate::dsp::{db_to_gain, gain_to_db};
use crate::processor::{FxData, NoDenormals, ParamBlock, ProcessCtx, Processor, METERS};
use chain::{MasterCfg, MasterChain, MasterLive};
use clip::{ClipCfg, ClipEngine, ClipLive};
use finish::{Dither, LevelMatch};
use legacy::Legacy;
use limit::{LimitCfg, LimitEngine, LimitLive};
use params::{idx, DITHER_BITS, FACTORS, K_OFFSETS, N, PLATFORM_LUFS, TABLE};
use switch::Xfade;

/// Frames processed at a time inside a host block.
pub const CHUNK: usize = 64;

pub const LIMIT: usize = 0;
pub const CLIP: usize = 1;
pub const MASTER: usize = 2;
pub const LEGACY: usize = 3;

/// Everything derived from the values.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Derived {
    mode: usize,
    limit_cfg: LimitCfg,
    limit_live: LimitLive,
    clip_cfg: ClipCfg,
    clip_live: ClipLive,
    master_cfg: MasterCfg,
    master_live: MasterLive,
    legacy: usize,
    out_db: f32,
    match_on: bool,
    bits: u32,
    nshape: usize,
    platform: usize,
    target: f32,
    k_offset: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Duck {
    None,
    Out(usize),
    Warm(usize, usize),
    In(usize),
}

pub struct Crest {
    v: Box<[f32; N]>,
    dirty: bool,
    sr: f32,
    max_block: usize,
    d: Derived,
    mode: usize,
    duck: Duck,
    duck_len: usize,
    snap: bool,
    offline: bool,
    limit: Xfade<LimitEngine>,
    clip: Xfade<ClipEngine>,
    master: MasterChain,
    legacy: Legacy,
    level: LevelMatch,
    dither: Dither,
    loud: Loudness,
    out: Smooth,
    preview: Smooth,
    guard: Guard,
    il: [f32; CHUNK],
    ir: [f32; CHUNK],
    mt: [f32; METERS],
}

impl Default for Crest {
    fn default() -> Self {
        let v = kit::values_box::<N>(&TABLE);
        let mut c = Crest {
            d: derive(&v),
            v,
            dirty: true,
            sr: 48_000.0,
            max_block: 4096,
            mode: LIMIT,
            duck: Duck::None,
            duck_len: 240,
            snap: true,
            offline: false,
            limit: Xfade::new(LimitEngine::default(), LimitEngine::default()),
            clip: Xfade::new(ClipEngine::default(), ClipEngine::default()),
            master: MasterChain::default(),
            legacy: Legacy::default(),
            level: LevelMatch::default(),
            dither: Dither::default(),
            loud: Loudness::default(),
            out: Smooth::default(),
            preview: Smooth::default(),
            guard: Guard::default(),
            il: [0.0; CHUNK],
            ir: [0.0; CHUNK],
            mt: [0.0; METERS],
        };
        c.mode = c.d.mode;
        c
    }
}

fn derive(v: &[f32; N]) -> Derived {
    let b = |i: usize| v[i] >= 0.5;
    let pick = |i: usize| v[i].round().max(0.0) as usize;
    let fac = |i: usize| FACTORS[pick(i).min(4)];
    let limit_live = LimitLive {
        gain_db: v[idx::GAIN],
        ceil_db: v[idx::CEIL],
        release_ms: v[idx::RELEASE],
        attack: v[idx::ATTACK] / 100.0,
        auto: b(idx::AUTO),
        link_t: v[idx::LINK] / 100.0,
        link_r: v[idx::LINK_REL] / 100.0,
        clip: v[idx::LCLIP] / 100.0,
    };
    let delta = b(idx::DELTA);
    let limit_cfg = LimitCfg { style: pick(idx::STYLE).min(9), look_ms: v[idx::LOOK], factor: fac(idx::LQUAL), dc: b(idx::DC), delta };
    let mut band_shapes = [0usize; 4];
    let mut trims = [0f32; 4];
    for k in 0..4 {
        band_shapes[k] = pick(idx::C_BSHAPE + k).min(9);
        trims[k] = v[idx::C_TRIM + k];
    }
    let clip_cfg = ClipCfg {
        shape: pick(idx::C_SHAPE).min(7),
        bands: pick(idx::C_BANDS).min(3) + 1,
        wher: pick(idx::C_WHERE).min(3),
        factor: fac(idx::C_QUAL),
        band_shapes,
        delta,
    };
    let clip_live = ClipLive {
        drive_db: v[idx::C_DRIVE],
        ceil_db: v[idx::C_CEIL],
        soft: v[idx::C_SOFT] / 100.0,
        out_db: v[idx::C_OUT],
        trims_db: trims,
        xovers: [v[idx::C_X1], v[idx::C_X1 + 1], v[idx::C_X1 + 2]],
    };
    let more = |i: usize| v[i] / 100.0;
    let tone_scale = v[idx::M_TONE] / 100.0;
    let mut tone_db = [0f32; 5];
    for k in 0..5 {
        tone_db[k] = (v[idx::M_EQ + k] * tone_scale).clamp(-12.0, 12.0);
    }
    let mut thr_db = [0f32; 3];
    for k in 0..3 {
        let base = v[idx::M_THR + k];
        // Glue: ±6 dB on bands the assistant switched on; more glue also wakes the rest (−12 to −24 dB)
        let g = more(idx::M_GLUE);
        thr_db[k] = if base < 0.0 {
            (base - 6.0 * g).min(0.0)
        } else if g > 0.0 {
            -12.0 - 12.0 * g
        } else {
            0.0
        };
    }
    let master_cfg = MasterCfg {
        limit: LimitCfg { style: pick(idx::M_STYLE).min(9), look_ms: v[idx::LOOK], factor: fac(idx::LQUAL), dc: b(idx::DC), delta },
        clip_shape: pick(idx::M_CLIP_SHAPE).min(7),
        clip_factor: fac(idx::M_CLIP_Q),
    };
    let master_live = MasterLive {
        drive_db: v[idx::M_GAIN] + v[idx::M_LOUD],
        tone_db,
        xlo: v[idx::M_XLO],
        xhi: v[idx::M_XHI],
        thr_db,
        ratio: v[idx::M_RATIO],
        low_hz: v[idx::M_LOW_HZ],
        low_ctl: (v[idx::M_LOW_CTL] / 100.0 * (1.0 + more(idx::M_LOW))).clamp(0.0, 1.0),
        punch: more(idx::M_PUNCH),
        width: more(idx::M_WIDTH),
        clip: (v[idx::M_CLIP_AMT] / 100.0 * (1.0 + more(idx::M_CLIP))
            + 0.25 * more(idx::M_CLIP).max(0.0) * (v[idx::M_CLIP_AMT] <= 0.0) as u8 as f32)
            .clamp(0.0, 1.0),
        leveler: b(idx::M_LEVELER),
        target: v[idx::TARGET],
        limit: limit_live,
    };
    Derived {
        mode: pick(idx::MODE).min(3),
        limit_cfg,
        limit_live,
        clip_cfg,
        clip_live,
        master_cfg,
        master_live,
        legacy: pick(idx::LEGACY).min(1),
        out_db: v[idx::OUT],
        match_on: b(idx::MATCH),
        bits: DITHER_BITS[pick(idx::DITHER).min(3)],
        nshape: pick(idx::NSHAPE).min(2),
        platform: pick(idx::PLATFORM).min(3),
        target: v[idx::TARGET],
        k_offset: K_OFFSETS[pick(idx::KSCALE).min(2)],
    }
}

impl Crest {
    pub fn new() -> Self {
        Self::default()
    }

    /// A whole value set (tests, off-thread setup); sanitized.
    pub fn set_values(&mut self, v: &[f32]) {
        for (d, x) in self.v.iter_mut().zip(v) {
            *d = *x;
        }
        kit::sanitize(&TABLE, &mut self.v[..]);
        self.dirty = true;
    }

    pub fn values(&self) -> &[f32; N] {
        &self.v
    }

    /// The mode playing now (it trails the `mode` row during a duck).
    pub fn playing_mode(&self) -> usize {
        self.mode
    }

    /// Offline render: the platform preview is left out (it is for listening only).
    pub fn set_offline(&mut self, on: bool) {
        self.offline = on;
    }

    /// Samples the limiter's last safety clamp touched since `prepare` (should stay 0).
    pub fn clamped(&self) -> u64 {
        match self.mode {
            MASTER => self.master.limit.clamped(),
            _ => self.limit.active().clamped(),
        }
    }

    fn refresh(&mut self) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        self.d = derive(&self.v);
        let d = self.d;
        for e in self.limit.both() {
            e.set_live(&d.limit_live);
        }
        for e in self.clip.both() {
            e.set_live(&d.clip_live);
        }
        self.master.set_live(&d.master_live);
        self.out.set(d.out_db);
        self.dither.set(d.bits, d.nshape);
    }

    fn latency_of(&self, mode: usize) -> usize {
        if mode == LEGACY {
            return if self.d.legacy == legacy::ENGINE_MASTER {
                crate::dsp::master::latency_samples(self.sr)
            } else {
                self.legacy.latency_for_limiter()
            };
        }
        mode_latency(&self.d, mode, self.sr)
    }

    fn needs_duck(&self) -> bool {
        self.d.mode != self.mode
            || (self.mode == MASTER && self.master.cfg() != self.d.master_cfg)
            || (self.mode == LEGACY && self.legacy.kind != self.d.legacy)
    }

    /// Puts the wanted mode in place (at a silent point or before the first block).
    fn apply_mode(&mut self) {
        let d = self.d;
        self.mode = d.mode;
        match d.mode {
            LIMIT => self.limit.snap(d.limit_cfg),
            CLIP => self.clip.snap(d.clip_cfg),
            MASTER => {
                self.master.configure(d.master_cfg);
                self.master.reset();
            }
            _ => {
                self.legacy.set_kind(d.legacy);
                self.legacy.reset();
            }
        }
    }

    fn chunk(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        let n = l.len();
        if self.snap {
            self.snap = false;
            self.apply_mode();
            self.duck = Duck::None;
        } else if self.duck == Duck::None && self.needs_duck() {
            self.duck = Duck::Out(0);
        }
        match self.mode {
            LIMIT => self.limit.want(self.d.limit_cfg),
            CLIP => self.clip.want(self.d.clip_cfg),
            _ => {}
        }
        self.il[..n].copy_from_slice(l);
        self.ir[..n].copy_from_slice(r);
        match self.mode {
            LIMIT => self.limit.run(l, r),
            CLIP => self.clip.run(l, r),
            MASTER => self.master.run(l, r),
            _ => self.legacy.process(l, r, ctx),
        }
        if self.mode != LEGACY {
            self.level.run(&self.il[..n], &self.ir[..n], l, r, self.d.match_on);
            if self.mode != CLIP {
                for i in 0..n {
                    let g = db_to_gain(self.out.next());
                    l[i] *= g;
                    r[i] *= g;
                }
            }
            self.loud.process(l, r, ctx);
            let mut m = [0f32; METERS];
            self.loud.meters(&mut m);
            let pv =
                if self.offline || self.d.platform == 0 || m[2] <= FLOOR { 0.0 } else { (PLATFORM_LUFS[self.d.platform] - m[2]).min(0.0) };
            self.preview.set(pv);
            for i in 0..n {
                let g = self.preview.next();
                if g != 0.0 {
                    let g = db_to_gain(g);
                    l[i] *= g;
                    r[i] *= g;
                }
            }
            if self.mode != CLIP {
                self.dither.run(l, r);
            }
        }
        // the duck
        if self.duck != Duck::None {
            let fade = self.duck_len;
            let mut apply = false;
            for i in 0..n {
                let g = match self.duck {
                    Duck::Out(k) => {
                        let k = k + 1;
                        if k >= fade {
                            apply = true;
                            self.duck = Duck::Warm(0, usize::MAX);
                        } else {
                            self.duck = Duck::Out(k);
                        }
                        1.0 - k as f32 / fade as f32
                    }
                    Duck::Warm(k, len) => {
                        if !apply {
                            let k = k + 1;
                            self.duck = if k >= len { Duck::In(0) } else { Duck::Warm(k, len) };
                        }
                        0.0
                    }
                    Duck::In(k) => {
                        let k = k + 1;
                        self.duck = if k >= fade { Duck::None } else { Duck::In(k) };
                        (k as f32 / fade as f32).min(1.0)
                    }
                    Duck::None => 1.0,
                };
                l[i] *= g;
                r[i] *= g;
            }
            if apply {
                self.apply_mode();
                let len = self.latency_of(self.mode) + 1;
                self.duck = Duck::Warm(0, len);
            }
        }
    }

    fn fill_meters(&mut self) {
        let mut m = [0f32; METERS];
        if self.mode == LEGACY {
            self.legacy.meters(&mut m);
            self.mt = m;
            return;
        }
        let mut lm = [0f32; METERS];
        self.loud.meters(&mut lm);
        m[0] = match self.mode {
            LIMIT => self.limit.active().gain_reduction_db(),
            CLIP => self.clip.active().gr_db,
            _ => self.master.limit.gain_reduction_db(),
        };
        m[1..7].copy_from_slice(&[lm[0], lm[1], lm[2], lm[3], lm[4], lm[5]]);
        m[7] = if lm[2] > FLOOR { self.d.target - lm[2] } else { 0.0 };
        m[8] = gain_to_db(self.level.gain());
        m[9] = self.preview.value();
        m[10] = self.mode as f32;
        m[11] = self.master.glue_gr_db();
        m[12] = self.master.leveler_db();
        m[13] = if lm[1] > FLOOR { lm[1] + self.d.k_offset } else { FLOOR };
        m[14] = self.clamped() as f32;
        self.mt = m;
    }

    fn run(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        let _nd = NoDenormals::new();
        self.refresh();
        let n = l.len().min(r.len());
        if !self.snap && self.duck == Duck::None && self.mode == LEGACY && !self.needs_duck() {
            // the old device on the host's own block: bit-identical
            self.legacy.process(&mut l[..n], &mut r[..n], ctx);
        } else {
            let mut at = 0;
            while at < n {
                let e = (at + CHUNK).min(n);
                self.chunk(&mut l[at..e], &mut r[at..e], ctx);
                at = e;
            }
        }
        if self.guard.process(&mut l[..n], &mut r[..n]) == kit::GuardResult::Fault {
            self.reset();
        }
        self.fill_meters();
    }
}

impl Processor for Crest {
    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        self.sr = sample_rate;
        self.max_block = max_block;
        self.limit.set_rate(sample_rate);
        self.clip.set_rate(sample_rate);
        for e in self.limit.both() {
            e.prepare(sample_rate, max_block);
        }
        for e in self.clip.both() {
            e.prepare(sample_rate);
        }
        self.master.prepare(sample_rate, max_block);
        self.legacy.prepare(sample_rate, max_block);
        self.level.prepare(sample_rate);
        self.dither.prepare(sample_rate);
        self.loud.prepare(sample_rate, max_block);
        self.out.set_time(20.0, sample_rate);
        self.preview.set_time(200.0, sample_rate);
        self.duck_len = ((0.005 * sample_rate) as usize).max(8);
        self.dirty = true;
        self.refresh();
        self.reset();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        self.run(l, r, ctx);
    }

    fn set_params(&mut self, p: &ParamBlock) {
        // an old project's Limit / Master block (Legacy)
        let kind = derive(&self.v).legacy;
        self.legacy.set_params(kind, p);
    }

    fn set_plugin_param(&mut self, param_id: u32, normalized: f32) {
        let i = param_id as usize;
        if i < N {
            self.v[i] = from_normalized(&TABLE[i], normalized);
            self.dirty = true;
        }
    }

    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        let (changed, back) = kit::swap_values::<N>(&mut self.v, data);
        if changed {
            kit::sanitize(&TABLE, &mut self.v[..]);
            self.dirty = true;
        }
        back
    }

    fn reset(&mut self) {
        self.refresh();
        self.limit.reset();
        self.clip.reset();
        self.master.reset();
        self.legacy.reset();
        self.level.reset();
        self.dither.reset();
        self.loud.reset();
        for s in [&mut self.out, &mut self.preview] {
            let t = s.target();
            s.snap(t);
        }
        self.duck = Duck::None;
        self.snap = true;
    }

    fn park(&mut self) {
        self.reset();
        self.legacy.park();
    }

    fn latency_samples(&self) -> usize {
        self.latency_of(self.d.mode)
    }

    fn tail_samples(&self) -> Option<usize> {
        match self.d.mode {
            LEGACY => self.legacy.tail(),
            LIMIT => Some(self.limit.active().tail()),
            CLIP => Some(self.clip.latency() + 64),
            _ => Some(self.master.tail()),
        }
    }

    fn gain_reduction_db(&self) -> f32 {
        if self.mode == LEGACY {
            self.legacy.gain_reduction_db()
        } else {
            self.mt[0]
        }
    }

    fn meters(&self, out: &mut [f32; METERS]) {
        *out = self.mt;
    }
}

/// Limit, Clip and Master's delay for derived values `d` at `sr` (Legacy is the old device's).
fn mode_latency(d: &Derived, mode: usize, sr: f32) -> usize {
    let lim = |c: &LimitCfg| {
        crate::dsp::limiter_v2::latency_samples(c.look_ms, sr) + oversample::latency_samples(oversample::normalize(c.factor))
    };
    match mode {
        LIMIT => lim(&d.limit_cfg),
        CLIP => oversample::latency_samples(oversample::normalize(d.clip_cfg.factor)),
        _ => {
            // two oversampling pairs: add their delays before rounding
            let c = &d.master_cfg;
            crate::dsp::limiter_v2::latency_samples(c.limit.look_ms, sr)
                + (oversample::latency(oversample::normalize(c.limit.factor)) + oversample::latency(oversample::normalize(c.clip_factor)))
                    .round() as usize
        }
    }
}

/// Samples of delay a Crest with values `v` adds at `sr` in Limit, Clip or Master (what
/// [`Processor::latency_samples`] reports once the values are in); `None` in Legacy, whose
/// delay is the old device's (`catalog::latency` of the old Limit or Master).
pub fn latency_for_values(v: &[f32], sr: f32) -> Option<usize> {
    let mut b = [0.0f32; N];
    kit::defaults_into(&TABLE, &mut b);
    for (d, x) in b.iter_mut().zip(v) {
        *d = *x;
    }
    kit::sanitize(&TABLE, &mut b);
    let d = derive(&b);
    (d.mode != LEGACY).then(|| mode_latency(&d, d.mode, sr))
}

/// Whether values `v` dither (Limit and Master do when Dither is on; export then skips its own).
pub fn dithers(v: &[f32]) -> bool {
    let mode = v.get(idx::MODE).map_or(LIMIT, |m| m.round().max(0.0) as usize);
    v.get(idx::DITHER).is_some_and(|x| x.round() >= 1.0) && (mode == LIMIT || mode == MASTER)
}

/// Set Output for Clip mode: the Output (dB) that puts the loudest sample of `l`/`r` (the
/// loudest bars Lens found) exactly on the ceiling, for the value set `values`. Off the audio
/// thread (renders a copy of Crest).
pub fn set_output_db(values: &[f32], l: &[f32], r: &[f32], sr: f32) -> f32 {
    let mut v = values.to_vec();
    v.resize(N, 0.0);
    v[idx::C_OUT] = 0.0;
    let mut c = Crest::new();
    c.set_values(&v);
    c.prepare(sr, 512);
    let (mut ol, mut or) = (l.to_vec(), r.to_vec());
    let ctx = ProcessCtx { sample_rate: sr, bpm: 120.0, beat: 0.0, playing: true };
    for (a, b) in ol.chunks_mut(512).zip(or.chunks_mut(512)) {
        c.process(a, b, &ctx);
    }
    let pk = ol.iter().chain(or.iter()).fold(0f32, |m, x| m.max(x.abs()));
    if pk <= 1e-9 {
        return 0.0;
    }
    (c.values()[idx::C_CEIL] - gain_to_db(pk)).clamp(-24.0, 12.0)
}
