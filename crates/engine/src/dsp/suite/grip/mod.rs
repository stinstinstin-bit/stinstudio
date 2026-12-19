//! Grip: StinStudio suite plugin (design: `stinstudio-suite/grip.md`). Coded in wave 2.
//!
//! The dynamics flagship: downward compression in fourteen models, upward compression, gates
//! and expanders in seven characters, de-essing, transient shaping, any of them (but De-ess) in
//! 1 to 6 clean bands, triggered by the signal itself, a key, MIDI notes or the beat; plus the
//! engine's old Compressor, FET, Gate and De-esser as Legacy flavours that run the old code
//! unchanged (bit-identical, tested).
//!
//! ```text
//! in ─ trim ─ [character: pre] ─┬─ band split ×1–6 ─ look-ahead ─ × gain (per band, L/R or M/S) ─ Σ ─ [character: post] ─ drift ─ makeup·auto ─ wet ┐
//!                               └ detector: own │ key │ notes │ beat ─ sidechain EQ ─ band split ─ gain computer (per band) ┘              mix ─ out ─ Guard
//!        └────────────────────────────────── dry, delayed by the latency (and phase-matched to the bands) ───────────────────────────────────┘
//! ```
//!
//! Every mode is a gain computer ([`core::BandCore`]) producing a gain in dB per channel, so a
//! band can run any mode and the audio is touched only by a multiply (and the optional
//! Character stage). Control runs every [`util::CTRL`] samples on a grid counted from `reset`:
//! continuous rows are smoothed there (20 ms) and the output gains ramp per sample, so the
//! output never depends on the host's block size. Structural changes (mode, band count, Tri,
//! look-ahead, Character voice and oversampling, stereo and band placements, crossover slope
//! and phase, Legacy flavour) duck the output for 8 ms, switch and come back, click-free;
//! the latency reported is the structure running. Gain reduction is capped at 60 dB and lift at
//! 24 dB; upward lift fades out under the floor, so silence never becomes hiss.
//!
//! Values arrive as a whole set through `swap_data` (`Box<[f32; params::N]>`), one row at a
//! time through `set_plugin_param` (row index, normalized), or through [`Grip::set_values`].
//! Note-ons arrive through `note_ons` (the Notes trigger); the key through `process_keyed` /
//! `process_sidechain` (stereo key used per channel).
//!
//! # Plugging in
//!
//! Left for the engine side (not done here):
//! * `FxKind::Grip`, its catalog entry and device registry, `takes_key` true, note-ons routed
//!   to it, and a parameter path wider than `MAX_PARAMS` (values go through `swap_data` /
//!   `set_plugin_param`; the table has [`params::N`] rows).
//! * Project migration: `comp`, `fet`, `gate` and `deess` inserts become Grip with Mode =
//!   Legacy, the flavour row set, and their parameters copied into the `comp.*`, `fet.*`,
//!   `gate.*`, `deess.*` rows (same ids after the prefix, same ranges). The Legacy entry shows
//!   only for old projects (design question 2's default).
//! * The UI: faces from [`params::FACE`], tooltips [`params::TIPS`], the beat ring from
//!   [`Grip::ring`], "match the vibe" ([`Grip::vibe_start`], [`vibe::suggest`] with the track's
//!   role, its rows applied as a new value set), the transfer curve (recompute it from the rows), the plain-words line from
//!   [`plain_words`] over `meters`, band rings, Carve's Instances drawer.
//! * Auto Vocal's rebuilt chain (Lyric Level → Grip Spark → Grip Glow → Grip De-ess) and its
//!   research fixtures; Crest embedding Grip's engine; Carve's one-click band hand-off.
//! * The sidechain EQ is a low cut, a high cut and one bell on Carve's band filters
//!   ([`crate::dsp::shared::eqband::EqBand`]); the design's 6-band sidechain EQ would add rows.
//! * Song tempo map: "release to the beat" and the Beat trigger follow `ProcessCtx::bpm` and
//!   `beat` (tempo changes take effect per block).

pub mod autogain;
pub mod character;
pub mod core;
pub mod deess;
pub mod legacy;
pub mod models;
pub mod params;
pub mod presets;
pub mod util;
pub mod vibe;

#[cfg(test)]
mod tests;

use self::core::{BandCore, BandSet, Shared, K_COMP, K_GATE, K_OFF, K_TRANS, K_UP};
use autogain::AutoGain;
use character::{Character, Drift};
use deess::{DeEss, DeEssSet};
use legacy::Legacy;
use models::{model, TRI_XO};
use params::*;
use util::{Delay, Ramp, CTRL};

use crate::dsp::pump::{curve_gain, curves};
use crate::dsp::shared::bands::{DryMatch, Splitter, Topology, MAX_BANDS};
use crate::dsp::shared::detector::{coef, from_db, to_db, Detect, Follower, Release};
use crate::dsp::shared::eqband::{BandSpec, EqBand, Shape};
use crate::dsp::shared::oversample;
use crate::dsp::suite::kit::{self, choice, from_normalized, Guard, GuardResult};
use crate::model::WarpSlot;
use crate::processor::{FxData, NoDenormals, ProcessCtx, Processor, Sidechain, METERS};

/// Each half of a structural duck, ms.
const DUCK_MS: f32 = 8.0;
/// Control-rate smoothing of continuous rows, ms.
const SMOOTH_MS: f32 = 20.0;
/// Longest look-ahead, ms (lines sized for it at 192 kHz).
const MAX_LOOK_MS: f32 = 20.0;
/// Beat-ring cells: 1/64 notes over four bars.
pub const RING: usize = 256;
/// Most note-ons kept per block.
const MAX_NOTES: usize = 64;

/// The discrete settings that change the signal path; a change ducks the output.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
struct Structure {
    mode: usize,
    legacy: usize,
    nb: usize,
    tri: bool,
    look: usize,
    /// De-ess Highs: the split FIR's share of `look`.
    fir: usize,
    voice: usize,
    factor: usize,
    pre: bool,
    stereo: usize,
    phase: usize,
    slope: usize,
    kinds: [usize; MAX_BANDS],
    places: [usize; MAX_BANDS],
    srcs: [usize; MAX_BANDS],
}

/// The character voice a value set asks for ([`character`]'s `V_*`, 0 = off).
fn voice_of(v: &[f32; N]) -> usize {
    match choice(v[CHAR], CHAR_NAMES.len()) {
        0 => {
            if choice(v[MODE], MODES.len()) == MODE_COMP {
                model(choice(v[MODEL], MODEL_NAMES.len())).character
            } else {
                0
            }
        }
        c => c - 1,
    }
}

fn structure_of(v: &[f32; N], sr: f32) -> Structure {
    let mode = choice(v[MODE], MODES.len());
    let tri = mode == MODE_COMP && model(choice(v[MODEL], MODEL_NAMES.len())).tri;
    let multi = matches!(mode, MODE_COMP | MODE_UP | MODE_GATE | MODE_TRANS);
    let nb = if tri {
        3
    } else if multi {
        choice(v[BANDS], 6) + 1
    } else {
        1
    };
    let look_ms = if mode == MODE_DEESS { v[DS_LOOK] } else { v[LOOK] };
    let fir = if mode == MODE_DEESS && choice(v[DS_BAND], 2) == 1 { DeEss::fir_latency(sr) } else { 0 };
    let voice = if matches!(mode, MODE_DEESS | MODE_LEGACY) { 0 } else { voice_of(v) };
    let mut factor = if voice == 0 { 1 } else { oversample::FACTORS[choice(v[OS], 5)] };
    if v[ECO] >= 0.5 {
        factor = factor.min(2);
    }
    let mut s = Structure {
        mode,
        legacy: if mode == MODE_LEGACY { choice(v[LEG], 4) } else { 0 },
        nb,
        tri,
        look: if mode == MODE_LEGACY { 0 } else { (look_ms.clamp(0.0, MAX_LOOK_MS) * 0.001 * sr).round() as usize + fir },
        fir,
        voice,
        factor,
        pre: v[CHAR_POS] >= 0.5,
        stereo: choice(v[STEREO], STEREO_NAMES.len()),
        phase: if tri { 1 } else { choice(v[PHASE], 2) },
        slope: if tri { 3 } else { choice(v[SLOPE], 8) },
        ..Structure::default()
    };
    if multi && !tri && nb > 1 {
        for b in 0..nb {
            s.kinds[b] = choice(v[brow(b, B_MODE)], BAND_MODES.len());
            s.places[b] = choice(v[brow(b, B_PLACE)], PLACES.len());
            s.srcs[b] = choice(v[brow(b, B_SRC)], SOURCES.len());
        }
    }
    s
}

/// The computer kind for a mode (Compress, Upward, Gate, Transient).
fn kind_of_mode(mode: usize) -> usize {
    match mode {
        MODE_UP => K_UP,
        MODE_GATE => K_GATE,
        MODE_TRANS => K_TRANS,
        _ => K_COMP,
    }
}

/// A band's computer kind from its mode row and the global mode.
fn band_kind(row: usize, mode: usize) -> usize {
    match row {
        1 => K_COMP,
        2 => K_UP,
        3 => K_GATE,
        4 => K_TRANS,
        5 => K_OFF,
        _ => kind_of_mode(mode),
    }
}

/// Grip.
pub struct Grip {
    vals: Box<[f32; N]>,
    sm: [f32; N],
    sm_k: f32,
    sr: f32,
    max_block: usize,
    left: usize,
    fresh: bool,
    st: Structure,
    /// −1 ducking out, +1 coming back, 0 steady; `duck` the gain 0..1.
    duck_dir: i8,
    duck: f32,
    duck_step: f32,
    mute_rest: bool,

    split: [Splitter; 2],
    dsplit_own: [Splitter; 2],
    dsplit_key: [Splitter; 2],
    drymatch: [DryMatch; 2],
    xo: [f64; 5],
    /// The sidechain EQ (low cut, high cut, bell) on Carve's band filters, for the own signal
    /// and for the key (each band holds both channels).
    sc_own: [EqBand; 3],
    sc_key: [EqBand; 3],
    sc_set: (f32, f32, f32, f32),
    sc_flat: bool,
    cores: [BandCore; MAX_BANDS],
    bset: [BandSet; MAX_BANDS],
    bgain: [Ramp; MAX_BANDS],
    shared: Shared,
    look: [[Delay; 2]; MAX_BANDS],
    dry_line: [Delay; 2],
    deess: DeEss,
    ds_set: DeEssSet,
    chr: Character,
    drift: Drift,
    ag: AutoGain,
    legacy: Legacy,
    guard: Guard,
    r_trim: Ramp,
    r_makeup: Ramp,
    r_out: Ramp,
    r_mix: Ramp,
    r_dry: Ramp,
    r_wet: Ramp,
    r_drift: bool,

    slots: Vec<(WarpSlot, f64)>,
    notes: [u32; MAX_NOTES],
    n_notes: usize,
    note_left: u32,
    note_len: u32,
    hit: Follower,
    scg: f32,
    last_in: f32,

    // meters
    in_peak: f32,
    out_peak: f32,
    det_peak: f32,
    gr_now: f32,
    band_gr: [f32; MAX_BANDS],
    gr_avg: f32,
    gr_avg_k: f32,
    ring: [[f32; 2]; RING],
    ring_cell: usize,
    vibe: vibe::VibeListener,
}

impl Default for Grip {
    fn default() -> Self {
        Self::new()
    }
}

impl Grip {
    /// A Grip at its defaults (allocates: call off the audio thread).
    pub fn new() -> Self {
        let t = table();
        let vals = kit::values_box::<N>(t);
        let slots = curves().into_iter().map(|c| (WarpSlot { name: c.name, points: c.points }, c.knee)).collect();
        let mut g = Grip {
            sm: *vals,
            vals,
            sm_k: 1.0,
            sr: 48_000.0,
            max_block: 0,
            left: 0,
            fresh: true,
            st: Structure::default(),
            duck_dir: 0,
            duck: 1.0,
            duck_step: 0.01,
            mute_rest: false,
            split: [Splitter::default(); 2],
            dsplit_own: [Splitter::default(); 2],
            dsplit_key: [Splitter::default(); 2],
            drymatch: [DryMatch::default(); 2],
            xo: [0.0; 5],
            sc_own: [EqBand::default(); 3],
            sc_key: [EqBand::default(); 3],
            sc_set: (0.0, 0.0, 0.0, 0.0),
            sc_flat: true,
            cores: [BandCore::default(); MAX_BANDS],
            bset: [BandSet::default(); MAX_BANDS],
            bgain: [Ramp::default(); MAX_BANDS],
            shared: Shared::default(),
            look: Default::default(),
            dry_line: Default::default(),
            deess: DeEss::default(),
            ds_set: DeEssSet::default(),
            chr: Character::default(),
            drift: Drift::default(),
            ag: AutoGain::default(),
            legacy: Legacy::default(),
            guard: Guard::default(),
            r_trim: Ramp::default(),
            r_makeup: Ramp::default(),
            r_out: Ramp::default(),
            r_mix: Ramp::default(),
            r_dry: Ramp::default(),
            r_wet: Ramp::default(),
            r_drift: false,
            slots,
            notes: [0; MAX_NOTES],
            n_notes: 0,
            note_left: 0,
            note_len: 0,
            hit: Follower::default(),
            scg: 1.0,
            last_in: 0.0,
            in_peak: 0.0,
            out_peak: 0.0,
            det_peak: 0.0,
            gr_now: 0.0,
            band_gr: [0.0; MAX_BANDS],
            gr_avg: 0.0,
            gr_avg_k: 0.0,
            ring: [[0.0, 0.0]; RING],
            ring_cell: usize::MAX,
            vibe: vibe::VibeListener::default(),
        };
        g.st = structure_of(&g.vals, g.sr);
        g
    }

    /// Sets the whole value set (tests, off-thread setup); takes effect like `swap_data`.
    pub fn set_values(&mut self, v: &[f32]) {
        let n = v.len().min(N);
        self.vals[..n].copy_from_slice(&v[..n]);
        kit::sanitize(table(), &mut self.vals[..]);
        self.legacy.push_all(&self.vals);
    }

    /// The current value set.
    pub fn values(&self) -> &[f32; N] {
        &self.vals
    }

    /// Starts "match the vibe": listens to the next 8 bars (audio-thread safe, no allocation).
    pub fn vibe_start(&mut self) {
        self.vibe.start();
    }

    /// What the vibe listener heard (`done` once the 8 bars are in); pass it to
    /// [`vibe::suggest`] off the audio thread.
    pub fn vibe_heard(&self) -> &vibe::Heard {
        &self.vibe.heard
    }

    /// The beat ring: for each 1/64 note of the last four bars, the input's peak (linear) and
    /// the gain Grip applied there (dB, the largest in size).
    pub fn ring(&self) -> &[[f32; 2]; RING] {
        &self.ring
    }

    fn apply_structure(&mut self) {
        let new = structure_of(&self.vals, self.sr);
        let old = self.st;
        self.st = new;
        // restart what the change affects (all of it is cheap, and the output is silent now)
        for c in &mut self.cores {
            c.reset();
        }
        for s in self.split.iter_mut().chain(self.dsplit_own.iter_mut()).chain(self.dsplit_key.iter_mut()) {
            s.reset();
        }
        for d in &mut self.drymatch {
            d.reset();
        }
        if old.look != new.look || old.factor != new.factor || old.voice != new.voice {
            for b in &mut self.look {
                for l in b {
                    l.clear();
                }
            }
            for l in &mut self.dry_line {
                l.clear();
            }
        }
        self.chr.set(new.voice, self.drive_of(), new.factor);
        self.chr.reset();
        self.deess.reset();
        if new.mode == MODE_LEGACY {
            self.legacy.proc(new.legacy).reset();
            self.legacy.push(new.legacy, &self.vals);
        }
        self.xo = [0.0; 5];
        self.set_splits();
    }

    fn drive_of(&self) -> f32 {
        let d = self.sm[DRIVE] / 100.0;
        if choice(self.sm[CHAR], CHAR_NAMES.len()) == 0 {
            let m = model(choice(self.sm[MODEL], MODEL_NAMES.len()));
            m.drive * self.sm[DRIVE] / 30.0
        } else {
            d
        }
    }

    fn set_splits(&mut self) {
        let st = self.st;
        let mut f = [0.0f64; 5];
        if st.tri {
            f[0] = TRI_XO[0];
            f[1] = TRI_XO[1];
        } else {
            let mut lo = 20.0f64;
            for k in 0..5 {
                let v = (self.sm[XO + k] as f64).clamp(20.0, 20_000.0).max(lo * 1.25);
                f[k] = v.min(0.45 * self.sr as f64);
                lo = f[k];
            }
        }
        let changed = f.iter().zip(&self.xo).any(|(a, b)| (a / b.max(1e-9) - 1.0).abs() > 1e-4);
        if !changed {
            return;
        }
        self.xo = f;
        let topo = if st.phase == 1 { Topology::Complementary } else { Topology::Coherent };
        let sr = self.sr as f64;
        for s in &mut self.split {
            s.set(st.nb, &f, st.slope, topo, sr);
        }
        // the detector always hears cleanly separated bands (a complementary split leaks the
        // lows into the upper bands); Dynamic phase only changes how the audio is split
        for s in self.dsplit_own.iter_mut().chain(self.dsplit_key.iter_mut()) {
            s.set(st.nb, &f, st.slope, Topology::Coherent, sr);
        }
        for d in &mut self.drymatch {
            d.set(st.nb, &f, st.slope, topo, sr);
        }
    }

    fn signature_changed(&self) -> bool {
        structure_of(&self.vals, self.sr) != self.st
    }

    /// One control block: smoothing, structure watch, derived settings.
    fn control(&mut self, ctx: &ProcessCtx) {
        let t = table();
        if self.fresh {
            self.sm = *self.vals;
        } else {
            for j in 0..N {
                if t[j].options.is_none() {
                    self.sm[j] += (self.vals[j] - self.sm[j]) * self.sm_k;
                    if (self.sm[j] - self.vals[j]).abs() < 1e-6 {
                        self.sm[j] = self.vals[j];
                    }
                } else {
                    self.sm[j] = self.vals[j];
                }
            }
        }
        if self.duck_dir == 0 && self.signature_changed() {
            if self.fresh {
                self.apply_structure();
            } else {
                self.duck_dir = -1;
            }
        }
        let v = self.sm;
        let st = self.st;
        let sr = self.sr;
        let m = model(choice(v[MODEL], MODEL_NAMES.len()));
        let rel_beat = REL_BEAT_BEATS[choice(v[REL_BEAT], 4)];
        let mut rel_ms = v[REL] * m.release_scale;
        if rel_beat > 0.0 {
            // the gain is back (within 1 %) by the next grid line
            rel_ms = (rel_beat * 60_000.0 / ctx.bpm.max(20.0)) as f32 / 5.0;
        }
        let release = if v[AUTO_REL] >= 0.5 && m.release == Release::Plain && rel_beat == 0.0 {
            Release::Auto
        } else if rel_beat > 0.0 && m.release != Release::Swell {
            Release::Plain
        } else {
            m.release
        };
        let detect = match choice(v[DETECT], 3) {
            1 => Detect::Peak,
            2 => Detect::Rms,
            _ => m.detect,
        };
        let feedback = match choice(v[TOPO], 3) {
            1 => false,
            2 => true,
            _ => m.feedback,
        };
        let model_eff = models::ModelSet { detect, ..m };
        self.shared = Shared {
            sr,
            model: model_eff,
            thr: v[THR],
            ratio: v[RATIO],
            knee: v[KNEE],
            range: v[RANGE],
            feedback,
            detect,
            att_ms: v[ATT] * m.attack_scale,
            rel_ms,
            release,
            hold: (v[HOLD] * 0.001 * sr) as u32,
            all_buttons: v[SPARK_ALL] >= 0.5,
            auto_thr: v[AUTO_THR] >= 0.5,
            link: v[LINK] * 0.01,
            u_thr: v[U_THR],
            u_lift: v[U_LIFT],
            u_floor: v[U_FLOOR],
            u_ratio: v[U_RATIO],
            u_att: v[U_ATT],
            u_rel: v[U_REL],
            u_ghost: v[U_GHOST] >= 0.5,
            g_thr: v[G_THR],
            g_range: v[G_RANGE],
            g_hyst: v[G_HYST],
            g_ratio: v[G_RATIO],
            g_att: v[G_ATT] * if choice(v[G_CHAR], 7) == 4 { 2.0 } else { 1.0 },
            g_rel: v[G_REL],
            g_hold: ((if choice(v[G_CHAR], 7) == 3 { v[G_HOLD].max(20.0) } else { v[G_HOLD] }) * 0.001 * sr) as u32,
            g_char: choice(v[G_CHAR], 7),
            t_att: v[T_ATTACK] * 0.01,
            t_sus: v[T_SUSTAIN] * 0.01,
            t_speed: v[T_SPEED] * 0.01,
            t_focus: choice(v[T_FOCUS], 4),
        };
        for b in 0..st.nb {
            let (row, thr_off, amt) =
                if st.nb > 1 && !st.tri { (st.kinds[b], v[brow(b, B_THR)], v[brow(b, B_AMT)] * 0.01) } else { (0, 0.0, 1.0) };
            self.bset[b] = BandSet { kind: band_kind(row, st.mode), thr_off, amt };
            self.cores[b].control(&self.shared);
            let mut g = if st.nb > 1 && !st.tri { from_db(v[brow(b, B_GAIN)]) } else { 1.0 };
            if st.nb > 1 && !st.tri {
                let any_solo = (0..st.nb).any(|k| v[brow(k, B_SOLO)] >= 0.5);
                if v[brow(b, B_MUTE)] >= 0.5 || (any_solo && v[brow(b, B_SOLO)] < 0.5) {
                    g = 0.0;
                }
            }
            if self.fresh {
                self.bgain[b].snap(g);
            } else {
                self.bgain[b].set(g, CTRL);
            }
        }
        self.set_splits();
        // sidechain filters
        let sc = (v[SC_HP], v[SC_LP], v[SC_BELL_F], v[SC_BELL_G]);
        if sc != self.sc_set {
            self.sc_set = sc;
            self.sc_flat = sc.0 <= 20.5 && sc.1 >= 19_900.0 && sc.3.abs() < 0.05;
            let q = std::f32::consts::FRAC_1_SQRT_2;
            let specs = [
                BandSpec::new(Shape::LowCut, sc.0, 0.0, q, 12.0),
                BandSpec::new(Shape::HighCut, sc.1.min(0.45 * sr), 0.0, q, 12.0),
                BandSpec::new(Shape::Bell, sc.2.min(0.45 * sr), sc.3, 1.0, 12.0),
            ];
            for bank in [&mut self.sc_own, &mut self.sc_key] {
                for (b, spec) in bank.iter_mut().zip(&specs) {
                    b.set(spec, sr);
                }
            }
        }
        self.ds_set = DeEssSet {
            thr: v[DS_THR],
            range: v[DS_RANGE],
            freq: v[DS_FREQ],
            voice: choice(v[DS_DETECT], 2) == 0,
            highs: choice(v[DS_BAND], 2) == 1,
            listen: choice(v[DS_LISTEN], 3),
            link: v[LINK] * 0.01,
        };
        self.deess.control(&self.ds_set);
        self.chr.set(st.voice, self.drive_of(), st.factor);
        self.note_len = (v[NOTE_LEN] * 0.001 * sr) as u32;
        let wet_db = if v[WET] <= -59.9 { -200.0 } else { v[WET] };
        let dry_db = if v[DRY] <= -59.9 { -200.0 } else { v[DRY] };
        let targets = [from_db(v[IN]), from_db(v[MAKEUP]), from_db(v[OUT]), v[MIX] * 0.01, from_db(dry_db), from_db(wet_db)];
        let ramps = [&mut self.r_trim, &mut self.r_makeup, &mut self.r_out, &mut self.r_mix, &mut self.r_dry, &mut self.r_wet];
        for (r, t) in ramps.into_iter().zip(targets) {
            if self.fresh {
                r.snap(t);
            } else {
                r.set(t, CTRL);
            }
        }
        self.r_drift = v[DRIFT] >= 0.5;
        self.scg = from_db(v[SC_GAIN]);
        self.fresh = false;
    }

    /// The synthetic key of the Notes and Beat triggers at sample `i` of the block.
    #[inline]
    fn made_key(&mut self, trig: usize, i: usize, ctx: &ProcessCtx) -> f32 {
        match trig {
            TRIG_NOTES => {
                for k in 0..self.n_notes {
                    if self.notes[k] as usize == i {
                        self.note_left = self.note_len.max(1);
                    }
                }
                if self.note_left > 0 {
                    self.note_left -= 1;
                    1.0
                } else {
                    0.0
                }
            }
            TRIG_BEAT => {
                if !ctx.playing || self.slots.is_empty() {
                    return 0.0;
                }
                let v = &self.sm;
                let div = DIV_BEATS[choice(v[BEAT_DIV], 5)];
                let beat = ctx.beat + i as f64 / self.sr as f64 * ctx.bpm / 60.0;
                let ph = (beat / div + v[BEAT_OFFSET] as f64 * 0.01).rem_euclid(1.0);
                let len = (v[BEAT_LEN] as f64 * 0.01).max(0.05);
                let p = ph / len;
                if p >= 1.0 {
                    return 0.0;
                }
                let (slot, knee) = &self.slots[choice(v[BEAT_CURVE], self.slots.len())];
                1.0 - curve_gain(slot, *knee, p, 0.0)
            }
            _ => 0.0,
        }
    }

    #[inline]
    fn sc_filter(bank: &mut [EqBand; 3], ch: usize, x: f32) -> f32 {
        let mut y = x;
        for b in bank.iter_mut() {
            y = b.tick(ch, y);
        }
        y
    }

    fn duck_gain(&mut self) -> f32 {
        match self.duck_dir {
            -1 => {
                self.duck = (self.duck - self.duck_step).max(0.0);
            }
            1 => {
                self.duck = (self.duck + self.duck_step).min(1.0);
                if self.duck >= 1.0 {
                    self.duck_dir = 0;
                }
            }
            _ => {}
        }
        0.5 - 0.5 * (std::f32::consts::PI * self.duck).cos()
    }

    fn total_latency(&self) -> usize {
        if self.st.mode == MODE_LEGACY {
            return self.legacy_latency();
        }
        self.st.look + self.chr.latency()
    }

    fn legacy_latency(&self) -> usize {
        let v = &self.vals;
        match self.st.legacy {
            2 => crate::dsp::gate::latency_samples(v[L_GATE + crate::dsp::gate::idx::LOOK] as f64, self.sr),
            3 => ((v[L_DEESS + 4].clamp(0.0, 15.0) as f64 / 1000.0) * self.sr as f64) as usize,
            _ => 0,
        }
    }

    fn run(&mut self, l: &mut [f32], r: &mut [f32], key: Option<Sidechain<'_>>, ctx: &ProcessCtx) {
        let _nd = NoDenormals::new();
        let n = l.len().min(r.len());
        if self.max_block == 0 {
            return;
        }
        self.mute_rest = false;
        if self.st.mode == MODE_LEGACY {
            self.run_legacy(&mut l[..n], &mut r[..n], key, ctx);
            self.n_notes = 0;
            return;
        }
        self.in_peak = 0.0;
        self.out_peak = 0.0;
        self.det_peak = 0.0;
        let mut gr_min = 0.0f32;
        let mut band_min = [0.0f32; MAX_BANDS];
        for i in 0..n {
            if self.left == 0 {
                let c = ProcessCtx { beat: ctx.beat + i as f64 / self.sr as f64 * ctx.bpm / 60.0, ..*ctx };
                self.control(&c);
                self.left = CTRL;
            }
            self.left -= 1;
            let dg = self.duck_gain();
            if self.duck_dir == -1 && self.duck <= 0.0 {
                self.apply_structure();
                self.duck_dir = 1;
                if self.st.mode == MODE_LEGACY {
                    self.mute_rest = true;
                }
            }
            if self.mute_rest {
                l[i] = 0.0;
                r[i] = 0.0;
                continue;
            }
            let (kl, kr) = match &key {
                Some(k) => (k.l[i], k.r[i]),
                None => (0.0, 0.0),
            };
            let (y0, y1, gr) = self.tick(l[i], r[i], kl, kr, i, ctx, &mut band_min);
            if gr.abs() > gr_min.abs() {
                gr_min = gr;
            }
            let y0 = y0 * dg;
            let y1 = y1 * dg;
            self.out_peak = self.out_peak.max(y0.abs()).max(y1.abs());
            l[i] = y0;
            r[i] = y1;
            let beat = ctx.beat + i as f64 / self.sr as f64 * ctx.bpm / 60.0;
            self.vibe.tick(self.last_in, beat, ctx.playing);
            // beat ring
            if ctx.playing {
                let cell = ((beat * 16.0).floor() as i64).rem_euclid(RING as i64) as usize;
                if cell != self.ring_cell {
                    self.ring_cell = cell;
                    self.ring[cell] = [0.0, 0.0];
                }
                let c = &mut self.ring[cell];
                c[0] = c[0].max(self.last_in);
                c[1] = c[1].min(gr);
            }
        }
        self.n_notes = 0;
        self.gr_now = gr_min;
        self.band_gr = band_min;
        if self.guard.process(&mut l[..n], &mut r[..n]) == GuardResult::Fault {
            self.reset();
        }
    }

    fn run_legacy(&mut self, l: &mut [f32], r: &mut [f32], key: Option<Sidechain<'_>>, ctx: &ProcessCtx) {
        let n = l.len();
        // bookkeeping once per block (no smoothing needed by the old code)
        let c = *ctx;
        self.control(&c);
        self.left = 0;
        self.legacy.run(self.st.legacy, l, r, key, ctx);
        if self.duck_dir != 0 {
            for i in 0..n {
                let g = self.duck_gain();
                l[i] *= g;
                r[i] *= g;
            }
            if self.duck_dir == -1 && self.duck <= 0.0 {
                self.apply_structure();
                self.duck_dir = 1;
            }
        }
        self.gr_now = self.legacy.proc_ref(self.st.legacy).gain_reduction_db();
        let ceil = Guard::with_ceiling(16.0).ceiling;
        self.guard.ceiling = ceil;
        let res = self.guard.process(l, r);
        self.guard.ceiling = Guard::default().ceiling;
        if res == GuardResult::Fault {
            self.reset();
        }
    }
}

impl Grip {
    /// One sample of the Grip modes. Returns the output pair and the gain shown on the meter
    /// (the band gain of largest size, dB).
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn tick(&mut self, xl: f32, xr: f32, kl: f32, kr: f32, i: usize, ctx: &ProcessCtx, band_min: &mut [f32; MAX_BANDS]) -> (f32, f32, f32) {
        let st = self.st;
        // every ramp advances once a sample, whatever the path
        let trim = self.r_trim.next();
        let makeup = self.r_makeup.next();
        let out = self.r_out.next();
        let mix = self.r_mix.next();
        let dryg = self.r_dry.next();
        let wetg = self.r_wet.next();
        let mut bg = [0.0f32; MAX_BANDS];
        for b in 0..st.nb {
            bg[b] = self.bgain[b].next();
        }
        let (mut al, mut ar) = (xl * trim, xr * trim);
        let (dl, dr) = (al, ar);
        self.last_in = al.abs().max(ar.abs());
        self.in_peak = self.in_peak.max(self.last_in);
        if st.pre {
            (al, ar) = self.chr.tick(al, ar);
        }
        let trig = choice(self.sm[TRIG], TRIGGERS.len());
        let scg = self.scg;
        let made = matches!(trig, TRIG_NOTES | TRIG_BEAT);
        let (ksl, ksr) = if made {
            let k = self.made_key(trig, i, ctx);
            (k, k)
        } else {
            (kl, kr)
        };
        let flat = self.sc_flat && scg == 1.0;
        let own =
            if flat { [al, ar] } else { [Self::sc_filter(&mut self.sc_own, 0, al * scg), Self::sc_filter(&mut self.sc_own, 1, ar * scg)] };
        let keyd = if made {
            [ksl * scg, ksr * scg]
        } else if flat {
            [ksl, ksr]
        } else {
            [Self::sc_filter(&mut self.sc_key, 0, ksl * scg), Self::sc_filter(&mut self.sc_key, 1, ksr * scg)]
        };
        let gdet = if trig == TRIG_OWN { own } else { keyd };
        self.det_peak = self.det_peak.max(gdet[0].abs()).max(gdet[1].abs());
        let hit = if self.shared.u_ghost {
            let h = self.hit.tick(ksl.abs().max(ksr.abs()));
            ((to_db(h) + 40.0) / 10.0).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let (pl, pr) = self.chr.tick_dry(dl, dr);
        let mut dry = [self.dry_line[0].tick(pl, st.look), self.dry_line[1].tick(pr, st.look)];
        if st.phase == 0 && st.nb > 1 {
            dry = [self.drymatch[0].run(dry[0] as f64) as f32, self.drymatch[1].run(dry[1] as f64) as f32];
        }

        if self.sm[SC_LISTEN] >= 0.5 {
            // a made-up key (Notes, Beat) is a level, not audio: listen to the own detector then
            let h = if made { own } else { gdet };
            return (h[0] * out, h[1] * out, 0.0);
        }

        let mut gshow = 0.0f32;
        let (mut wl, mut wr);
        if st.mode == MODE_DEESS {
            let d = st.look - st.fir;
            let x = [self.look[0][0].tick(al, d), self.look[0][1].tick(ar, d)];
            let y = self.deess.tick(&self.ds_set, gdet, x);
            (wl, wr) = (y[0], y[1]);
            gshow = self.deess.gain;
        } else {
            let nb = st.nb;
            let mut ab = [[0.0f64; MAX_BANDS]; 2];
            let mut ob = [[0.0f64; MAX_BANDS]; 2];
            let mut kb = [[0.0f64; MAX_BANDS]; 2];
            if nb > 1 {
                self.split[0].split(al as f64, &mut ab[0]);
                self.split[1].split(ar as f64, &mut ab[1]);
                let mut need_own = false;
                let mut need_key = false;
                for b in 0..nb {
                    match st.srcs[b] {
                        1 => need_own = true,
                        2 => need_key = true,
                        _ => {
                            if trig == TRIG_OWN {
                                need_own = true
                            } else {
                                need_key = true
                            }
                        }
                    }
                }
                if need_own {
                    if flat && !st.pre && st.phase == 0 {
                        ob = ab;
                    } else {
                        self.dsplit_own[0].split(own[0] as f64, &mut ob[0]);
                        self.dsplit_own[1].split(own[1] as f64, &mut ob[1]);
                    }
                }
                if need_key && !made {
                    self.dsplit_key[0].split(keyd[0] as f64, &mut kb[0]);
                    self.dsplit_key[1].split(keyd[1] as f64, &mut kb[1]);
                }
            } else {
                ab[0][0] = al as f64;
                ab[1][0] = ar as f64;
            }
            (wl, wr) = (0.0, 0.0);
            for b in 0..nb {
                let use_key = match st.srcs[b] {
                    1 => false,
                    2 => true,
                    _ => trig != TRIG_OWN,
                };
                let d = if nb == 1 {
                    if use_key {
                        keyd
                    } else {
                        own
                    }
                } else if use_key {
                    if made {
                        keyd
                    } else {
                        [kb[0][b] as f32, kb[1][b] as f32]
                    }
                } else {
                    [ob[0][b] as f32, ob[1][b] as f32]
                };
                let place = match st.places[b] {
                    1 => 0,
                    2 => 1,
                    3 => 2,
                    _ => st.stereo,
                };
                let dd = match place {
                    1 => {
                        let m = 0.5 * (d[0] + d[1]);
                        [m, m]
                    }
                    2 => {
                        let s = 0.5 * (d[0] - d[1]);
                        [s, s]
                    }
                    3 => [d[0], d[0]],
                    4 => [d[1], d[1]],
                    5 => [0.5 * (d[0] + d[1]), 0.5 * (d[0] - d[1])],
                    _ => d,
                };
                let g = self.cores[b].tick(&self.shared, &self.bset[b], dd, hit, st.tri);
                let bl = self.look[b][0].tick(ab[0][b] as f32, st.look);
                let br = self.look[b][1].tick(ab[1][b] as f32, st.look);
                let (g0, g1) = (from_db(g[0]), from_db(g[1]));
                let (yl, yr) = match place {
                    0 => (bl * g0, br * g1),
                    1 => {
                        let (m, s) = (0.5 * (bl + br), 0.5 * (bl - br));
                        let m = m * g0;
                        (m + s, m - s)
                    }
                    2 => {
                        let (m, s) = (0.5 * (bl + br), 0.5 * (bl - br));
                        let s = s * g0;
                        (m + s, m - s)
                    }
                    3 => (bl * g0, br),
                    4 => (bl, br * g0),
                    _ => {
                        let (m, s) = (0.5 * (bl + br) * g0, 0.5 * (bl - br) * g1);
                        (m + s, m - s)
                    }
                };
                let gb = bg[b];
                wl += yl * gb;
                wr += yr * gb;
                let ge = if g[0].abs() >= g[1].abs() { g[0] } else { g[1] };
                if ge.abs() > band_min[b].abs() {
                    band_min[b] = ge;
                }
                if ge.abs() > gshow.abs() {
                    gshow = ge;
                }
            }
        }
        if !st.pre {
            (wl, wr) = self.chr.tick(wl, wr);
        }
        if self.r_drift {
            let d = self.drift.tick();
            wl *= d;
            wr *= d;
        }
        let on = self.sm[AUTO_GAIN] >= 0.5 && matches!(st.mode, MODE_COMP | MODE_UP | MODE_TRANS);
        let mk = self.ag.tick([dl, dr], [wl, wr], on, self.sm[GAIN_FREEZE] >= 0.5);
        let wg = makeup * mk * wetg;
        let dg = dryg * (1.0 - mix);
        let mut yl = (dry[0] * dg + wl * wg * mix) * out;
        let mut yr = (dry[1] * dg + wr * wg * mix) * out;
        if st.mode == MODE_TRANS && self.sm[T_GUARD] >= 0.5 {
            yl = clip_guard(yl);
            yr = clip_guard(yr);
        }
        self.gr_avg += (gshow.min(0.0) - self.gr_avg) * self.gr_avg_k;
        (yl, yr, gshow)
    }
}

/// Soft ceiling at 0 dBFS for Transient's clip guard: untouched below −0.9 dBFS.
#[inline]
fn clip_guard(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.9 {
        x
    } else {
        x.signum() * (0.9 + 0.1 * crate::dsp::saturate_tanh((a - 0.9) / 0.1))
    }
}

/// The plain-words meter line under the history ("Squeezing 3 dB on the loudest hits"), from
/// [`Processor::meters`] output. Off the audio thread (it allocates the text).
/// The latency a Grip with values `v` reports at `sr` (the studio's plugin delay compensation
/// reads it without building a device).
pub fn latency_of(v: &[f32; N], sr: f32) -> usize {
    let s = structure_of(v, sr);
    if s.mode == MODE_LEGACY {
        return match s.legacy {
            2 => crate::dsp::gate::latency_samples(v[L_GATE + crate::dsp::gate::idx::LOOK] as f64, sr),
            3 => ((v[L_DEESS + 4].clamp(0.0, 15.0) as f64 / 1000.0) * sr as f64) as usize,
            _ => 0,
        };
    }
    s.look + if s.voice != 0 { oversample::latency_samples(s.factor) } else { 0 }
}

pub fn plain_words(m: &[f32; METERS]) -> String {
    let gr = -m[0];
    let avg = -m[13];
    let mode = m[5] as usize;
    if mode == MODE_LEGACY {
        return format!("Legacy: {:.1} dB of reduction", gr.max(0.0));
    }
    if m[0] > 0.05 {
        return format!("Lifting {:.0} dB", m[0]);
    }
    if gr < 0.3 {
        return "Not touching it".to_string();
    }
    if avg > 0.5 && gr > avg * 2.0 {
        format!("Squeezing {:.0} dB on the loudest hits, {:.1} dB on average", gr, avg)
    } else {
        format!("Squeezing {:.0} dB", gr)
    }
}

impl Processor for Grip {
    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        let _ = table();
        self.sr = sample_rate.max(8000.0);
        self.max_block = max_block.max(1);
        self.sm_k = coef(SMOOTH_MS, self.sr / CTRL as f32);
        self.duck_step = 1.0 / (DUCK_MS * 0.001 * self.sr);
        let look = (MAX_LOOK_MS * 0.001 * self.sr) as usize + 4;
        for b in &mut self.look {
            for l in b {
                l.alloc(look);
            }
        }
        let os = oversample::latency_samples(oversample::MAX_FACTOR) + 8;
        for l in &mut self.dry_line {
            l.alloc(look + os);
        }
        self.deess.prepare(self.sr);
        self.chr.prepare(self.sr);
        self.drift.prepare(self.sr);
        self.ag.prepare(self.sr);
        self.legacy.prepare(self.sr, self.max_block);
        self.legacy.push_all(&self.vals);
        self.hit = Follower::new(Detect::Peak, 0.1, 80.0, self.sr);
        self.gr_avg_k = coef(3000.0, self.sr);
        self.vibe.prepare(self.sr);
        self.sc_set = (0.0, 0.0, 0.0, 0.0);
        self.reset();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        self.run(l, r, None, ctx);
    }

    fn process_keyed(&mut self, l: &mut [f32], r: &mut [f32], key: &[f32], ctx: &ProcessCtx) {
        self.run(l, r, Some(Sidechain { mono: key, l: key, r: key }), ctx);
    }

    fn process_sidechain(&mut self, l: &mut [f32], r: &mut [f32], key: Sidechain<'_>, ctx: &ProcessCtx) {
        self.run(l, r, Some(key), ctx);
    }

    fn set_plugin_param(&mut self, id: u32, normalized: f32) {
        let i = id as usize;
        if i < N && normalized.is_finite() {
            self.vals[i] = from_normalized(&table()[i], normalized.clamp(0.0, 1.0));
            if i >= L_COMP {
                let f = if i >= L_DEESS {
                    3
                } else if i >= L_GATE {
                    2
                } else if i >= L_FET {
                    1
                } else {
                    0
                };
                self.legacy.push(f, &self.vals);
            }
        }
    }

    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        let (changed, back) = kit::swap_values::<N>(&mut self.vals, data);
        if changed {
            kit::sanitize(table(), &mut self.vals[..]);
            self.legacy.push_all(&self.vals);
        }
        back
    }

    fn note_ons(&mut self, offsets: &[u32]) {
        let n = offsets.len().min(MAX_NOTES);
        self.notes[..n].copy_from_slice(&offsets[..n]);
        self.n_notes = n;
    }

    fn reset(&mut self) {
        for c in &mut self.cores {
            c.reset();
        }
        for s in self.split.iter_mut().chain(self.dsplit_own.iter_mut()).chain(self.dsplit_key.iter_mut()) {
            s.reset();
        }
        for d in &mut self.drymatch {
            d.reset();
        }
        for b in self.sc_own.iter_mut().chain(self.sc_key.iter_mut()) {
            b.reset();
        }
        for b in &mut self.look {
            for l in b {
                l.clear();
            }
        }
        for l in &mut self.dry_line {
            l.clear();
        }
        self.deess.reset();
        self.chr.reset();
        self.drift.reset();
        self.ag.reset();
        self.legacy.reset();
        self.hit.reset();
        self.duck = 1.0;
        self.duck_dir = 0;
        self.mute_rest = false;
        self.left = 0;
        self.fresh = true;
        self.n_notes = 0;
        self.note_left = 0;
        self.gr_now = 0.0;
        self.gr_avg = 0.0;
        self.band_gr = [0.0; MAX_BANDS];
        self.st = structure_of(&self.vals, self.sr);
        self.sm = *self.vals;
        self.chr.set(self.st.voice, self.drive_of(), self.st.factor);
        self.xo = [0.0; 5];
        self.set_splits();
    }

    fn latency_samples(&self) -> usize {
        latency_of(&self.vals, self.sr)
    }

    fn tail_samples(&self) -> Option<usize> {
        if self.st.mode == MODE_LEGACY {
            return self.legacy.proc_ref(self.st.legacy).tail_samples();
        }
        // silence in is silence out (after the latency); what must settle is the slowest
        // gain envelope running (7 time constants, under 0.1 dB) and the colour's DC blocker
        let v = &self.vals;
        let m = model(choice(v[MODEL], MODEL_NAMES.len()));
        let slow = match m.release {
            Release::Opto => 12.0,
            Release::Auto => 5.0,
            Release::Crest => 4.0,
            Release::Swell => 1.0,
            Release::Plain => {
                if v[AUTO_REL] >= 0.5 {
                    5.0
                } else {
                    1.0
                }
            }
        };
        let ms = match self.st.mode {
            MODE_UP => v[U_REL],
            MODE_GATE => v[G_REL] * 2.0,
            MODE_DEESS => 60.0,
            MODE_TRANS => 400.0,
            _ => v[REL] * m.release_scale * slow,
        };
        let settle = (7.0 * ms * 0.001).min(30.0) + if self.chr.active() { 0.5 } else { 0.0 };
        Some(self.total_latency() + (settle * self.sr) as usize)
    }

    fn runs_in_silence(&self, keyed: bool) -> bool {
        if self.st.mode == MODE_LEGACY {
            return self.legacy.proc_ref(self.st.legacy).runs_in_silence(keyed);
        }
        keyed || matches!(choice(self.vals[TRIG], TRIGGERS.len()), TRIG_NOTES | TRIG_BEAT)
    }

    fn park(&mut self) {
        self.reset();
    }

    fn gain_reduction_db(&self) -> f32 {
        self.gr_now.min(0.0)
    }

    /// 0: gain now (dB; reduction negative, lift positive); 1: input peak (dBFS); 2: output
    /// peak; 3: detector peak; 4: auto gain (dB); 5: mode; 6: bands running; 7–12: each band's
    /// gain (dB); 13: average reduction (dB, about 3 s); 14: de-ess reduction (dB); 15:
    /// latency (samples).
    fn meters(&self, out: &mut [f32; METERS]) {
        out.fill(0.0);
        out[0] = self.gr_now;
        out[1] = to_db(self.in_peak).max(-120.0);
        out[2] = to_db(self.out_peak).max(-120.0);
        out[3] = to_db(self.det_peak).max(-120.0);
        out[4] = self.ag.db;
        out[5] = self.st.mode as f32;
        out[6] = self.st.nb as f32;
        out[7..13].copy_from_slice(&self.band_gr);
        out[13] = self.gr_avg;
        out[14] = self.deess.gain;
        out[15] = self.total_latency() as f32;
    }
}
