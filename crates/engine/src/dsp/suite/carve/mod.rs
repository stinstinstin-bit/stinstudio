//! **Carve**, the suite's EQ: static and dynamic bands, resonance taming, matching, sketching
//! and splitting, with the engine's old 24-band `Eq` inside as Legacy (design:
//! `stinstudio-suite/carve.md`).
//!
//! ```text
//! in ─ trim ─ [Split, bands on Part A] ─ bands ─ spectral ─ Character (2×) ─ [Split, bands on
//!   Whole] ─ solo ─ auto gain ─ output ─ listen (A | B | A+B) ─ Guard ─ out
//!               │ Zero latency: ZDF sections   Natural: matched biquads   Linear: FFT kernel
//!               └ dynamic detectors: own signal, key (process_sidechain / process_keyed), Beat
//! ```
//!
//! **Modes.** *EQ*, *Match* and *Sketch* play the same bands (Match also learns the long-term
//! spectra of this insert and of the key while LEARN is on; the fit itself runs off the audio
//! thread: [`Carve::match_bands`], [`fit::sketch_target`] + [`fit::fit`], [`fit::write_bands`]).
//! *Split* cuts the sound into A (heard here) and B ([`Carve::part_b`], for another insert),
//! with LISTEN to hear A, B or both. *Legacy* runs the old `Eq` (`dsp.rs`) untouched, on whole
//! host blocks, fed by [`Processor::set_params`]: a project made before Carve renders bit for
//! bit what it did ([`legacy_to_values`] moves its bands into EQ mode as "classic" bands, which
//! run the old biquads with the old recipe, so the move changes nothing either).
//!
//! **Bands** ([`bands`]): 24, every shape and slope of [`eqband`] (bell, shelves, cuts 3–96
//! dB/oct and brickwall, fractional slopes, notch, band pass, tilt shelf, flat tilt, all-pass),
//! each Static, Dynamic (threshold manual or auto, ratio, knee, attack, release or auto, signed
//! range; sidechain own / key / Beat, through the band's filter or wide) or Spectral
//! ([`spectral`]), on Stereo, Left, Right, Mid or Side. Dynamic bands run in series, or in
//! parallel (their changes summed on the static result, Nova's topology). DEPTH scales every
//! static gain (−100 to +200 %). FOLLOW moves a band's frequency with the song's root
//! ([`Carve::set_root_ratio`]).
//!
//! **Phase** ([`params::PHASES`]): Zero latency (trapezoidal SVFs), Natural (magnitude-matched
//! biquads, no cramping near Nyquist, zero latency; [`natural`]), Linear ([`linear`]: static
//! stereo bands as one symmetric FIR, Low/Medium/High; kernels designed off the audio thread from
//! [`Carve::linear_request`] and handed over with `swap_data`; until one arrives, the same bands
//! play through the zero-latency path delayed to the same latency, then crossfade). Dynamic,
//! placed and classic bands stay minimum-phase in Linear mode.
//!
//! **Real time.** Everything is allocated in `prepare` (sized for the rate; 192 kHz included).
//! Work runs in chunks aligned to a global sample counter: band settings glide and filters are
//! redesigned every [`CTL`] samples (32 in Eco), the dynamic detectors run per sample, so the
//! output does not depend on the host's block size (Legacy's own processing is per sample too).
//! Heavy analysis is bounded: the spectral stage does one STFT frame per hop, the linear
//! convolver one partition frame per `P` samples, Match's learning at most one 8,192/16,384-point
//! FFT per host block. Changes of structure (mode Legacy/Split, phase, resolution, quality, a
//! spectral band appearing, character) go through a dip: 10 ms down, the change, a hold while the
//! new path fills (its latency), 10 ms up, so nothing clicks or flams. Band shape and slope
//! changes crossfade per band over 30 ms. The output passes the suite [`kit::Guard`].
//!
//! Meters ([`Processor::meters`]): 0–23 each band's dynamic movement (dB), 24 deepest spectral
//! pull, 25 auto gain (dB), 26 latency, 27 applied mode, 28–29 Match frames learned (source,
//! reference), 30 dip gain, 31 guard faults.
//!
//! # Plugging in
//! - Catalog: `FxKind::Carve` (saved as `carve`), device registry, the face (grain spectrum,
//!   chisel-mark bands, eight big controls re-pointed at the selected band, deep pages), presets
//!   browser; `MAX_PARAMS` is not needed (values arrive as a `Box<[f32; SLOTS]>`).
//! - Project migration: an `eq` insert opens as Carve in Legacy mode (`mode = Legacy`, its
//!   `ParamBlock` through `set_params`); the "move to EQ" click writes [`legacy_to_values`].
//! - A housekeeping worker that calls [`Carve::linear_request`] when it changes, runs
//!   [`linear::design`] and hands the kernel over with `swap_data` (and drops what comes back).
//!   The doc's kernel redraw for dynamic bands in Linear mode needs that worker loop too.
//! - Match's sources other than the key (a reference file, Lens's reference, another insert's
//!   tap), the Instances drawer, collision hatching from `masking.rs`, the Mix assistant and
//!   Lens's "Make room" inserting Carve bands, "Open in Carve" from the strip EQ, spectrum grab,
//!   piano axis, section snapshots tied to markers, Explain and smart starting bands: UI and
//!   studio data.
//! - Split's part B routed to the chosen mixer insert with latency compensation (an engine
//!   route); the inner chain option.
//! - The song's root for FOLLOW ([`Carve::set_root_ratio`], from `project_key.rs` / clip pitch).
//! - Beat-source bands follow a fixed rise-and-fall curve; offering Pump's drawn curves there
//!   needs Pump's curve library in the band page.
//! - Owned elsewhere and left out on purpose: width and bass mono (Gyre), de-essing ("Tame S"
//!   inserts Grip De-ess), wideband compression (Grip), creative moving filters (Filter, Build's
//!   Sweep, Contour), measuring (Lens).
//! - Grip's sidechain EQ should call [`crate::dsp::shared::eqband::EqBand`] (the same filters).

pub mod bands;
pub mod fit;
pub mod linear;
pub mod natural;
pub mod params;
pub mod presets;
pub mod spectral;
pub mod split;
#[cfg(test)]
mod tests;

use crate::dsp::db_to_gain;
use crate::dsp::saturator::{self, Core as SatCore, Settings as SatSettings};
use crate::dsp::shared::eqband::{self as eqband, BandSpec, Coefs, Design, EqBand, Shape, State};
use crate::dsp::shared::spectrum::{FftBank, Ring};
use crate::dsp::Eq;
use crate::processor::{FxData, NoDenormals, ParamBlock, ProcessCtx, Processor, Sidechain, METERS};

use super::kit::{self, choice, from_normalized, sanitize, sanitize_one, Guard, Smooth};
use bands::{Band, BandIn, Ctl, Engine};
use linear::{Conv, Kernel, LinearRequest};
use params::*;
use spectral::{SpecBand, Spectral};
use split::Splitter;

/// Control period in samples (Quality); Eco uses twice this.
pub const CTL: usize = 16;
/// Dip ramp, seconds each way.
const DIP_S: f32 = 0.01;
/// Parameter glide time, seconds.
const GLIDE_S: f32 = 0.02;

/// What changes only through a dip.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct Layout {
    legacy: bool,
    split: bool,
    split_kind: usize,
    pre_split: bool,
    phase: usize,
    res: usize,
    quality: bool,
    spectral: bool,
    character: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dip {
    Steady,
    Down,
    Hold(usize),
    Up,
}

/// A plain delay line (fixed size, set in `prepare`).
#[derive(Default)]
struct Delay {
    buf: Vec<f32>,
    pos: usize,
}

impl Delay {
    fn new(n: usize) -> Self {
        Delay { buf: vec![0.0; n.max(1)], pos: 0 }
    }
    #[inline]
    fn tick(&mut self, x: f32, d: usize) -> f32 {
        let n = self.buf.len();
        self.buf[self.pos] = x;
        let d = d.min(n - 1);
        let y = self.buf[(self.pos + n - d) % n];
        self.pos = (self.pos + 1) % n;
        y
    }
    fn clear(&mut self) {
        self.buf.iter_mut().for_each(|x| *x = 0.0);
        self.pos = 0;
    }
}

/// The K-weighting of BS.1770 as two bands (auto gain's ear).
#[derive(Clone, Copy, Default)]
struct KWeight {
    shelf: Coefs,
    hp: Coefs,
    st: [[State; 2]; 2],
}

impl KWeight {
    fn new(sr: f32) -> Self {
        let s = Design::new(&BandSpec::new(Shape::HighShelf, 1681.97, 4.0, 0.7072, 12.0), sr);
        let h = Design::new(&BandSpec::new(Shape::LowCut, 38.135, 0.0, 0.5003, 12.0), sr);
        KWeight { shelf: Coefs::new(&s, sr), hp: Coefs::new(&h, sr), st: Default::default() }
    }
    #[inline]
    fn power(&mut self, a: f32, b: f32) -> f32 {
        let x0 = self.st[0][0].tick(&self.shelf, a);
        let x = self.st[0][1].tick(&self.hp, x0);
        let y0 = self.st[1][0].tick(&self.shelf, b);
        let y = self.st[1][1].tick(&self.hp, y0);
        x * x + y * y
    }
    fn reset(&mut self) {
        self.st = Default::default();
    }
}

/// Match's learning: long-term spectra of this insert and of the key.
#[derive(Default)]
struct Learn {
    n: usize,
    bank: Option<FftBank>,
    src: Option<Ring>,
    refr: Option<Ring>,
    tmp: Vec<f32>,
    acc_src: Vec<f64>,
    acc_ref: Vec<f64>,
    frames_src: u64,
    frames_ref: u64,
    count: usize,
    pend_src: bool,
    pend_ref: bool,
    on: bool,
}

/// What Match's Learn has heard, copied out of a running Carve (`processor::Probe`).
#[derive(Clone, Debug, Default)]
pub struct LearnState {
    pub acc_src: Vec<f64>,
    pub acc_ref: Vec<f64>,
    pub frames_src: u64,
    pub frames_ref: u64,
    pub n: usize,
    pub sr: f32,
}

impl LearnState {
    /// A request with room for any learn size (allocated off the audio thread).
    pub fn request() -> Self {
        LearnState { acc_src: Vec::with_capacity(1 << 16), acc_ref: Vec::with_capacity(1 << 16), ..Default::default() }
    }

    /// The source's and the reference's spectra on the fit grid, smoothed by `smooth`
    /// (0 = 1/3, 1 = 1/6, 2 = 1/12 octave); `None` until both have been heard.
    pub fn grids(&self, smooth: usize) -> Option<([f32; fit::GRID], [f32; fit::GRID])> {
        let s = self.src_grid(smooth)?;
        if self.frames_ref == 0 {
            return None;
        }
        let oct = [1.0 / 3.0, 1.0 / 6.0, 1.0 / 12.0][smooth.min(2)];
        let r: Vec<f64> = self.acc_ref.iter().map(|x| x / self.frames_ref as f64).collect();
        Some((s, fit::to_grid(&r, self.sr as f64 / self.n as f64, oct)))
    }

    /// The source's spectrum alone (Match to a saved curve).
    pub fn src_grid(&self, smooth: usize) -> Option<[f32; fit::GRID]> {
        if self.frames_src == 0 || self.n == 0 || self.sr <= 0.0 {
            return None;
        }
        let oct = [1.0 / 3.0, 1.0 / 6.0, 1.0 / 12.0][smooth.min(2)];
        let s: Vec<f64> = self.acc_src.iter().map(|x| x / self.frames_src as f64).collect();
        Some(fit::to_grid(&s, self.sr as f64 / self.n as f64, oct))
    }
}

/// The bands Match writes for source `s` against reference `r` with Carve's values `v`
/// (Amount and band count as set).
pub fn match_fit(s: &[f32; fit::GRID], r: &[f32; fit::GRID], v: &[f32], sr: f32) -> Vec<fit::FitBand> {
    let t = fit::match_target(s, r, v[idx::MATCH_AMOUNT] / 100.0);
    let lo = (0..fit::GRID).find(|&i| fit::grid_hz(i) >= 30.0).unwrap_or(0);
    let hi = (0..fit::GRID).rev().find(|&i| fit::grid_hz(i) <= 18_000.0f32.min(0.45 * sr)).unwrap_or(fit::GRID - 1);
    fit::fit(&t, v[idx::MATCH_BANDS].round() as usize, lo, hi)
}

/// FOLLOW's ratio for song key `key`: bands are set as if the song were in C, and move to the
/// key's root by the shorter way (F# and above go down), so a band never moves more than half
/// an octave.
pub fn root_ratio_for(key: Option<u8>) -> f32 {
    match key {
        Some(k) => {
            let k = (k % 12) as i32;
            let st = if k > 6 { k - 12 } else { k };
            2f32.powf(st as f32 / 12.0)
        }
        None => 1.0,
    }
}

pub struct Carve {
    v: Box<[f32; SLOTS]>,
    sr: f32,
    max_block: usize,
    bpm: f64,
    root_ratio: f32,
    bands: Box<[Band; BANDS]>,
    elig: [bool; BANDS],
    dyn_order: [u8; BANDS],
    n_static: usize,
    n_dyn: usize,
    legacy: Eq,
    guard: Guard,
    guard_c: Guard,
    spec: Spectral,
    conv: Conv,
    kern: Option<Box<Kernel>>,
    kern_old: Option<Box<Kernel>>,
    /// A kernel for a resolution the convolver is not on yet (taken when the layout moves to it).
    kern_next: Option<Box<Kernel>>,
    kfb: f32,
    stamp: u64,
    lin_d: [Delay; 2],
    splitter: Splitter,
    split_f: f32,
    b_d: [Delay; 2],
    b_out: [Vec<f32>; 2],
    sat: SatCore,
    sat_set: SatSettings,
    kw_in: KWeight,
    kw_out: KWeight,
    p_in: f32,
    p_out: f32,
    ag_db: f32,
    ag_k: f32,
    agg_k: f32,
    solo: EqBand,
    solo_cur: usize,
    solo_g: f32,
    trim: Smooth,
    out: Smooth,
    depth: f32,
    cur: Layout,
    dip: Dip,
    dip_g: f32,
    dip_step: f32,
    xstep: f32,
    k_ctl: f32,
    ctl: usize,
    counter: u64,
    lat: usize,
    first: bool,
    learn: Learn,
    meters: [f32; METERS],
}

impl Default for Carve {
    fn default() -> Self {
        Self::new()
    }
}

fn layout_of(v: &[f32; SLOTS]) -> Layout {
    let mode = choice(v[idx::MODE], MODES.len());
    let spectral = (0..BANDS).any(|b| {
        let i = BandIn::read(&v[..], b);
        i.on && i.spectral()
    });
    Layout {
        legacy: mode == MODE_LEGACY,
        split: mode == MODE_SPLIT,
        split_kind: if mode == MODE_SPLIT { choice(v[idx::SPLIT_TYPE], SPLITS.len()) } else { 0 },
        pre_split: mode == MODE_SPLIT && choice(v[idx::BANDS_ON], 2) == 1,
        phase: if mode == MODE_LEGACY { 0 } else { choice(v[idx::PHASE], 3) },
        res: choice(v[idx::LIN_RES], 3),
        quality: choice(v[idx::QUALITY], 2) == 1,
        spectral: mode != MODE_LEGACY && spectral,
        character: if mode == MODE_LEGACY { 0 } else { choice(v[idx::CHARACTER], 4) },
    }
}

fn sat_settings(character: usize, color: f32) -> SatSettings {
    SatSettings {
        style: match character {
            1 => saturator::TRANSFORMER,
            2 => saturator::TRIODE,
            _ => saturator::TAPE,
        },
        drive: (color / 100.0).clamp(0.0, 1.0) * 0.5,
        auto: true,
        mix: 1.0,
        out_db: 0.0,
        hq: false,
        ..SatSettings::default()
    }
}

/// FNV-1a over the static curve a linear kernel holds.
fn stamp_of(v: &[f32; SLOTS], sr: f32, res: usize) -> (u64, Vec<BandSpec>) {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |x: u32| {
        for b in x.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    eat(sr.to_bits());
    eat(res as u32);
    let depth = v[idx::DEPTH] / 100.0;
    let mut specs = Vec::new();
    for b in 0..BANDS {
        let i = BandIn::read(&v[..], b);
        if !eligible(&i) {
            continue;
        }
        let mut s = eqband::clamp_spec(&i.spec, sr);
        s.gain_db = (s.gain_db * depth).clamp(-30.0, 30.0);
        eat(b as u32);
        eat(s.shape.index() as u32);
        eat(s.freq.to_bits());
        eat(s.gain_db.to_bits());
        eat(s.q.to_bits());
        eat(s.slope.to_bits());
        specs.push(s);
    }
    (h, specs)
}

/// Bands whose static part goes into a linear-phase kernel.
fn eligible(i: &BandIn) -> bool {
    i.on && !i.dynamic() && i.place == 0 && !(i.classic && bands::classic_kind(i.spec.shape).is_some()) && !i.follow
}

impl Carve {
    pub fn new() -> Self {
        Carve {
            v: kit::values_box::<SLOTS>(PARAMS),
            sr: 0.0,
            max_block: 0,
            bpm: 120.0,
            root_ratio: 1.0,
            bands: Box::new([Band::default(); BANDS]),
            elig: [false; BANDS],
            dyn_order: [0; BANDS],
            n_static: 0,
            n_dyn: 0,
            legacy: Eq::default(),
            guard: Guard::default(),
            guard_c: Guard::with_ceiling(f32::MAX),
            spec: Spectral::default(),
            conv: Conv::default(),
            kern: None,
            kern_old: None,
            kern_next: None,
            kfb: 1.0,
            stamp: 0,
            lin_d: [Delay::default(), Delay::default()],
            splitter: Splitter::default(),
            split_f: 120.0,
            b_d: [Delay::default(), Delay::default()],
            b_out: [Vec::new(), Vec::new()],
            sat: SatCore::default(),
            sat_set: SatSettings::default(),
            kw_in: KWeight::default(),
            kw_out: KWeight::default(),
            p_in: 0.0,
            p_out: 0.0,
            ag_db: 0.0,
            ag_k: 0.0,
            agg_k: 0.0,
            solo: EqBand::default(),
            solo_cur: 0,
            solo_g: 0.0,
            trim: Smooth::default(),
            out: Smooth::default(),
            depth: 1.0,
            cur: Layout::default(),
            dip: Dip::Steady,
            dip_g: 1.0,
            dip_step: 1.0,
            xstep: 1.0,
            k_ctl: 1.0,
            ctl: CTL,
            counter: 0,
            lat: 0,
            first: true,
            learn: Learn::default(),
            meters: [0.0; METERS],
        }
    }

    /// A whole value set (off the audio thread, or in tests).
    pub fn set_values(&mut self, v: &[f32]) {
        let n = v.len().min(SLOTS);
        self.v[..n].copy_from_slice(&v[..n]);
        sanitize(PARAMS, &mut self.v[..]);
    }

    pub fn values(&self) -> &[f32; SLOTS] {
        &self.v
    }

    /// The song's root relative to where FOLLOW bands were set (1 = unchanged).
    pub fn set_root_ratio(&mut self, ratio: f32) {
        if ratio.is_finite() && ratio > 0.0 {
            self.root_ratio = ratio.clamp(0.25, 4.0);
        }
    }

    /// Part B of the last block (Split mode), `n` frames.
    pub fn part_b(&self, n: usize) -> (&[f32], &[f32]) {
        let n = n.min(self.b_out[0].len());
        (&self.b_out[0][..n], &self.b_out[1][..n])
    }

    /// In Linear phase, what a kernel for the current curve needs, unless the kernel held is
    /// already for it. Off the audio thread (allocates).
    pub fn linear_request(&self) -> Option<LinearRequest> {
        if self.cur.phase != PHASE_LINEAR || self.sr <= 0.0 {
            return None;
        }
        let res = choice(self.v[idx::LIN_RES], 3);
        let (stamp, bands) = stamp_of(&self.v, self.sr, res);
        if self.kern.as_ref().map(|k| k.stamp == stamp).unwrap_or(false) {
            return None;
        }
        Some(LinearRequest { sr: self.sr, res, stamp, bands })
    }

    /// Match's learned spectra on the fit grid (source, reference), smoothed as set. Off the
    /// audio thread.
    pub fn learned(&self) -> Option<([f32; fit::GRID], [f32; fit::GRID])> {
        let l = &self.learn;
        if l.frames_src == 0 || l.frames_ref == 0 || l.n == 0 {
            return None;
        }
        let oct = [1.0 / 3.0, 1.0 / 6.0, 1.0 / 12.0][choice(self.v[idx::MATCH_SMOOTH], 3)];
        let bin = self.sr as f64 / l.n as f64;
        let s: Vec<f64> = l.acc_src.iter().map(|x| x / l.frames_src as f64).collect();
        let r: Vec<f64> = l.acc_ref.iter().map(|x| x / l.frames_ref as f64).collect();
        Some((fit::to_grid(&s, bin, oct), fit::to_grid(&r, bin, oct)))
    }

    /// The bands Match would write (Amount, smoothing and band count as set). Off the audio
    /// thread.
    pub fn match_bands(&self) -> Option<Vec<fit::FitBand>> {
        let (s, r) = self.learned()?;
        let t = fit::match_target(&s, &r, self.v[idx::MATCH_AMOUNT] / 100.0);
        let lo = (0..fit::GRID).find(|&i| fit::grid_hz(i) >= 30.0).unwrap_or(0);
        let hi = (0..fit::GRID).rev().find(|&i| fit::grid_hz(i) <= 18_000.0f32.min(0.45 * self.sr)).unwrap_or(fit::GRID - 1);
        Some(fit::fit(&t, self.v[idx::MATCH_BANDS].round() as usize, lo, hi))
    }

    /// The ringiest frequency in what Match has heard from this insert, as a suggested cut.
    pub fn resonance(&self) -> Option<fit::FitBand> {
        let l = &self.learn;
        if l.frames_src == 0 {
            return None;
        }
        let s: Vec<f64> = l.acc_src.iter().map(|x| x / l.frames_src as f64).collect();
        fit::find_resonance(&s, self.sr as f64 / l.n as f64)
    }

    /// Total latency of a layout.
    fn latency_of(&self, lay: &Layout) -> usize {
        layout_latency(lay, self.sr)
    }

    fn apply_layout(&mut self, lay: Layout) {
        let old = self.cur;
        self.cur = lay;
        if lay.legacy && !old.legacy {
            self.legacy.reset();
        }
        if lay.phase != old.phase || lay.res != old.res {
            self.conv.set_res(lay.res);
            // a kernel that arrived ahead of its resolution: the old one is kept to hand back
            if self.kern_next.as_ref().is_some_and(|k| k.res == lay.res) {
                let next = self.kern_next.take();
                self.kern_next = std::mem::replace(&mut self.kern, next);
            }
            self.lin_d.iter_mut().for_each(Delay::clear);
            self.kfb = if self.kern.as_ref().map(|k| k.res == lay.res).unwrap_or(false) { 1.0 } else { 0.0 };
            for b in self.bands.iter_mut() {
                b.reset();
            }
            self.first = true;
        }
        if lay.quality != old.quality || lay.spectral != old.spectral {
            self.spec.set_size(lay.quality);
        }
        self.ctl = if lay.quality { CTL } else { 2 * CTL };
        self.k_ctl = 1.0 - (-(self.ctl as f32) / (GLIDE_S * self.sr)).exp();
        if lay.character != old.character {
            self.sat_set = sat_settings(lay.character, self.v[idx::COLOR]);
            self.sat.set(&self.sat_set);
            self.sat.reset();
        }
        if lay.split != old.split || lay.split_kind != old.split_kind || lay.pre_split != old.pre_split {
            self.splitter.reset();
            self.b_d.iter_mut().for_each(Delay::clear);
        }
        self.lat = self.latency_of(&lay);
    }

    /// Every `ctl` samples: dips, glides, bands.
    fn control(&mut self, beat: f64) {
        let want = layout_of(&self.v);
        match self.dip {
            Dip::Steady if want != self.cur => self.dip = Dip::Down,
            Dip::Down if self.dip_g <= 0.0 => {
                self.apply_layout(want);
                self.dip = Dip::Hold(self.lat + 1);
            }
            _ => {}
        }
        let snap = self.first;
        self.trim.set(db_to_gain(self.v[idx::TRIM]));
        self.out.set(db_to_gain(self.v[idx::OUTPUT]));
        let depth_t = self.v[idx::DEPTH] / 100.0;
        self.depth = if snap { depth_t } else { self.depth + (depth_t - self.depth) * self.k_ctl };
        if (self.depth - depth_t).abs() < 1e-5 {
            self.depth = depth_t;
        }
        if snap {
            self.trim.snap(db_to_gain(self.v[idx::TRIM]));
            self.out.snap(db_to_gain(self.v[idx::OUTPUT]));
        }
        if self.cur.legacy {
            self.first = false;
            return;
        }
        let engine = match self.cur.phase {
            PHASE_NATURAL => Engine::Natural,
            _ => Engine::Zdf,
        };
        let c = Ctl {
            sr: self.sr,
            engine,
            k: self.k_ctl,
            depth: self.depth,
            root_ratio: self.root_ratio,
            xstep: self.xstep,
            ctl: self.ctl,
            beat,
            bpm: self.bpm,
            snap,
        };
        let parallel = choice(self.v[idx::PARALLEL], 2) == 1;
        let mut ns = 0;
        let mut nd = 0;
        let mut order = [0u8; BANDS];
        let mut dyn_list = [0u8; BANDS];
        let linear = self.cur.phase == PHASE_LINEAR;
        let mut specs = [SpecBand::default(); BANDS];
        let mut n_spec = 0;
        for b in 0..BANDS {
            let inp = BandIn::read(&self.v[..], b);
            self.bands[b].control(inp, &c);
            if snap {
                self.bands[b].settle();
            }
            self.elig[b] = linear && eligible(&inp);
            self.bands[b].in_kernel = self.elig[b];
            if parallel && inp.dynamic() {
                dyn_list[nd] = b as u8;
                nd += 1;
            } else {
                order[ns] = b as u8;
                ns += 1;
            }
            if inp.on && inp.spectral() && n_spec < BANDS {
                let s = eqband::clamp_spec(&inp.spec, self.sr);
                specs[n_spec] = SpecBand {
                    shape: s.shape,
                    freq: s.freq,
                    q: s.q,
                    place: if inp.place <= 2 { inp.place } else { 0 },
                    thr_db: inp.thr,
                    sel_db: inp.knee,
                    ratio: inp.ratio,
                    range: inp.range,
                    att_ms: inp.att,
                    rel_ms: inp.rel,
                    density: self.v[row(b, F_DENSITY)],
                };
                n_spec += 1;
            }
        }
        // static (or all, in series) first in band order, then the parallel dynamic ones
        let mut k = 0;
        for &b in order[..ns].iter() {
            self.dyn_order[k] = b;
            k += 1;
        }
        for &b in dyn_list[..nd].iter() {
            self.dyn_order[k] = b;
            k += 1;
        }
        self.n_static = ns;
        self.n_dyn = nd;
        if self.cur.spectral {
            self.spec.set_bands(&specs[..n_spec]);
        }
        if linear {
            self.stamp = stamp_hash(&self.v, self.sr, self.cur.res);
        }
        // split
        let sf = self.v[idx::SPLIT_FREQ];
        self.split_f = if snap { sf } else { (self.split_f.ln() + (sf.ln() - self.split_f.ln()) * self.k_ctl).exp() };
        self.splitter.control(
            self.cur.split_kind,
            self.split_f,
            choice(self.v[idx::SPLIT_SLOPE], 3),
            self.v[idx::SPLIT_THR],
            self.v[idx::SPLIT_SPEED],
        );
        // character colour
        if self.cur.character != 0 {
            let s = sat_settings(self.cur.character, self.v[idx::COLOR]);
            if s != self.sat_set {
                self.sat_set = s;
                self.sat.set(&s);
            }
        }
        // solo
        let want_solo = choice(self.v[idx::SOLO], SOLO.len());
        if want_solo != self.solo_cur && self.solo_g <= 0.0 {
            self.solo_cur = want_solo;
            self.solo.reset();
        }
        if self.solo_cur > 0 {
            let bnd = &self.bands[self.solo_cur - 1];
            let s = bnd.inp.spec;
            let shape = match s.shape {
                Shape::LowShelf => Shape::HighCut,
                Shape::HighShelf => Shape::LowCut,
                _ => Shape::BandPass,
            };
            self.solo.set(&BandSpec::new(shape, s.freq, 0.0, s.q.max(0.7), 12.0), self.sr);
        }
        // learning
        let learn = choice(self.v[idx::MODE], MODES.len()) == MODE_MATCH && choice(self.v[idx::MATCH_LEARN], 2) == 1;
        if learn && !self.learn.on {
            self.learn.acc_src.iter_mut().for_each(|x| *x = 0.0);
            self.learn.acc_ref.iter_mut().for_each(|x| *x = 0.0);
            self.learn.frames_src = 0;
            self.learn.frames_ref = 0;
            self.learn.count = 0;
            if let Some(r) = self.learn.src.as_mut() {
                r.clear();
            }
            if let Some(r) = self.learn.refr.as_mut() {
                r.clear();
            }
        }
        self.learn.on = learn;
        self.first = false;
    }

    /// One band chain sample (Zero latency / Natural, or Linear's two passes).
    #[inline]
    fn chain(&mut self, a: f32, b: f32, key: Option<(f32, f32)>, parallel: bool) -> (f32, f32) {
        let xs = self.xstep;
        let (mut a, mut b) = (a, b);
        if self.cur.phase == PHASE_LINEAR {
            let need_fb = self.kern.is_none() || self.kfb < 1.0;
            let mut fb = (a, b);
            if need_fb {
                for k in 0..BANDS {
                    if self.elig[k] {
                        fb = self.bands[k].tick(fb.0, fb.1, key, xs);
                    }
                }
                let d = linear::latency_for(self.cur.res);
                fb = (self.lin_d[0].tick(fb.0, d), self.lin_d[1].tick(fb.1, d));
            }
            let y = match self.kern.as_deref() {
                Some(k) => {
                    let old = self.kern_old.as_deref();
                    let y = self.conv.tick(a, b, k, old);
                    if self.kfb < 1.0 {
                        let t = self.kfb;
                        self.kfb = (self.kfb + xs).min(1.0);
                        (fb.0 + (y.0 - fb.0) * t, fb.1 + (y.1 - fb.1) * t)
                    } else {
                        y
                    }
                }
                None => fb,
            };
            a = y.0;
            b = y.1;
        }
        let linear = self.cur.phase == PHASE_LINEAR;
        for i in 0..self.n_static {
            let k = self.dyn_order[i] as usize;
            if linear && self.elig[k] {
                continue;
            }
            if self.bands[k].live() {
                let y = self.bands[k].tick(a, b, key, xs);
                a = y.0;
                b = y.1;
            }
        }
        if parallel && self.n_dyn > 0 {
            let (sa, sb) = (a, b);
            for i in self.n_static..self.n_static + self.n_dyn {
                let k = self.dyn_order[i] as usize;
                if self.bands[k].live() {
                    let y = self.bands[k].tick(sa, sb, key, xs);
                    a += y.0 - sa;
                    b += y.1 - sb;
                }
            }
        }
        (a, b)
    }

    /// One chunk (≤ `ctl` samples, never crossing a control boundary).
    fn chunk(&mut self, l: &mut [f32], r: &mut [f32], key: Option<(&[f32], &[f32])>, b_at: usize, ctx: &ProcessCtx) {
        let n = l.len();
        if self.cur.legacy {
            match key {
                Some((kl, _)) => self.legacy.process_keyed(l, r, kl, ctx),
                None => self.legacy.process(l, r, ctx),
            }
            self.dip_ramp(l, r);
            for c in 0..2 {
                if b_at + n <= self.b_out[c].len() {
                    self.b_out[c][b_at..b_at + n].iter_mut().for_each(|x| *x = 0.0);
                }
            }
            return;
        }
        let parallel = choice(self.v[idx::PARALLEL], 2) == 1;
        let listen = choice(self.v[idx::LISTEN], 3);
        let auto = choice(self.v[idx::AUTO_GAIN], 3);
        let lay = self.cur;
        let lat = self.lat;
        let mut bl = [0.0f32; 2 * CTL];
        let mut br = [0.0f32; 2 * CTL];
        for j in 0..n {
            let t = self.trim.next();
            let (mut a, mut b) = (l[j] * t, r[j] * t);
            if !a.is_finite() {
                a = 0.0;
            }
            if !b.is_finite() {
                b = 0.0;
            }
            if self.learn.on {
                self.learn_feed(a, b, key.map(|(kl, kr)| (kl[j], kr[j])));
            }
            if auto == 1 {
                let p = self.kw_in.power(a, b);
                self.p_in += (p - self.p_in) * self.ag_k;
            }
            if lay.split && lay.pre_split {
                let (pa, pb) = self.splitter.tick(a, b);
                a = pa.0;
                b = pa.1;
                bl[j] = self.b_d[0].tick(pb.0, lat);
                br[j] = self.b_d[1].tick(pb.1, lat);
            }
            let k = key.map(|(kl, kr)| (kl[j], kr[j]));
            let y = self.chain(a, b, k, parallel);
            let y = if lay.spectral { self.spec.tick(y.0, y.1) } else { y };
            l[j] = y.0;
            r[j] = y.1;
        }
        if lay.character != 0 {
            self.sat.process(l, Some(r));
        }
        for j in 0..n {
            let (mut a, mut b) = (l[j], r[j]);
            if lay.split && !lay.pre_split {
                let (pa, pb) = self.splitter.tick(a, b);
                a = pa.0;
                b = pa.1;
                bl[j] = pb.0;
                br[j] = pb.1;
            }
            if self.solo_cur > 0 || self.solo_g > 0.0 {
                let want = if self.solo_cur > 0 && self.solo_cur == choice(self.v[idx::SOLO], SOLO.len()) { 1.0 } else { 0.0 };
                let sa = self.solo.tick(0, a);
                let sb = self.solo.tick(1, b);
                let g = self.solo_g;
                a += (sa - a) * g;
                b += (sb - b) * g;
                self.solo_g = if want > g { (g + self.xstep).min(1.0) } else { (g - self.xstep).max(0.0) };
            }
            if auto == 1 {
                let p = self.kw_out.power(a, b);
                self.p_out += (p - self.p_out) * self.ag_k;
                let t = if self.p_out > 1e-12 && self.p_in > 1e-12 {
                    (10.0 * (self.p_in / self.p_out).log10()).clamp(-24.0, 24.0)
                } else {
                    self.ag_db
                };
                self.ag_db += (t - self.ag_db) * self.agg_k;
            } else if auto == 0 && self.ag_db != 0.0 {
                self.ag_db += (0.0 - self.ag_db) * self.agg_k * 4.0;
                if self.ag_db.abs() < 1e-4 {
                    self.ag_db = 0.0;
                }
            }
            if self.ag_db != 0.0 {
                let g = db_to_gain(self.ag_db);
                a *= g;
                b *= g;
            }
            let o = self.out.next();
            a *= o;
            b *= o;
            if lay.split {
                let (ba, bb) = (bl[j] * o, br[j] * o);
                match listen {
                    1 => {
                        a = ba;
                        b = bb;
                    }
                    2 => {
                        a += ba;
                        b += bb;
                    }
                    _ => {}
                }
                if b_at + j < self.b_out[0].len() {
                    self.b_out[0][b_at + j] = ba;
                    self.b_out[1][b_at + j] = bb;
                }
            } else if b_at + j < self.b_out[0].len() {
                self.b_out[0][b_at + j] = 0.0;
                self.b_out[1][b_at + j] = 0.0;
            }
            l[j] = a;
            r[j] = b;
        }
        self.dip_ramp(l, r);
    }

    /// The structural dip's gain over a chunk.
    fn dip_ramp(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.dip == Dip::Steady {
            return;
        }
        for j in 0..l.len() {
            match self.dip {
                Dip::Down => self.dip_g = (self.dip_g - self.dip_step).max(0.0),
                Dip::Hold(k) => {
                    self.dip_g = 0.0;
                    self.dip = if k <= 1 { Dip::Up } else { Dip::Hold(k - 1) };
                }
                Dip::Up => {
                    self.dip_g = (self.dip_g + self.dip_step).min(1.0);
                    if self.dip_g >= 1.0 {
                        self.dip = Dip::Steady;
                    }
                }
                Dip::Steady => {}
            }
            let g = self.dip_g * self.dip_g;
            l[j] *= g;
            r[j] *= g;
        }
    }

    fn learn_feed(&mut self, a: f32, b: f32, key: Option<(f32, f32)>) {
        let l = &mut self.learn;
        if let Some(s) = l.src.as_mut() {
            s.push((a + b) * 0.5);
        }
        if let (Some(rr), Some((ka, kb))) = (l.refr.as_mut(), key) {
            rr.push((ka + kb) * 0.5);
        }
        l.count += 1;
        if l.count >= l.n / 2 {
            l.count = 0;
            l.pend_src = true;
            l.pend_ref = key.is_some();
        }
    }

    /// At most one FFT per host block.
    fn learn_fft(&mut self) {
        let l = &mut self.learn;
        let (Some(bank), Some(src), Some(refr)) = (l.bank.as_mut(), l.src.as_ref(), l.refr.as_ref()) else { return };
        let n = l.n;
        if l.pend_src {
            l.pend_src = false;
            if bank.power(src, n, &mut l.tmp) {
                for (a, p) in l.acc_src.iter_mut().zip(&l.tmp) {
                    *a += *p as f64;
                }
                l.frames_src += 1;
            }
        } else if l.pend_ref {
            l.pend_ref = false;
            if bank.power(refr, n, &mut l.tmp) {
                for (a, p) in l.acc_ref.iter_mut().zip(&l.tmp) {
                    *a += *p as f64;
                }
                l.frames_ref += 1;
            }
        }
    }

    fn run(&mut self, l: &mut [f32], r: &mut [f32], key: Option<(&[f32], &[f32])>, ctx: &ProcessCtx) {
        if self.sr <= 0.0 {
            return;
        }
        let _ftz = NoDenormals::new();
        let n = l.len().min(r.len());
        let (l, r) = (&mut l[..n], &mut r[..n]);
        let key = key.filter(|(kl, kr)| kl.len() >= n && kr.len() >= n);
        if ctx.bpm.is_finite() && ctx.bpm > 0.0 {
            self.bpm = ctx.bpm;
        }
        let spb = self.bpm / 60.0 / self.sr as f64;
        let mut i = 0;
        while i < n {
            let into = (self.counter % self.ctl as u64) as usize;
            if into == 0 {
                self.control(ctx.beat + i as f64 * spb);
            }
            let len = (n - i).min(self.ctl - (self.counter % self.ctl as u64) as usize);
            let k = key.map(|(kl, kr)| (&kl[i..i + len], &kr[i..i + len]));
            let (cl, cr) = (&mut l[i..i + len], &mut r[i..i + len]);
            self.chunk(cl, cr, k, i, ctx);
            self.counter += len as u64;
            i += len;
        }
        if self.learn.on {
            self.learn_fft();
        }
        let res = if self.cur.legacy && self.dip == Dip::Steady { self.guard_c.process(l, r) } else { self.guard.process(l, r) };
        if res == kit::GuardResult::Fault {
            self.reset();
        }
        for b in 0..BANDS {
            self.meters[b] = self.bands[b].moving_db();
        }
        self.meters[24] = self.spec.depth_db;
        self.meters[25] = self.ag_db;
        self.meters[26] = self.lat as f32;
        self.meters[27] = choice(self.v[idx::MODE], MODES.len()) as f32;
        self.meters[28] = self.learn.frames_src as f32;
        self.meters[29] = self.learn.frames_ref as f32;
        self.meters[30] = self.dip_g;
        self.meters[31] = (self.guard.faults + self.guard_c.faults) as f32;
    }

    fn any_band(&self, f: impl Fn(&BandIn) -> bool) -> bool {
        (0..BANDS).any(|b| {
            let i = BandIn::read(&self.v[..], b);
            i.on && f(&i)
        })
    }
}

fn stamp_hash(v: &[f32; SLOTS], sr: f32, res: usize) -> u64 {
    // same hash as `stamp_of`, without building the list (audio thread)
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |x: u32| {
        for b in x.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    eat(sr.to_bits());
    eat(res as u32);
    let depth = v[idx::DEPTH] / 100.0;
    for b in 0..BANDS {
        let i = BandIn::read(&v[..], b);
        if !eligible(&i) {
            continue;
        }
        let mut s = eqband::clamp_spec(&i.spec, sr);
        s.gain_db = (s.gain_db * depth).clamp(-30.0, 30.0);
        eat(b as u32);
        eat(s.shape.index() as u32);
        eat(s.freq.to_bits());
        eat(s.gain_db.to_bits());
        eat(s.q.to_bits());
        eat(s.slope.to_bits());
    }
    h
}

impl Processor for Carve {
    fn prepare(&mut self, sr: f32, max_block: usize) {
        self.sr = sr;
        self.max_block = max_block.max(1);
        self.legacy.prepare(sr, max_block);
        self.spec.prepare(sr);
        self.conv.prepare(sr);
        let lmax = linear::latency_for(2) + 1;
        self.lin_d = [Delay::new(lmax), Delay::new(lmax)];
        let bmax = lmax + spectral::size_for(sr, true) + saturator::latency_samples(true) + 8;
        self.b_d = [Delay::new(bmax), Delay::new(bmax)];
        self.b_out = [vec![0.0; self.max_block], vec![0.0; self.max_block]];
        self.splitter.prepare(sr);
        self.sat.prepare(sr, 2);
        self.kw_in = KWeight::new(sr);
        self.kw_out = KWeight::new(sr);
        self.ag_k = 1.0 - (-1.0 / (3.0 * sr)).exp();
        self.agg_k = 1.0 - (-1.0 / (1.0 * sr)).exp();
        self.trim = Smooth::new(GLIDE_S * 1000.0, sr);
        self.out = Smooth::new(GLIDE_S * 1000.0, sr);
        self.dip_step = 1.0 / (DIP_S * sr);
        self.xstep = 1.0 / (bands::XF_S * sr);
        // learning: an 8,192-point FFT up to 48 kHz, 16,384 above
        let ln = if sr > 50_000.0 { 16_384 } else { 8192 };
        self.learn = Learn {
            n: ln,
            bank: Some(FftBank::new(&[ln])),
            src: Some(Ring::new(ln)),
            refr: Some(Ring::new(ln)),
            tmp: vec![0.0; ln / 2 + 1],
            acc_src: vec![0.0; ln / 2 + 1],
            acc_ref: vec![0.0; ln / 2 + 1],
            ..Learn::default()
        };
        if self.kern.as_ref().map(|k| k.sr != sr).unwrap_or(false) {
            self.kern = None;
            self.kern_old = None;
        }
        let lay = layout_of(&self.v);
        self.cur = Layout { character: usize::MAX, quality: !lay.quality, ..lay };
        self.cur.phase = usize::MAX;
        self.apply_layout(lay);
        self.dip = Dip::Steady;
        self.dip_g = 1.0;
        self.first = true;
        self.counter = 0;
        self.reset_state();
        self.control(0.0);
        self.counter = 0;
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        self.run(l, r, None, ctx);
    }

    fn process_keyed(&mut self, l: &mut [f32], r: &mut [f32], key: &[f32], ctx: &ProcessCtx) {
        self.run(l, r, Some((key, key)), ctx);
    }

    fn process_sidechain(&mut self, l: &mut [f32], r: &mut [f32], key: Sidechain<'_>, ctx: &ProcessCtx) {
        if key.l.len() >= l.len() && key.r.len() >= l.len() {
            self.run(l, r, Some((key.l, key.r)), ctx);
        } else {
            self.run(l, r, Some((key.mono, key.mono)), ctx);
        }
    }

    /// The old `Eq`'s parameter block (Legacy mode).
    fn set_params(&mut self, p: &ParamBlock) {
        self.legacy.set_params(p);
    }

    /// Row `param_id` of [`params::PARAMS`] to `normalized` 0..1.
    fn set_plugin_param(&mut self, param_id: u32, normalized: f32) {
        let i = param_id as usize;
        if i >= COUNT || !normalized.is_finite() {
            return;
        }
        let d = &PARAMS[i];
        self.v[i] = sanitize_one(d, from_normalized(d, normalized.clamp(0.0, 1.0)));
    }

    /// A whole value set (`Box<[f32; SLOTS]>`), or a linear-phase `Box<Kernel>`.
    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        // Match asks what Learn has heard so far (copied into the request's own buffers)
        let data = match data.downcast::<crate::processor::Probe>() {
            Ok(mut p) => {
                if let Some(s) = p.body.downcast_mut::<LearnState>() {
                    let l = &self.learn;
                    if s.acc_src.capacity() >= l.acc_src.len() && s.acc_ref.capacity() >= l.acc_ref.len() {
                        s.acc_src.clear();
                        s.acc_src.extend_from_slice(&l.acc_src);
                        s.acc_ref.clear();
                        s.acc_ref.extend_from_slice(&l.acc_ref);
                        s.frames_src = l.frames_src;
                        s.frames_ref = l.frames_ref;
                        s.n = l.n;
                        s.sr = self.sr;
                        p.answered = true;
                    }
                }
                return Some(p);
            }
            Err(d) => d,
        };
        let data = match data.downcast::<crate::dsp::suite::kit::SongData>() {
            Ok(s) => {
                self.set_root_ratio(root_ratio_for(s.key));
                return Some(s);
            }
            Err(d) => d,
        };
        let data = match data.downcast::<Kernel>() {
            Ok(k) => {
                if k.sr != self.sr {
                    return Some(k);
                }
                if k.res != self.conv.res() {
                    return self.kern_next.replace(k).map(|b| b as FxData);
                }
                let back = self.kern_old.take();
                match self.kern.take() {
                    Some(prev) => {
                        self.kern_old = Some(prev);
                        self.conv.begin_fade();
                    }
                    None => self.kfb = 0.0,
                }
                self.kern = Some(k);
                return back.map(|b| b as FxData);
            }
            Err(d) => d,
        };
        let (changed, back) = kit::swap_values::<SLOTS>(&mut self.v, data);
        if changed {
            sanitize(PARAMS, &mut self.v[..]);
        }
        back
    }

    fn reset(&mut self) {
        self.reset_state();
    }

    fn park(&mut self) {
        self.reset_state();
        self.sat.park();
    }

    fn latency_samples(&self) -> usize {
        self.lat
    }

    fn tail_samples(&self) -> Option<usize> {
        if self.sr <= 0.0 {
            return Some(0);
        }
        if self.cur.legacy {
            return self.legacy.tail_samples();
        }
        if self.any_band(|i| i.dynamic()) {
            return None;
        }
        let mut tau = 0.0f32;
        for b in self.bands.iter().filter(|b| b.live()) {
            let s = b.inp.spec;
            let stages = (s.slope / 12.0).max(1.0);
            let boost = 10f32.powf(s.gain_db.abs().min(30.0) / 40.0);
            tau += stages * s.q.max(0.707) * boost / (std::f32::consts::PI * s.freq.max(10.0));
        }
        let mut n = ((tau * 23.0 + 0.05) * self.sr) as usize + 64 + self.lat;
        if self.cur.spectral {
            n += self.spec.size();
        }
        if self.cur.phase == PHASE_LINEAR {
            n += linear::taps_for(self.cur.res);
        }
        Some(n)
    }

    fn runs_in_silence(&self, keyed: bool) -> bool {
        if self.cur.legacy {
            return keyed;
        }
        self.any_band(|i| i.dynamic() && (i.source == SRC_BEAT || (keyed && i.source == SRC_KEY)))
    }

    fn meters(&self, out: &mut [f32; METERS]) {
        *out = self.meters;
    }
}

impl Carve {
    fn reset_state(&mut self) {
        for b in self.bands.iter_mut() {
            b.reset();
        }
        self.spec.reset();
        self.conv.reset();
        self.kfb = if self.kern.is_some() { 1.0 } else { 0.0 };
        self.lin_d.iter_mut().for_each(Delay::clear);
        self.b_d.iter_mut().for_each(Delay::clear);
        self.splitter.reset();
        self.sat.reset();
        self.kw_in.reset();
        self.kw_out.reset();
        self.p_in = 0.0;
        self.p_out = 0.0;
        self.solo.reset();
        self.solo_g = if self.solo_cur > 0 { 1.0 } else { 0.0 };
        self.legacy.reset();
        if self.dip != Dip::Steady {
            let want = layout_of(&self.v);
            self.apply_layout(want);
            self.dip = Dip::Steady;
            self.dip_g = 1.0;
        }
        self.trim.snap(self.trim.target());
        self.out.snap(self.out.target());
    }
}

/// Samples of delay a Carve with values `v` adds at `sr` (what [`Processor::latency_samples`]
/// reports once the values are in), for the studio's delay compensation.
pub fn latency_for_values(v: &[f32], sr: f32) -> usize {
    let mut b = kit::values_box::<SLOTS>(PARAMS);
    let n = v.len().min(SLOTS);
    b[..n].copy_from_slice(&v[..n]);
    layout_latency(&layout_of(&b), sr)
}

fn layout_latency(lay: &Layout, sr: f32) -> usize {
    if lay.legacy {
        return 0;
    }
    let mut n = 0;
    if lay.phase == PHASE_LINEAR {
        n += linear::latency_for(lay.res);
    }
    if lay.spectral {
        n += spectral::size_for(sr, lay.quality);
    }
    if lay.character != 0 {
        n += saturator::latency_samples(false);
    }
    n
}

/// The linear-phase kernel request for values `v` at `sr`, or `None` when they are not in
/// Linear phase (or in Legacy). Off the audio thread: the studio designs it ([`linear::design`])
/// whenever the curve's stamp changes and hands it over with `swap_data`.
pub fn linear_request_for(v: &[f32], sr: f32) -> Option<LinearRequest> {
    let mut b = kit::values_box::<SLOTS>(PARAMS);
    let n = v.len().min(SLOTS);
    b[..n].copy_from_slice(&v[..n]);
    sanitize(PARAMS, &mut b[..]);
    let lay = layout_of(&b);
    if lay.legacy || lay.phase != PHASE_LINEAR || sr <= 0.0 {
        return None;
    }
    let (stamp, bands) = stamp_of(&b, sr, lay.res);
    Some(LinearRequest { sr, res: lay.res, stamp, bands })
}

/// An old `eq` insert's parameter block as Carve's values in EQ mode: each band becomes a
/// "classic" band (the old biquads and recipe), so static bands sound exactly as before.
/// Dynamic bands keep threshold and range (ratio ∞, knee 6 dB) on Carve's detector.
pub fn legacy_to_values(pb: &ParamBlock, out: &mut [f32]) {
    kit::defaults_into(PARAMS, out);
    out[idx::MODE] = MODE_EQ as f32;
    out[idx::OUTPUT] = pb.values[0].clamp(-24.0, 24.0);
    for (b, bp) in pb.bands.iter().enumerate().take(BANDS) {
        let shape = match bp.kind {
            0 => Shape::LowCut,
            1 => Shape::LowShelf,
            3 => Shape::HighShelf,
            4 => Shape::HighCut,
            5 => Shape::Notch,
            6 => Shape::BandPass,
            7 => Shape::TiltShelf,
            _ => Shape::Bell,
        };
        out[row(b, F_ON)] = if bp.on { 1.0 } else { 0.0 };
        out[row(b, F_SHAPE)] = shape.index() as f32;
        out[row(b, F_FREQ)] = bp.f.clamp(10.0, 22_000.0);
        out[row(b, F_GAIN)] = bp.g.clamp(-30.0, 30.0);
        out[row(b, F_Q)] = bp.q.clamp(0.025, 40.0);
        out[row(b, F_SLOPE)] = (bp.stages.clamp(1, 4) as f32) * 12.0;
        out[row(b, F_PLACE)] = bp.place.min(4) as f32;
        out[row(b, F_MOVE)] = if bp.dynamic { MOVE_DYNAMIC } else { MOVE_STATIC } as f32;
        out[row(b, F_THR)] = bp.thr.clamp(-80.0, 0.0);
        out[row(b, F_RANGE)] = bp.range.clamp(-30.0, 30.0);
        out[row(b, F_RATIO)] = 100.0;
        out[row(b, F_KNEE)] = 6.0;
        out[row(b, F_ATT)] = 5.0;
        out[row(b, F_REL)] = 80.0;
        out[row(b, F_CLASSIC)] = 1.0;
    }
}
