//! **Convolve**: real spaces from impulse responses: the factory set (`irs.rs`, built from code)
//! or the user's own file (WAV, FLAC, AIFF, MP3; any rate).
//!
//! ```text
//! in ─ (pre-delay, the strip's) ─┬─ zero-latency partitioned convolution (current IR) ──┬─ tone ─ width ─ out
//!                                └─ the IR before it, ringing out with no new input ────┘
//! ```
//!
//! - **The convolver** is the suite's shared one ([`LowLatency`](crate::dsp::shared::convolver)):
//!   a 64-tap direct head, then partitions of 64, 256, 2,048 and 8,192 samples with the big FFT
//!   work spread evenly over the blocks, so Convolve adds **no latency**. True stereo: four paths.
//! - **Off the audio thread** ([`request`], [`build`]): the response is rendered or decoded (and
//!   resampled to the session rate; both cached), then shaped (trim, stretch, decay envelope,
//!   reverse, Eco's 3 s cut), cut into partitions and transformed, and delivered as an [`IrPack`]
//!   through `swap_data`. The audio thread only moves pointers.
//! - **A new shape of the same IR** (SIZE, DECAY, trims …) morphs: both kernels run on the same
//!   input history for 50 ms, so the tail never resets. **Another IR** rings: the old one stops
//!   taking input and rings out (to its end or 2 s, then a 300 ms fade) while the new one takes the
//!   input over 20 ms. A pack that arrives mid-fade waits for the fade to end (the newest wins).
//!   What the audio thread lets go of goes back inside the next pack's return slots: nothing is
//!   freed on the audio thread.
//! - **Live controls**: TONE (a tilt around 1 kHz, ±7.5 dB highs) and WIDTH (Gyre's
//!   [`WidthCore`], 0–200 %), both smoothed. Freeze (Hold) stops the input; the tail rings out.
//!
//! The kernel rows (`conv.ir`, `.size`, `.decay`, `.start`, `.end`, `.reverse`, `.true`, `.file`)
//! are set by hand, not automated: a new kernel is built by the studio when values change.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::super::super::shared::convolver::{LlKernel, LlState};
use super::super::gyre::width::{WidthCore, WidthSettings};
use super::super::kit::{choice, Smooth};
use super::irs::{self, Raw};
use super::params::{idx, IRS, IR_FILE, SLOTS};
use super::Ctl;

/// Longest response after shaping (s).
pub const MAX_IR_S: f32 = 12.0;
/// Eco cuts responses here (s).
pub const ECO_IR_S: f32 = 3.0;
/// Longest user file read (s).
pub const MAX_FILE_S: f32 = 20.0;
/// Same-IR kernel crossfade (s).
const MORPH_S: f32 = 0.05;
/// Another IR: input hand-over (s).
const HANDOVER_S: f32 = 0.02;
/// The old IR rings at most this long (s), then fades over `RING_FADE_S`.
const RING_MAX_S: f32 = 2.0;
const RING_FADE_S: f32 = 0.3;

/// A kernel (and, for a new IR, the state to run it), from the studio; also the way garbage goes
/// back: what the audio thread lets go of rides back in the pack it returns.
pub struct IrPack {
    /// The IR and rate: kernels with the same key share an input history.
    pub key: u64,
    pub stamp: u64,
    pub kernel: Option<Box<LlKernel>>,
    pub state: Option<Box<LlState>>,
    back_k: [Option<Box<LlKernel>>; 6],
    back_s: [Option<Box<LlState>>; 2],
    back_p: Option<Box<IrPack>>,
}

impl IrPack {
    pub fn new(key: u64, stamp: u64, kernel: Box<LlKernel>, state: Option<Box<LlState>>) -> Self {
        IrPack { key, stamp, kernel: Some(kernel), state, back_k: [None, None, None, None, None, None], back_s: [None, None], back_p: None }
    }

    fn put_k(&mut self, k: Option<Box<LlKernel>>) {
        if let Some(k) = k {
            if let Some(s) = self.back_k.iter_mut().find(|s| s.is_none()) {
                *s = Some(k);
            }
        }
    }

    fn put_s(&mut self, s: Option<Box<LlState>>) {
        if let Some(s) = s {
            if let Some(x) = self.back_s.iter_mut().find(|x| x.is_none()) {
                *x = Some(s);
            }
        }
    }
}

/// The IR ringing out after another took over (`done`: silent, waiting to go back).
struct Ring {
    k: Box<LlKernel>,
    s: Box<LlState>,
    left: u64,
    g: f32,
    inp: f32,
    done: bool,
}

/// The Convolve engine.
pub struct Convolve {
    sr: f32,
    cur: Option<Box<LlKernel>>,
    key: u64,
    stamp: u64,
    old: Option<Box<LlKernel>>,
    state: Option<Box<LlState>>,
    ring: Option<Ring>,
    pending: Option<Box<IrPack>>,
    fade: f32,
    fstep: f32,
    inp: f32,
    hstep: f32,
    rstep: f32,
    hold: bool,
    tone: Smooth,
    lp: [f32; 2],
    k_lp: f32,
    width: WidthCore,
}

impl Convolve {
    /// Allocates the live controls' state (the kernels come with packs).
    pub fn new(sr: f32) -> Self {
        let mut width = WidthCore::default();
        width.prepare(sr);
        Convolve {
            sr,
            cur: None,
            key: 0,
            stamp: 0,
            old: None,
            state: None,
            ring: None,
            pending: None,
            fade: 1.0,
            fstep: 1.0 / (MORPH_S * sr),
            inp: 1.0,
            hstep: 1.0 / (HANDOVER_S * sr),
            rstep: 1.0 / (RING_FADE_S * sr),
            hold: false,
            tone: Smooth::new(20.0, sr),
            lp: [0.0; 2],
            k_lp: 1.0 - (-2.0 * std::f32::consts::PI * 1000.0 / sr).exp(),
            width,
        }
    }

    pub fn control(&mut self, v: &[f32; SLOTS], cx: &Ctl) {
        let t = (v[idx::CONV_TONE] / 100.0).clamp(-1.0, 1.0);
        self.tone.set(t);
        let s = WidthSettings { width: (v[idx::CONV_WIDTH] / 100.0).clamp(0.0, 2.0), ..WidthSettings::neutral() };
        self.width.set(&s);
        self.hold = cx.freeze && !cx.freeze_add;
        if cx.snap {
            self.tone.snap(t);
            self.width.snap();
        }
    }

    /// The stamp of the kernel playing (0 = none).
    pub fn stamp(&self) -> u64 {
        if self.cur.is_some() {
            self.stamp
        } else {
            0
        }
    }

    /// A pack from the studio; what comes back is dropped off the audio thread.
    pub fn take(&mut self, mut pack: Box<IrPack>) -> Option<Box<IrPack>> {
        // a waiting pack already put in holds only what goes back: it rides with this one
        if self.pending.as_ref().is_some_and(|p| p.kernel.is_none()) {
            pack.back_p = self.pending.take();
        }
        if self.fade < 1.0 || self.inp < 1.0 {
            // mid-fade: it waits (the newest wins; the one it replaces goes back)
            return self.pending.replace(pack);
        }
        self.apply(&mut pack);
        Some(pack)
    }

    /// Puts `pack`'s kernel in; what is let go of goes into the pack.
    fn apply(&mut self, pack: &mut IrPack) {
        let Some(k) = pack.kernel.take() else { return };
        if self.ring.as_ref().is_some_and(|r| r.done) {
            if let Some(r) = self.ring.take() {
                pack.put_k(Some(r.k));
                pack.put_s(Some(r.s));
            }
        }
        let morph = self.cur.is_some() && pack.key == self.key && self.state.as_ref().is_some_and(|s| s.fits(&k));
        if morph {
            if let Some(s) = self.state.as_mut() {
                s.begin_fade();
            }
            pack.put_k(self.old.take());
            self.old = self.cur.replace(k);
            self.fade = 0.0;
        } else {
            let Some(st) = pack.state.take().filter(|s| s.fits(&k)) else {
                // no room to run it: keep what plays
                pack.put_k(Some(k));
                return;
            };
            // the IR playing rings out; one still ringing goes back
            if let Some(r) = self.ring.take() {
                pack.put_k(Some(r.k));
                pack.put_s(Some(r.s));
            }
            pack.put_k(self.old.take());
            if let (Some(ck), Some(cs)) = (self.cur.take(), self.state.take()) {
                let tail = ck.len as f32 / self.sr;
                let left = (tail.min(RING_MAX_S) * self.sr) as u64;
                self.ring = Some(Ring { k: ck, s: cs, left, g: 1.0, inp: 1.0, done: false });
                self.inp = 0.0;
            } else {
                self.inp = 1.0;
            }
            self.state = Some(st);
            self.cur = Some(k);
            self.fade = 1.0;
        }
        self.key = pack.key;
        self.stamp = pack.stamp;
    }

    /// Forgets every history (no delay line is cleared: the stages stop reading what they hold).
    pub fn clear(&mut self) {
        if let Some(s) = self.state.as_mut() {
            s.reset();
        }
        if let Some(r) = self.ring.as_mut() {
            r.done = true;
        }
        self.fade = 1.0;
        self.inp = 1.0;
        self.lp = [0.0; 2];
        self.width.reset();
    }

    #[inline]
    pub fn tick(&mut self, xl: f32, xr: f32) -> (f32, f32) {
        let hold = if self.hold { 0.0 } else { 1.0 };
        let (xl, xr) = (xl * hold, xr * hold);
        let mut y = [0.0f32; 2];
        if self.inp < 1.0 {
            self.inp = (self.inp + self.hstep).min(1.0);
        }
        if let (Some(s), Some(k)) = (self.state.as_mut(), self.cur.as_deref()) {
            let fading = self.fade < 1.0;
            let old = if fading { self.old.as_deref() } else { None };
            let [a, b] = s.tick(xl * self.inp, xr * self.inp, Some(k), old);
            if fading {
                let f = self.fade;
                y = [b[0] + (a[0] - b[0]) * f, b[1] + (a[1] - b[1]) * f];
                self.fade = (self.fade + self.fstep).min(1.0);
            } else {
                y = a;
            }
        }
        if let Some(r) = self.ring.as_mut().filter(|r| !r.done) {
            r.inp = (r.inp - self.hstep).max(0.0);
            let [a, _] = r.s.tick(xl * r.inp, xr * r.inp, Some(&r.k), None);
            y[0] += a[0] * r.g;
            y[1] += a[1] * r.g;
            if r.left > 0 {
                r.left -= 1;
            } else {
                r.g -= self.rstep;
            }
            r.done = r.g <= 0.0;
        }
        // a pack that waited for the fade
        if self.fade >= 1.0 && self.inp >= 1.0 && self.pending.as_ref().is_some_and(|p| p.kernel.is_some()) {
            if let Some(mut p) = self.pending.take() {
                self.apply(&mut p);
                // it goes back with the next pack
                self.pending = Some(p);
            }
        }
        // tone: a tilt around 1 kHz
        let t = self.tone.next();
        let (gh, gl) = (10f32.powf(7.5 * t / 20.0), 10f32.powf(-3.0 * t / 20.0));
        let mut out = [0.0f32; 2];
        for c in 0..2 {
            self.lp[c] += (y[c] - self.lp[c]) * self.k_lp;
            out[c] = self.lp[c] * gl + (y[c] - self.lp[c]) * gh;
        }
        self.width.tick(out[0], out[1])
    }

    /// Seconds until silence after the input stops.
    pub fn tail_s(&self) -> f32 {
        let a = self.cur.as_ref().map_or(0.0, |k| k.len as f32 / self.sr);
        let b = self.ring.as_ref().filter(|r| !r.done).map_or(0.0, |r| r.left as f32 / self.sr + RING_FADE_S);
        a.max(b) + 0.05
    }
}

// ------------------------------------------------------------------ the studio's side

/// Where a response comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum IrSource {
    Factory(usize),
    File(PathBuf),
}

/// Everything a kernel needs (a copy, so it can be built anywhere).
#[derive(Clone, Debug, PartialEq)]
pub struct IrRequest {
    pub sr: f32,
    pub src: IrSource,
    pub size: f32,
    pub decay: f32,
    pub start_ms: f32,
    pub end_pct: f32,
    pub reverse: bool,
    pub true_stereo: bool,
    pub eco: bool,
}

fn fnv(h: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *h ^= u64::from(*b);
        *h = h.wrapping_mul(0x100_0000_01b3);
    }
}

impl IrRequest {
    /// The IR and the rate (same key: the input history carries over).
    pub fn key(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        fnv(&mut h, &self.sr.to_bits().to_le_bytes());
        match &self.src {
            IrSource::Factory(i) => fnv(&mut h, &(*i as u64).to_le_bytes()),
            IrSource::File(p) => fnv(&mut h, p.to_string_lossy().as_bytes()),
        }
        h.max(1)
    }

    /// Everything the kernel depends on.
    pub fn stamp(&self) -> u64 {
        let mut h = self.key();
        for x in [self.size, self.decay, self.start_ms, self.end_pct] {
            fnv(&mut h, &x.to_bits().to_le_bytes());
        }
        fnv(&mut h, &[u8::from(self.reverse), u8::from(self.true_stereo), u8::from(self.eco)]);
        h.max(1)
    }
}

/// The request for values `v` at `sr` in Convolve (`None` in another mode, or "Your file" with
/// no file); `file` is the path of the source `conv.file` names.
pub fn request(v: &[f32], sr: f32, file: Option<&Path>) -> Option<IrRequest> {
    if v.len() <= idx::CONV_FILE || choice(v[idx::MODE], super::params::MODES.len()) != super::params::MODE_CONVOLVE || sr <= 0.0 {
        return None;
    }
    let ir = choice(v[idx::CONV_IR], IRS.len());
    let src = if ir == IR_FILE { IrSource::File(file?.to_path_buf()) } else { IrSource::Factory(ir) };
    Some(IrRequest {
        sr,
        src,
        size: v[idx::CONV_SIZE],
        decay: v[idx::CONV_DECAY],
        start_ms: v[idx::CONV_START],
        end_pct: v[idx::CONV_END],
        reverse: v[idx::CONV_REVERSE] >= 0.5,
        true_stereo: v[idx::CONV_TRUE] >= 0.5,
        eco: choice(v[idx::QUALITY], 2) == 1,
    })
}

type Cached = (IrSource, u32, Option<(u64, std::time::SystemTime)>, Arc<Raw>);

/// Rendered and decoded responses, newest last (a few: they are big).
static CACHE: Mutex<Vec<Cached>> = Mutex::new(Vec::new());
const CACHE_MAX: usize = 6;

fn file_sig(p: &Path) -> Option<(u64, std::time::SystemTime)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// The response at the session rate, normalised (cached).
fn raw(src: &IrSource, sr: f32) -> Result<Arc<Raw>, String> {
    let sig = match src {
        IrSource::File(p) => Some(file_sig(p).ok_or_else(|| format!("{} is missing", p.display()))?),
        IrSource::Factory(_) => None,
    };
    if let Ok(c) = CACHE.lock() {
        if let Some(x) = c.iter().find(|x| &x.0 == src && x.1 == sr.to_bits() && x.2 == sig) {
            return Ok(x.3.clone());
        }
    }
    let r = Arc::new(match src {
        IrSource::Factory(i) => irs::render(*i, sr),
        IrSource::File(p) => decode(p, sr)?,
    });
    if let Ok(mut c) = CACHE.lock() {
        c.retain(|x| !(&x.0 == src && x.1 == sr.to_bits()));
        c.push((src.clone(), sr.to_bits(), sig, r.clone()));
        while c.len() > CACHE_MAX {
            c.remove(0);
        }
    }
    Ok(r)
}

/// The response a request plays, before shaping (tests).
pub fn irs_raw(req: &IrRequest) -> Result<Arc<Raw>, String> {
    raw(&req.src, req.sr)
}

/// A user file at `sr`: mono or stereo (left to left, right to right), normalised.
fn decode(p: &Path, sr: f32) -> Result<Raw, String> {
    let d = wave_audio_file::decode_stereo(p, |fsr| Some((fsr * f64::from(MAX_FILE_S)) as usize)).map_err(|e| e.to_string())?;
    if d.frames == 0 || d.sample_rate <= 0.0 {
        return Err(format!("{} holds no audio", p.display()));
    }
    let mut ch = [Vec::with_capacity(d.frames), Vec::with_capacity(d.frames)];
    for f in 0..d.frames {
        ch[0].push(d.data[2 * f]);
        ch[1].push(d.data[2 * f + 1]);
    }
    let ratio = sr / d.sample_rate as f32;
    let ch = ch.map(|c| if (ratio - 1.0).abs() > 1e-6 { stretch(&c, ratio) } else { c });
    let mono = ch[0].iter().zip(&ch[1]).all(|(a, b)| (a - b).abs() <= 1e-7);
    let [l, r] = ch;
    let paths = if mono { vec![(0, 0, l.clone()), (1, 1, l)] } else { vec![(0, 0, l), (1, 1, r)] };
    let mut raw = Raw { sr, paths };
    raw.normalise();
    Ok(raw)
}

/// `x` stretched in time by `s` (`out(n) = x(n / s)`), band-limited windowed-sinc interpolation
/// (the band narrows when it shrinks).
pub fn stretch(x: &[f32], s: f32) -> Vec<f32> {
    let s = f64::from(s.max(0.01));
    let n_out = ((x.len() as f64) * s).ceil() as usize;
    let c = s.min(1.0) * 0.95;
    let half = (16.0 / c).ceil() as isize;
    let mut out = vec![0.0f32; n_out];
    for (n, o) in out.iter_mut().enumerate() {
        let t = n as f64 / s;
        let k0 = t.floor() as isize;
        let mut acc = 0.0f64;
        for k in (k0 - half + 1)..=(k0 + half) {
            if k < 0 || k as usize >= x.len() {
                continue;
            }
            let d = t - k as f64;
            let w =
                0.42 + 0.5 * (std::f64::consts::PI * d / half as f64).cos() + 0.08 * (2.0 * std::f64::consts::PI * d / half as f64).cos();
            let a = std::f64::consts::PI * d * c;
            let sinc = if a.abs() < 1e-9 { 1.0 } else { a.sin() / a };
            acc += f64::from(x[k as usize]) * c * sinc * w.max(0.0);
        }
        *o = acc as f32;
    }
    out
}

/// The shaped responses (trim, stretch, decay, cut, reverse), per path.
pub fn shape(raw: &Raw, req: &IrRequest) -> Vec<(usize, usize, Vec<f32>)> {
    let sr = req.sr;
    let cross = raw.paths.iter().any(|p| p.0 != p.1);
    let keep: Vec<&(usize, usize, Vec<f32>)> = raw.paths.iter().filter(|p| req.true_stereo || p.0 == p.1).collect();
    // without the cross paths, the direct ones make up their energy
    let comp = if cross && !req.true_stereo {
        let energy = |direct_only: bool| {
            raw.paths
                .iter()
                .filter(|p| !direct_only || p.0 == p.1)
                .map(|p| p.2.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>())
                .sum::<f64>()
        };
        (energy(false) / energy(true).max(1e-20)).sqrt() as f32
    } else {
        1.0
    };
    let s = (req.size / 100.0).clamp(0.5, 2.0);
    let mut out = Vec::with_capacity(keep.len());
    for (i, o, h) in keep {
        let start = ((req.start_ms.max(0.0) * 1e-3 * sr) as usize).min(h.len());
        let mut x: Vec<f32> = h[start..].to_vec();
        if start > 0 {
            let f = ((0.002 * sr) as usize).min(x.len());
            for (t, v) in x.iter_mut().take(f).enumerate() {
                *v *= t as f32 / f as f32;
            }
        }
        let end = ((x.len() as f32 * (req.end_pct / 100.0).clamp(0.05, 1.0)).ceil() as usize).max(1).min(x.len());
        if end < x.len() {
            x.truncate(end);
            fade_out(&mut x, ((0.05 * end as f32) as usize).max((0.01 * sr) as usize));
        }
        if (s - 1.0).abs() > 1e-4 {
            x = stretch(&x, s);
            let g = 1.0 / s.sqrt();
            x.iter_mut().for_each(|v| *v *= g);
        }
        let d = (req.decay / 100.0).clamp(0.1, 1.0);
        if d < 0.999 && !x.is_empty() {
            let a = (1000f32.ln() * (1.0 / d - 1.0) / x.len() as f32) as f64;
            let r = (-a).exp();
            let mut env = 1.0f64;
            for v in x.iter_mut() {
                *v = (f64::from(*v) * env) as f32;
                env *= r;
            }
        }
        let cap = ((if req.eco { ECO_IR_S } else { MAX_IR_S }) * sr) as usize;
        if x.len() > cap {
            x.truncate(cap);
            fade_out(&mut x, (0.05 * sr) as usize);
        }
        x.iter_mut().for_each(|v| *v *= comp);
        out.push((*i, *o, x));
    }
    // the end: where every path has fallen 100 dB under the peak
    let peak = out.iter().flat_map(|p| p.2.iter()).fold(0.0f32, |m, v| m.max(v.abs()));
    let floor = peak * 1e-5;
    let last = out.iter().map(|p| p.2.iter().rposition(|v| v.abs() > floor).map_or(0, |i| i + 1)).max().unwrap_or(0).max(1);
    for p in out.iter_mut() {
        p.2.truncate(last);
        if req.reverse {
            p.2.reverse();
        }
    }
    out
}

fn fade_out(x: &mut [f32], n: usize) {
    let n = n.min(x.len()).max(1);
    let len = x.len();
    for t in 0..n {
        let g = (t as f32 / n as f32 * std::f32::consts::FRAC_PI_2).sin().powi(2);
        x[len - 1 - t] *= g;
    }
}

/// The longest kernel any shape of `raw` makes (stretched to 200 %, capped).
fn capacity(raw: &Raw) -> usize {
    ((raw.len() as f32 * 2.0 + 64.0).min(MAX_IR_S * raw.sr) as usize).max(1)
}

/// Off the audio thread: the pack for `req`, with a state when `with_state` (a new IR, or the
/// first one; a reshaped kernel of the IR playing runs on the state it has).
pub fn build(req: &IrRequest, with_state: bool) -> Result<Box<IrPack>, String> {
    let r = raw(&req.src, req.sr)?;
    let shaped = shape(&r, req);
    let views: Vec<(usize, usize, &[f32])> = shaped.iter().map(|(i, o, h)| (*i, *o, &h[..])).collect();
    let kernel = Box::new(LlKernel::design(&views));
    let state = with_state.then(|| Box::new(LlState::new(capacity(&r).max(kernel.len))));
    Ok(Box::new(IrPack::new(req.key(), req.stamp(), kernel, state)))
}
