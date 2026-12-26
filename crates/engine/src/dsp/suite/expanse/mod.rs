//! Expanse: every reverb and delay job in one device (design: `stinstudio-suite/expanse.md`).
//!
//! ```text
//! in ─┬──────────────────────────── dry (delayed by Reverse Live's look-ahead) ────────────────┬─ mix ─ guard ─ out
//!     └─ input (cuts, drive) ─ throw ─ pre-delay ─┬─ Space ──┐                                 │
//!                                                 ├─ Room ───┤ (the old mode rings out while   │
//!                                                 ├─ Echo ───┤  the new one fades in)          │
//!                                                 ├─ Convolve┤                                 │
//!                    (no pre-delay) ──────────────┴─ Reverse ┴─ wet out (cuts, M/S EQ, thick, ┘
//!                                                     width, bass mono) ─ duck ─ tail gate ─ drop
//! ```
//!
//! **Modes** (row `mode`): **Space** (`space.rs`: 16 shapes, two tanks, taps, shimmer,
//! key-tuned tail, pump), **Room** (`room.rs`: 9 algorithms, 3 eras, Decay EQ; the old engine
//! Reverb as "Classic v2"), **Echo** (`echo.rs`: 5 layouts, 12 voicings, groove, 6 loop
//! filters; the old engine Delay as "Classic"), **Reverse** (`reverse.rs`: Live with
//! look-ahead and Backwards), **Convolve** (`convolve.rs`: zero-latency partitioned convolution
//! of the factory impulse responses in `irs.rs` or the user's file; kernels built off the audio
//! thread and handed over as an [`IrPack`] through `swap_data`).
//!
//! **Shared strip** (`strip.rs`): input cuts and drive, pre-delay (ms or synced), Freeze (Hold
//! or Add, with fade), Duck (dry, key via [`Processor::process_sidechain`], or a synced curve;
//! full band or lows), tail gate, wet-out chain, Throw, Clear / Freeze / Duck at the song's
//! drop, mix lock for presets, Eco quality. **Mod bank** (`modbank.rs`): 4 LFOs, 2 followers,
//! 2 envelopes, XY, 4 macros, 50 routes onto 44 targets.
//!
//! **How it runs**: the block is cut into chunks of [`CTL`] frames on the absolute frame count;
//! at each chunk start the mod bank steps, values are smoothed (20 ms) and every live engine
//! gets its controls. So the output does not depend on the host block size (the same samples
//! for any split; the compat voices, which take whole host blocks, aside). Choice changes
//! inside a mode (shape, algorithm, layout, voicing, slopes …) dip the wet 25 ms down, switch
//! and come back up; a mode change hands the input to the new engine over 50 ms while the old
//! one rings out (to its −90 dB time or 2 s at most, then fades over 300 ms and parks). Every engine's memory is
//! allocated in `prepare` (sized for the sample rate; 192 kHz included); `process` never
//! allocates, locks or waits. Feedback paths pass soft limiters; the output passes
//! [`kit::Guard`]. Parking an engine and Clear at the drop zero its lines at once (a memset of
//! a few MB on the audio thread).
//!
//! **Latency**: 0, except Reverse Live: the swell length (≤ 1 bar), reported by
//! `latency_samples` (it follows LENGTH and tempo; the dry crossfades to the new delay).
//! **Tail**: the longest live engine's −90 dB time plus pre-delay and look-ahead; `None` while
//! frozen, at ∞ feedback or with shimmer above 60 %.
//!
//! # Plugging in
//!
//! What the studio has to add (none of it is sound code):
//! - **Catalog and registry**: `FxKind::Expanse` (in `takes_key` for the keyed duck), the
//!   factory constructor, presets from [`presets::PRESETS`], values through `swap_data` (the
//!   table is [`params::PARAMS`], [`params::SLOTS`] values) or `MAX_PARAMS` 96 for the face.
//! - **UI**: the panel ([`params::FACES`] lists each mode's 8 face controls in doc order,
//!   [`params::tooltip`] their words), deep pages, the 16-tap ruler, the XY pad, the rings.
//! - **Project migration**: a saved `FxKind::Reverb` becomes Expanse Room "Classic v2" and a
//!   `FxKind::Delay` Echo "Classic", their parameter blocks handed over unchanged
//!   ([`Expanse::set_classic_reverb`], [`Expanse::set_classic_delay`]).
//! - **Song data**: the drop's beat into `song_drop` (beat + 1; Build's `SONG_DROP` convention),
//!   the key and scale into `song_key` / `song_scale`, once `ProcessCtx` carries markers and
//!   the key (for now they are rows any caller can set); the tempo before `prepare`
//!   ([`Expanse::set_tempo`]) so Reverse's first kernel matches it.
//! - **Reverse Render** (written to the timeline before the clip): needs a timeline-write op.
//! - **Convolve**: the studio builds each kernel off the audio thread ([`convolve::request`],
//!   [`convolve::build`]) when its rows change, the user's file being a project source
//!   (`conv.file` holds its id). Left for later: Match to Room, Capture to IR.
//! - **Throw**: the Throw toggle is a row; writing it as automation from a pad is the studio's.
//! - **Mod bank**: MIDI CC as a source and drawn LFO curves need the studio's MIDI routing and
//!   curve editor; the bank is Expanse's private copy until the suite dedupes it.
//! - **Mix lock** applies when a preset arrives through `swap_data`; the browser builds preset
//!   sets with [`kit::preset_values`].
//! - **CPU bench** (`STIN_BENCH=1`) and the Lens spectrum hook.

pub mod compat;
pub mod convolve;
pub mod echo;
pub mod irs;
pub mod modbank;
pub mod params;
pub mod presets;
pub mod reverse;
pub mod room;
pub mod space;
pub mod strip;

#[cfg(test)]
mod tests;

use crate::processor::{FxData, NoDenormals, ParamBlock, ProcessCtx, Processor, Sidechain, METERS};

use super::super::shared::delayline::DelayLine;
use super::kit::{self, choice, from_normalized, sanitize, sanitize_one, Guard, Smooth};
use compat::{ClassicDelay, ClassicReverb};
use convolve::{Convolve, IrPack};
use echo::Echo;
use modbank::{ModBank, Sense};
use params::{
    idx, sync_beats, MODES, MODE_CONVOLVE, MODE_ECHO, MODE_REVERSE, MODE_ROOM, MODE_SPACE, PARAMS, ROOM_CLASSIC, SLOTS, VOICE_CLASSIC,
};
use reverse::Reverse;
use room::Room;
use space::Space;
use strip::{Ducker, Input, TailGate, WetOut};

/// How many modes (engines) there are.
const NM: usize = MODES.len();

/// Control period (frames): mod bank, smoothing and engine controls run every `CTL` frames.
pub const CTL: usize = 32;
/// Control-rate smoothing of every continuous row (ms).
const SMOOTH_MS: f32 = 20.0;
/// Choice changes inside a mode: wet down, switch, up (s each way).
const DIP_S: f32 = 0.025;
/// Mode change: the new engine's input fades in, the old one's fades out (s).
const HANDOVER_S: f32 = 0.05;
/// The old mode rings at most this long (s), then fades out over `PARK_FADE_S` and parks.
pub const RING_MAX_S: f32 = 2.0;
const PARK_FADE_S: f32 = 0.3;
/// Compat voice in/out crossfade (s).
const COMPAT_XF_S: f32 = 0.025;
/// Longest pre-delay (s).
const MAX_PRE_S: f32 = 2.0;
/// Drop: the wet cuts over this (s), and comes back over `DROP_UP_S`.
const DROP_CUT_S: f32 = 0.003;
const DROP_UP_S: f32 = 0.01;
/// Duck at the drop: how far down (dB).
const DROP_DUCK_DB: f32 = 24.0;
/// Look-ahead change: the dry crossfades over this (s).
const DRY_XF_S: f32 = 0.04;

/// What every engine gets with its controls.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ctl {
    pub bpm: f64,
    pub eco: bool,
    pub freeze: bool,
    pub freeze_add: bool,
    pub freeze_fade_s: f32,
    /// Choice rows may change now (the wet is dipped, or nothing is heard yet).
    pub discrete_ok: bool,
    /// Jump to the new values, no glides (prepare, or a silent engine taking over).
    pub snap: bool,
}

struct Engines {
    space: Space,
    room: Room,
    echo: Echo,
    rev: Reverse,
    conv: Convolve,
}

impl Engines {
    fn control(&mut self, m: usize, v: &[f32; SLOTS], cx: &Ctl) {
        match m {
            MODE_SPACE => self.space.control(v, cx),
            MODE_ROOM => self.room.control(v, cx),
            MODE_ECHO => self.echo.control(v, cx),
            MODE_CONVOLVE => self.conv.control(v, cx),
            _ => self.rev.control(v, cx),
        }
    }

    #[inline]
    fn tick(&mut self, m: usize, xl: f32, xr: f32, beat: f64) -> (f32, f32) {
        match m {
            MODE_SPACE => self.space.tick(xl, xr, beat),
            MODE_ROOM => self.room.tick(xl, xr),
            MODE_ECHO => self.echo.tick(xl, xr),
            MODE_CONVOLVE => self.conv.tick(xl, xr),
            _ => self.rev.tick(xl, xr),
        }
    }

    fn clear(&mut self, m: usize) {
        match m {
            MODE_SPACE => self.space.clear(),
            MODE_ROOM => self.room.clear(),
            MODE_ECHO => self.echo.clear(),
            MODE_CONVOLVE => self.conv.clear(),
            _ => self.rev.clear(),
        }
    }

    fn tail_s(&self, m: usize) -> Option<f32> {
        match m {
            MODE_SPACE => self.space.tail_s(),
            MODE_ROOM => self.room.tail_s(),
            MODE_ECHO => self.echo.tail_s(),
            MODE_CONVOLVE => Some(self.conv.tail_s()),
            _ => Some(self.rev.tail_s()),
        }
    }
}

/// One engine's place in the hand-over.
#[derive(Clone, Copy, Debug, Default)]
struct Slot {
    live: bool,
    inp: f32,
    inp_tgt: f32,
    out: f32,
    out_tgt: f32,
    ring: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dip {
    Idle,
    Down,
    Up,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum DropState {
    Idle,
    /// Cut the wet, clear the engines, hold it off until the beat.
    Clear {
        until: f64,
        cleared: bool,
    },
    Freeze {
        until: f64,
    },
    Duck {
        until: f64,
    },
}

/// Which compat voice runs: 0 none, 1 Classic v2 reverb, 2 Classic delay.
fn compat_kind(v: &[f32; SLOTS]) -> u8 {
    match choice(v[idx::MODE], NM) {
        MODE_ROOM if choice(v[idx::ROOM_ALGO], params::ROOMS.len()) == ROOM_CLASSIC => 1,
        MODE_ECHO if choice(v[idx::ECHO_VOICE], params::VOICES.len()) == VOICE_CLASSIC => 2,
        _ => 0,
    }
}

/// Which mode a row belongs to (`None` = the shared strip), by its id's prefix.
fn row_owner(i: usize) -> Option<usize> {
    let id = PARAMS[i].id;
    if id.starts_with("space.") {
        Some(MODE_SPACE)
    } else if id.starts_with("room.") {
        Some(MODE_ROOM)
    } else if id.starts_with("echo.") {
        Some(MODE_ECHO)
    } else if id.starts_with("rev.") {
        Some(MODE_REVERSE)
    } else if id.starts_with("conv.") {
        Some(MODE_CONVOLVE)
    } else {
        None
    }
}

/// Choice rows whose change dips the wet (structure changes inside a mode); the rest glide or
/// are handled by their own stage.
fn dips(i: usize) -> bool {
    if PARAMS[i].options.is_none() || i >= idx::LFO1_SHAPE {
        // continuous rows glide; the mod bank's choices (shapes, syncs, routes) are its own
        return false;
    }
    let skip = [
        idx::MODE,
        idx::FREEZE,
        idx::FREEZE_MODE,
        idx::MIX_LOCK,
        idx::THROW_MODE,
        idx::THROW,
        idx::AT_DROP,
        idx::GATE,
        idx::MONO,
        idx::DUCK_SRC,
        idx::DUCK_BAND,
        idx::DUCK_CURVE,
        idx::DUCK_RATE,
        idx::PRE_SYNC,
        idx::ECHO_TAP_DIV,
        idx::ECHO_SYNC,
        idx::SPACE_SYNC,
        idx::REV_LENGTH,
        idx::REV_STUTTER_DIV,
        idx::ROOM_DECAY_UNIT,
    ];
    !skip.contains(&i)
}

pub struct Expanse {
    sr: f32,
    max_block: usize,
    v: Box<[f32; SLOTS]>,
    eff: Box<[f32; SLOTS]>,
    sm: Box<[f32; SLOTS]>,
    applied: Box<[f32; SLOTS]>,
    view: Box<[f32; SLOTS]>,
    last_view: Box<[f32; SLOTS]>,
    dip_rows: Box<[bool; SLOTS]>,
    owner: Box<[Option<usize>; SLOTS]>,
    eng: Option<Box<Engines>>,
    slots: [Slot; NM],
    mode: usize,
    frames: u64,
    first: bool,
    /// The engines start again after a compat voice: their input fades in.
    fade_in: bool,
    k_ctl: f32,
    bpm: f64,
    hstep: f32,
    pstep: f32,
    // strip
    input: Input,
    wet_out: WetOut,
    ducker: Ducker,
    gate: TailGate,
    pre: [DelayLine; 2],
    pre_cur: f32,
    pre_tgt: f32,
    k_pre: f32,
    dry: [DelayLine; 2],
    dry_cur: usize,
    dry_next: usize,
    dry_xf: f32,
    dry_step: f32,
    lat: usize,
    mix: Smooth,
    width: Smooth,
    throw_g: f32,
    throw_tgt: f32,
    k_throw: f32,
    frozen: bool,
    // dip
    dip: Dip,
    dip_g: f32,
    dip_step: f32,
    // drop
    drop: DropState,
    drop_fired: f64,
    drop_g: f32,
    drop_duck: f32,
    k_duck_down: f32,
    k_duck_up: f32,
    // mod bank
    bank: ModBank,
    sense: Sense,
    note: bool,
    // compat
    rev_c: Box<ClassicReverb>,
    del_c: Box<ClassicDelay>,
    cmp_cur: u8,
    cmp_g: f32,
    cmp_step: f32,
    sc_l: Vec<f32>,
    sc_r: Vec<f32>,
    guard: Guard,
    guard_c: Guard,
    meters: [f32; METERS],
}

impl Default for Expanse {
    fn default() -> Self {
        Self::new()
    }
}

impl Expanse {
    /// A new instance with the table's defaults (off the audio thread; `prepare` allocates the
    /// engines).
    pub fn new() -> Self {
        let v = params::defaults();
        let mut dip_rows = Box::new([false; SLOTS]);
        let mut owner = Box::new([None; SLOTS]);
        for i in 0..params::COUNT {
            dip_rows[i] = dips(i);
            owner[i] = row_owner(i);
        }
        Expanse {
            sr: 0.0,
            max_block: 0,
            eff: v.clone(),
            sm: v.clone(),
            applied: v.clone(),
            view: v.clone(),
            last_view: v.clone(),
            v,
            dip_rows,
            owner,
            eng: None,
            slots: [Slot::default(); NM],
            mode: MODE_SPACE,
            frames: 0,
            first: true,
            fade_in: false,
            k_ctl: 1.0,
            bpm: 120.0,
            hstep: 1.0,
            pstep: 1.0,
            input: Input::default(),
            wet_out: WetOut::default(),
            ducker: Ducker::default(),
            gate: TailGate::default(),
            pre: [DelayLine::empty(), DelayLine::empty()],
            pre_cur: 0.0,
            pre_tgt: 0.0,
            k_pre: 1.0,
            dry: [DelayLine::empty(), DelayLine::empty()],
            dry_cur: 0,
            dry_next: 0,
            dry_xf: 1.0,
            dry_step: 1.0,
            lat: 0,
            mix: Smooth::default(),
            width: Smooth::default(),
            throw_g: 1.0,
            throw_tgt: 1.0,
            k_throw: 1.0,
            frozen: false,
            dip: Dip::Idle,
            dip_g: 1.0,
            dip_step: 1.0,
            drop: DropState::Idle,
            drop_fired: f64::NAN,
            drop_g: 1.0,
            drop_duck: 1.0,
            k_duck_down: 1.0,
            k_duck_up: 1.0,
            bank: ModBank::default(),
            sense: Sense::default(),
            note: false,
            rev_c: Box::default(),
            del_c: Box::default(),
            cmp_cur: 0,
            cmp_g: 0.0,
            cmp_step: 1.0,
            sc_l: Vec::new(),
            sc_r: Vec::new(),
            guard: Guard::default(),
            guard_c: Guard::with_ceiling(f32::MAX),
            meters: [0.0; METERS],
        }
    }

    /// Every value at once (sanitized; extra entries ignored, missing ones kept). Takes effect
    /// at the next control tick, like automation (before `prepare`: from the start).
    pub fn set_values(&mut self, v: &[f32]) {
        let n = v.len().min(params::COUNT);
        self.v[..n].copy_from_slice(&v[..n]);
        sanitize(PARAMS, &mut self.v[..]);
        if self.sr <= 0.0 {
            self.reload_all();
        }
    }

    /// The values in use.
    pub fn values(&self) -> &[f32; SLOTS] {
        &self.v
    }

    /// The song tempo before `prepare`, so Reverse's first kernel and latency match it.
    pub fn set_tempo(&mut self, bpm: f64) {
        if bpm.is_finite() && bpm > 1.0 {
            self.bpm = bpm;
        }
    }

    /// The old engine Reverb's parameter block (Room "Classic v2").
    pub fn set_classic_reverb(&mut self, pb: &ParamBlock) {
        self.rev_c.set_params(pb);
    }

    /// The old engine Delay's parameter block (Echo "Classic").
    pub fn set_classic_delay(&mut self, pb: &ParamBlock) {
        self.del_c.set_params(pb);
    }

    /// The mode whose engine takes the input now.
    pub fn mode(&self) -> usize {
        self.mode
    }

    /// How many engines are running (the active one plus any ringing out).
    pub fn live_engines(&self) -> usize {
        self.slots.iter().filter(|s| s.live).count()
    }

    /// The Room engine's designed RT60 at `f` (tests, the panel's decay picture).
    pub fn room_rt60(&self, f: f32) -> f32 {
        self.eng.as_ref().map_or(0.0, |e| e.room.design_rt60(f))
    }

    /// Reverse's partition block (samples).
    pub fn reverse_block(&self) -> usize {
        self.eng.as_ref().map_or(0, |e| e.rev.block())
    }

    fn reload_all(&mut self) {
        *self.eff = *self.v;
        *self.sm = *self.v;
        *self.applied = *self.v;
        *self.view = *self.v;
        *self.last_view = *self.v;
        self.mode = choice(self.v[idx::MODE], NM);
        self.first = true;
    }

    fn pre_samples(&self) -> f32 {
        let v = &self.view;
        let s = match sync_beats(v[idx::PRE_SYNC]) {
            Some(b) => (b * 60.0 / self.bpm.max(1.0)) as f32,
            None => v[idx::PREDELAY] / 1000.0,
        };
        (s.min(MAX_PRE_S) * self.sr).max(0.0)
    }

    /// Runs at each control tick (`beat` = the chunk's first frame).
    fn control_tick(&mut self, beat: f64, ctx: &ProcessCtx, e: &mut Engines) {
        let sr = self.sr;
        let bpm = if ctx.bpm.is_finite() && ctx.bpm > 1.0 { ctx.bpm } else { self.bpm };
        let bpm_changed = (bpm - self.bpm).abs() > 1e-9;
        self.bpm = bpm;
        // the mod bank hears the last period
        self.sense.beat = beat;
        self.sense.bpm = bpm;
        self.sense.playing = ctx.playing;
        self.sense.note = std::mem::take(&mut self.note);
        if ModBank::any_route(&self.v) {
            self.bank.advance(&self.v, &self.sense);
            self.bank.apply(&self.v, &mut self.eff);
        } else {
            *self.eff = *self.v;
        }
        self.meters[1] = self.sense.wet_pk;
        self.sense.input_pk = 0.0;
        self.sense.key_pk = 0.0;
        self.sense.wet_pk = 0.0;
        // smoothing (choice rows and the song's drop jump)
        let k = if self.first { 1.0 } else { self.k_ctl };
        for i in 0..params::COUNT {
            let t = self.eff[i];
            if PARAMS[i].options.is_some() || i == idx::SONG_DROP {
                self.sm[i] = t;
            } else {
                let d = t - self.sm[i];
                self.sm[i] = if d.abs() <= 1e-6 * (1.0 + t.abs()) { t } else { self.sm[i] + d * k };
            }
        }
        // mode change: the new engine takes the input, the old one rings out
        let want = choice(self.sm[idx::MODE], NM);
        let mut fresh = false;
        if self.first {
            self.mode = want;
            for (m, s) in self.slots.iter_mut().enumerate() {
                let inp = if self.fade_in { 0.0 } else { 1.0 };
                *s = if m == want { Slot { live: true, inp, inp_tgt: 1.0, out: 1.0, out_tgt: 1.0, ring: 0 } } else { Slot::default() };
            }
            self.fade_in = false;
        } else if want != self.mode {
            let old = self.mode;
            let ring = e.tail_s(old).unwrap_or(RING_MAX_S).min(RING_MAX_S);
            let s = &mut self.slots[old];
            s.inp_tgt = 0.0;
            s.ring = (ring * sr) as u64;
            let n = &mut self.slots[want];
            if !n.live {
                *n = Slot { live: true, inp: 0.0, inp_tgt: 1.0, out: 1.0, out_tgt: 1.0, ring: 0 };
                fresh = true;
            } else {
                n.inp_tgt = 1.0;
                n.out_tgt = 1.0;
                n.ring = 0;
            }
            self.mode = want;
            if fresh {
                // a silent engine takes this mode's choices as they are now
                for i in 0..params::COUNT {
                    if self.owner[i] == Some(want) {
                        self.applied[i] = self.sm[i];
                    }
                }
            }
        }
        let mode = self.mode;
        // the song's drop
        self.drop_logic(beat, ctx);
        // dip: a choice row of this mode or of the strip changed
        let mut pending = false;
        for i in 0..params::COUNT {
            if self.dip_rows[i] && self.sm[i] != self.applied[i] && (self.owner[i].is_none() || self.owner[i] == Some(mode)) {
                pending = true;
                break;
            }
        }
        let mut discrete_now = self.first;
        if !self.first {
            if pending && self.dip == Dip::Idle {
                self.dip = Dip::Down;
            } else if self.dip == Dip::Down && self.dip_g <= 0.0 {
                discrete_now = true;
                self.dip = Dip::Up;
            }
        }
        if discrete_now {
            for i in 0..params::COUNT {
                if self.owner[i].is_none() || self.owner[i] == Some(mode) {
                    self.applied[i] = self.sm[i];
                }
            }
        }
        for i in 0..params::COUNT {
            self.view[i] = if self.dip_rows[i] { self.applied[i] } else { self.sm[i] };
        }
        let changed = self.first || bpm_changed || discrete_now || fresh || self.view[..] != self.last_view[..];
        // strip
        let strip = idx::IN_LO..=idx::MONO_HZ;
        // Duck sits outside the strip rows, so a mod route or automation on it is checked too
        if self.first
            || bpm_changed
            || self.view[strip.clone()] != self.last_view[strip]
            || self.view[idx::DUCK] != self.last_view[idx::DUCK]
        {
            self.input.control(&self.view[..], sr);
            self.wet_out.control(&self.view[..], sr);
            self.ducker.control(&self.view[..], sr);
            self.gate.control(&self.view[..], sr);
        }
        self.pre_tgt = self.pre_samples();
        let m = (self.view[idx::MIX] / 100.0).clamp(0.0, 1.0);
        self.mix.set(m);
        self.width.set(self.wet_out.width());
        let throw_only = choice(self.view[idx::THROW_MODE], 2) == 1;
        self.throw_tgt = if !throw_only || choice(self.view[idx::THROW], 2) == 1 { 1.0 } else { 0.0 };
        if self.first {
            self.pre_cur = self.pre_tgt;
            self.mix.snap(m);
            self.width.snap(self.wet_out.width());
            self.throw_g = self.throw_tgt;
        }
        // engines
        let freeze_drop = matches!(self.drop, DropState::Freeze { .. });
        self.frozen = choice(self.view[idx::FREEZE], 2) == 1 || freeze_drop;
        let base = Ctl {
            bpm,
            eco: choice(self.view[idx::QUALITY], 2) == 1,
            freeze: self.frozen,
            freeze_add: choice(self.view[idx::FREEZE_MODE], 2) == 1,
            freeze_fade_s: self.view[idx::FREEZE_FADE] / 1000.0,
            discrete_ok: false,
            snap: false,
        };
        if changed {
            for m in 0..NM {
                if !self.slots[m].live && !self.first {
                    continue;
                }
                let cx = if m == mode {
                    let jump = self.first || fresh || discrete_now;
                    // lines that hold audio glide even inside a dip: a jump would come round again later
                    Ctl { discrete_ok: jump, snap: self.first || fresh, ..base }
                } else {
                    Ctl { freeze: false, discrete_ok: self.first, snap: self.first, ..base }
                };
                e.control(m, &self.view, &cx);
            }
        }
        self.lat = if mode == MODE_REVERSE { e.rev.latency() } else { 0 };
        if self.dry_next != self.lat && self.dry_xf >= 1.0 {
            if self.first {
                self.dry_cur = self.lat;
            } else {
                self.dry_xf = 0.0;
            }
            self.dry_next = self.lat;
        }
        *self.last_view = *self.view;
        self.first = false;
        self.meters[0] = mode as f32;
        self.meters[3] = if self.frozen { 1.0 } else { 0.0 };
        self.meters[4] = self.lat as f32;
        self.meters[5] = self.live_engines() as f32;
    }

    fn drop_logic(&mut self, beat: f64, ctx: &ProcessCtx) {
        let hold = self.sm[idx::DROP_DRY].max(0.0) as f64;
        match self.drop {
            DropState::Clear { until, .. } | DropState::Freeze { until } | DropState::Duck { until } => {
                if beat >= until || !ctx.playing {
                    self.drop = DropState::Idle;
                }
            }
            DropState::Idle => {}
        }
        let dv = self.sm[idx::SONG_DROP];
        if dv < 1.0 || !ctx.playing {
            return;
        }
        let d = (dv - 1.0) as f64;
        if beat < d - 1e-9 && self.drop_fired == d {
            // the playhead went back before the drop: it can fire again
            self.drop_fired = f64::NAN;
        }
        let end = beat + CTL as f64 * self.bpm / (60.0 * self.sr as f64);
        if beat <= d + 1e-9 && d < end && self.drop_fired != d {
            self.drop_fired = d;
            self.drop = match choice(self.sm[idx::AT_DROP], 4) {
                1 => DropState::Clear { until: d + hold, cleared: false },
                2 => DropState::Freeze { until: d + hold },
                3 => DropState::Duck { until: d + hold },
                _ => DropState::Idle,
            };
        }
    }

    #[inline]
    fn sample(&mut self, e: &mut Engines, xl: f32, xr: f32, kpk: f32, beat: f64, frame: u64) -> (f32, f32) {
        let (xl, xr) = (if xl.is_finite() { xl } else { 0.0 }, if xr.is_finite() { xr } else { 0.0 });
        // dry, behind Reverse Live's look-ahead
        self.dry[0].push(xl);
        self.dry[1].push(xr);
        let (dl, dr) = if self.dry_xf < 1.0 {
            self.dry_xf = (self.dry_xf + self.dry_step).min(1.0);
            let w = self.dry_xf;
            let (a, b) = (self.dry_cur + 1, self.dry_next + 1);
            let l = self.dry[0].tap(a) + (self.dry[0].tap(b) - self.dry[0].tap(a)) * w;
            let r = self.dry[1].tap(a) + (self.dry[1].tap(b) - self.dry[1].tap(a)) * w;
            if self.dry_xf >= 1.0 {
                self.dry_cur = self.dry_next;
            }
            (l, r)
        } else {
            (self.dry[0].tap(self.dry_cur + 1), self.dry[1].tap(self.dry_cur + 1))
        };
        let dpk = dl.abs().max(dr.abs());
        self.sense.input_pk = self.sense.input_pk.max(xl.abs().max(xr.abs()));
        self.sense.key_pk = self.sense.key_pk.max(kpk);
        // input stage, throw, dip
        let (il, ir) = self.input.tick(xl, xr);
        self.throw_g += (self.throw_tgt - self.throw_g) * self.k_throw;
        let g_in = self.throw_g * self.dip_g;
        let (il, ir) = (il * g_in, ir * g_in);
        // pre-delay
        self.pre_cur += (self.pre_tgt - self.pre_cur) * self.k_pre;
        if (self.pre_cur - self.pre_tgt).abs() < 1e-3 {
            self.pre_cur = self.pre_tgt;
        }
        self.pre[0].push(il);
        self.pre[1].push(ir);
        let (pl, pr) = if self.pre_cur < 1.0 {
            (self.pre[0].read_lin(1.0 + self.pre_cur), self.pre[1].read_lin(1.0 + self.pre_cur))
        } else {
            (self.pre[0].read_cubic(1.0 + self.pre_cur), self.pre[1].read_cubic(1.0 + self.pre_cur))
        };
        // engines
        let (mut wl, mut wr) = (0.0f32, 0.0f32);
        let mode = self.mode;
        for m in 0..NM {
            let s = &mut self.slots[m];
            if !s.live {
                continue;
            }
            if s.inp != s.inp_tgt {
                s.inp = if s.inp < s.inp_tgt { (s.inp + self.hstep).min(s.inp_tgt) } else { (s.inp - self.hstep).max(s.inp_tgt) };
            }
            if s.out != s.out_tgt {
                s.out = if s.out < s.out_tgt { (s.out + self.pstep).min(s.out_tgt) } else { (s.out - self.pstep).max(s.out_tgt) };
            }
            let (a, b) = if m == MODE_REVERSE { (il, ir) } else { (pl, pr) };
            let (yl, yr) = e.tick(m, a * s.inp, b * s.inp, beat);
            wl += yl * s.out;
            wr += yr * s.out;
            if m != mode {
                if s.ring > 0 {
                    s.ring -= 1;
                } else {
                    s.out_tgt = 0.0;
                }
                if s.out <= 0.0 && s.inp <= 0.0 {
                    s.live = false;
                    e.clear(m);
                }
            }
        }
        // wet out
        let w = self.width.next();
        let (wl, wr) = self.wet_out.tick(wl, wr, w);
        let gd = self.ducker.gain(dpk, kpk, beat, frame % 8 == 0);
        let (wl, wr) = self.ducker.apply(wl, wr, gd);
        let gg = self.gate.gain(dpk);
        // the drop
        match &mut self.drop {
            DropState::Clear { cleared, .. } => {
                self.drop_g = (self.drop_g - 1.0 / (DROP_CUT_S * self.sr)).max(0.0);
                if self.drop_g <= 0.0 && !*cleared {
                    *cleared = true;
                    for m in 0..NM {
                        if self.slots[m].live {
                            e.clear(m);
                        }
                    }
                }
            }
            _ => {
                if self.drop_g < 1.0 {
                    self.drop_g = (self.drop_g + 1.0 / (DROP_UP_S * self.sr)).min(1.0);
                }
            }
        }
        let duck_tgt = if matches!(self.drop, DropState::Duck { .. }) { 10f32.powf(-DROP_DUCK_DB / 20.0) } else { 1.0 };
        if self.drop_duck != duck_tgt {
            let k = if duck_tgt < self.drop_duck { self.k_duck_down } else { self.k_duck_up };
            self.drop_duck += (duck_tgt - self.drop_duck) * k;
            if (self.drop_duck - duck_tgt).abs() < 1e-6 {
                self.drop_duck = duck_tgt;
            }
        }
        // the dip
        match self.dip {
            Dip::Idle => {}
            Dip::Down => self.dip_g = (self.dip_g - self.dip_step).max(0.0),
            Dip::Up => {
                self.dip_g = (self.dip_g + self.dip_step).min(1.0);
                if self.dip_g >= 1.0 {
                    self.dip = Dip::Idle;
                }
            }
        }
        let wg = gg * self.drop_g * self.drop_duck * self.dip_g;
        let (wl, wr) = (wl * wg, wr * wg);
        self.sense.wet_pk = self.sense.wet_pk.max(wl.abs().max(wr.abs()));
        self.meters[2] = gd;
        // mix (equal-gain law: full dry and full wet meet at 50 %)
        let m = self.mix.next();
        let wet = (2.0 * m).min(1.0);
        let dry = (2.0 * (1.0 - m)).min(1.0);
        (dl * dry + wl * wet, dr * dry + wr * wet)
    }

    fn expanse_block(&mut self, l: &mut [f32], r: &mut [f32], key: Option<(&[f32], &[f32])>, ctx: &ProcessCtx, e: &mut Engines) {
        let n = l.len().min(r.len());
        let dbeat = if ctx.bpm.is_finite() && ctx.bpm > 0.0 { ctx.bpm / (60.0 * self.sr as f64) } else { 0.0 };
        let mut i = 0;
        while i < n {
            let pos = (self.frames % CTL as u64) as usize;
            if pos == 0 {
                self.control_tick(ctx.beat + i as f64 * dbeat, ctx, e);
            }
            let len = (CTL - pos).min(n - i);
            for j in i..i + len {
                let kpk = match key {
                    Some((kl, kr)) => kl.get(j).map_or(0.0, |x| x.abs()).max(kr.get(j).map_or(0.0, |x| x.abs())),
                    None => 0.0,
                };
                let kpk = if kpk.is_finite() { kpk } else { 0.0 };
                let beat = ctx.beat + j as f64 * dbeat;
                let frame = self.frames + (j - i) as u64;
                let (a, b) = self.sample(e, l[j], r[j], kpk, beat, frame);
                l[j] = a;
                r[j] = b;
            }
            self.frames += len as u64;
            i += len;
        }
    }

    fn clear_engines(&mut self, e: &mut Engines) {
        for m in 0..NM {
            e.clear(m);
        }
        self.slots = [Slot::default(); NM];
        self.first = true;
    }

    fn run(&mut self, l: &mut [f32], r: &mut [f32], key: Option<(&[f32], &[f32])>, ctx: &ProcessCtx) {
        if self.sr <= 0.0 {
            return;
        }
        let Some(mut e) = self.eng.take() else { return };
        let _ftz = NoDenormals::new();
        let n = l.len().min(r.len());
        let (l, r) = (&mut l[..n], &mut r[..n]);
        // compat voices: whole host blocks, exactly as before
        let want = compat_kind(&self.v);
        if self.cmp_cur != want && self.cmp_g <= 0.0 {
            self.cmp_cur = want;
            match want {
                1 => self.rev_c.reset(),
                2 => self.del_c.reset(),
                _ => {}
            }
        }
        let target = if want != 0 && self.cmp_cur == want { 1.0 } else { 0.0 };
        if self.cmp_cur != 0 && self.cmp_g >= 1.0 && target >= 1.0 {
            match self.cmp_cur {
                1 => self.rev_c.process(l, r, ctx),
                _ => self.del_c.process(l, r, ctx),
            }
            self.frames += n as u64;
            if self.guard_c.process(l, r) == kit::GuardResult::Fault {
                self.rev_c.reset();
                self.del_c.reset();
            }
            self.eng = Some(e);
            return;
        }
        let mixing = self.cmp_cur != 0 && (self.cmp_g > 0.0 || target > 0.0) && n <= self.sc_l.len();
        if mixing {
            self.sc_l[..n].copy_from_slice(l);
            self.sc_r[..n].copy_from_slice(r);
            let (sl, sr_) = (&mut self.sc_l[..n], &mut self.sc_r[..n]);
            match self.cmp_cur {
                1 => self.rev_c.process(sl, sr_, ctx),
                _ => self.del_c.process(sl, sr_, ctx),
            }
        }
        self.expanse_block(l, r, key, ctx, &mut e);
        if mixing {
            for i in 0..n {
                self.cmp_g =
                    if target > self.cmp_g { (self.cmp_g + self.cmp_step).min(1.0) } else { (self.cmp_g - self.cmp_step).max(0.0) };
                let g = self.cmp_g;
                l[i] += (self.sc_l[i] - l[i]) * g;
                r[i] += (self.sc_r[i] - r[i]) * g;
            }
            if self.cmp_g >= 1.0 {
                // the compat voice has taken over: the engines start afresh when it hands back
                self.clear_engines(&mut e);
                self.fade_in = true;
            }
        }
        if self.guard.process(l, r) == kit::GuardResult::Fault {
            self.clear_engines(&mut e);
            self.reset_strip();
        }
        self.meters[6] = self.cmp_cur as f32;
        self.eng = Some(e);
    }

    fn reset_strip(&mut self) {
        self.input.reset();
        self.wet_out.reset();
        self.ducker.reset();
        self.gate.reset();
        for d in self.pre.iter_mut().chain(self.dry.iter_mut()) {
            d.clear();
        }
        self.dip = Dip::Idle;
        self.dip_g = 1.0;
        self.drop = DropState::Idle;
        self.drop_g = 1.0;
        self.drop_duck = 1.0;
        self.dry_xf = 1.0;
        self.dry_cur = self.dry_next;
    }
}

impl Processor for Expanse {
    fn prepare(&mut self, sr: f32, max_block: usize) {
        self.max_block = max_block.max(1);
        // a Convolve kernel survives a new `prepare` at the same rate (its pack came separately)
        let conv = match self.eng.take() {
            Some(old) if self.sr == sr => {
                let mut c = old.conv;
                c.clear();
                c
            }
            _ => Convolve::new(sr),
        };
        self.sr = sr;
        let mut e = Box::new(Engines { space: Space::new(sr), room: Room::new(sr), echo: Echo::new(sr), rev: Reverse::new(sr), conv });
        self.k_ctl = 1.0 - (-(CTL as f32) / (SMOOTH_MS * 0.001 * sr)).exp();
        self.hstep = 1.0 / (HANDOVER_S * sr);
        self.pstep = 1.0 / (PARK_FADE_S * sr);
        self.input = Input::default();
        self.wet_out = WetOut::default();
        self.wet_out.prepare(sr);
        self.ducker = Ducker::default();
        self.ducker.prepare(sr);
        self.gate = TailGate::default();
        self.gate.prepare(sr);
        let pre_n = (MAX_PRE_S * sr) as usize + 8;
        self.pre = [DelayLine::new(pre_n), DelayLine::new(pre_n)];
        let dry_n = (reverse::MAX_SWELL_S * sr) as usize + 8;
        self.dry = [DelayLine::new(dry_n), DelayLine::new(dry_n)];
        self.dry_step = 1.0 / (DRY_XF_S * sr);
        self.dry_xf = 1.0;
        self.dry_cur = 0;
        self.dry_next = 0;
        self.k_pre = 1.0 - (-1.0 / (0.05 * sr)).exp();
        self.k_throw = 1.0 - (-1.0 / (0.005 * sr)).exp();
        self.k_duck_down = 1.0 - (-1.0 / (0.004 * sr)).exp();
        self.k_duck_up = 1.0 - (-1.0 / (0.03 * sr)).exp();
        self.mix = Smooth::new(SMOOTH_MS, sr);
        self.width = Smooth::new(SMOOTH_MS, sr);
        self.dip_step = 1.0 / (DIP_S * sr);
        self.cmp_step = 1.0 / (COMPAT_XF_S * sr);
        self.bank.prepare(sr, CTL);
        self.sc_l = vec![0.0; self.max_block];
        self.sc_r = vec![0.0; self.max_block];
        self.rev_c.prepare(sr, self.max_block);
        self.del_c.prepare(sr, self.max_block);
        self.frames = 0;
        self.drop = DropState::Idle;
        self.drop_fired = f64::NAN;
        self.drop_g = 1.0;
        self.drop_duck = 1.0;
        self.dip = Dip::Idle;
        self.dip_g = 1.0;
        self.reload_all();
        // the first controls now, so latency and Reverse's kernel are ready before audio
        let ctx = ProcessCtx { sample_rate: sr, bpm: self.bpm, beat: 0.0, playing: false };
        self.control_tick(0.0, &ctx, &mut e);
        e.rev.settle();
        self.first = true;
        self.eng = Some(e);
        let want = compat_kind(&self.v);
        self.cmp_cur = want;
        self.cmp_g = if want != 0 { 1.0 } else { 0.0 };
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

    /// The compat voice's parameter block: the old Reverb's in Room, the old Delay's in Echo.
    fn set_params(&mut self, p: &ParamBlock) {
        match choice(self.v[idx::MODE], NM) {
            MODE_ROOM => self.rev_c.set_params(p),
            MODE_ECHO => self.del_c.set_params(p),
            _ => {}
        }
    }

    /// Row `param_id` of [`params::PARAMS`] to `normalized` 0..1.
    fn set_plugin_param(&mut self, param_id: u32, normalized: f32) {
        let i = param_id as usize;
        if i >= params::COUNT || !normalized.is_finite() {
            return;
        }
        let d = &PARAMS[i];
        self.v[i] = sanitize_one(d, from_normalized(d, normalized.clamp(0.0, 1.0)));
    }

    /// A whole value set (`Box<[f32; SLOTS]>`, e.g. a preset from [`kit::preset_values`]; with
    /// Mix lock on, the mix stays where it is), or a Convolve kernel ([`IrPack`]).
    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        // a Convolve kernel (`convolve::build`): the engine takes it, what it lets go of goes back
        let data = match data.downcast::<IrPack>() {
            Ok(p) => {
                return match self.eng.as_mut() {
                    Some(e) => e.conv.take(p).map(|b| b as FxData),
                    None => Some(p),
                };
            }
            Err(d) => d,
        };
        let lock = choice(self.v[idx::MIX_LOCK], 2) == 1;
        let mix = self.v[idx::MIX];
        let (changed, back) = kit::swap_values::<SLOTS>(&mut self.v, data);
        if changed {
            sanitize(PARAMS, &mut self.v[..]);
            if lock {
                self.v[idx::MIX] = mix;
                self.v[idx::MIX_LOCK] = 1.0;
            }
        }
        back
    }

    fn note_ons(&mut self, offsets: &[u32]) {
        if !offsets.is_empty() {
            self.note = true;
        }
    }

    fn reset(&mut self) {
        if let Some(mut e) = self.eng.take() {
            self.clear_engines(&mut e);
            self.eng = Some(e);
        }
        self.reset_strip();
        self.bank.reset();
        self.sense = Sense::default();
        self.note = false;
        self.rev_c.reset();
        self.del_c.reset();
        self.frames = 0;
        self.drop_fired = f64::NAN;
        self.first = true;
        self.fade_in = false;
    }

    fn park(&mut self) {
        self.reset();
        self.rev_c.park();
        self.del_c.park();
    }

    fn latency_samples(&self) -> usize {
        if self.cmp_cur != 0 && self.cmp_g >= 1.0 {
            0
        } else {
            self.lat
        }
    }

    fn tail_samples(&self) -> Option<usize> {
        if self.sr <= 0.0 {
            return Some(0);
        }
        let compat = match self.cmp_cur {
            1 => self.rev_c.tail_samples(),
            2 => self.del_c.tail_samples(),
            _ => Some(0),
        };
        if self.cmp_cur != 0 && self.cmp_g >= 1.0 {
            return compat;
        }
        if self.frozen {
            return None;
        }
        let e = self.eng.as_ref()?;
        let mut t = 0.0f32;
        for (m, s) in self.slots.iter().enumerate() {
            if !s.live {
                continue;
            }
            let mut x = e.tail_s(m)?;
            if m != self.mode {
                x = x.min(s.ring as f32 / self.sr + PARK_FADE_S);
            }
            t = t.max(x);
        }
        let pre = self.pre_cur.max(self.pre_tgt) / self.sr;
        let mut n = ((t + pre + 0.1) * self.sr) as usize + self.lat.max(self.dry_cur);
        if self.cmp_cur != 0 {
            n = n.max(compat?);
        }
        Some(n)
    }

    fn meters(&self, out: &mut [f32; METERS]) {
        *out = self.meters;
    }
}
