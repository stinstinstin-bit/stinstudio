//! Forge: StinStudio suite plugin (design: `stinstudio-suite/forge.md`). Coded in wave 1.
//!
//! Drive, distortion and multiband dynamics in five modes (Bass, Drive, Squash, Wear, Tape),
//! a Finish strip (squash and clip) in every mode, a phase-matched Mix, Fair A/B loudness
//! matching, a mod bank, Morph between two snapshots, and Classic voices that run the engine's
//! old Saturator, Multiband (OTT) and Patina unchanged.
//!
//! ```text
//! in ─ trim ─ PRE (base rate: Squash, Wear) ─ up N× ─ CORE (Bass, Drive, Tape) ─ Finish ─ mix ─ down ─ Match ─ out ─ Guard
//!        └──── dry (phase-matched: the PRE's own dry, the same up/down, the ADAA stages' linear part) ─┘
//! ```
//!
//! Control runs every [`util::CTRL`] base samples on a grid counted from `reset`, so output never
//! depends on the host's block size (the Classic voices excepted: they run as the old effects
//! do). Every continuous row is smoothed (about 20 ms at control rate, then ramped per sample);
//! a mode switch crossfades two complete paths (30 ms); a shape or stereo change crossfades the
//! band (20 ms); structural changes (Quality, band count, slope, phase mode, lookahead) duck the
//! output for 3 ms, rebuild and come back. Latency is reported for the mode and Quality running
//! (the oversampler's, the ADAA stages', Tape's and Wear's delay centres, Squash's lookahead and
//! linear phase).
//!
//! Values arrive as a whole set through `swap_data` (`Box<[f32; params::N]>`, or a [`MorphB`]
//! for Morph's second snapshot), one row at a time through `set_plugin_param` (row index,
//! normalized), or through [`Forge::set_values`]. Old Saturator / Multiband / Patina parameter
//! blocks still work through `set_params` on a Forge made with [`Forge::classic`].
//!
//! # Plugging in
//!
//! Left for the engine side (not done here):
//! * `FxKind::Forge`, its catalog entry and device registry, `takes_key` true, and a parameter
//!   path wider than `MAX_PARAMS` (the table has [`params::N`] rows: values go through
//!   `swap_data` / `set_plugin_param`, not `ParamBlock`).
//! * Project migration: map old `sat`, `multiband` and `patina` inserts to [`Forge::classic`]
//!   with their parameters in the `sat.*`, `mb.*`, `pat.*` rows ("Unlock full mode" switches
//!   the Voice row to Forge).
//! * Song data: call [`Forge::set_song_key`] with the song key's root, [`Forge::set_note`] /
//!   [`Forge::set_midi`] with the played note and controllers (note-ons through `note_ons`
//!   retrigger Note envelopes), and [`Forge::set_offline`] while rendering (Render quality).
//! * The UI (faces from [`params::FACE`], band pages, the heat view from `meters`), the
//!   presets in the browser ([`presets::PRESETS`]), Lens's spectrum behind the editor.
//! * Wear's Space and Echo (Expanse's Room and Echo cores) and Varispeed (Contour's Time core):
//!   slots reserved in the design, not built here.

pub mod bass;
pub mod drive;
pub mod finish;
pub mod linear;
pub mod modbank;
pub mod params;
pub mod presets;
pub mod shapes;
pub mod squash;
pub mod tape;
pub mod util;
pub mod wear;

#[cfg(test)]
mod tests;

use params::*;
use util::{Ctl, Fade, Line, Ramp, CTRL};

use crate::dsp::multiband::Multiband;
use crate::dsp::patina::Patina;
use crate::dsp::saturator::Saturator;
use crate::dsp::shared::oversample::{self, Downsampler, Frame, Upsampler};
use crate::dsp::shared::shaper::{adaa_eq_taps, AdaaLinear, ADAA_DELAY};
use crate::dsp::suite::kit::{self, choice, from_normalized, Guard, GuardResult};
use crate::model::FxKind;
use crate::processor::{FxData, NoDenormals, ParamBlock, ProcessCtx, Processor, Sidechain, MAX_PARAMS, METERS};

/// Path kinds: the five modes, then the three Classic voices.
pub const K_SAT: usize = 5;
pub const K_OTT: usize = 6;
pub const K_PAT: usize = 7;
const KINDS: usize = 8;

/// Most ADAA stages a path runs in series (Tape's three plus Finish).
const MAX_UNITS: usize = 4;
/// Mode switch crossfade, ms.
const SWITCH_MS: f32 = 30.0;
/// Each half of a structural duck, ms.
const DUCK_MS: f32 = 3.0;
/// Control-rate smoothing of continuous rows, ms.
const SMOOTH_MS: f32 = 20.0;

/// Morph's second snapshot, for `swap_data`.
pub struct MorphB(pub Box<[f32; N]>);

/// Drops Morph's second snapshot ("Clear B"), for `swap_data`.
pub struct MorphClear;

/// The path kind `v` asks for.
pub fn kind_of(v: &[f32; N]) -> usize {
    let mode = choice(v[MODE], MODES.len());
    match mode {
        MODE_DRIVE if choice(v[D_VOICE], 2) == 1 => K_SAT,
        MODE_SQUASH if choice(v[S_VOICE], 2) == 1 => K_OTT,
        MODE_WEAR if choice(v[W_VOICE], 2) == 1 => K_PAT,
        m => m,
    }
}

/// The oversampling factor `v` asks for (live or offline). Eco caps live work at 2×.
pub fn factor_of(v: &[f32; N], offline: bool) -> usize {
    let live = oversample::FACTORS[choice(v[OS], 5)];
    if offline {
        match choice(v[OS_RENDER], 4) {
            0 => live,
            i => [4, 8, 16][i - 1].max(live),
        }
    } else if v[ECO] >= 0.5 {
        live.min(2)
    } else {
        live
    }
}

/// ADAA stages of a mode's core.
fn core_units(kind: usize) -> usize {
    match kind {
        MODE_BASS | MODE_DRIVE => 1,
        MODE_TAPE => tape::Tape::ADAA_UNITS,
        _ => 0,
    }
}

/// Latency of mode `kind` with values `v` at base rate `sr` and factor `f`, base samples
/// (fractional; the reported latency rounds it).
pub fn mode_latency(kind: usize, v: &[f32; N], sr: f32, f: usize) -> f64 {
    let pre = match kind {
        MODE_SQUASH => squash::Squash::latency(v, sr),
        MODE_WEAR => wear::center(sr),
        MODE_TAPE => tape::center(sr),
        _ => 0,
    } as f64;
    let units = if f >= 2 { (core_units(kind) + 1) as f64 } else { 0.0 };
    pre + oversample::latency(f) + units * ADAA_DELAY as f64 / f as f64
}

/// The structure key: what cannot change without a duck.
fn structure(v: &[f32; N], sr: f32, offline: bool) -> [usize; 8] {
    [
        factor_of(v, offline),
        choice(v[D_BANDS], 6),
        choice(v[D_SLOPE], 8),
        choice(v[S_BANDS], 6),
        choice(v[S_SLOPE], 8),
        choice(v[S_PHASE], 3),
        squash::lookahead(v, sr),
        choice(v[B_SLOPE], 8),
    ]
}

/// One path's oversampling shell, dry line, Finish and Match.
#[derive(Default)]
struct Shell {
    up: [Upsampler; 2],
    upd: [Upsampler; 2],
    down: [Downsampler; 2],
    dry_line: [Line; 2],
    dry_lin: [[AdaaLinear; MAX_UNITS]; 2],
    finish: finish::Finish,
    matcher: finish::Match,
    mix: Ramp,
    out: Ramp,
}

impl Shell {
    fn reset(&mut self) {
        for u in self.up.iter_mut().chain(self.upd.iter_mut()) {
            u.reset();
        }
        for d in &mut self.down {
            d.reset();
        }
        for l in &mut self.dry_line {
            l.clear();
        }
        for a in self.dry_lin.iter_mut().flatten() {
            a.reset();
        }
        self.finish.reset();
        self.matcher.reset();
    }
    fn set_factor(&mut self, f: usize) {
        for u in self.up.iter_mut().chain(self.upd.iter_mut()) {
            u.set_factor(f);
        }
        for d in &mut self.down {
            d.set_factor(f);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Duck {
    None,
    /// Gain left, going down.
    Out(f32),
    /// Gain so far, coming back.
    In(f32),
}

pub struct Forge {
    vals: Box<[f32; N]>,
    morph_b: Option<Box<MorphB>>,
    /// Values after Morph, before modulation.
    base: Box<[f32; N]>,
    /// After modulation.
    eff: Box<[f32; N]>,
    /// Smoothed: what the engines read.
    cur: Box<[f32; N]>,
    applied: [usize; 8],
    modbank: modbank::ModBank,
    // engines
    bass: bass::Bass,
    drive: drive::Drive,
    squash: squash::Squash,
    wear: wear::Wear,
    tape: tape::Tape,
    sat: Saturator,
    ott: Multiband,
    pat: Patina,
    hint: Option<usize>,
    pushed: [bool; 3],
    // paths
    shells: [Shell; 2],
    slot_kind: [usize; 2],
    cur_slot: usize,
    fade: Fade,
    fading: bool,
    duck: Duck,
    duck_step: f32,
    trim: Ramp,
    factor: usize,
    taps: [[f32; 3]; 5],
    // chunk buffers
    xin: [[f32; CTRL]; 2],
    raw: [[f32; CTRL]; 2],
    outb: [[[f32; CTRL]; 2]; 2],
    // state
    sr: f32,
    max_block: usize,
    left: usize,
    fresh: bool,
    offline: bool,
    song_root: Option<u8>,
    guard: Guard,
    in_peak: f32,
    key_peak: f32,
}

impl Default for Forge {
    fn default() -> Self {
        Forge::new()
    }
}

impl Forge {
    /// A Forge at its defaults (Bass mode). Builds the table: off the audio thread.
    pub fn new() -> Self {
        let vals = defaults();
        Forge {
            base: vals.clone(),
            eff: vals.clone(),
            cur: vals.clone(),
            vals,
            morph_b: None,
            applied: [0; 8],
            modbank: modbank::ModBank::default(),
            bass: bass::Bass::default(),
            drive: drive::Drive::default(),
            squash: squash::Squash::default(),
            wear: wear::Wear::default(),
            tape: tape::Tape::default(),
            sat: Saturator::default(),
            ott: Multiband::default(),
            pat: Patina::default(),
            hint: None,
            pushed: [false; 3],
            shells: [Shell::default(), Shell::default()],
            slot_kind: [MODE_BASS, MODE_BASS],
            cur_slot: 0,
            fade: Fade::default(),
            fading: false,
            duck: Duck::None,
            duck_step: 0.0,
            trim: Ramp::default(),
            factor: 1,
            taps: [[0.0; 3]; 5],
            xin: [[0.0; CTRL]; 2],
            raw: [[0.0; CTRL]; 2],
            outb: [[[0.0; CTRL]; 2]; 2],
            sr: 48_000.0,
            max_block: 0,
            left: 0,
            fresh: true,
            offline: false,
            song_root: None,
            guard: Guard::default(),
            in_peak: 0.0,
            key_peak: 0.0,
        }
    }

    /// A Forge running one of the engine's old effects unchanged (Classic voice), for projects
    /// that had `kind` on an insert: `Sat`, `Multiband` or `Patina`. Its `set_params` takes that
    /// effect's own parameter block.
    pub fn classic(kind: FxKind) -> Self {
        let mut f = Forge::new();
        let (mode, voice, k) = match kind {
            FxKind::Multiband => (MODE_SQUASH, S_VOICE, K_OTT),
            FxKind::Patina => (MODE_WEAR, W_VOICE, K_PAT),
            _ => (MODE_DRIVE, D_VOICE, K_SAT),
        };
        f.vals[MODE] = mode as f32;
        f.vals[voice] = 1.0;
        f.hint = Some(k);
        // the classic rows hold the catalog's defaults: don't push them over the caller's block
        f.pushed = [true; 3];
        f.slot_kind = [k, k];
        f
    }

    /// The whole value set (one per table row, in table order), clamped to the rows. Copies
    /// only: audio thread safe.
    pub fn set_values(&mut self, v: &[f32]) {
        let n = v.len().min(N);
        self.vals[..n].copy_from_slice(&v[..n]);
        kit::sanitize(table(), &mut self.vals[..]);
        self.pushed = [false; 3];
    }

    /// The values in use (before Morph and modulation).
    pub fn values(&self) -> &[f32; N] {
        &self.vals
    }

    /// The song key's root as a pitch class (0 = C), or `None` when the song has no key.
    pub fn set_song_key(&mut self, root: Option<u8>) {
        self.song_root = root.map(|r| r % 12);
    }

    /// The note being played (MIDI number, may be fractional) and its velocity 0..1; `None`
    /// when no note is held. A new note retriggers Note envelopes.
    pub fn set_note(&mut self, note: Option<f32>, velocity: f32) {
        if note.is_some() && note != self.modbank.midi.note {
            self.modbank.midi.note_on = true;
        }
        self.modbank.midi.note = note;
        self.modbank.midi.velocity = velocity;
    }

    /// A MIDI controller 0..1: mod wheel (`Some(1)`), expression (`Some(11)`), channel
    /// aftertouch (`None`).
    pub fn set_midi(&mut self, cc: Option<u8>, value: f32) {
        match cc {
            Some(1) => self.modbank.midi.mod_wheel = value,
            Some(11) => self.modbank.midi.expression = value,
            None => self.modbank.midi.aftertouch = value,
            _ => {}
        }
    }

    /// Rendering offline: Render quality applies (ducks once if it changes the factor).
    pub fn set_offline(&mut self, offline: bool) {
        self.offline = offline;
    }

    /// The path kind running now (a mode, or [`K_SAT`], [`K_OTT`], [`K_PAT`]).
    pub fn kind(&self) -> usize {
        self.slot_kind[self.cur_slot]
    }

    fn engine_sr(&self, kind: usize) -> f32 {
        if matches!(kind, MODE_BASS | MODE_DRIVE | MODE_TAPE) {
            self.sr * self.factor as f32
        } else {
            self.sr
        }
    }

    fn reset_kind(&mut self, kind: usize) {
        match kind {
            MODE_BASS => self.bass.reset(),
            MODE_DRIVE => self.drive.reset(),
            MODE_SQUASH => self.squash.reset(),
            MODE_WEAR => self.wear.reset(),
            MODE_TAPE => self.tape.reset(),
            K_SAT => self.sat.reset(),
            K_OTT => self.ott.reset(),
            _ => self.pat.reset(),
        }
    }

    fn classic_proc(&mut self, kind: usize) -> &mut dyn Processor {
        match kind {
            K_SAT => &mut self.sat,
            K_OTT => &mut self.ott,
            _ => &mut self.pat,
        }
    }

    /// Hands the Classic rows to the old effects when they changed.
    fn push_classic(&mut self) {
        let rows = [(C_SAT, C_SAT_N), (C_MB, C_MB_N), (C_PAT, C_PAT_N)];
        for (i, (first, n)) in rows.into_iter().enumerate() {
            if self.pushed[i] {
                continue;
            }
            let mut b = ParamBlock::default();
            let n = n.min(MAX_PARAMS);
            b.values[..n].copy_from_slice(&self.vals[first..first + n]);
            match i {
                0 => self.sat.set_params(&b),
                1 => self.ott.set_params(&b),
                _ => self.pat.set_params(&b),
            }
            self.pushed[i] = true;
        }
    }

    /// One control block, at `off` samples into the host block.
    fn control(&mut self, ctx: &ProcessCtx, off: usize) {
        let sr = self.sr;
        let beat = ctx.beat + off as f64 / sr as f64 * ctx.bpm / 60.0;
        let cont = continuous();
        // Morph
        match (&self.morph_b, self.vals[MORPH_ON] >= 0.5) {
            (Some(b), true) => {
                let t = self.vals[MORPH] * 0.01;
                for i in 0..N {
                    self.base[i] = if cont[i] {
                        self.vals[i] + (b.0[i] - self.vals[i]) * t
                    } else if t < 0.5 {
                        self.vals[i]
                    } else {
                        b.0[i]
                    };
                }
                self.base[MORPH] = self.vals[MORPH];
                self.base[MORPH_ON] = 1.0;
            }
            _ => self.base.copy_from_slice(&self.vals[..]),
        }
        // modulation
        self.modbank.update(&self.base, sr, CTRL, ctx.bpm, beat, ctx.playing, self.in_peak, self.key_peak);
        self.eff.copy_from_slice(&self.base[..]);
        if self.modbank.any {
            self.modbank.apply(&self.base, &mut self.eff, table(), dest_rows());
        }
        // ducks around structural changes
        let want = structure(&self.eff, sr, self.offline);
        let mut bottom = false;
        match self.duck {
            Duck::None if !self.fresh && want != self.applied => self.duck = Duck::Out(1.0),
            Duck::Out(g) if g <= 0.0 => bottom = true,
            _ => {}
        }
        let frozen = matches!(self.duck, Duck::Out(_)) && !bottom;
        // smoothing
        if self.fresh || bottom {
            self.cur.copy_from_slice(&self.eff[..]);
        } else if !frozen {
            let k = 1.0 - (-(CTRL as f32) / (SMOOTH_MS * 0.001 * sr)).exp();
            for i in 0..N {
                let t = self.eff[i];
                let c = &mut self.cur[i];
                if cont[i] {
                    *c += (t - *c) * k;
                    if (t - *c).abs() <= 1e-6 * (1.0 + t.abs()) {
                        *c = t;
                    }
                } else {
                    *c = t;
                }
            }
        }
        if self.fresh || bottom {
            self.applied = want;
            if want[0] != self.factor || self.fresh {
                self.factor = want[0];
                for s in &mut self.shells {
                    s.set_factor(want[0]);
                }
            }
            if bottom {
                for s in 0..2 {
                    self.shells[s].reset();
                    let k = self.slot_kind[s];
                    self.reset_kind(k);
                }
                self.duck = Duck::In(0.0);
            }
        }
        // mode switches: crossfade two whole paths
        let k = kind_of(&self.cur);
        if self.fresh {
            self.slot_kind = [k, k];
            self.fading = false;
        } else if k != self.slot_kind[self.cur_slot] {
            let other = 1 - self.cur_slot;
            if self.fading && self.slot_kind[other] == k {
                // back to where the fade came from: reverse it
                self.fade.w = 1.0 - self.fade.w;
            } else {
                if self.fading && self.fade.w < 0.5 {
                    // a third kind mid-fade: the quieter path gives way
                    self.cur_slot = other;
                    self.fade.w = 1.0 - self.fade.w;
                }
                let other = 1 - self.cur_slot;
                self.slot_kind[other] = k;
                self.shells[other].reset();
                self.reset_kind(k);
                let w = if self.fading { 1.0 - self.fade.w } else { 0.0 };
                self.fade.start(SWITCH_MS, sr);
                self.fade.w = w;
            }
            self.cur_slot = 1 - self.cur_slot;
            self.fading = true;
        }
        // engines and shells of the running paths
        let trim = util::db(self.cur[IN]);
        if self.fresh {
            self.trim.snap(trim);
        } else {
            self.trim.set(trim, CTRL);
        }
        let f = self.factor;
        let taps = self.taps[oversample::stages(f)];
        for s in 0..2 {
            if s != self.cur_slot && !self.fading {
                continue;
            }
            let kind = self.slot_kind[s];
            if kind >= K_SAT {
                continue;
            }
            let fresh_slot = self.fresh || bottom;
            let esr = self.engine_sr(kind);
            let os = esr > sr;
            let ctl = Ctl {
                v: &self.cur,
                sr: esr,
                factor: if os { f } else { 1 },
                adaa: f >= 2,
                n: if os { CTRL * f } else { CTRL },
                bpm: ctx.bpm,
                beat,
                playing: ctx.playing,
                song_root: self.song_root,
                note: self.modbank.midi.note,
            };
            match kind {
                MODE_BASS => self.bass.control(&ctl, self.key_peak),
                MODE_DRIVE => self.drive.control(&ctl),
                MODE_SQUASH => self.squash.control(&ctl),
                MODE_WEAR => self.wear.control(&ctl),
                _ => self.tape.control(&ctl),
            }
            let fctl = Ctl { sr: sr * f as f32, factor: f, n: CTRL * f, ..ctl };
            let sh = &mut self.shells[s];
            sh.finish.control(&fctl, sr, taps);
            sh.matcher.control(self.cur[FIN_MATCH] >= 0.5, sr, CTRL, fresh_slot);
            let mix = self.cur[MIX] * 0.01;
            let out = util::db(self.cur[OUT]);
            if fresh_slot {
                sh.mix.snap(mix);
                sh.out.snap(out);
            } else {
                sh.mix.set(mix, CTRL);
                sh.out.set(out, CTRL);
            }
        }
        self.fresh = false;
    }

    /// Runs path `s` over the chunk in `xin` / `raw` into `outb[s]`.
    fn run_slot(&mut self, s: usize, n: usize, key: &[f32], ctx: &ProcessCtx) {
        let kind = self.slot_kind[s];
        if kind >= K_SAT {
            let mut ol = self.raw[0];
            let mut or = self.raw[1];
            self.classic_proc(kind).process(&mut ol[..n], &mut or[..n], ctx);
            self.outb[s] = [ol, or];
            return;
        }
        let f = self.factor;
        let adaa = f >= 2;
        let units = if adaa { core_units(kind) + 1 } else { 0 };
        let os_delay = if kind == MODE_TAPE { tape::center(self.sr) * f } else { 0 };
        let taps = self.taps[oversample::stages(f)];
        let pre = matches!(kind, MODE_SQUASH | MODE_WEAR);
        let mut fl: Frame = [0.0; 16];
        let mut fr: Frame = [0.0; 16];
        let mut gl: Frame = [0.0; 16];
        let mut gr: Frame = [0.0; 16];
        let mut ol: Frame = [0.0; 16];
        let mut or: Frame = [0.0; 16];
        for i in 0..n {
            let (xl, xr) = (self.xin[0][i], self.xin[1][i]);
            let (pl, pr, dl, dr) = match kind {
                MODE_SQUASH => self.squash.tick(xl, xr, key.get(i).copied().unwrap_or(0.0)),
                MODE_WEAR => self.wear.tick(xl, xr),
                _ => (xl, xr, xl, xr),
            };
            let sh = &mut self.shells[s];
            sh.up[0].process(pl, &mut fl);
            sh.up[1].process(pr, &mut fr);
            if pre {
                sh.upd[0].process(dl, &mut gl);
                sh.upd[1].process(dr, &mut gr);
            } else {
                gl = fl;
                gr = fr;
            }
            let mix = sh.mix.next();
            let mut peak = 0.0f32;
            for j in 0..f {
                let (wl, wr) = match kind {
                    MODE_BASS => self.bass.tick(fl[j], fr[j], adaa),
                    MODE_DRIVE => self.drive.tick(fl[j], fr[j], adaa),
                    MODE_TAPE => self.tape.tick(fl[j], fr[j], adaa),
                    _ => (fl[j], fr[j]),
                };
                let sh = &mut self.shells[s];
                peak = peak.max(wl.abs()).max(wr.abs());
                let (wl, wr) = sh.finish.tick(wl, wr, adaa);
                let mut d = [gl[j], gr[j]];
                for ch in 0..2 {
                    if os_delay > 0 {
                        sh.dry_line[ch].push(d[ch]);
                        d[ch] = sh.dry_line[ch].at(os_delay);
                    }
                    for u in 0..units {
                        d[ch] = sh.dry_lin[ch][u].tick(&taps, d[ch]);
                    }
                }
                ol[j] = d[0] + mix * (wl - d[0]);
                or[j] = d[1] + mix * (wr - d[1]);
            }
            let sh = &mut self.shells[s];
            sh.finish.detect(peak);
            let mut yl = sh.down[0].process(&ol);
            let mut yr = sh.down[1].process(&or);
            let xp = 0.5 * (self.raw[0][i] * self.raw[0][i] + self.raw[1][i] * self.raw[1][i]);
            let yp = 0.5 * (yl * yl + yr * yr);
            let g = sh.matcher.tick(xp, yp) * sh.out.next();
            yl *= g;
            yr *= g;
            if sh.finish.clipping() {
                let c = sh.finish.ceiling();
                yl = yl.clamp(-c, c);
                yr = yr.clamp(-c, c);
            }
            self.outb[s][0][i] = yl;
            self.outb[s][1][i] = yr;
        }
    }

    fn run(&mut self, l: &mut [f32], r: &mut [f32], key: Option<&[f32]>, ctx: &ProcessCtx) {
        let _nd = NoDenormals::new();
        let n = l.len().min(r.len());
        if self.max_block == 0 {
            // not prepared: pass through
            return;
        }
        if !self.pushed.iter().all(|p| *p) {
            self.push_classic();
        }
        // a Classic voice on its own runs the old effect on the host's block, unchanged
        let k = self.slot_kind[self.cur_slot];
        if k >= K_SAT && !self.fading && self.duck == Duck::None && kind_of(&self.vals) == k {
            // the bookkeeping still runs once a block (smoothed rows, structure, the first
            // block's snap), so a later switch away from the voice starts from where it is
            self.control(ctx, 0);
            self.classic_proc(k).process(&mut l[..n], &mut r[..n], ctx);
            self.left = 0;
            if self.guard.process(&mut l[..n], &mut r[..n]) == GuardResult::Fault {
                self.reset();
            }
            return;
        }
        let mut i0 = 0;
        while i0 < n {
            if self.left == 0 {
                self.control(ctx, i0);
                self.left = CTRL;
                self.in_peak = 0.0;
                self.key_peak = 0.0;
            }
            let i1 = (i0 + self.left).min(n);
            let m = i1 - i0;
            self.left -= m;
            let mut kz = [0.0f32; CTRL];
            if let Some(k) = key {
                for (d, s) in kz[..m].iter_mut().zip(&k[i0..i1]) {
                    *d = *s;
                    self.key_peak = self.key_peak.max(s.abs());
                }
            }
            for i in 0..m {
                let (a, b) = (l[i0 + i], r[i0 + i]);
                self.raw[0][i] = a;
                self.raw[1][i] = b;
                self.in_peak = self.in_peak.max(a.abs()).max(b.abs());
                let t = self.trim.next();
                self.xin[0][i] = a * t;
                self.xin[1][i] = b * t;
            }
            let chunk_ctx = ProcessCtx { beat: ctx.beat + i0 as f64 / self.sr as f64 * ctx.bpm / 60.0, ..*ctx };
            let cur = self.cur_slot;
            self.run_slot(cur, m, &kz[..m], &chunk_ctx);
            if self.fading {
                self.run_slot(1 - cur, m, &kz[..m], &chunk_ctx);
            }
            for i in 0..m {
                let mut yl = self.outb[cur][0][i];
                let mut yr = self.outb[cur][1][i];
                if self.fading {
                    // equal power
                    let w = self.fade.next() * std::f32::consts::FRAC_PI_2;
                    let (a, b) = (w.sin(), w.cos());
                    yl = a * yl + b * self.outb[1 - cur][0][i];
                    yr = a * yr + b * self.outb[1 - cur][1][i];
                }
                let g = match &mut self.duck {
                    Duck::None => 1.0,
                    Duck::Out(g) => {
                        *g = (*g - self.duck_step).max(0.0);
                        0.5 - 0.5 * (std::f32::consts::PI * *g).cos()
                    }
                    Duck::In(g) => {
                        *g = (*g + self.duck_step).min(1.0);
                        0.5 - 0.5 * (std::f32::consts::PI * *g).cos()
                    }
                };
                l[i0 + i] = yl * g;
                r[i0 + i] = yr * g;
            }
            if let Duck::In(g) = self.duck {
                if g >= 1.0 {
                    self.duck = Duck::None;
                }
            }
            if self.fading && self.fade.done() {
                self.fading = false;
                let old = 1 - self.cur_slot;
                self.slot_kind[old] = self.slot_kind[self.cur_slot];
            }
            i0 = i1;
        }
        if self.guard.process(&mut l[..n], &mut r[..n]) == GuardResult::Fault {
            self.reset();
        }
    }
}

impl Processor for Forge {
    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        let _ = (table(), continuous(), dest_rows());
        self.sr = sample_rate.max(8000.0);
        self.max_block = max_block.max(1);
        for (i, f) in oversample::FACTORS.iter().enumerate() {
            self.taps[i] = adaa_eq_taps(self.sr * *f as f32);
        }
        self.bass.prepare(self.sr);
        self.drive.prepare(self.sr);
        self.squash.prepare(self.sr);
        self.wear.prepare(self.sr);
        self.tape.prepare(self.sr);
        self.sat.prepare(self.sr, max_block);
        self.ott.prepare(self.sr, max_block);
        self.pat.prepare(self.sr, max_block);
        let len = tape::center(self.sr) * oversample::MAX_FACTOR + 8;
        for s in &mut self.shells {
            for l in &mut s.dry_line {
                l.alloc(len);
            }
        }
        self.duck_step = 1.0 / (DUCK_MS * 0.001 * self.sr);
        self.reset();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        self.run(l, r, None, ctx);
    }

    fn process_keyed(&mut self, l: &mut [f32], r: &mut [f32], key: &[f32], ctx: &ProcessCtx) {
        self.run(l, r, Some(key), ctx);
    }

    fn process_sidechain(&mut self, l: &mut [f32], r: &mut [f32], key: Sidechain<'_>, ctx: &ProcessCtx) {
        self.run(l, r, Some(key.mono), ctx);
    }

    fn set_params(&mut self, p: &ParamBlock) {
        match self.hint.unwrap_or(self.slot_kind[self.cur_slot]) {
            K_SAT => self.sat.set_params(p),
            K_OTT => self.ott.set_params(p),
            K_PAT => self.pat.set_params(p),
            _ => {}
        }
    }

    fn set_plugin_param(&mut self, id: u32, normalized: f32) {
        let i = id as usize;
        if i < N && normalized.is_finite() {
            self.vals[i] = from_normalized(&table()[i], normalized.clamp(0.0, 1.0));
            if i >= C_SAT {
                self.pushed = [false; 3];
            }
        }
    }

    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        let (changed, back) = kit::swap_values::<N>(&mut self.vals, data);
        if changed {
            kit::sanitize(table(), &mut self.vals[..]);
            self.pushed = [false; 3];
            return back;
        }
        match back?.downcast::<MorphB>() {
            Ok(mut b) => {
                kit::sanitize(table(), &mut b.0[..]);
                // the old snapshot goes back in its own box (no allocation here)
                self.morph_b.replace(b).map(|o| o as FxData)
            }
            Err(d) => match d.downcast::<kit::SongData>() {
                Ok(s) => {
                    self.set_song_key(s.key);
                    Some(s)
                }
                Err(d) => match d.downcast::<MorphClear>() {
                    // the old snapshot goes back to be dropped off the audio thread
                    Ok(_) => self.morph_b.take().map(|o| o as FxData),
                    Err(d) => Some(d),
                },
            },
        }
    }

    fn note_ons(&mut self, offsets: &[u32]) {
        if !offsets.is_empty() {
            self.modbank.midi.note_on = true;
        }
    }

    fn midi_ctl(&mut self, cc: Option<u8>, value: f32) {
        self.set_midi(cc, value);
    }

    fn note_events(&mut self, ev: &[(u32, u8, f32)]) {
        // the held note for Note follow, the Note and Velocity sources and Note envelopes
        for &(_, key, vel) in ev {
            if vel > 0.0 {
                self.set_note(Some(f32::from(key)), vel);
            } else if self.modbank.midi.note == Some(f32::from(key)) {
                self.set_note(None, 0.0);
            }
        }
    }

    fn reset(&mut self) {
        for s in &mut self.shells {
            s.reset();
        }
        for k in 0..KINDS {
            self.reset_kind(k);
        }
        self.modbank.reset();
        self.duck = Duck::None;
        self.fading = false;
        self.fade.finish();
        self.left = 0;
        self.fresh = true;
        self.in_peak = 0.0;
        self.key_peak = 0.0;
        let k = kind_of(&self.vals);
        self.slot_kind = [k, k];
        self.cur_slot = 0;
        self.factor = factor_of(&self.vals, self.offline);
        for s in &mut self.shells {
            s.set_factor(self.factor);
        }
    }

    fn latency_samples(&self) -> usize {
        let k = kind_of(&self.vals);
        match k {
            K_SAT => self.sat.latency_samples(),
            K_OTT => self.ott.latency_samples(),
            K_PAT => self.pat.latency_samples(),
            _ => mode_latency(k, &self.vals, self.sr, factor_of(&self.vals, self.offline)).round() as usize,
        }
    }

    fn tail_samples(&self) -> Option<usize> {
        match self.slot_kind[self.cur_slot] {
            K_SAT => self.sat.tail_samples(),
            K_OTT => self.ott.tail_samples(),
            K_PAT => self.pat.tail_samples(),
            _ => {
                if self.wear.noisy() || self.tape.hissing() {
                    return None;
                }
                // feedback, the comb and the slowest releases settle within 20 s
                Some(self.latency_samples() + (TAIL_S * self.sr) as usize)
            }
        }
    }

    fn park(&mut self) {
        self.reset();
    }

    fn gain_reduction_db(&self) -> f32 {
        match self.slot_kind[self.cur_slot] {
            MODE_SQUASH => self.squash.reduction_db,
            MODE_BASS => self.bass.ducked_db.min(0.0),
            K_OTT => self.ott.gain_reduction_db(),
            _ => self.shells[self.cur_slot].finish.gain_db().min(0.0),
        }
    }

    /// 0–5: drive per Drive band (dB, the heat view); 6: Squash reduction (dB); 7: Kick Room
    /// duck (dB); 8: Throat comb pitch (Hz); 9: Match gain (dB); 10: Finish squash gain (dB);
    /// 11: path kind; 12: oversampling factor; 13–18: Wear module amounts (0..1).
    fn meters(&self, out: &mut [f32; METERS]) {
        out.fill(0.0);
        self.drive.heat(&mut out[0..6]);
        out[6] = self.squash.reduction_db;
        out[7] = self.bass.ducked_db;
        out[8] = self.bass.comb_hz();
        let sh = &self.shells[self.cur_slot];
        out[9] = sh.matcher.gain_db();
        out[10] = sh.finish.gain_db();
        out[11] = self.slot_kind[self.cur_slot] as f32;
        out[12] = self.factor as f32;
        out[13..19].copy_from_slice(&self.wear.amounts);
    }
}

/// Seconds Forge's own modes need to settle after the input stops (beyond the latency).
pub const TAIL_S: f32 = 20.0;
