//! Pulse, StinStudio's drum machine, kick designer and groove engine (design: the project's
//! `stinstudio-suite/pulse.md`). An Instrument with three modes:
//!
//! - **Kit**: 32 lanes (two banks of 16), each a synthesized drum ([`voices`]) of up to three
//!   layers plus a sample layer (Chop's voice, through the [`SampleLayer`] hook), played by
//!   incoming notes (each lane's trigger key) and by Pulse's own step sequencer ([`pattern`]:
//!   velocity, probability, trig conditions, ratchets on the roll clock, flam, ghosts, accents,
//!   micro-timing, parameter locks with slides, trigless locks, fills, patterns A–P and a chain).
//! - **Kick**: the kick designer (five layers: Body, Sub, Click, Knock, Sample; plus the Rumble
//!   tail, [`kick`]); incoming notes play it chromatically as a tuned 808-style bass (or the
//!   Boom or Log voice) with glide and legato, through lane 1's strip.
//! - **Perform**: 16 pads (keys 36–51, bank A or B) with note repeat on the roll clock
//!   ([`roll`]), swing, accent waves and pressure (the mod wheel) setting the velocity; hits are
//!   recorded into a fixed buffer the host turns into pattern notes ([`Pulse::recorded`]).
//!
//! # How it runs
//!
//! - **One parameter table** ([`params::params`], 1,426 rows): rows 0–7 are the Kit face (Kick
//!   Pitch, Punch, Tail, Swing, Ghosts, Life, Tone, Drive); [`params::FACES`] gives each mode's
//!   eight. Values arrive whole through [`Pulse::swap_data`] or one at a time through
//!   `set_plugin_param`.
//! - **Step compiler.** Each block, every lane's steps whose hits can land in the block are
//!   evaluated from the beat position alone (probability and conditions are stateless hashes
//!   of the pattern seed, lane and step count); groove, swing by family, Life, Age, accent
//!   waves, flam and ratchets are applied and each hit is placed on its absolute sample.
//!   Nothing depends on block boundaries: the output is the same at every block size (tests:
//!   16–2048 within −120 dBFS; the one exception is two lock-only steps of one lane inside one
//!   block, where the later wins).
//! - **Voices.** 4 + 1 fade slot per lane (160 slots, built in `prepare`); a steal or a choke
//!   fades over 2 ms; a non-finite layer turns itself off.
//! - **Lane strip** (per sample): transient shaper, filter (low-pass below centre, high-pass
//!   above), drive, lo-fi (sample hold and bit depth), level and pan (smoothed, lockable), two
//!   sends and an output (Main or Bus 1–4). Idle lanes cost nothing.
//! - **Main**: Pump (kick-keyed duck of everything but the low lanes), the Rumble tail, buses,
//!   the two returns (embedded [`super::expanse::Expanse`] instances in Room and Echo mode),
//!   glue compressor, Tone tilt, Drive (Soft, Tape, Hard, Fold), clipper (never above 0 dBFS),
//!   trim, then the suite's [`Guard`].
//! - **Genre content** ([`genres`]): a curated kit for every genre and subgenre the plan lists
//!   (Pulse's own voices only, style names only), a seeded kit generator, a drum groove library
//!   per genre and a standard MIDI file writer ([`midi`]).
//!
//! Not built here: hats are not oversampled (their squares are polyBLEP band-limited); the
//! per-lane LFOs and mod matrix (the shared mod matrix); the lane EQ, comp and Era lo-fi use
//! simple stand-ins (filter, transient, sample-hold crusher).
//!
//! # Plugging in
//!
//! - **Catalog / registry**: an instrument entry (id `pulse`) built from [`Pulse::new`] with
//!   [`params::params`] as its parameter list; "First open" is [`Pulse::first_open`] (Up the
//!   Warehouse with its pattern).
//! - **Data swap**: [`crate::processor::Instrument`] has no `swap_data`; the host needs one to
//!   call [`Pulse::swap_data`] with a values box, a `Box<PatternBank>` or a `Box<UserGroove>`.
//!   Until then [`Pulse::set_values`] / [`Pulse::set_bank`] (between blocks) work.
//! - **Chop's voice core** (sample lanes, the kick's Sample layer, Convert to Pulse, Send slices
//!   to Pulse, Jungle Cutup's break lane): implement [`SampleLayer`] over Chop's voices and hand
//!   it to [`Pulse::set_sample_hook`]. Pulse calls `hit` / `choke` at the exact frame and mixes
//!   `render`'s output into the lane before its strip, scaled by the lane's sample level. With
//!   no hook (or a lane the hook doesn't have) the lane's synth layers play alone.
//! - **One note source**: the Pulse channel kind whose pattern notes carry the step data (a
//!   `Note` field holding [`pattern::Step`]'s extras) and the Piano Roll lane view; the host
//!   compiles them into a [`pattern::PatternBank`] off-thread. Live recording drains
//!   [`Pulse::recorded`].
//! - **Groove pool for any channel**: [`groove::apply_to_notes`] is the engine side; the pool
//!   UI, Extract from audio (the onset detector on a clip feeding [`groove::extract`]) and Commit.
//! - **Song data**: the song key rides in the `song_key` row (0 = none); Build's Fill drives the
//!   `fill` row.
//! - **Multi-out / Split to mixer**: lane outputs Bus 1–4 are mixed into the main here; shared
//!   multi-out routing would send them to inserts instead. Kick note-ons to `NoteTaps`.
//! - **Dig's Sound Map, Shortlist, Kit Dice on the map, Beat to Pulse, isolating a kick from a
//!   track** (workers, HTDemucs stems). [`kick::match_kick`] is ready for Match.
//! - **Pressure**: Perform reads the mod wheel (CC 1) as pad pressure until the engine sends
//!   channel pressure.
//! - **UI**: the Lean face, grid, lane, kick, groove, mix and kits pages.

pub mod genres;
pub mod groove;
pub mod kick;
pub mod midi;
pub mod params;
pub mod pattern;
pub mod presets;
pub mod roll;
pub mod voices;

#[cfg(test)]
mod tests;

use std::f32::consts::{PI, SQRT_2};

use crate::catalog::ParamDef;
use crate::dsp::shared::osc::sine_table;
use crate::dsp::shared::svf::{Svf, SvfCoefs};
use crate::dsp::{db_to_gain, flush};
use crate::processor::{FxData, InstEvent, InstMsg, Instrument, NoDenormals, ProcessCtx, Processor};

use super::expanse::{params as xp, Expanse};
use super::kit::{self, choice, Guard, Smooth};
use groove::{classic_offset, offset_at, swing_steps, UserGroove, CLASSIC, TEMPLATES, USER};
use kick::{KickSpec, Rumble};
use params::{self as pr, g, k, l, lane, COUNT, GLOBAL, KICK, N_LANES};
use pattern::{fires, hash01, FillCtx, Lock, PatternBank, MAX_LOCKS, N_PATTERNS};
use roll::{ratchet_hit, repeat_next, RETRIG_BEATS};
use voices::{base_freq, family, hz_note, note_hz, pitched, snap_to_key, v, Family, HitSpec, Sine, Src};

pub use pattern::{Cond, LaneSeq, Pattern, Step};

/// Voice slots per lane: 4 sounding + 1 fading.
pub const SLOTS: usize = 5;
const SOUNDING: usize = 4;
/// Most events one chunk handles (sequencer, live, repeats).
const MAX_EV: usize = 1024;
/// Most kick hits per chunk (pump and Rumble keys).
const MAX_KICKS: usize = 64;
/// Recorded Perform hits kept until the host drains them.
pub const MAX_REC: usize = 512;
/// Steal and choke fade.
const FADE_S: f32 = 0.002;
/// A lane's strip keeps running this long after its last hit.
const STRIP_HOLD_S: f32 = 0.25;
/// Parameter smoothing.
const SMOOTH_MS: f32 = 20.0;
/// Lane 1 (index 0) carries Kick mode's bass.
pub const BASS_LANE: usize = 0;
/// Perform pads start at this key (General MIDI kick).
pub const PAD_KEY: u8 = 36;

/// Plays a lane's sample layer through Chop's voice core (implemented outside Pulse). Every
/// method but `prepare` runs on the audio thread: no allocation, no locks.
pub trait SampleLayer: Send {
    fn prepare(&mut self, sample_rate: f32, max_block: usize);
    /// Whether `lane` has a sample loaded (else the lane plays only its synth layers).
    fn has(&self, lane: usize) -> bool;
    /// A hit at frame `offset` of the coming block: gain, pitch in semitones, start 0..1.
    fn hit(&mut self, lane: usize, offset: usize, gain: f32, semis: f32, start: f32);
    /// Choke the lane's sounding sample from frame `offset` (2 ms fade).
    fn choke(&mut self, lane: usize, offset: usize);
    /// Adds the lane's sample sound for this block (mono) into `out`.
    fn render(&mut self, lane: usize, out: &mut [f32]);
    /// Loads (or with `None` clears) a lane's recording; answers the old one, to drop off the
    /// audio thread. No allocation.
    fn set_lane(
        &mut self,
        lane: usize,
        d: Option<Box<crate::dsp::suite::chop::data::ChopData>>,
    ) -> Option<Box<crate::dsp::suite::chop::data::ChopData>>;
}

/// The Perform take for a [`crate::processor::Probe`]: Pulse copies its recorded hits in (room for
/// [`MAX_REC`] made off the audio thread) and starts the next take empty.
pub struct PulseTake {
    pub hits: Vec<RecHit>,
}

impl PulseTake {
    pub fn request() -> Self {
        PulseTake { hits: Vec::with_capacity(MAX_REC) }
    }
}

/// A lane's sample layer for [`Pulse::swap_data`]: the recording (analysed off the audio thread)
/// for lane `lane`, or `None` to take it off.
pub struct LaneSample {
    pub lane: usize,
    pub data: Option<Box<crate::dsp::suite::chop::data::ChopData>>,
}

/// A recorded Perform hit: lane, beat, velocity.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RecHit {
    pub lane: u8,
    pub beat: f64,
    pub vel: f32,
}

const EV_HIT: u8 = 0;
const EV_LOCKS: u8 = 1;
const EV_BASS_ON: u8 = 2;
const EV_BASS_OFF: u8 = 3;

#[derive(Clone, Copy, Debug)]
struct Ev {
    off: u32,
    kind: u8,
    lane: u8,
    key: u8,
    ghost: bool,
    accent: bool,
    slide: bool,
    nlocks: u8,
    vel: f32,
    semis: f32,
    /// Seeds Age and the voice's noise.
    seed: u32,
    /// Lock hold (samples) for strip locks.
    hold: u32,
    locks: [Lock; MAX_LOCKS],
}

impl Default for Ev {
    fn default() -> Self {
        Ev {
            off: 0,
            kind: EV_HIT,
            lane: 0,
            key: 0,
            ghost: false,
            accent: false,
            slide: false,
            nlocks: 0,
            vel: 1.0,
            semis: 0.0,
            seed: 1,
            hold: 0,
            locks: [Lock { field: 0, value: 0.0 }; MAX_LOCKS],
        }
    }
}

/// One hit of a lane: up to three synth layers.
#[derive(Clone, Copy, Debug, Default)]
struct Hit {
    on: bool,
    lane: u8,
    fading: bool,
    sat: bool,
    order: u64,
    fade: f32,
    fade_step: f32,
    src: [Src; 3],
}

/// Strip fields that can be locked per step (index into the lane's lock arrays).
const STRIP_FIELDS: [usize; 8] = [l::LEVEL, l::PAN, l::DRIVE, l::FILTER, l::CRUSH, l::SEND_A, l::SEND_B, l::TRANS];
const SF_LEVEL: usize = 0;
const SF_PAN: usize = 1;
const SF_DRIVE: usize = 2;
const SF_FILTER: usize = 3;
const SF_CRUSH: usize = 4;
const SF_SEND_A: usize = 5;
const SF_SEND_B: usize = 6;
const SF_TRANS: usize = 7;

#[derive(Clone, Copy, Debug, Default)]
struct LaneState {
    sm: [Smooth; 8],
    lock_val: [f32; 8],
    lock_mask: u8,
    lock_start: u64,
    lock_end: u64,
    slide_s: f32,
    hold: u32,
    filt: Svf,
    fc: SvfCoefs,
    f_last: f32,
    env_f: f32,
    env_s: f32,
    crush_hold: f32,
    crush_n: u32,
    last_hz: f32,
}

/// Kick mode's mono bass: the sounding note and the one fading out under a retrigger.
#[derive(Clone, Copy, Debug, Default)]
struct Bass {
    src: [Src; 2],
    gain: [f32; 2],
    rel: [f32; 2],
    keys: [u8; 16],
    nkeys: usize,
    cur: usize,
}

#[derive(Clone, Copy, Debug, Default)]
struct Pad {
    down: bool,
    lane: u8,
    vel: f32,
    last: f64,
}

const M_TONE: usize = 0;
const M_DRIVE: usize = 1;
const M_PUMP: usize = 2;
const M_GLUE: usize = 3;
const M_TRIM: usize = 4;
const M_RET_A: usize = 5;
const M_RET_B: usize = 6;
const M_RUMBLE: usize = 7;
const N_MAIN: usize = 8;

/// Mix buffers (stereo, `cap` frames per channel): low, rest, bus 1–4, send A, send B.
const MIX_BUFS: usize = 8;
const MIX_LOW: usize = 0;
const MIX_REST: usize = 1;
const MIX_BUS: usize = 2;
const MIX_SEND_A: usize = 6;
const MIX_SEND_B: usize = 7;

/// Pulse: see the module docs.
pub struct Pulse {
    defs: &'static [ParamDef],
    values: Box<[f32; COUNT]>,
    bank: Box<PatternBank>,
    user: Box<UserGroove>,
    sine: &'static Sine,
    sr: f32,
    cap: usize,
    ready: bool,
    /// Samples processed since `prepare` (the strip's clock).
    t: u64,
    free_beat: f64,
    hits: Vec<Hit>,
    order: u64,
    lanes: Vec<LaneState>,
    lane_buf: Vec<f32>,
    mix: Vec<f32>,
    evs: Box<[Ev; MAX_EV]>,
    nev: usize,
    kicks: [(u32, f32); MAX_KICKS],
    nkicks: usize,
    span: [f64; N_LANES],
    bass: Bass,
    pads: [Pad; 16],
    pressure: Option<f32>,
    rec: Box<[RecHit; MAX_REC]>,
    nrec: usize,
    mode: usize,
    hook: Option<Box<dyn SampleLayer>>,
    rumble: Rumble,
    room: Box<Expanse>,
    echo: Box<Expanse>,
    pushed: [f32; 4],
    send_idle: [u64; 2],
    /// Some step locks a lane's room or echo send (from the bank).
    send_lock: [bool; 2],
    sm_main: [Smooth; N_MAIN],
    pump_env: f32,
    pump_att: u32,
    glue_env: f32,
    tilt: [Svf; 2],
    tilt_c: SvfCoefs,
    guard: Guard,
    live_seed: u32,
}

impl Default for Pulse {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
fn db(x: f32) -> f32 {
    db_to_gain(x)
}

/// The main drive's shapes (Soft, Tape, Hard, Fold), unity slope at 0.
#[inline]
fn shape(kind: usize, x: f32) -> f32 {
    match kind {
        0 => x.tanh(),
        1 => x / (1.0 + x.abs()),
        2 => x.clamp(-1.0, 1.0),
        _ => x.clamp(-8.0, 8.0).sin(),
    }
}

/// The clipper: transparent below 0.8, a soft knee up to its 0.98 ceiling.
#[inline]
fn clip(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.8 {
        x
    } else {
        x.signum() * (0.8 + 0.18 * ((a - 0.8) / 0.18).tanh())
    }
}

#[inline]
fn ret_gain(d: f32) -> f32 {
    if d <= -59.9 {
        0.0
    } else {
        db(d)
    }
}

impl Pulse {
    /// A new Pulse with the table's defaults (the Init Kit) and an empty pattern. Off the
    /// audio thread.
    pub fn new() -> Self {
        let defs = pr::params();
        let mut room = Box::new(Expanse::new());
        let mut echo = Box::new(Expanse::new());
        let mut rv = [0.0f32; xp::COUNT];
        kit::defaults_into(xp::PARAMS, &mut rv);
        rv[xp::row("mix")] = 100.0;
        rv[xp::row("mode")] = 1.0;
        room.set_values(&rv);
        rv[xp::row("mode")] = 2.0;
        echo.set_values(&rv);
        Pulse {
            defs,
            values: kit::values_box::<COUNT>(defs),
            bank: Box::default(),
            user: Box::default(),
            sine: sine_table(),
            sr: 48_000.0,
            cap: 0,
            ready: false,
            t: 0,
            free_beat: 0.0,
            hits: Vec::new(),
            order: 0,
            lanes: Vec::new(),
            lane_buf: Vec::new(),
            mix: Vec::new(),
            evs: Box::new([Ev::default(); MAX_EV]),
            nev: 0,
            kicks: [(0, 0.0); MAX_KICKS],
            nkicks: 0,
            span: [0.0; N_LANES],
            bass: Bass::default(),
            pads: [Pad::default(); 16],
            pressure: None,
            rec: Box::new([RecHit::default(); MAX_REC]),
            nrec: 0,
            mode: 0,
            hook: None,
            rumble: Rumble::default(),
            room,
            echo,
            pushed: [f32::NAN; 4],
            send_idle: [u64::MAX / 2; 2],
            send_lock: [false; 2],
            sm_main: [Smooth::default(); N_MAIN],
            pump_env: 0.0,
            pump_att: 0,
            glue_env: 0.0,
            tilt: [Svf::default(); 2],
            tilt_c: SvfCoefs::default(),
            guard: Guard::with_ceiling(1.0),
            live_seed: 1,
        }
    }

    /// A new Pulse on its first-open kit (Up the Warehouse with its pattern). Off the audio
    /// thread.
    pub fn first_open() -> Self {
        let mut p = Pulse::new();
        p.load_preset("Up the Warehouse");
        p
    }

    /// Loads a factory preset by name: its values and its pattern. Off the audio thread.
    /// Returns false for an unknown name.
    pub fn load_preset(&mut self, name: &str) -> bool {
        let Some(pr) = presets::find(name) else { return false };
        let Ok(vals) = presets::values(pr) else { return false };
        self.set_values(&vals);
        self.set_bank(presets::pattern_for(pr.name));
        true
    }

    /// Every value at once (sanitized; extra entries ignored). Between blocks or off-thread.
    pub fn set_values(&mut self, vals: &[f32]) {
        let n = vals.len().min(COUNT);
        self.values[..n].copy_from_slice(&vals[..n]);
        kit::sanitize(self.defs, &mut self.values[..]);
    }

    /// The values in use.
    pub fn values(&self) -> &[f32; COUNT] {
        &self.values
    }

    /// Replaces the patterns (between blocks or off-thread).
    pub fn set_bank(&mut self, b: PatternBank) {
        *self.bank = b;
        self.rescan_spans();
    }

    /// The extracted (User) groove.
    pub fn set_user_groove(&mut self, u: UserGroove) {
        *self.user = u;
    }

    /// Hands Pulse the sample player (Chop's voice core). Off the audio thread.
    pub fn set_sample_hook(&mut self, mut h: Box<dyn SampleLayer>) {
        if self.ready {
            h.prepare(self.sr, self.cap);
        }
        self.hook = Some(h);
    }

    /// Takes a values box (`[f32; COUNT]`), a `Box<PatternBank>` or a `Box<UserGroove>`;
    /// returns what it replaced (to drop off the audio thread), or `data` itself. Move only.
    pub fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        let (changed, back) = kit::swap_values::<COUNT>(&mut self.values, data);
        if changed {
            kit::sanitize(self.defs, &mut self.values[..]);
            return back;
        }
        let data = back?;
        let data = match data.downcast::<PatternBank>() {
            Ok(mut b) => {
                std::mem::swap(&mut b, &mut self.bank);
                self.rescan_spans();
                return Some(b);
            }
            Err(d) => d,
        };
        let data = match data.downcast::<UserGroove>() {
            Ok(mut u) => {
                std::mem::swap(&mut u, &mut self.user);
                return Some(u);
            }
            Err(d) => d,
        };
        let data = match data.downcast::<crate::processor::Probe>() {
            Ok(mut q) => {
                if let Some(t) = q.body.downcast_mut::<PulseTake>() {
                    t.hits.clear();
                    let n = self.nrec.min(t.hits.capacity());
                    t.hits.extend_from_slice(&self.rec[..n]);
                    self.nrec = 0;
                    q.answered = true;
                }
                return Some(q);
            }
            Err(d) => d,
        };
        match data.downcast::<LaneSample>() {
            Ok(mut s) => {
                let d = s.data.take();
                // the old recording goes back in the message, to be dropped off the audio thread
                s.data = self.hook.as_mut().and_then(|h| h.set_lane(s.lane, d));
                Some(s)
            }
            Err(d) => Some(d),
        }
    }

    /// Perform hits recorded since the last [`Pulse::clear_recorded`].
    pub fn recorded(&self) -> &[RecHit] {
        &self.rec[..self.nrec]
    }

    pub fn clear_recorded(&mut self) {
        self.nrec = 0;
    }

    /// Voice slots sounding (tests, meters).
    pub fn active_hits(&self) -> usize {
        self.hits.iter().filter(|h| h.on).count()
    }

    /// Faults the guard has caught (tests).
    pub fn faults(&self) -> u32 {
        self.guard.faults
    }

    /// The kick's tail note now (fractional MIDI note; key snap applied): the face's lens.
    pub fn kick_note(&self) -> f32 {
        self.kick_note_for(self.lv(BASS_LANE, l::TUNE))
    }

    // ------------------------------------------------------------------ values

    #[inline]
    fn val(&self, row: usize) -> f32 {
        self.values[row]
    }

    #[inline]
    fn gv(&self, f: usize) -> f32 {
        self.values[GLOBAL + f]
    }

    #[inline]
    fn kv(&self, f: usize) -> f32 {
        self.values[KICK + f]
    }

    #[inline]
    fn lv(&self, i: usize, f: usize) -> f32 {
        self.values[lane(i, f)]
    }

    #[inline]
    fn pick_of(&self, row: usize) -> usize {
        let d = &self.defs[row];
        choice(self.values[row], d.options.map(|o| o.len()).unwrap_or(1))
    }

    /// A lane field, a lock from `ev` taking its place (clamped into the row).
    fn lf(&self, i: usize, f: usize, ev: &Ev) -> f32 {
        for lk in &ev.locks[..ev.nlocks as usize] {
            if lk.field as usize == f && f < l::LEN {
                return kit::sanitize_one(&self.defs[lane(i, f)], lk.value);
            }
        }
        self.lv(i, f)
    }

    fn lane_family(&self, i: usize) -> Family {
        match self.pick_of(lane(i, l::FAMILY)) {
            1 => Family::Low,
            2 => Family::Snare,
            3 => Family::Hats,
            4 => Family::Perc,
            5 => Family::Fx,
            _ => family(self.pick_of(lane(i, l::VOICE))),
        }
    }

    fn song_key(&self) -> Option<usize> {
        let k = self.pick_of(GLOBAL + g::SONG_KEY);
        if k == 0 {
            None
        } else {
            Some(k - 1)
        }
    }

    fn kick_note_for(&self, tune: f32) -> f32 {
        let n = self.val(pr::KICK_PITCH) + tune;
        match self.song_key() {
            Some(key) if self.gv(g::KEY_SNAP) >= 0.5 => snap_to_key(n, key),
            _ => n,
        }
    }

    /// The face's Tail as a decay multiplier for the low voices (0.35×..2.8×).
    fn tail_mult(&self) -> f32 {
        ((self.val(pr::TAIL) / 100.0 - 0.5) * 3.0).exp2()
    }

    fn kick_spec(&self) -> KickSpec {
        let punch = self.val(pr::PUNCH) / 100.0;
        let tail = self.tail_mult();
        KickSpec {
            start_st: self.kv(k::START) * (0.4 + 1.2 * punch),
            sweep_s: self.kv(k::SWEEP) * 0.001,
            curve: self.kv(k::CURVE) / 100.0,
            decay_s: self.kv(k::DECAY) * 0.001 * tail,
            body: db(self.kv(k::BODY)),
            sub: self.kv(k::SUB) / 100.0,
            subharm: self.kv(k::SUBHARM) / 100.0,
            subdecay_s: self.kv(k::SUBDECAY) * 0.001 * tail,
            click: (self.kv(k::CLICK) / 100.0 * (0.3 + 1.4 * punch)).min(1.5),
            click_type: self.pick_of(KICK + k::CLICKTYPE),
            click_tone: self.kv(k::CLICKTONE) / 100.0,
            knock: self.kv(k::KNOCK) / 100.0,
            knock_freq: self.kv(k::KNOCKFREQ),
            knock_decay_s: self.kv(k::KNOCKDECAY) * 0.001,
            gate: self.kv(k::GATE) / 100.0,
            track_click: self.kv(k::TRACK_CLICK) >= 0.5,
            track_knock: self.kv(k::TRACK_KNOCK) >= 0.5,
            ref_hz: note_hz(self.val(pr::KICK_PITCH)),
        }
    }

    /// Longest ratchet span (beats) per lane over every pattern (the compiler's look-back).
    fn rescan_spans(&mut self) {
        self.span = [0.0; N_LANES];
        self.send_lock = [false; 2];
        for p in self.bank.pats.iter().take(N_PATTERNS) {
            for (li, ls) in p.lanes.iter().enumerate() {
                let sb = ls.step_beats();
                for s in &ls.steps[..ls.len()] {
                    for lk in s.locks() {
                        self.send_lock[0] |= lk.field as usize == l::SEND_A && lk.value > 0.0;
                        self.send_lock[1] |= lk.field as usize == l::SEND_B && lk.value > 0.0;
                    }
                    if s.on && s.ratchet > 1 {
                        let sp = match RETRIG_BEATS.get(s.rrate as usize) {
                            Some(&b) if b > 0.0 => b,
                            _ => sb / s.ratchet as f64,
                        };
                        self.span[li] = self.span[li].max(sp * (s.ratchet.min(16) - 1) as f64);
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------ events

    fn push(&mut self, e: Ev) {
        if self.nev < MAX_EV {
            self.evs[self.nev] = e;
            self.nev += 1;
        }
    }

    /// The accent waves' velocity factor at `tb` beats.
    fn accent_wave(&self, tb: f64, seed: u32, li: usize, kk: i64) -> f32 {
        let mut gn = 1.0f32;
        for (f, period) in [(g::AW_2, 2.0), (g::AW_4, 1.0), (g::AW_6, 2.0 / 3.0), (g::AW_8, 0.5)] {
            let d = self.gv(f) / 100.0;
            if d > 0.0 {
                let ph = (tb / period).rem_euclid(1.0) as f32;
                gn *= 1.0 - d * 0.5 * (1.0 - (2.0 * PI * ph).cos());
            }
        }
        let r = self.gv(g::AW_RAND) / 100.0;
        if r > 0.0 {
            gn *= 1.0 - r * 0.5 * hash01(seed, li, kk, 11);
        }
        gn
    }

    /// The step sequencer's hits for the chunk starting at sample `abs0` (beat `b0`), `n` long.
    fn compile(&mut self, b0: f64, abs0: i64, n: usize, spb: f64) {
        if self.bank.pats.is_empty() {
            return;
        }
        let b1 = b0 + n as f64 / spb;
        let sel = self.pick_of(GLOBAL + g::PATTERN);
        let chain = self.gv(g::CHAIN) >= 0.5;
        let fill = FillCtx { fill: self.gv(g::FILL) >= 0.5, every: pr::FILL_BARS[self.pick_of(GLOBAL + g::FILL_EVERY)] };
        let tpl = self.pick_of(GLOBAL + g::GROOVE);
        let gamt = self.gv(g::GROOVE_AMT) / 100.0;
        let quant = self.gv(g::QUANT) as f64 / 100.0;
        let timing = self.gv(g::TIMING) / 100.0;
        let rnd_ms = self.gv(g::RANDOM) as f64;
        let vel_amt = self.gv(g::VEL) / 100.0;
        let swing = self.val(pr::SWING) / 100.0;
        let life = self.val(pr::LIFE) / 100.0;
        let ms_b = self.sr as f64 * 0.001 / spb; // beats per ms
        let fam_sw = [g::SW_LOW, g::SW_SNARE, g::SW_HAT, g::SW_PERC, g::SW_FX].map(|f| self.gv(f) / 100.0);
        let any_solo = (0..N_LANES).any(|i| self.lv(i, l::SOLO) >= 0.5);
        for li in 0..N_LANES {
            if self.lv(li, l::MUTE) >= 0.5 || (any_solo && self.lv(li, l::SOLO) < 0.5) {
                continue;
            }
            let p0 = self.bank.at(b0, sel, chain);
            let ls0 = &self.bank.pats[p0].lanes[li];
            if ls0.is_empty() && !chain {
                continue;
            }
            let sb = ls0.step_beats();
            let fam = self.lane_family(li) as usize;
            let lg = self.lv(li, l::GROOVE) / 100.0;
            let early = sb * 0.5 + 0.03 + 80.0 * ms_b;
            let late = sb * 0.5 + 0.3 + 80.0 * ms_b + self.span[li];
            let kmin = (((b0 - late) / sb).floor() as i64 - 1).max(0);
            let kmax = (((b1 + early) / sb).ceil() as i64 + 1).min(kmin + 4096);
            for kk in kmin..=kmax {
                let tb = kk as f64 * sb;
                let pi = self.bank.at(tb, sel, chain);
                let pat = &self.bank.pats[pi];
                let ls = &pat.lanes[li];
                if (ls.step_beats() - sb).abs() > 1e-12 {
                    continue;
                }
                let st = ls.steps[kk.rem_euclid(ls.len() as i64) as usize];
                if !st.on && !(st.trigless && st.nlocks > 0) {
                    continue;
                }
                let seed = pat.seed;
                // timing: micro-timing, groove, swing, random, Life
                let mut t = tb + st.nudge.clamp(-0.5, 0.5) as f64 * (1.0 - quant) * sb;
                let pos16 = tb * 4.0;
                let (mut off16, vf) = if tpl == CLASSIC {
                    (classic_offset(pos16 as f32, gamt * lg) as f64, 1.0)
                } else {
                    let (tm, vl) =
                        if tpl < USER { (&TEMPLATES[tpl].timing, &TEMPLATES[tpl].vel) } else { (&self.user.timing, &self.user.vel) };
                    offset_at(tm, vl, pos16, gamt * lg * timing, vel_amt * gamt)
                };
                off16 += swing_steps(pos16, swing) * (fam_sw[fam] * lg) as f64;
                t += off16 * 0.25;
                if rnd_ms > 0.0 {
                    t += (hash01(seed, li, kk, 21) as f64 * 2.0 - 1.0) * rnd_ms * ms_b;
                }
                if life > 0.0 {
                    t += (hash01(seed, li, kk, 22) as f64 * 2.0 - 1.0) * (life * 8.0) as f64 * ms_b;
                }
                let hold = (sb * spb) as u32;
                if !st.on {
                    // trigless locks: applied at the step when its probability passes
                    if st.prob < 1.0 && hash01(seed, li, kk, 1) >= st.prob {
                        continue;
                    }
                    let e =
                        Ev { kind: EV_LOCKS, lane: li as u8, slide: st.slide, nlocks: st.nlocks, locks: st.locks, hold, ..Ev::default() };
                    self.emit_at(t, abs0, n, spb, e);
                    continue;
                }
                if !fires(pat, li, kk, &fill, 0) {
                    continue;
                }
                let mut vel = st.vel * vf * self.accent_wave(tb, seed, li, kk);
                if life > 0.0 {
                    vel *= 1.0 + (hash01(seed, li, kk, 23) * 2.0 - 1.0) * life * 0.25;
                }
                let semis = st.pitch + if life > 0.0 { (hash01(seed, li, kk, 24) * 2.0 - 1.0) * life * 0.1 } else { 0.0 };
                let base = Ev {
                    kind: EV_HIT,
                    lane: li as u8,
                    ghost: st.ghost,
                    accent: st.accent,
                    slide: st.slide,
                    nlocks: st.nlocks,
                    locks: st.locks,
                    semis,
                    seed: (hash01(seed, li, kk, 25) * 16_777_215.0) as u32 | 1,
                    hold,
                    ..Ev::default()
                };
                if st.flam > 0.0 {
                    let tf = t - st.flam.min(30.0) as f64 * ms_b;
                    self.emit_at(tf, abs0, n, spb, Ev { vel: vel * 0.55, nlocks: 0, seed: base.seed ^ 0x55, ..base });
                }
                let cnt = st.ratchet.clamp(1, 16) as u32;
                for j in 0..cnt {
                    let h = ratchet_hit(j, cnt, st.rrate as usize, t, sb, st.rvel, st.rpitch);
                    let e = Ev {
                        vel: vel * h.vel,
                        semis: semis + h.semis,
                        seed: base.seed.wrapping_add(j * 7919),
                        nlocks: if j == 0 { base.nlocks } else { 0 },
                        ..base
                    };
                    self.emit_at(h.beat, abs0, n, spb, e);
                }
            }
        }
        // Ghost Shuffle: quiet swung hits on the first snare/clap lane around kicks and claps
        let ghosts = self.val(pr::GHOSTS) / 100.0;
        if ghosts > 0.0 {
            let pi = self.bank.at(b0, sel, chain);
            let live = |i: usize| self.pick_of(lane(i, l::VOICE)) != v::OFF && self.lv(i, l::MUTE) < 0.5;
            let gl = (0..N_LANES).find(|&i| live(i) && self.lane_family(i) == Family::Snare);
            let kl = (0..N_LANES).find(|&i| live(i) && self.lane_family(i) == Family::Low);
            if let Some(gl) = gl {
                let pat = &self.bank.pats[pi];
                let seed = pat.seed;
                let on16 = |li: usize, p: i64| -> bool {
                    let ls = &pat.lanes[li];
                    ls.rate == pattern::RATE_16 && ls.steps[p.rem_euclid(ls.len() as i64) as usize].on
                };
                let p_min = ((b0 * 4.0).floor() as i64 - 4).max(0);
                let p_max = (b1 * 4.0).ceil() as i64 + 1;
                let sw = 0.5 * swing.max(0.3) as f64 * fam_sw[Family::Snare as usize] as f64;
                let mut found: [(f64, u32); 32] = [(0.0, 0); 32];
                let mut nf = 0;
                for p in p_min..=p_max.min(p_min + 512) {
                    if p.rem_euclid(2) != 1 || on16(gl, p) {
                        continue;
                    }
                    let near = on16(gl, p - 1) || on16(gl, p + 1) || kl.map(|k| on16(k, p - 1) || on16(k, p + 1)).unwrap_or(false);
                    if near && hash01(seed, gl, p, 31) < ghosts * 0.7 && nf < found.len() {
                        found[nf] = ((p as f64 + sw) * 0.25, (hash01(seed, gl, p, 32) * 1e6) as u32 | 1);
                        nf += 1;
                    }
                }
                for &(tb, sd) in &found[..nf] {
                    self.emit_at(tb, abs0, n, spb, Ev { kind: EV_HIT, lane: gl as u8, ghost: true, vel: 0.7, seed: sd, ..Ev::default() });
                }
            }
        }
    }

    fn emit_at(&mut self, beat: f64, abs0: i64, n: usize, spb: f64, mut e: Ev) {
        if beat < 0.0 {
            return;
        }
        let s = (beat * spb).round() as i64;
        if s >= abs0 && s < abs0 + n as i64 {
            e.off = (s - abs0) as u32;
            self.push(e);
        }
    }

    /// Stable insertion sort of the chunk's events by offset (bounded by `MAX_EV`).
    fn sort_events(&mut self) {
        let ev = &mut self.evs[..self.nev];
        for i in 1..ev.len() {
            let x = ev[i];
            let mut j = i;
            while j > 0 && ev[j - 1].off > x.off {
                ev[j] = ev[j - 1];
                j -= 1;
            }
            ev[j] = x;
        }
    }

    fn next_seed(&mut self) -> u32 {
        self.live_seed = self.live_seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.live_seed | 1
    }

    /// Live input for one chunk.
    fn live(&mut self, events: &[InstEvent], from: usize, to: usize, b0: f64, spb: f64, playing: bool) {
        let mode = self.mode;
        let any_solo = (0..N_LANES).any(|i| self.lv(i, l::SOLO) >= 0.5);
        for e in events {
            let o = e.offset as usize;
            if o < from || o >= to {
                continue;
            }
            let off = (o - from) as u32;
            match e.msg {
                InstMsg::NoteOn { key, vel, tuning, .. } => {
                    let seed = self.next_seed();
                    let semis = tuning / 100.0;
                    if mode == pr::MODE_KICK {
                        self.push(Ev { off, kind: EV_BASS_ON, key, vel, semis, seed, ..Ev::default() });
                        continue;
                    }
                    if mode == pr::MODE_PERFORM && (PAD_KEY..PAD_KEY + 16).contains(&key) {
                        let pad = (key - PAD_KEY) as usize;
                        let li = self.pick_of(GLOBAL + g::PERF_BANK) * 16 + pad;
                        let tb = b0 + off as f64 / spb;
                        self.pads[pad] = Pad { down: true, lane: li as u8, vel, last: tb };
                        self.push(Ev { off, kind: EV_HIT, lane: li as u8, vel, semis, seed, ..Ev::default() });
                        self.record(li, tb, vel, playing);
                        continue;
                    }
                    for li in 0..N_LANES {
                        if self.lv(li, l::KEY).round() as u8 == key
                            && self.lv(li, l::MUTE) < 0.5
                            && !(any_solo && self.lv(li, l::SOLO) < 0.5)
                        {
                            self.push(Ev {
                                off,
                                kind: EV_HIT,
                                lane: li as u8,
                                vel,
                                semis,
                                seed: seed.wrapping_add(li as u32 * 31),
                                ..Ev::default()
                            });
                        }
                    }
                }
                InstMsg::NoteOff { key, .. } => {
                    if mode == pr::MODE_KICK {
                        self.push(Ev { off, kind: EV_BASS_OFF, key, ..Ev::default() });
                    } else if (PAD_KEY..PAD_KEY + 16).contains(&key) {
                        self.pads[(key - PAD_KEY) as usize].down = false;
                    }
                }
                InstMsg::Control { cc: 1, value } => self.pressure = Some(value.clamp(0.0, 1.0)),
                _ => {}
            }
        }
    }

    /// Perform's note repeat for held pads, on the roll clock's grid.
    fn repeats(&mut self, abs0: i64, n: usize, spb: f64, playing: bool) {
        let rate = pr::REPEAT_BEATS[self.pick_of(GLOBAL + g::PERF_RATE)];
        if rate <= 0.0 || self.mode != pr::MODE_PERFORM {
            return;
        }
        let sw = self.val(pr::SWING) as f64 / 100.0 * 0.5;
        let use_p = self.gv(g::PERF_PRESSURE) >= 0.5;
        let acc = db(self.gv(g::ACCENT) * 0.5);
        for pi in 0..16 {
            if !self.pads[pi].down {
                continue;
            }
            for _ in 0..256 {
                let t = repeat_next(self.pads[pi].last + 1e-9, rate, sw);
                let s = (t * spb).round() as i64;
                if s >= abs0 + n as i64 {
                    break;
                }
                self.pads[pi].last = t;
                if s < abs0 {
                    continue;
                }
                let base = if use_p { self.pressure.unwrap_or(self.pads[pi].vel) } else { self.pads[pi].vel };
                let on_beat = (t - t.round()).abs() < 1e-9;
                let vel = base * self.accent_wave(t, 7, pi, s) * if on_beat { acc } else { 1.0 };
                let li = self.pads[pi].lane as usize;
                let seed = self.next_seed();
                self.push(Ev { off: (s - abs0) as u32, kind: EV_HIT, lane: li as u8, vel, seed, ..Ev::default() });
                self.record(li, t, vel, playing);
            }
        }
    }

    fn record(&mut self, li: usize, beat: f64, vel: f32, playing: bool) {
        if self.gv(g::PERF_REC) >= 0.5 && playing && self.nrec < MAX_REC {
            self.rec[self.nrec] = RecHit { lane: li as u8, beat, vel };
            self.nrec += 1;
        }
    }

    // ------------------------------------------------------------------ triggering

    /// The frequency of a layer of lane `li`.
    fn layer_freq(&self, kind: usize, var: usize, tune: f32, li: usize) -> f32 {
        match kind {
            v::BOOM | v::THUMP | v::KICK => note_hz(self.kick_note_for(tune)),
            _ => {
                let f = base_freq(kind, var) * (tune / 12.0).exp2();
                match self.song_key() {
                    Some(key) if pitched(kind) && self.lv(li, l::KEYTRACK) >= 0.5 => note_hz(snap_to_key(hz_note(f), key)),
                    _ => f,
                }
            }
        }
    }

    fn trigger(&mut self, e: &Ev, off: usize) {
        let li = e.lane as usize;
        if li >= N_LANES {
            return;
        }
        let hold = (STRIP_HOLD_S * self.sr) as u32 + self.cap as u32;
        // strip locks
        if e.nlocks > 0 {
            let mut mask = 0u8;
            let mut vals = [0.0f32; 8];
            for lk in &e.locks[..e.nlocks as usize] {
                if let Some(si) = STRIP_FIELDS.iter().position(|&f| f == lk.field as usize) {
                    mask |= 1 << si;
                    vals[si] = kit::sanitize_one(&self.defs[lane(li, STRIP_FIELDS[si])], lk.value);
                }
            }
            if mask != 0 {
                let now = self.t + off as u64;
                let sr = self.sr;
                let st = &mut self.lanes[li];
                st.lock_mask = mask;
                st.lock_val = vals;
                st.lock_start = now;
                st.lock_end = now + e.hold.max(1) as u64;
                st.slide_s = if e.slide { e.hold as f32 / sr / 3.0 } else { 0.0 };
                st.hold = st.hold.max(hold);
            }
        }
        if e.kind == EV_LOCKS {
            return;
        }
        let nv = voices::VOICES.len();
        let kind = choice(self.lf(li, l::VOICE, e), nv);
        let b_kind = choice(self.lf(li, l::B_VOICE, e), nv);
        let c_kind = choice(self.lf(li, l::C_VOICE, e), nv);
        let has_sample = self.hook.as_ref().map(|h| h.has(li)).unwrap_or(false);
        if kind == v::OFF && b_kind == v::OFF && c_kind == v::OFF && !has_sample {
            return;
        }
        self.lanes[li].hold = hold;
        // chokes and cut-by
        let grp = self.pick_of(lane(li, l::CHOKE));
        if grp > 0 {
            for m in 0..N_LANES {
                if m != li && (self.pick_of(lane(m, l::CHOKE)) == grp || self.pick_of(lane(m, l::CUTBY)) == grp) {
                    self.choke_lane(m, off);
                }
            }
        }
        let vs = self.lf(li, l::VELSENS, e) / 100.0;
        let vel = e.vel.clamp(0.0, 2.0);
        let mut amp = (1.0 - vs + vs * vel.min(1.0)) * vel.max(1.0);
        let mut tone = self.lf(li, l::TONE, e) / 100.0;
        if e.ghost {
            amp *= db(self.gv(g::GHOST_LVL));
            tone -= self.gv(g::GHOST_TONE) / 100.0;
        }
        if e.accent {
            amp *= db(self.gv(g::ACCENT));
        }
        // Age: seeded per-hit tolerance of pitch, decay and level
        let age = self.lf(li, l::AGE, e) / 100.0;
        let (a_p, a_d, a_l) = if age > 0.0 {
            let h = |s: u32| hash01(e.seed, li, 0, s) * 2.0 - 1.0;
            (h(41) * age * 0.25, 1.0 + h(42) * age * 0.2, db(h(43) * age * 2.0))
        } else {
            (0.0, 1.0, 1.0)
        };
        amp *= a_l;
        let fam = self.lane_family(li);
        let decay_mul = if fam == Family::Low { self.tail_mult() } else { 1.0 };
        let chr = self.lf(li, l::CHR, e) / 100.0;
        let bend = self.lf(li, l::BEND, e) / 100.0;
        let glide_ms = self.lf(li, l::GLIDE, e);
        let ks = self.kick_spec();
        let layers = [
            (kind, choice(self.lf(li, l::VAR, e), 4), self.lf(li, l::TUNE, e), self.lf(li, l::DECAY, e), tone, 1.0f32),
            (
                b_kind,
                choice(self.lf(li, l::B_VAR, e), 4),
                self.lf(li, l::B_TUNE, e),
                self.lf(li, l::B_DECAY, e),
                self.lf(li, l::B_TONE, e) / 100.0,
                db(self.lf(li, l::B_LEVEL, e) + 6.0),
            ),
            (
                c_kind,
                choice(self.lf(li, l::C_VAR, e), 4),
                self.lf(li, l::C_TUNE, e),
                self.lf(li, l::C_DECAY, e),
                self.lf(li, l::C_TONE, e) / 100.0,
                db(self.lf(li, l::C_LEVEL, e) + 6.0),
            ),
        ];
        let mut hit = Hit { on: true, lane: li as u8, fade: 1.0, sat: e.accent, ..Hit::default() };
        let mut main_hz = 0.0;
        let last_hz = self.lanes[li].last_hz;
        let mut any = false;
        for (j, &(kd, var, tn, dec, tone, lvl)) in layers.iter().enumerate() {
            if kd == v::OFF {
                continue;
            }
            let freq = self.layer_freq(kd, var, tn + e.semis + a_p, li);
            if main_hz == 0.0 {
                main_hz = freq;
            }
            let glide = glide_ms > 0.0 && pitched(kd) && last_hz > 0.0 && j == 0;
            let spec = HitSpec {
                kind: kd,
                var,
                freq,
                decay: dec * decay_mul * a_d,
                tone: tone.clamp(-1.0, 1.0),
                chr,
                bend,
                amp: amp * lvl,
                glide_from: if glide { last_hz } else { 0.0 },
                glide_ms,
                seed: e.seed.wrapping_add(j as u32 * 104_729),
            };
            hit.src[j].trigger(&spec, &ks, self.sr);
            any = true;
        }
        if main_hz > 0.0 {
            self.lanes[li].last_hz = main_hz;
        }
        if has_sample {
            let sl = self.lf(li, l::S_LEVEL, e) / 100.0 * if kind == v::KICK { self.kv(k::SAMPLE) / 100.0 } else { 1.0 };
            let semis = self.lf(li, l::S_TUNE, e) + e.semis;
            let start = self.lf(li, l::S_START, e) / 100.0;
            if let Some(h) = self.hook.as_mut() {
                h.hit(li, off, (amp * sl).min(4.0), semis, start);
            }
        }
        if fam == Family::Low && matches!(kind, v::BOOM | v::THUMP | v::KICK) {
            self.kick_event(off, main_hz);
        }
        if any {
            self.alloc(li, hit);
        }
    }

    fn kick_event(&mut self, off: usize, hz: f32) {
        if self.nkicks < MAX_KICKS {
            self.kicks[self.nkicks] = (off as u32, hz);
            self.nkicks += 1;
        }
    }

    fn choke_lane(&mut self, m: usize, off: usize) {
        let step = 1.0 / (FADE_S * self.sr);
        for h in self.hits[m * SLOTS..(m + 1) * SLOTS].iter_mut() {
            if h.on && !h.fading {
                h.fading = true;
                h.fade_step = step;
            }
        }
        if let Some(hk) = self.hook.as_mut() {
            if hk.has(m) {
                hk.choke(m, off);
            }
        }
    }

    /// Puts a new hit into lane `li`'s slots: past 4 sounding, the oldest fades out (2 ms).
    fn alloc(&mut self, li: usize, mut hit: Hit) {
        let step = 1.0 / (FADE_S * self.sr);
        self.order += 1;
        hit.order = self.order;
        let slots = &mut self.hits[li * SLOTS..(li + 1) * SLOTS];
        let sounding = slots.iter().filter(|h| h.on && !h.fading).count();
        if sounding >= SOUNDING {
            if let Some(old) = slots.iter_mut().filter(|h| h.on && !h.fading).min_by_key(|h| h.order) {
                old.fading = true;
                old.fade_step = step;
            }
        }
        let idx = match slots.iter().position(|h| !h.on) {
            Some(i) => i,
            None => {
                // every slot busy: take the quietest fading one
                let mut best = 0;
                let mut bf = f32::MAX;
                for (i, h) in slots.iter().enumerate() {
                    let f = if h.fading { h.fade } else { 2.0 };
                    if f < bf {
                        bf = f;
                        best = i;
                    }
                }
                best
            }
        };
        slots[idx] = hit;
    }

    fn bass_on(&mut self, e: &Ev, off: usize) {
        let legato = self.kv(k::LEGATO) >= 0.5;
        let held = self.bass.nkeys > 0;
        if self.bass.nkeys < self.bass.keys.len() {
            self.bass.keys[self.bass.nkeys] = e.key;
            self.bass.nkeys += 1;
        }
        let hz = note_hz(e.key as f32 + e.semis + self.lv(BASS_LANE, l::TUNE));
        let glide = self.kv(k::GLIDE);
        let cur = self.bass.cur;
        let sounding = self.bass.src[cur].on && self.bass.rel[cur] == 0.0;
        if held && legato && sounding {
            self.bass.src[cur].glide_to(hz, glide);
            return;
        }
        let kind = [v::KICK, v::BOOM, v::LOG][self.pick_of(KICK + k::BASSVOICE)];
        let ks = self.kick_spec();
        let vs = self.lv(BASS_LANE, l::VELSENS) / 100.0;
        let spec = HitSpec {
            kind,
            var: 0,
            freq: hz,
            decay: self.lv(BASS_LANE, l::DECAY) * self.tail_mult(),
            tone: self.lv(BASS_LANE, l::TONE) / 100.0,
            chr: self.lv(BASS_LANE, l::CHR) / 100.0,
            bend: self.lv(BASS_LANE, l::BEND) / 100.0,
            amp: 1.0 - vs + vs * e.vel.clamp(0.0, 1.0),
            glide_from: if held && sounding { self.bass.src[cur].pitch() } else { 0.0 },
            glide_ms: glide,
            seed: e.seed,
        };
        // the sounding note fades out under the new one
        let new = 1 - cur;
        if self.bass.src[cur].on {
            self.bass.rel[cur] = 1.0 / (FADE_S * 2.0 * self.sr);
        }
        self.bass.src[new].trigger(&spec, &ks, self.sr);
        self.bass.gain[new] = 1.0;
        self.bass.rel[new] = 0.0;
        self.bass.cur = new;
        self.lanes[BASS_LANE].hold = (STRIP_HOLD_S * self.sr) as u32 + self.cap as u32;
        self.kick_event(off, hz);
    }

    fn bass_off(&mut self, key: u8) {
        let nk = self.bass.nkeys;
        if let Some(p) = self.bass.keys[..nk].iter().position(|&x| x == key) {
            self.bass.keys.copy_within(p + 1..nk, p);
            self.bass.nkeys -= 1;
        }
        let cur = self.bass.cur;
        if self.bass.nkeys > 0 {
            let back = self.bass.keys[self.bass.nkeys - 1];
            let hz = note_hz(back as f32 + self.lv(BASS_LANE, l::TUNE));
            let gl = self.kv(k::GLIDE);
            self.bass.src[cur].glide_to(hz, gl);
        } else if self.bass.src[cur].on && self.bass.rel[cur] == 0.0 {
            self.bass.rel[cur] = 1.0 / (0.03 * self.sr);
        }
    }

    /// Releases what the old mode played live (mode switches): 5 ms.
    fn release_live(&mut self) {
        let r = 1.0 / (0.005 * self.sr);
        for i in 0..2 {
            if self.bass.src[i].on {
                self.bass.rel[i] = self.bass.rel[i].max(r);
            }
        }
        self.bass.nkeys = 0;
        for p in self.pads.iter_mut() {
            p.down = false;
        }
    }

    // ------------------------------------------------------------------ rendering

    fn render_hits(&mut self, from: usize, to: usize) {
        if to <= from {
            return;
        }
        let cap = self.cap;
        let sine = self.sine;
        for h in self.hits.iter_mut() {
            if !h.on {
                continue;
            }
            let base = h.lane as usize * cap;
            for x in self.lane_buf[base + from..base + to].iter_mut() {
                let mut y = 0.0;
                let mut alive = false;
                for s in h.src.iter_mut() {
                    if s.on {
                        y += s.tick(sine);
                        alive = true;
                    }
                }
                if !alive {
                    h.on = false;
                    break;
                }
                if h.sat {
                    y = (y * 1.6).tanh() * (1.0 / 0.921_669);
                }
                if h.fading {
                    h.fade -= h.fade_step;
                    if h.fade <= 0.0 {
                        h.on = false;
                        break;
                    }
                }
                *x += y * h.fade;
            }
        }
        // Kick mode's bass into lane 1
        let base = BASS_LANE * cap;
        for i in 0..2 {
            let b = &mut self.bass;
            if !b.src[i].on {
                continue;
            }
            for x in self.lane_buf[base + from..base + to].iter_mut() {
                let y = b.src[i].tick(sine);
                if b.rel[i] > 0.0 {
                    b.gain[i] -= b.rel[i];
                    if b.gain[i] <= 0.0 {
                        b.gain[i] = 0.0;
                        b.src[i].stop();
                        break;
                    }
                }
                *x += y * b.gain[i];
                if !b.src[i].on {
                    break;
                }
            }
        }
    }

    /// Lane strips into the mix buffers.
    fn strips(&mut self, n: usize) {
        let cap = self.cap;
        let sr = self.sr;
        let hold_n = (STRIP_HOLD_S * sr) as u32;
        let fam_low: [bool; N_LANES] = std::array::from_fn(|i| self.lane_family(i) == Family::Low);
        let buses: [usize; N_LANES] = std::array::from_fn(|i| choice(self.values[lane(i, l::BUS)], pr::BUSES.len()));
        for li in 0..N_LANES {
            let base = li * cap;
            let busy = self.hits[li * SLOTS..(li + 1) * SLOTS].iter().any(|h| h.on)
                || (li == BASS_LANE && (self.bass.src[0].on || self.bass.src[1].on));
            if busy {
                self.lanes[li].hold = self.lanes[li].hold.max(hold_n);
            }
            let targets: [f32; 8] = STRIP_FIELDS.map(|f| self.values[lane(li, f)]);
            if self.lanes[li].hold == 0 {
                // idle: settle the smoothers on their targets and skip
                let st = &mut self.lanes[li];
                for si in 0..8 {
                    st.sm[si].snap(targets[si]);
                }
                st.lock_mask = 0;
                continue;
            }
            let out_buf = match buses[li] {
                0 if fam_low[li] => MIX_LOW,
                0 => MIX_REST,
                b => MIX_BUS + b - 1,
            };
            let t0 = self.t;
            let st = &mut self.lanes[li];
            for i in 0..n {
                let now = t0 + i as u64;
                if st.lock_mask != 0 && now >= st.lock_end {
                    st.lock_mask = 0;
                    for s in st.sm.iter_mut() {
                        s.set_time(SMOOTH_MS, sr);
                    }
                }
                let locked = st.lock_mask != 0 && now >= st.lock_start;
                for si in 0..8 {
                    let lk = locked && st.lock_mask & (1 << si) != 0;
                    if lk {
                        st.sm[si].set_time(if st.slide_s > 0.0 { st.slide_s * 1000.0 } else { 3.0 }, sr);
                    }
                    st.sm[si].set(if lk { st.lock_val[si] } else { targets[si] });
                }
                let level = st.sm[SF_LEVEL].next();
                let pan = st.sm[SF_PAN].next() / 100.0;
                let drive = st.sm[SF_DRIVE].next() / 100.0;
                let filt = st.sm[SF_FILTER].next() / 100.0;
                let crush = st.sm[SF_CRUSH].next() / 100.0;
                let sa = st.sm[SF_SEND_A].next() / 100.0;
                let sb = st.sm[SF_SEND_B].next() / 100.0;
                let trans = st.sm[SF_TRANS].next() / 100.0;
                let mut x = self.lane_buf[base + i];
                // transient shaper: fast against slow envelope
                let ax = x.abs();
                st.env_f = flush(if ax > st.env_f { st.env_f + (ax - st.env_f) * 0.3 } else { st.env_f * 0.999 });
                st.env_s = flush(st.env_s + (ax - st.env_s) * if ax > st.env_s { 0.002 } else { 0.0005 });
                if trans.abs() > 1e-4 {
                    let d = ((st.env_f - st.env_s) / (st.env_s + 1e-3)).clamp(0.0, 4.0);
                    x *= (1.0 + trans * d * 0.5).clamp(0.1, 3.0);
                }
                // filter: low-pass below centre, high-pass above
                if filt.abs() > 1e-3 {
                    if (now & 15) == 0 || (filt - st.f_last).abs() > 0.05 {
                        let fc = if filt < 0.0 { 20_000.0 * (filt * 9.0).exp2() } else { 20.0 * (filt * 9.0).exp2() };
                        st.fc = SvfCoefs::new(fc.min(0.45 * sr), 0.707, sr);
                        st.f_last = filt;
                    }
                    let o = st.filt.tick(&st.fc, x);
                    x = if filt < 0.0 { o.0 } else { o.2 };
                }
                if drive > 1e-4 {
                    let gd = 1.0 + drive * 8.0;
                    x = (x * gd).tanh() / gd.sqrt();
                }
                if crush > 1e-3 {
                    let every = 1 + (crush * 15.0) as u32;
                    if st.crush_n == 0 {
                        let q = (16.0 - crush * 12.0).exp2();
                        st.crush_hold = (x * q).round() / q;
                    }
                    st.crush_n = (st.crush_n + 1) % every;
                    x = st.crush_hold;
                }
                let a = (pan.clamp(-1.0, 1.0) + 1.0) * PI * 0.25;
                let (pl, pr_) = ((a.cos() * SQRT_2).min(1.0), (a.sin() * SQRT_2).min(1.0));
                let y = flush(x * db(level));
                let (yl, yr) = (y * pl, y * pr_);
                self.mix[out_buf * 2 * cap + i] += yl;
                self.mix[(out_buf * 2 + 1) * cap + i] += yr;
                if sa > 0.0 {
                    self.mix[MIX_SEND_A * 2 * cap + i] += yl * sa;
                    self.mix[(MIX_SEND_A * 2 + 1) * cap + i] += yr * sa;
                }
                if sb > 0.0 {
                    self.mix[MIX_SEND_B * 2 * cap + i] += yl * sb;
                    self.mix[(MIX_SEND_B * 2 + 1) * cap + i] += yr * sb;
                }
                if !busy {
                    st.hold = st.hold.saturating_sub(1);
                }
            }
        }
    }

    /// Pushes the return rows into the embedded Expanse instances when they changed.
    fn update_sends(&mut self) {
        let vals = [self.gv(g::ROOM_DECAY), self.gv(g::ROOM_TONE), self.pick_of(GLOBAL + g::ECHO_SYNC) as f32, self.gv(g::ECHO_FB)];
        if vals == self.pushed {
            return;
        }
        let set = |x: &mut Expanse, id: &str, val: f32| {
            let r = xp::row(id);
            x.set_plugin_param(r as u32, kit::to_normalized(&xp::PARAMS[r], val));
        };
        set(&mut self.room, "room.decay", vals[0]);
        set(&mut self.room, "room.tone", vals[1]);
        set(&mut self.echo, "echo.sync", pr::ECHO_SYNC_EXPANSE[vals[2] as usize]);
        set(&mut self.echo, "echo.fb", vals[3]);
        self.pushed = vals;
    }

    fn set_main_targets(&mut self, snap: bool) {
        let t = [
            self.val(pr::TONE) / 100.0,
            self.val(pr::DRIVE) / 100.0,
            self.gv(g::PUMP) / 100.0,
            self.gv(g::GLUE) / 100.0,
            db(self.gv(g::TRIM)),
            ret_gain(self.gv(g::RET_A)),
            ret_gain(self.gv(g::RET_B)),
            self.kv(k::RUMBLE) / 100.0,
        ];
        for (s, v) in self.sm_main.iter_mut().zip(t) {
            if snap {
                s.snap(v);
            } else {
                s.set(v);
            }
        }
    }

    fn main(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        let n = l.len();
        let cap = self.cap;
        let sr = self.sr;
        // Returns: skipped once no sounding lane has sent to them (by its settings or a step
        // lock) for longer than their tail. The choice follows the settings, never the audio,
        // so the output stays the same at every block size (the returns' own control grid
        // runs on the frames they process).
        self.update_sends();
        let tails = [((self.gv(g::ROOM_DECAY) * 1.5 + 0.5) * sr) as u64, (8.0 * sr) as u64];
        let mut used = self.send_lock;
        for li in 0..N_LANES {
            if self.values[lane(li, l::VOICE)] >= 0.5 || self.hook.as_ref().is_some_and(|h| h.has(li)) {
                used[0] |= self.values[lane(li, l::SEND_A)] > 0.0;
                used[1] |= self.values[lane(li, l::SEND_B)] > 0.0;
            }
        }
        for (si, buf) in [MIX_SEND_A, MIX_SEND_B].into_iter().enumerate() {
            let lo = buf * 2 * cap;
            self.send_idle[si] = if used[si] { 0 } else { self.send_idle[si].saturating_add(n as u64) };
            if self.send_idle[si] < tails[si] + n as u64 {
                let (a, b) = self.mix.split_at_mut(lo + cap);
                let sl = &mut a[lo..lo + n];
                let srr = &mut b[..n];
                if si == 0 {
                    self.room.process(sl, srr, ctx);
                } else {
                    self.echo.process(sl, srr, ctx);
                }
            }
        }
        self.set_main_targets(false);
        self.rumble.set_tone(self.kv(k::RUMBLE_TONE) / 100.0);
        let bus_g: [f32; 4] = std::array::from_fn(|b| ret_gain(self.gv(g::BUS_LVL + b)));
        let bus_d: [f32; 4] = std::array::from_fn(|b| self.gv(g::BUS_DRIVE + b) / 100.0);
        let rel_k = (-1.0 / (self.gv(g::PUMP_REL) * 0.001 * sr)).exp();
        let att_n = ((0.001 * sr) as u32).max(1);
        let shape_k = self.pick_of(GLOBAL + g::SHAPE);
        let clip_on = self.gv(g::CLIP) >= 0.5;
        let glue_a = 1.0 - (-1.0 / (0.005 * sr)).exp();
        let glue_r = 1.0 - (-1.0 / (0.12 * sr)).exp();
        let mut ki = 0;
        for i in 0..n {
            while ki < self.nkicks && self.kicks[ki].0 as usize <= i {
                self.pump_att = att_n;
                self.rumble.kick(self.kicks[ki].1.max(20.0));
                ki += 1;
            }
            if self.pump_att > 0 {
                self.pump_env += (1.0 - self.pump_env) / self.pump_att as f32;
                self.pump_att -= 1;
            } else {
                self.pump_env = flush(self.pump_env * rel_k);
            }
            let tone = self.sm_main[M_TONE].next();
            let drive = self.sm_main[M_DRIVE].next();
            let pump = self.sm_main[M_PUMP].next();
            let glue = self.sm_main[M_GLUE].next();
            let trim = self.sm_main[M_TRIM].next();
            let ra = self.sm_main[M_RET_A].next();
            let rb = self.sm_main[M_RET_B].next();
            let rum_amt = self.sm_main[M_RUMBLE].next();
            let duck = 1.0 - pump * self.pump_env;
            let m = |b: usize, c: usize| self.mix[(b * 2 + c) * cap + i];
            let (lo_l, lo_r) = (m(MIX_LOW, 0), m(MIX_LOW, 1));
            let rum = self.rumble.tick(0.5 * (lo_l + lo_r), rum_amt);
            let mut busl = 0.0;
            let mut busr = 0.0;
            for b in 0..4 {
                let (x, y) = (m(MIX_BUS + b, 0), m(MIX_BUS + b, 1));
                if x == 0.0 && y == 0.0 {
                    continue;
                }
                let gd = 1.0 + bus_d[b] * 6.0;
                let (x, y) = if bus_d[b] > 0.0 { ((x * gd).tanh() / gd.sqrt(), (y * gd).tanh() / gd.sqrt()) } else { (x, y) };
                busl += x * bus_g[b];
                busr += y * bus_g[b];
            }
            let rest_l = m(MIX_REST, 0) + m(MIX_SEND_A, 0) * ra + m(MIX_SEND_B, 0) * rb;
            let rest_r = m(MIX_REST, 1) + m(MIX_SEND_A, 1) * ra + m(MIX_SEND_B, 1) * rb;
            let mut ol = lo_l + rum + rest_l * duck + busl;
            let mut or = lo_r + rum + rest_r * duck + busr;
            // glue
            let lev = ol.abs().max(or.abs());
            self.glue_env = flush(self.glue_env + (lev - self.glue_env) * if lev > self.glue_env { glue_a } else { glue_r });
            if glue > 1e-4 {
                let thr = db(-6.0 - 18.0 * glue);
                let ratio = 1.0 + 3.0 * glue;
                let gr = if self.glue_env > thr { (thr / self.glue_env).powf(1.0 - 1.0 / ratio) } else { 1.0 };
                let mk = db(glue * 6.0);
                ol *= gr * mk;
                or *= gr * mk;
            }
            // Tone: tilt around 700 Hz
            let lpl = self.tilt[0].tick(&self.tilt_c, ol).0;
            let lpr = self.tilt[1].tick(&self.tilt_c, or).0;
            let (gl, gh) = (1.0 - 0.5 * tone, 1.0 + 0.5 * tone);
            ol = lpl * gl + (ol - lpl) * gh;
            or = lpr * gl + (or - lpr) * gh;
            if drive > 1e-4 {
                let gd = 1.0 + drive * 9.0;
                let comp = 1.0 / gd.sqrt();
                ol = ol * (1.0 - drive) + drive * shape(shape_k, ol * gd) * comp;
                or = or * (1.0 - drive) + drive * shape(shape_k, or * gd) * comp;
            }
            ol *= trim;
            or *= trim;
            if clip_on {
                ol = clip(ol);
                or = clip(or);
            }
            l[i] = flush(ol);
            r[i] = flush(or);
        }
    }

    fn reset_state(&mut self) {
        for h in self.hits.iter_mut() {
            h.on = false;
        }
        self.bass = Bass::default();
        let sr = self.sr;
        for li in 0..self.lanes.len() {
            let mut st = LaneState::default();
            for (si, &f) in STRIP_FIELDS.iter().enumerate() {
                st.sm[si] = Smooth::new(SMOOTH_MS, sr);
                st.sm[si].snap(self.values[lane(li, f)]);
            }
            self.lanes[li] = st;
        }
        self.rumble.reset();
        Processor::reset(&mut *self.room);
        Processor::reset(&mut *self.echo);
        self.send_idle = [u64::MAX / 2; 2];
        self.pump_env = 0.0;
        self.pump_att = 0;
        self.glue_env = 0.0;
        self.tilt = [Svf::default(); 2];
        self.pads = [Pad::default(); 16];
        for s in self.sm_main.iter_mut() {
            *s = Smooth::new(SMOOTH_MS, sr);
        }
        self.set_main_targets(true);
        self.mode = self.pick_of(GLOBAL + g::MODE);
    }

    fn process_chunk(&mut self, events: &[InstEvent], from: usize, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        let n = l.len();
        let bpm = ctx.bpm.clamp(1.0, 999.0);
        let spb = self.sr as f64 * 60.0 / bpm;
        let b0 = if ctx.playing { ctx.beat + from as f64 / spb } else { self.free_beat };
        let abs0 = (b0 * spb).round() as i64;
        // mode switches release what the old mode played live
        let mode = self.pick_of(GLOBAL + g::MODE);
        if mode != self.mode {
            self.release_live();
            self.mode = mode;
        }
        self.nev = 0;
        self.nkicks = 0;
        if ctx.playing && self.gv(g::SEQ) >= 0.5 {
            self.compile(b0, abs0, n, spb);
        }
        self.live(events, from, from + n, b0, spb, ctx.playing);
        self.repeats(abs0, n, spb, ctx.playing);
        self.sort_events();
        let cap = self.cap;
        self.lane_buf.fill(0.0);
        self.mix.fill(0.0);
        let mut pos = 0usize;
        for ei in 0..self.nev {
            let e = self.evs[ei];
            let off = (e.off as usize).min(n);
            self.render_hits(pos, off);
            pos = off;
            match e.kind {
                EV_BASS_ON => self.bass_on(&e, off),
                EV_BASS_OFF => self.bass_off(e.key),
                _ => self.trigger(&e, off),
            }
        }
        self.render_hits(pos, n);
        if let Some(h) = self.hook.as_mut() {
            for li in 0..N_LANES {
                if h.has(li) && self.values[lane(li, l::S_LEVEL)] > 0.0 {
                    h.render(li, &mut self.lane_buf[li * cap..li * cap + n]);
                    if self.lane_buf[li * cap..li * cap + n].iter().any(|&x| x != 0.0) {
                        self.lanes[li].hold = (STRIP_HOLD_S * self.sr) as u32;
                    }
                }
            }
        }
        self.strips(n);
        let sub = ProcessCtx { sample_rate: ctx.sample_rate, bpm, beat: b0, playing: ctx.playing };
        self.main(l, r, &sub);
        self.t += n as u64;
        if !ctx.playing {
            self.free_beat += n as f64 / spb;
        }
    }
}

impl Instrument for Pulse {
    /// The host's data hand-over (a values box, a pattern bank or a user groove), as
    /// [`Pulse::swap_data`].
    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        Pulse::swap_data(self, data)
    }

    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        self.sr = sample_rate.clamp(8_000.0, 384_000.0);
        self.cap = max_block.clamp(16, 8192);
        self.hits = vec![Hit::default(); N_LANES * SLOTS];
        self.lanes = vec![LaneState::default(); N_LANES];
        self.lane_buf = vec![0.0; N_LANES * self.cap];
        self.mix = vec![0.0; MIX_BUFS * 2 * self.cap];
        self.rumble.prepare(self.sr);
        self.room.prepare(self.sr, self.cap);
        self.echo.prepare(self.sr, self.cap);
        self.pushed = [f32::NAN; 4];
        self.tilt_c = SvfCoefs::new(700.0, 0.5, self.sr);
        if let Some(h) = self.hook.as_mut() {
            h.prepare(self.sr, self.cap);
        }
        self.t = 0;
        self.free_beat = 0.0;
        self.rescan_spans();
        self.ready = true;
        self.reset_state();
    }

    fn process(&mut self, events: &[InstEvent], l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        let _nd = NoDenormals::new();
        let n = l.len().min(r.len());
        if !self.ready {
            l.fill(0.0);
            r.fill(0.0);
            return;
        }
        let mut at = 0;
        while at < n {
            let end = (at + self.cap).min(n);
            self.process_chunk(events, at, &mut l[at..end], &mut r[at..end], ctx);
            at = end;
        }
        if self.guard.process(&mut l[..n], &mut r[..n]) == kit::GuardResult::Fault {
            self.reset_state();
        }
    }

    fn set_plugin_param(&mut self, param_id: u32, normalized: f32) {
        let i = param_id as usize;
        if i >= COUNT || !normalized.is_finite() {
            return;
        }
        let d = &self.defs[i];
        self.values[i] = kit::sanitize_one(d, kit::from_normalized(d, normalized.clamp(0.0, 1.0)));
    }
}
