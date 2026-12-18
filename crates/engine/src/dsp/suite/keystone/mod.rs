//! **Keystone**: music theory you can play. A note processor that sits in front of any
//! instrument and works on notes before they reach it: keeps what you play in key, turns one
//! finger into a chord, writes progressions, basslines and hooks that follow those chords,
//! arpeggiates and strums them, grooves them and reshapes them. Every stage runs live while the
//! song plays; [`Keystone::print`] writes exactly what you heard as notes, and the genre pattern
//! library ([`library`]) prints any style's bassline, chords or arp as a standard .mid file
//! ([`midi`]). Design: the project's `stinstudio-suite/keystone.md`.
//!
//! The chain runs in a fixed order, each stage with its own on/off row:
//! Scale → Chords → one generator (Progression, Bass or Melody) → Arp → Strum → Groove →
//! Reshape. Generators play *plans* ([`plan`]): rhythm plus roles (root, fifth, approach,
//! chord...) that become pitches only at note-on time, from the chord sounding then (a held
//! chord, the device's own progression slot, or a linked leader's chord).
//!
//! Real time: [`Keystone::process`] takes the block's input events and writes at most
//! [`MAX_OUT`] output events, sorted by offset, into a [`NoteBuf`] the caller owns; nothing is
//! allocated, locked or logged. Every note-on is tracked in a fixed active table so every one
//! gets its note-off: transport stop, loop jumps and generator changes end generated notes in
//! the same block, stage changes re-voice held keys, [`Keystone::reset`] ends everything.
//! Overflow drops new note-ons (counted in [`Keystone::dropped`]), never note-offs (they wait for
//! the next block). Timing is computed from the transport beat, so the output does not depend
//! on the block size (to one sample).
//!
//! The 8 big controls (rows 0–7) mean the nearest thing for every stage at once: COMPLEXITY is
//! chord size, bass roles and melody colour; DENSITY drops or adds notes; ENERGY is velocity and
//! accents; MOVEMENT is voice leading, bass octave jumps and melody leaps; FEEL is swing and
//! lay-back; RANGE is register; VARIATION is fills, repeats with change and arp mutation.
//!
//! **Read mode** (the old Chords insert): [`KeystoneRead`] passes audio untouched, so an old
//! project's bounce is bit-identical; the chord timeline stays `chord_coach`'s.
//!
//! **Tools verbs** (`transform.rs`): [`tools::apply_verb`] runs the Piano roll's Tools verbs
//! for Keystone's Print path with the exact code and order `transformNotes` uses, so a Print
//! with a stage set to a verb's settings equals the Tools strip byte for byte.
//!
//! # Plugging in
//! Needs StinStudio's shared code, not built here:
//! - The channel note-effect slot (engine routing that runs a note processor between a
//!   channel's notes and its instrument, also for hosted plugins), `FxKind::Keystone` for Read
//!   plus the Chords alias, catalog rows, project migration of old Chords inserts.
//! - UI: the Arch, the 8-control face, deep pages, Teach overlay, Audition piano (rows exist:
//!   `teach`, `audition`, `page`), Dice/Print buttons, the pattern browser.
//! - Song data the engine fills through setters: [`Keystone::set_song_key`],
//!   [`Keystone::set_kick_mask`] (Pulse's kick lane or a detected kick), [`Keystone::set_section`]
//!   (Compass tags), [`Keystone::set_rhythm`] (onsets of another channel),
//!   [`Keystone::set_groove_lock`] (Pulse's swing or a channel's extracted template),
//!   [`Keystone::set_link`] (a leader's [`LinkBus`]).
//! - Progression helpers that read other engine data: Take from audio (`chord_loops`), Fit to
//!   melody/song/vocal (`harmonize`, `song_harmony`, `note_track`), Next-chord ranking by
//!   `harmonize.rs` costs (its transition table is private there).
//! - `ops.rs` calling [`tools::apply_verb`] so the Tools strip and Keystone share one function
//!   (today both run the same `transform.rs` verbs in the same order; the test proves equality).

//!
//! # Not built yet (pure note code that can follow)
//! - Reshape's Recombine, Connect, Time warp, Bounce, Glide and live LFO (Print reaches Chop,
//!   Glue and LFO through the Tools verbs today); the arp's Euclid gate; per-step arp lanes
//!   beyond the pattern grid (velocity, gate, octave, chance, tie are built).
//! - Melody's drawn contour (the four seeded contours are built) and an 8-candidate picker UI
//!   ([`plan::best_hook`] gives the best seed and its score parts).
//! - Groove's half-time/double-time for live input (generators honour it), Eco limits.

#![allow(clippy::new_without_default)]

pub mod library;
pub mod midi;
pub mod params;
pub mod plan;
pub mod presets;
pub mod styles;
pub mod theory;
pub mod tools;

#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use super::kit::{self, from_normalized};
use crate::processor::{FxData, InstEvent, InstMsg, ProcessCtx, Processor};
use params::{idx, N, PLAN_ROWS, TABLE};
use plan::{hash, unit, Plan, PlanInput, Role, REG_BASS, REG_MELODY};
use styles::{ARP_RATES, TEMPLATES};
use theory::{Chord, Key, Voiced};

pub use params::TABLE as PARAMS;

/// Most events one block's output carries (the engine's instrument event cap).
pub const MAX_OUT: usize = crate::processor::MAX_INST_EVENTS;
/// Output slots kept for note-offs.
const OFF_RESERVE: usize = 256;
/// Pending events (future note-ons and note-offs).
const QCAP: usize = 4096;
/// Queue slots kept for note-offs.
const Q_RESERVE: usize = 512;
/// Sounding notes tracked.
const ACTIVE: usize = 256;
/// Keys held (or latched) at once.
const HELD: usize = 32;
/// Notes one held key can sound.
const OUTS: usize = 12;

/// Where a note came from (for per-source counters and stop rules).
const SRC_LIVE: u8 = 0;
const SRC_GEN: u8 = 1;
const SRC_ARP: u8 = 2;

/// One block's output events.
pub struct NoteBuf {
    pub ev: [InstEvent; MAX_OUT],
    pub n: usize,
}

impl Default for NoteBuf {
    fn default() -> Self {
        Self { ev: [InstEvent { offset: 0, msg: InstMsg::Bend(0.5) }; MAX_OUT], n: 0 }
    }
}

impl NoteBuf {
    pub fn events(&self) -> &[InstEvent] {
        &self.ev[..self.n]
    }
}

/// A leader's chord, shared with its followers: single writer, lock-free readers.
#[derive(Default)]
pub struct LinkBus {
    cur: AtomicU32,
    next: AtomicU32,
}

impl LinkBus {
    pub fn publish(&self, cur: &Chord, next: &Chord) {
        self.cur.store(cur.pack(), Ordering::Relaxed);
        self.next.store(next.pack(), Ordering::Relaxed);
    }

    pub fn read(&self) -> Option<(Chord, Chord)> {
        let c = Chord::unpack(self.cur.load(Ordering::Relaxed))?;
        let n = Chord::unpack(self.next.load(Ordering::Relaxed)).unwrap_or(c);
        Some((c, n))
    }
}

/// One step of the arp's pattern grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridStep {
    /// Rows (chord note 1..8, wrapping up an octave) that play on this step.
    pub rows: u8,
    pub vel: f32,
    /// Gate as a share of the step.
    pub gate: f32,
    pub octave: i8,
    /// 0..1 chance the step plays.
    pub chance: f32,
    /// Hold into the next step (no new note-on there).
    pub tie: bool,
}

impl Default for GridStep {
    fn default() -> Self {
        Self { rows: 0, vel: 0.8, gate: 0.6, octave: 0, chance: 1.0, tie: false }
    }
}

#[derive(Clone, Copy, Debug)]
struct Q {
    t: u64,
    /// 0 note-off, 1 control, 2 note-on (the order at one sample).
    kind: u8,
    msg: InstMsg,
    gen: bool,
    seq: u32,
}

const Q0: Q = Q { t: 0, kind: 0, msg: InstMsg::Bend(0.5), gen: false, seq: 0 };

#[derive(Clone, Copy, Debug, Default)]
struct Act {
    key: u8,
    id: i32,
    gen: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct Held {
    in_key: u8,
    in_id: i32,
    vel: f32,
    order: u32,
    down: bool,
    /// Steers a generator or feeds the arp instead of sounding itself.
    steer: bool,
    zone: bool,
    pit: [i32; 8],
    np: u8,
    /// (key, id, delay in samples) of what it sounds.
    outs: [(u8, i32, u32); OUTS],
    nout: u8,
    t_on: u64,
}

/// The Keystone note processor.
pub struct Keystone {
    v: Box<[f32; N]>,
    prev: [f32; N],
    dirty: bool,
    plan_dirty: bool,
    restage: bool,
    panic: bool,
    plan: Box<Plan>,
    input: PlanInput,
    song_key: Option<Key>,
    lock: Option<styles::Template>,
    link: Option<Arc<LinkBus>>,
    learned: [[u8; 8]; 24],
    learned_n: [u8; 24],
    grid: [GridStep; 32],
    grid_len: usize,

    q: Box<[Q]>,
    nq: usize,
    scratch: Box<[Q]>,
    seq: u32,
    active: [Act; ACTIVE],
    nact: usize,
    held: [Held; HELD],
    nheld: usize,
    order: u32,
    next_id: i32,
    sustain: bool,
    pending_slot: Option<u8>,

    clock: u64,
    expect_beat: f64,
    was_playing: bool,
    last_rebuild: i64,
    free_beat: f64,
    arp_last: i64,
    arp_walk: i32,
    arp_had_pool: bool,
    counters: [u32; 3],
    voiced: Voiced,
    voiced_pack: u32,
    live_voiced: Voiced,
    dropped: u32,
}

impl Default for Keystone {
    fn default() -> Self {
        Self::new()
    }
}

impl Keystone {
    /// A new instance at the table's defaults (allocates: off the audio thread).
    pub fn new() -> Self {
        let mut s = Self {
            v: kit::values_box::<N>(&TABLE),
            prev: [0.0; N],
            dirty: true,
            plan_dirty: true,
            restage: false,
            panic: false,
            plan: Box::default(),
            input: PlanInput::default(),
            song_key: None,
            lock: None,
            link: None,
            learned: [[0; 8]; 24],
            learned_n: [0; 24],
            grid: [GridStep::default(); 32],
            grid_len: 16,
            q: vec![Q0; QCAP].into_boxed_slice(),
            nq: 0,
            scratch: vec![Q0; QCAP].into_boxed_slice(),
            seq: 0,
            active: [Act::default(); ACTIVE],
            nact: 0,
            held: [Held::default(); HELD],
            nheld: 0,
            order: 0,
            next_id: 1,
            sustain: false,
            pending_slot: None,
            clock: 0,
            expect_beat: 0.0,
            was_playing: false,
            last_rebuild: i64::MIN,
            free_beat: 0.0,
            arp_last: i64::MIN,
            arp_walk: 0,
            arp_had_pool: false,
            counters: [0; 3],
            voiced: Voiced::default(),
            voiced_pack: 0,
            live_voiced: Voiced::default(),
            dropped: 0,
        };
        // a default pattern grid: up, with an accent on each beat
        for i in 0..16 {
            s.grid[i] = GridStep { rows: 1 << (i % 4), vel: if i % 4 == 0 { 1.0 } else { 0.75 }, ..GridStep::default() };
        }
        s.prev.copy_from_slice(&s.v[..]);
        let v = *s.v;
        s.plan.build(&v, &s.input);
        s
    }

    // -----------------------------------------------------------------------------------------
    // settings (setters are audio-thread safe unless noted)
    // -----------------------------------------------------------------------------------------

    /// Nothing to allocate: all memory is held from [`Keystone::new`]. Kept for symmetry.
    pub fn prepare(&mut self, _sample_rate: f32, _max_block: usize) {}

    pub fn values(&self) -> &[f32] {
        &self.v[..]
    }

    /// A whole value set (sanitized).
    pub fn set_values(&mut self, v: &[f32]) {
        for (d, x) in self.v.iter_mut().zip(v) {
            *d = *x;
        }
        kit::sanitize(&TABLE, &mut self.v[..]);
        self.dirty = true;
    }

    /// One row, normalized 0..1 (automation, a learned controller).
    pub fn set_plugin_param(&mut self, param_id: u32, normalized: f32) {
        let i = param_id as usize;
        if i < N {
            self.v[i] = from_normalized(&TABLE[i], normalized);
            self.dirty = true;
        }
    }

    /// Takes a whole value set (`Box<[f32; N]>`) or a prebuilt plan (`Box<Plan>`, built off the
    /// audio thread with [`Plan::build`]); hands back the old one. Move only.
    pub fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        let (changed, back) = kit::swap_values::<N>(&mut self.v, data);
        if changed {
            kit::sanitize(&TABLE, &mut self.v[..]);
            self.dirty = true;
            return back;
        }
        let data = back?;
        match data.downcast::<Plan>() {
            Ok(mut p) => {
                std::mem::swap(&mut p, &mut self.plan);
                self.plan_dirty = false;
                Some(p)
            }
            Err(d) => Some(d),
        }
    }

    /// The song key the "Follow song key" row follows (`None`: the rows' own key).
    pub fn set_song_key(&mut self, key: Option<Key>) {
        self.song_key = key;
    }

    /// Kick 16ths of a bar (bit i = step i), from Pulse's kick lane or a detected kick channel.
    pub fn set_kick_mask(&mut self, mask: u16) {
        if self.input.kick != mask {
            self.input.kick = mask;
            self.plan_dirty = true;
        }
    }

    /// The song section from Compass (params::SECTIONS index; 0 = none).
    pub fn set_section(&mut self, s: u8) {
        if self.input.section != s {
            self.input.section = s.min(5);
            self.plan_dirty = true;
        }
    }

    /// Two bars of another channel's onsets for "Rhythm from channel".
    pub fn set_rhythm(&mut self, mask: u32) {
        if self.input.rhythm != mask {
            self.input.rhythm = mask;
            self.plan_dirty = true;
        }
    }

    /// Lock the groove to a template (Pulse's swing, another channel's timing); `None` uses
    /// the template row.
    pub fn set_groove_lock(&mut self, t: Option<styles::Template>) {
        self.lock = t;
    }

    /// Connect to a leader's bus (off the audio thread).
    pub fn set_link(&mut self, bus: Option<Arc<LinkBus>>) {
        self.link = bus;
    }

    /// Teach slot `slot` (0..24) a chord: intervals above its key (Chords "Learn").
    pub fn learn(&mut self, slot: usize, intervals: &[u8]) {
        if slot < 24 {
            let n = intervals.len().min(8);
            self.learned[slot][..n].copy_from_slice(&intervals[..n]);
            self.learned_n[slot] = n as u8;
        }
    }

    /// The arp's pattern grid (up to 32 steps).
    pub fn set_grid(&mut self, steps: &[GridStep]) {
        let n = steps.len().clamp(1, 32);
        self.grid[..n].copy_from_slice(&steps[..n]);
        self.grid_len = n;
    }

    /// Note-ons dropped by overflow since creation (for the UI badge).
    pub fn dropped(&self) -> u32 {
        self.dropped
    }

    /// Notes sounding now (for the tests and the stuck-note check).
    pub fn sounding(&self) -> usize {
        self.nact
    }

    /// The current plan (read only).
    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// The key in force: the song's when following it, else the rows'.
    pub fn key(&self) -> Key {
        if self.v[idx::FOLLOW_KEY] > 0.5 {
            if let Some(k) = self.song_key {
                return k;
            }
        }
        Key::new(self.v[idx::KEY].round() as u8, self.v[idx::SCALE].round() as usize)
    }

    /// Ends every note in the next block (bypass, device removal, preset load).
    pub fn reset(&mut self) {
        self.panic = true;
    }

    // -----------------------------------------------------------------------------------------
    // the audio callback
    // -----------------------------------------------------------------------------------------

    /// Processes one block: `input` sorted by offset (< `frames`), output into `out`.
    pub fn process(&mut self, input: &[InstEvent], frames: usize, ctx: &ProcessCtx, out: &mut NoteBuf) {
        out.n = 0;
        if frames == 0 {
            return;
        }
        let t0 = self.clock;
        let spb = (ctx.sample_rate.max(1.0) as f64) * 60.0 / ctx.bpm.clamp(1.0, 999.0);
        if self.dirty {
            self.apply_values();
        }
        let read = self.v[idx::PAGE].round() as usize == 9;
        if self.panic {
            self.panic = false;
            self.all_off(t0, false);
            self.nheld = 0;
        }
        let jumped = ctx.playing && self.was_playing && (ctx.beat - self.expect_beat).abs() > 1e-6;
        // while the transport runs on, blocks tile exactly: this block starts where the last
        // ended, so no grid event is missed or played twice whatever the block size
        let tiled = ProcessCtx { beat: if ctx.playing && self.was_playing && !jumped { self.expect_beat } else { ctx.beat }, ..*ctx };
        let ctx = &tiled;
        if (self.was_playing && !ctx.playing) || jumped || (ctx.playing && !self.was_playing) {
            self.stop_generated(t0);
            self.arp_last = i64::MIN;
            self.counters = [0; 3];
        }
        if self.restage {
            self.restage = false;
            self.stop_generated(t0);
            self.revoice_held(t0, ctx, spb);
        }
        if self.plan_dirty {
            let q = (ctx.beat * 4.0).floor() as i64;
            if !ctx.playing || q != self.last_rebuild {
                let v = *self.v;
                self.plan.build(&v, &self.input);
                self.plan_dirty = false;
                self.last_rebuild = q;
            }
        }
        if read {
            // Read: the insert view; notes pass untouched (tracked, so leaving Read ends them)
            self.drain(t0, frames, out);
            for e in input {
                if out.n >= MAX_OUT {
                    break;
                }
                match e.msg {
                    InstMsg::NoteOn { key, id, .. } => {
                        if self.nact >= ACTIVE {
                            continue;
                        }
                        self.active[self.nact] = Act { key, id, gen: false };
                        self.nact += 1;
                    }
                    InstMsg::NoteOff { key, id } => {
                        let Some(k) = self.active[..self.nact].iter().position(|a| a.key == key && a.id == id) else {
                            continue;
                        };
                        self.active[k] = self.active[self.nact - 1];
                        self.nact -= 1;
                    }
                    _ => {}
                }
                out.ev[out.n] = *e;
                out.n += 1;
            }
            self.finish(ctx, frames, spb);
            return;
        }
        for e in input {
            let t = t0 + e.offset.min(frames as u32 - 1) as u64;
            match e.msg {
                InstMsg::NoteOn { key, vel, id, .. } => self.key_down(t, key, vel, id, ctx, spb),
                InstMsg::NoteOff { key, id } => self.key_up(t, key, id),
                InstMsg::Control { cc: 64, value } => {
                    self.sustain = value >= 0.5;
                    if !self.sustain && self.hold_mode() == 4 {
                        self.release_up(t);
                    }
                }
                m => {
                    self.push_q(t, 1, m, false);
                }
            }
        }
        let gen = self.v[idx::GEN].round() as u8;
        let arp_on = self.v[idx::ARP_ON] > 0.5;
        if ctx.playing && gen > 0 && !(arp_on && gen == 1) {
            self.scan_plan(ctx, frames, spb);
        }
        if arp_on {
            self.run_arp(ctx, frames, spb);
        }
        // a leader publishes the chord it plays now
        if self.v[idx::LINK].round() as u8 == 1 {
            if let Some(bus) = &self.link {
                let pos = self.plan_pos(ctx.beat);
                let (c, n) = self.own_chords(pos);
                bus.publish(&c, &n);
            }
        }
        self.drain(t0, frames, out);
        self.finish(ctx, frames, spb);
    }

    fn finish(&mut self, ctx: &ProcessCtx, frames: usize, spb: f64) {
        self.clock += frames as u64;
        self.expect_beat = if ctx.playing { ctx.beat + frames as f64 / spb } else { ctx.beat };
        self.was_playing = ctx.playing;
        self.free_beat += frames as f64 / spb;
    }

    fn apply_values(&mut self) {
        self.dirty = false;
        kit::sanitize(&TABLE, &mut self.v[..]);
        let v = &self.v;
        let changed = |i: usize| (v[i] - self.prev[i]).abs() > 1e-9;
        if PLAN_ROWS.iter().any(|&i| changed(i)) {
            self.plan_dirty = true;
        }
        const STAGE: [usize; 17] = [
            idx::KEY,
            idx::SCALE,
            idx::FOLLOW_KEY,
            idx::SCALE_ON,
            idx::SNAP,
            idx::TRANSPOSE,
            idx::HARMONY,
            idx::CHORDS_ON,
            idx::LAYOUT,
            idx::VOICING,
            idx::INVERSION,
            idx::BASS_HAND,
            idx::GEN,
            idx::ARP_ON,
            idx::ZONE_SPLIT,
            idx::COMPLEXITY,
            idx::RANGE,
        ];
        if STAGE.iter().any(|&i| changed(i)) {
            self.restage = true;
        }
        if changed(idx::PAGE) && (v[idx::PAGE].round() as usize == 9 || self.prev[idx::PAGE].round() as usize == 9) {
            self.panic = true;
        }
        if changed(idx::HOLD) && v[idx::HOLD] < 0.5 {
            // hold switched off: what was latched stops
            self.restage = true;
        }
        self.prev.copy_from_slice(&self.v[..]);
    }

    fn hold_mode(&self) -> u8 {
        self.v[idx::HOLD].round() as u8
    }

    // -----------------------------------------------------------------------------------------
    // queue and active table
    // -----------------------------------------------------------------------------------------

    fn push_q(&mut self, t: u64, kind: u8, msg: InstMsg, gen: bool) -> bool {
        let limit = if kind == 0 { QCAP } else { QCAP - Q_RESERVE };
        if self.nq >= limit {
            if kind == 2 {
                self.dropped = self.dropped.wrapping_add(1);
            }
            return false;
        }
        self.seq = self.seq.wrapping_add(1);
        self.q[self.nq] = Q { t, kind, msg, gen, seq: self.seq };
        self.nq += 1;
        true
    }

    fn new_id(&mut self) -> i32 {
        self.next_id = if self.next_id >= (1 << 30) { 1 } else { self.next_id + 1 };
        self.next_id
    }

    /// A note-on at `t` and, when the length is known, its note-off. Returns the id.
    fn note(&mut self, t: u64, key: i32, vel: f32, len: Option<u64>, gen: bool) -> Option<(u8, i32)> {
        if self.nq + 2 > QCAP - Q_RESERVE {
            self.dropped = self.dropped.wrapping_add(1);
            return None;
        }
        let key = key.clamp(0, 127) as u8;
        let vel = vel.clamp(1.0 / 127.0, 1.0);
        let id = self.new_id();
        self.push_q(t, 2, InstMsg::NoteOn { key, vel, id, tuning: 0.0 }, gen);
        if let Some(l) = len {
            self.push_q(t + l.max(1), 0, InstMsg::NoteOff { key, id }, gen);
        }
        Some((key, id))
    }

    /// Every sounding note (generated only, or all) ends at `t`; their queued events go.
    fn stop_generated(&mut self, t: u64) {
        self.all_off(t, true);
    }

    fn all_off(&mut self, t: u64, gen_only: bool) {
        let mut m = 0;
        for i in 0..self.nq {
            let e = self.q[i];
            let keep = gen_only && !e.gen;
            if keep {
                self.q[m] = e;
                m += 1;
            }
        }
        self.nq = m;
        for i in 0..self.nact {
            let a = self.active[i];
            if !gen_only || a.gen {
                self.push_q(t, 0, InstMsg::NoteOff { key: a.key, id: a.id }, a.gen);
            }
        }
        if !gen_only {
            // queued note-offs of live notes went with the queue: their notes are all ended above
            for h in self.held[..self.nheld].iter_mut() {
                h.nout = 0;
            }
        }
    }

    fn drain(&mut self, t0: u64, frames: usize, out: &mut NoteBuf) {
        let end = t0 + frames as u64;
        let mut ns = 0;
        let mut m = 0;
        for i in 0..self.nq {
            let e = self.q[i];
            if e.t < end {
                self.scratch[ns] = e;
                ns += 1;
            } else {
                self.q[m] = e;
                m += 1;
            }
        }
        self.nq = m;
        self.scratch[..ns].sort_unstable_by_key(|e| (e.t, e.kind, e.seq));
        for i in 0..ns {
            let e = self.scratch[i];
            let off = e.t.saturating_sub(t0).min(frames as u64 - 1) as u32;
            match e.msg {
                InstMsg::NoteOn { key, id, .. } => {
                    if out.n >= MAX_OUT - OFF_RESERVE || self.nact >= ACTIVE {
                        self.dropped = self.dropped.wrapping_add(1);
                        continue;
                    }
                    self.active[self.nact] = Act { key, id, gen: e.gen };
                    self.nact += 1;
                    out.ev[out.n] = InstEvent { offset: off, msg: e.msg };
                    out.n += 1;
                }
                InstMsg::NoteOff { key, id } => {
                    let Some(k) = self.active[..self.nact].iter().position(|a| a.key == key && a.id == id) else {
                        continue;
                    };
                    if out.n >= MAX_OUT {
                        // no room: it ends at the start of the next block
                        let _ = self.push_q(end, 0, e.msg, e.gen);
                        continue;
                    }
                    self.active[k] = self.active[self.nact - 1];
                    self.nact -= 1;
                    out.ev[out.n] = InstEvent { offset: off, msg: e.msg };
                    out.n += 1;
                }
                _ => {
                    if out.n < MAX_OUT - OFF_RESERVE {
                        out.ev[out.n] = InstEvent { offset: off, msg: e.msg };
                        out.n += 1;
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // live input: Scale and Chords
    // -----------------------------------------------------------------------------------------

    /// Scale stage on one input key: the pitch it plays, or `None` when blocked.
    fn scale_pitch(&self, key: u8, zone: bool) -> Option<i32> {
        let k = self.key();
        let mut p = key as i32;
        if self.v[idx::SCALE_ON] > 0.5 || zone {
            match self.v[idx::SNAP].round() as u8 {
                1 if !k.contains(p) => return None,
                2 => p = theory::remap_white(&k, p)?,
                _ => p = k.snap(p),
            }
            let tr = self.v[idx::TRANSPOSE].round() as i32;
            if tr != 0 {
                p = k.transpose(p, tr);
            }
        }
        Some(p)
    }

    /// The notes one held key sounds (Scale harmony or a Chords chord).
    fn key_notes(&mut self, key: u8, zone: bool, out: &mut [i32; 8]) -> usize {
        let Some(p) = self.scale_pitch(key, zone) else {
            return 0;
        };
        let k = self.key();
        let cx = self.v[idx::COMPLEXITY];
        if self.v[idx::CHORDS_ON] > 0.5 && !zone {
            let n = theory::tones_for_colour((cx * 3.0).round() as i32);
            let chord = match self.v[idx::LAYOUT].round() as u8 {
                2 => {
                    let s = (key % 24) as usize;
                    let ln = self.learned_n[s] as usize;
                    if ln == 0 {
                        Chord::from_tones((p.rem_euclid(12)) as u8, &[0])
                    } else {
                        Chord::from_tones((p.rem_euclid(12)) as u8, &self.learned[s][..ln])
                    }
                }
                1 => {
                    let Some(w) = theory::remap_white(&k, key as i32) else {
                        return 0;
                    };
                    let (d, _) = k.degree_of(w);
                    theory::diatonic(&k, d, theory::Build::Thirds, n)
                }
                _ => {
                    let s = k.snap(p);
                    let (d, _) = k.degree_of(s);
                    theory::diatonic(&k, d, theory::Build::Thirds, n)
                }
            };
            let range = self.v[idx::RANGE];
            let center = p + 4 + ((range - 0.5) * 2.0).round() as i32 * 12;
            let lead = self.lead_mode();
            let vo = if lead >= 2 {
                theory::voice_lead(&chord, &k, self.v[idx::VOICING].round() as usize, center, Some(&self.live_voiced), lead)
            } else {
                theory::voice(&chord, &k, self.v[idx::VOICING].round() as usize, self.v[idx::INVERSION].round() as usize, center)
            };
            self.live_voiced = vo;
            let mut n = 0;
            if self.v[idx::BASS_HAND] > 0.5 {
                let mut b = vo.bottom() as i32 - 12;
                while b.rem_euclid(12) != chord.root as i32 {
                    b -= 1;
                }
                out[n] = b;
                n += 1;
            }
            for &x in vo.notes() {
                if n < 8 {
                    out[n] = x as i32;
                    n += 1;
                }
            }
            return n;
        }
        out[0] = p;
        let mut n = 1;
        let steps: &[i32] = match self.v[idx::HARMONY].round() as u8 {
            1 => &[2],
            2 => &[2, 4],
            3 => &[5],
            4 => &[7],
            5 => &[-3],
            _ => &[],
        };
        for &s in steps {
            out[n] = if s == 7 { p + 12 } else { k.transpose(p, s) };
            n += 1;
        }
        n
    }

    fn lead_mode(&self) -> usize {
        match self.v[idx::LEAD].round() as usize {
            0 => {
                if self.v[idx::MOVEMENT] < 0.5 {
                    2
                } else {
                    1
                }
            }
            l => l,
        }
    }

    fn key_down(&mut self, t: u64, key: u8, vel: f32, id: i32, ctx: &ProcessCtx, spb: f64) {
        // slot switch keys (C0..G0)
        if self.v[idx::SLOT_BY_NOTE] > 0.5 && (12..20).contains(&key) {
            self.pending_slot = Some(key - 12);
            return;
        }
        let split = self.v[idx::ZONE_SPLIT].round() as u8;
        let zone = split > 0 && key >= split;
        let hold = self.hold_mode();
        // toggle: the same key again stops it
        if hold == 2 {
            if let Some(i) = self.held[..self.nheld].iter().position(|h| h.in_key == key && !h.down) {
                self.release(i, t);
                return;
            }
        }
        // latch: a new chord (nothing held down) replaces the latched one
        if hold == 1 && !self.held[..self.nheld].iter().any(|h| h.down) {
            let mut i = 0;
            while i < self.nheld {
                if !self.held[i].down {
                    self.release(i, t);
                } else {
                    i += 1;
                }
            }
        }
        if self.nheld >= HELD {
            self.dropped = self.dropped.wrapping_add(1);
            return;
        }
        let mut pit = [0i32; 8];
        let np = self.key_notes(key, zone, &mut pit);
        let gen = self.v[idx::GEN].round() as u8;
        let arp = self.v[idx::ARP_ON] > 0.5;
        let steer = !zone && (gen > 0 || arp);
        self.order = self.order.wrapping_add(1);
        let mut h = Held {
            in_key: key,
            in_id: id,
            vel,
            order: self.order,
            down: true,
            steer,
            zone,
            pit,
            np: np as u8,
            outs: [(0, 0, 0); OUTS],
            nout: 0,
            t_on: t,
        };
        if !steer && np > 0 {
            let n = self.emit_group(t, &pit[..np], vel, None, SRC_LIVE, t ^ key as u64, ctx, spb, &mut h.outs);
            h.nout = n as u8;
        }
        if arp && steer && !self.arp_had_pool && !ctx.playing && self.v[idx::ARP_RETRIG] > 0.5 {
            // the arp starts on the first key
            self.free_beat = -((t - self.clock) as f64) / spb;
            self.arp_last = i64::MIN;
        }
        self.held[self.nheld] = h;
        self.nheld += 1;
    }

    fn key_up(&mut self, t: u64, key: u8, id: i32) {
        let Some(i) = self.held[..self.nheld].iter().position(|h| h.in_id == id && h.in_key == key && h.down) else {
            return;
        };
        self.held[i].down = false;
        let keep = match self.hold_mode() {
            1 | 2 => true,
            4 => self.sustain,
            _ => false,
        };
        if !keep {
            self.release(i, t);
        }
    }

    /// Pedal up: everything not held down ends.
    fn release_up(&mut self, t: u64) {
        let mut i = 0;
        while i < self.nheld {
            if !self.held[i].down {
                self.release(i, t);
            } else {
                i += 1;
            }
        }
    }

    fn release(&mut self, i: usize, t: u64) {
        let h = self.held[i];
        for &(key, id, d) in &h.outs[..h.nout as usize] {
            let on = h.t_on + d as u64;
            let off = (t + d as u64).max(on + 1);
            self.push_q(off, 0, InstMsg::NoteOff { key, id }, false);
        }
        self.held[i] = self.held[self.nheld - 1];
        self.nheld -= 1;
    }

    /// Stage settings changed: held keys end and sound again with the new settings.
    fn revoice_held(&mut self, t: u64, ctx: &ProcessCtx, spb: f64) {
        for i in 0..self.nheld {
            let h = self.held[i];
            for &(key, id, _) in &h.outs[..h.nout as usize] {
                self.push_q(t, 0, InstMsg::NoteOff { key, id }, false);
            }
            let mut pit = [0i32; 8];
            let np = self.key_notes(h.in_key, h.zone, &mut pit);
            let gen = self.v[idx::GEN].round() as u8;
            let steer = !h.zone && (gen > 0 || self.v[idx::ARP_ON] > 0.5);
            let mut outs = [(0u8, 0i32, 0u32); OUTS];
            let n = if !steer && np > 0 {
                self.emit_group(t, &pit[..np], h.vel, None, SRC_LIVE, t ^ h.in_key as u64, ctx, spb, &mut outs)
            } else {
                0
            };
            let hh = &mut self.held[i];
            hh.pit = pit;
            hh.np = np as u8;
            hh.steer = steer;
            hh.outs = outs;
            hh.nout = n as u8;
            hh.t_on = t;
        }
    }

    // -----------------------------------------------------------------------------------------
    // Strum, Groove (live part) and Reshape: every note goes through here
    // -----------------------------------------------------------------------------------------

    /// Sounds a group of pitches that start together at `t`. `len`: known length in samples
    /// (generated and arp notes), `None` for a held key (its note-off comes on release; what
    /// it sounds is recorded in `rec`). Returns how many notes were recorded.
    #[allow(clippy::too_many_arguments)]
    fn emit_group(
        &mut self,
        t: u64,
        pitches: &[i32],
        vel: f32,
        len: Option<u64>,
        src: u8,
        salt: u64,
        ctx: &ProcessCtx,
        spb: f64,
        rec: &mut [(u8, i32, u32); OUTS],
    ) -> usize {
        let v = *self.v;
        let sr = ctx.sample_rate as f64;
        let ms = |x: f64| (x * 0.001 * sr).max(0.0) as u64;
        let reshape = v[idx::RESHAPE_ON] > 0.5;
        let seed = v[idx::SEED] as u64;
        let mut vel = vel;
        let mut t = t;
        // reshape: every N, chance
        if reshape {
            let c = self.counters[src as usize];
            self.counters[src as usize] = c.wrapping_add(1);
            let every = v[idx::EVERY].round().max(1.0) as u32;
            if c % every != 0 {
                return 0;
            }
            if unit(hash(seed, 0xC4A ^ src as u64, salt)) >= v[idx::CHANCE] {
                return 0;
            }
            let (lo, hi) = (v[idx::VEL_MIN], v[idx::VEL_MAX]);
            if hi > lo {
                vel = lo + (hi - lo) * vel;
            }
        }
        // groove on live input: late only (it cannot be early)
        if src == SRC_LIVE {
            let late = v[idx::FEEL] as f64 * 8.0 + if v[idx::GROOVE_ON] > 0.5 { v[idx::PUSH_MS].max(0.0) as f64 } else { 0.0 };
            let human = if v[idx::GROOVE_ON] > 0.5 { v[idx::HUMAN_MS] as f64 * unit(hash(seed, 0x4A, salt)) as f64 } else { 0.0 };
            t += ms(late + human);
        }
        if v[idx::GROOVE_ON] > 0.5 && v[idx::HUMAN_VEL] > 0.0 {
            vel *= 1.0 + (unit(hash(seed, 0x7E1, salt)) - 0.5) * v[idx::HUMAN_VEL] * 0.6;
        }
        // order for the strum
        let mut ps = [0i32; 8];
        let n = pitches.len().min(8);
        ps[..n].copy_from_slice(&pitches[..n]);
        ps[..n].sort_unstable();
        let strum = v[idx::STRUM_ON] > 0.5 && n > 1;
        let down = match v[idx::STRUM_DIR].round() as u8 {
            1 => true,
            2 => {
                let beat = (t - self.clock) as f64 / spb + ctx.beat;
                (beat.floor() as i64) % 2 == 1
            }
            3 => hash(seed, 0x57, salt) & 1 == 1,
            _ => false,
        };
        if strum && down {
            ps[..n].reverse();
        }
        let k = self.key();
        let ratchet = if reshape { v[idx::RATCHET].round().max(1.0) as u64 } else { 1 };
        let echoes = if reshape { v[idx::ECHO].round() as u32 } else { 0 };
        let echo_beats = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0][v[idx::ECHO_TIME].round().clamp(0.0, 5.0) as usize];
        let echo_t = (echo_beats * spb) as u64;
        let mut nrec = 0;
        for (i, &p0) in ps[..n].iter().enumerate() {
            let mut p = p0;
            if reshape {
                if v[idx::FLIP] > 0.5 {
                    let c = 60 + ((v[idx::RANGE] - 0.5) * 24.0) as i32;
                    p = k.snap(2 * c - p);
                }
                let (lo, hi) = (v[idx::LIMIT_LO].round() as i32, v[idx::LIMIT_HI].round() as i32);
                if hi - lo >= 12 {
                    while p < lo {
                        p += 12;
                    }
                    while p > hi {
                        p -= 12;
                    }
                } else if hi >= lo {
                    p = p.clamp(lo, hi);
                }
            }
            let frac = if n > 1 { i as f64 / (n - 1) as f64 } else { 0.0 };
            let mut d = 0u64;
            let mut nv = vel;
            if strum {
                let curve = v[idx::STRUM_CURVE] as f64;
                let shaped = frac.powf(2f64.powf(-curve * 1.5));
                d = ms(v[idx::STRUM_MS] as f64 * shaped);
                nv *= 1.0 + v[idx::STRUM_RAMP] * (frac as f32 - 0.5);
            }
            // ornament: a grace note a scale step above, just before
            if reshape && v[idx::ORNAMENT] > 0.0 && unit(hash(seed, 0x09A ^ i as u64, salt)) < v[idx::ORNAMENT] {
                let g = ms(28.0);
                if src == SRC_LIVE {
                    self.note(t + d, k.transpose(p, 1), nv * 0.7, Some(g), false);
                    d += g;
                } else {
                    let gt = (t + d).saturating_sub(g).max(self.clock);
                    self.note(gt, k.transpose(p, 1), nv * 0.7, Some(g.min(t + d - gt).max(1)), true);
                }
            }
            let span = if reshape { v[idx::SPAN].round() as u8 } else { 0 };
            let len_eff = match (len, span) {
                (Some(l), 1) => Some((l as f64 * 0.35).max(spb * 0.06) as u64),
                (Some(l), 3) => Some((l as f64 * 1.6) as u64),
                (None, 1) => Some((spb * 0.2) as u64),
                (l, _) => l,
            };
            let gen = src != SRC_LIVE;
            if ratchet > 1 {
                let whole = len_eff.unwrap_or((spb * 0.25) as u64 * ratchet);
                let piece = (whole / ratchet).max(2);
                for r in 0..ratchet {
                    self.note(t + d + r * piece, p, nv * if r == 0 { 1.0 } else { 0.85 }, Some((piece * 3 / 4).max(1)), gen);
                }
            } else if let Some((key, id)) = self.note(t + d, p, nv, len_eff, gen) {
                if len_eff.is_none() && nrec < OUTS {
                    rec[nrec] = (key, id, d as u32);
                    nrec += 1;
                }
            }
            // echo: repeats a scale step apart (or the same note), fading, bounded by count
            let decay = 1.0 - v[idx::ECHO_DECAY] * 0.8;
            let step = v[idx::ECHO_PITCH].round() as i32;
            let el = len_eff.unwrap_or(echo_t * 9 / 10).min(echo_t * 9 / 10).max(1);
            for e in 1..=echoes {
                let ev = nv * decay.powi(e as i32);
                if ev < 0.02 {
                    break;
                }
                self.note(t + d + echo_t * e as u64, k.transpose(p, step * e as i32), ev, Some(el), true);
            }
        }
        nrec
    }

    // -----------------------------------------------------------------------------------------
    // generators
    // -----------------------------------------------------------------------------------------

    fn speed(&self) -> f64 {
        match self.v[idx::SPEED].round() as u8 {
            1 => 0.5,
            2 => 2.0,
            _ => 1.0,
        }
    }

    fn plan_pos(&self, beat: f64) -> f64 {
        beat * self.speed()
    }

    /// The chord of the device's own progression at plan beat `pos`, and the next one.
    fn own_chords(&self, pos: f64) -> (Chord, Chord) {
        let k = self.key();
        let i = self.plan.chord_at(pos);
        let c = self.pal_chord(&k, i);
        let n = self.pal_chord(&k, (i + 1) % self.plan.nch.max(1));
        (c, n)
    }

    fn pal_chord(&self, k: &Key, i: usize) -> Chord {
        let pc = &self.plan.ch[i.min(self.plan.nch.saturating_sub(1))];
        let mut c = theory::diatonic(k, pc.pc.deg as i32, pc.pc.build, theory::tones_for_colour(pc.colour as i32));
        // Mood dark: borrowed iv in a major key, flat VI for vi
        let mood = self.v[idx::MOOD];
        if mood < -0.33 && k.scale == theory::MAJ && pc.pc.build == theory::Build::Thirds {
            if pc.pc.deg == 3 {
                c.tones[1] = 3; // IV → iv
            } else if pc.pc.deg == 5 && mood < -0.66 {
                c = Chord::from_tones((c.root + 11) % 12, &[0, 4, 7]); // vi → bVI
            }
        }
        c
    }

    /// The chords generators follow at plan beat `pos`: a linked leader's, the held chord, or
    /// the device's own progression.
    fn chords_now(&self, pos: f64) -> (Chord, Chord) {
        if self.v[idx::LINK].round() as u8 == 2 {
            if let Some(bus) = &self.link {
                if let Some(c) = bus.read() {
                    return c;
                }
            }
        }
        let mut ps = [0i32; 32];
        let mut n = 0;
        for h in &self.held[..self.nheld] {
            if h.steer {
                for &p in &h.pit[..h.np as usize] {
                    if n < 32 {
                        ps[n] = p;
                        n += 1;
                    }
                }
            }
        }
        if n > 0 && self.v[idx::GEN] > 0.5 {
            if let Some(c) = theory::chord_of_pitches(&ps[..n]) {
                return (c, c);
            }
        }
        self.own_chords(pos)
    }

    fn voicing_for(&mut self, c: &Chord, k: &Key, store: bool) -> Voiced {
        let pack = c.pack();
        if store && pack == self.voiced_pack && self.voiced.n > 0 {
            return self.voiced;
        }
        let center = 60 + ((self.v[idx::RANGE] - 0.5) * 24.0).round() as i32;
        let lead = self.lead_mode();
        let kind = self.v[idx::VOICING].round() as usize;
        let vo = if lead >= 2 {
            theory::voice_lead(c, k, kind, center, Some(&self.voiced), lead)
        } else {
            theory::voice(c, k, kind, self.v[idx::INVERSION].round() as usize, center)
        };
        if store {
            self.voiced = vo;
            self.voiced_pack = pack;
        }
        vo
    }

    /// Pitches of a role against the chords sounding.
    fn resolve(&mut self, role: Role, reg: u8, cur: &Chord, next: &Chord, out: &mut [i32; 8]) -> usize {
        let k = self.key();
        let range = self.v[idx::RANGE];
        let lowest = |pc: u8, lo: i32| {
            let mut p = lo;
            while p.rem_euclid(12) != pc as i32 {
                p += 1;
            }
            p
        };
        let tone = |c: &Chord, want: &[u8], fallback_steps: i32, root_p: i32| -> i32 {
            for &t in c.tones() {
                if want.contains(&(t % 12)) {
                    return root_p + (t % 12) as i32 + if t >= 12 { 12 } else { 0 };
                }
            }
            k.transpose(root_p, fallback_steps)
        };
        match reg {
            REG_BASS => {
                let lo = 28 + (range * 16.0).round() as i32;
                let r = lowest(cur.root, lo);
                out[0] = match role {
                    Role::Low => {
                        if r - 12 >= 24 {
                            r - 12
                        } else {
                            r
                        }
                    }
                    Role::Oct => r + 12,
                    Role::Fifth => tone(cur, &[7, 6, 8], 4, r),
                    Role::Third => tone(cur, &[3, 4], 2, r),
                    Role::Seventh => tone(cur, &[10, 11], 6, r),
                    Role::Ninth => r + 12 + (k.transpose(r, 1) - r),
                    Role::Approach => {
                        let nr = lowest(next.root, lo);
                        let nr = if (nr - r).abs() > 6 && nr - 12 >= lo - 2 { nr - 12 } else { nr };
                        k.transpose(nr, -1)
                    }
                    Role::Passing => k.transpose(r, 1),
                    Role::Next => lowest(next.root, lo),
                    Role::Deg(d) => {
                        let (rd, _) = k.degree_of(r);
                        k.pitch_of_degree(rd + d as i32)
                    }
                    _ => r,
                };
                1
            }
            REG_MELODY => {
                let lo = 60 + ((range - 0.5) * 24.0).round() as i32;
                let r = lowest(cur.root, lo);
                let (rd, _) = k.degree_of(k.snap(r));
                out[0] = match role {
                    Role::Deg(d) => k.pitch_of_degree(rd + d as i32),
                    _ => r,
                };
                1
            }
            _ => {
                let (c, store) = if role == Role::ChordNext { (*next, false) } else { (*cur, true) };
                let vo = self.voicing_for(&c, &k, store);
                let bass_lo = {
                    let mut b = vo.bottom() as i32 - 3;
                    while b.rem_euclid(12) != c.root as i32 {
                        b -= 1;
                    }
                    b
                };
                match role {
                    Role::Chord | Role::ChordNext => {
                        let n = vo.n as usize;
                        for (o, &x) in out.iter_mut().zip(vo.notes()) {
                            *o = x as i32;
                        }
                        n
                    }
                    Role::Top => {
                        out[0] = vo.top() as i32;
                        1
                    }
                    Role::BassLo => {
                        out[0] = bass_lo;
                        1
                    }
                    Role::BassHi => {
                        out[0] = bass_lo + 12;
                        1
                    }
                    Role::Root | Role::Third | Role::Fifth | Role::Seventh | Role::Ninth | Role::Oct => {
                        let want: &[u8] = match role {
                            Role::Third => &[3, 4],
                            Role::Fifth => &[7, 6, 8],
                            Role::Seventh => &[10, 11],
                            Role::Ninth => &[2, 1],
                            _ => &[0],
                        };
                        let base = lowest(c.root, vo.bottom() as i32 - 11).max(0);
                        let mut p = tone(&c, want, 1, base);
                        if role == Role::Oct {
                            p = base + 12;
                        }
                        while p < vo.bottom() as i32 {
                            p += 12;
                        }
                        out[0] = p;
                        1
                    }
                    _ => {
                        out[0] = vo.bottom() as i32;
                        1
                    }
                }
            }
        }
    }

    /// Timing shift (beats) of a grid note: swing, template, push/pull, FEEL lay-back.
    fn groove_shift(&self, grid: u8, accent_vel: &mut f32) -> f64 {
        let v = &self.v;
        let groove = v[idx::GROOVE_ON] > 0.5;
        let feel = v[idx::FEEL] as f64;
        let swing = if groove { v[idx::SWING] as f64 } else { 50.0 } + feel * 12.0;
        let s = (swing / 100.0).clamp(0.5, 0.8);
        let g = grid as usize % 16;
        let mut sh = 0.0;
        if v[idx::SWING_GRID].round() as u8 == 1 {
            if g % 4 == 2 {
                sh += (s - 0.5) * 1.0;
            }
        } else if g % 2 == 1 {
            sh += (s - 0.5) * 0.5;
        }
        if groove {
            let tp = match &self.lock {
                Some(t) => *t,
                None => TEMPLATES[(v[idx::TEMPLATE].round() as usize).min(TEMPLATES.len() - 1)],
            };
            sh += tp.off[g] as f64 * 0.25;
            *accent_vel *= tp.vel[g];
        }
        sh
    }

    fn scan_plan(&mut self, ctx: &ProcessCtx, frames: usize, spb: f64) {
        let f = self.speed();
        let len = self.plan.len;
        let p0 = ctx.beat * f;
        let p1 = (ctx.beat + frames as f64 / spb) * f;
        // slot switches land on the next bar
        if let Some(s) = self.pending_slot {
            let bar0 = (p0 / 4.0).floor();
            let crosses = (p1 / 4.0).floor() > bar0 || (p0 / 4.0 - bar0).abs() < 1e-9;
            if crosses {
                self.pending_slot = None;
                self.v[idx::SLOT] = s as f32;
                self.prev[idx::SLOT] = s as f32;
                let v = *self.v;
                self.plan.build(&v, &self.input);
            }
        }
        let v = *self.v;
        let seed = v[idx::SEED] as u64;
        let energy = v[idx::ENERGY];
        let push_b = if v[idx::GROOVE_ON] > 0.5 { v[idx::PUSH_MS] as f64 * 0.001 * ctx.bpm / 60.0 } else { 0.0 };
        let human_b = if v[idx::GROOVE_ON] > 0.5 { v[idx::HUMAN_MS] as f64 * 0.001 * ctx.bpm / 60.0 } else { 0.0 };
        let feel_b = v[idx::FEEL] as f64 * 0.008 * ctx.bpm / 60.0;
        for i in 0..self.plan.n {
            let e = self.plan.ev[i];
            let mut vel_scale = 1.0f32;
            let eff = e.beat + self.groove_shift(e.grid, &mut vel_scale) + (push_b + feel_b) * f;
            let k = ((p0 - eff) / len).ceil();
            let tb = eff + k * len;
            if !(tb >= p0 && tb < p1) {
                continue;
            }
            let k = k as i64;
            let human = human_b * f * unit(hash(seed, 0x4B ^ i as u64, k as u64)) as f64;
            let off = (((tb + human - p0) / f) * spb).ceil().max(0.0) as u64;
            let t = self.clock + off;
            let at = (e.beat + k as f64 * len).rem_euclid(len);
            let (cur, next) = self.chords_now(at);
            let mut ps = [0i32; 8];
            let n = self.resolve(e.role, e.reg, &cur, &next, &mut ps);
            let base = if e.accent { e.vel.max(0.92) } else { e.vel * (0.6 + 0.4 * energy) };
            let vel = if e.accent { base * (0.85 + 0.15 * energy) } else { base } * vel_scale;
            let l = ((e.len / f) * spb).max(1.0) as u64;
            let mut rec = [(0u8, 0i32, 0u32); OUTS];
            let salt = (k as u64).wrapping_mul(1 << 12) ^ i as u64;
            self.emit_group(t, &ps[..n], vel, Some(l), SRC_GEN, salt, ctx, spb, &mut rec);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Arp
    // -----------------------------------------------------------------------------------------

    fn run_arp(&mut self, ctx: &ProcessCtx, frames: usize, spb: f64) {
        let v = *self.v;
        // the pool: held notes in pitch order (and press order), or the progression's chord
        let mut pool = [0i32; 16];
        let mut played = [0i32; 16];
        let mut n = 0;
        let mut vel = 0.0f32;
        let mut ord = [(0u32, 0i32); 16];
        for h in &self.held[..self.nheld] {
            if h.steer {
                for &p in &h.pit[..h.np as usize] {
                    if n < 16 && !pool[..n].contains(&p) {
                        pool[n] = p;
                        ord[n] = (h.order, p);
                        n += 1;
                    }
                }
                vel = vel.max(h.vel);
            }
        }
        let from_prog = n == 0 && ctx.playing && v[idx::GEN].round() as u8 == 1;
        if from_prog {
            let (c, _) = self.own_chords(self.plan_pos(ctx.beat));
            let k = self.key();
            let vo = self.voicing_for(&c, &k, true);
            for &x in vo.notes() {
                if n < 16 {
                    pool[n] = x as i32;
                    ord[n] = (n as u32, x as i32);
                    n += 1;
                }
            }
            vel = 0.8;
        }
        let had = self.arp_had_pool;
        self.arp_had_pool = n > 0;
        if n == 0 {
            if !had {
                self.arp_last = i64::MIN;
            }
            return;
        }
        pool[..n].sort_unstable();
        ord[..n].sort_unstable();
        for i in 0..n {
            played[i] = ord[i].1;
        }
        // COMPLEXITY: how many chord notes the arp uses
        let use_n = n.min(2 + (v[idx::COMPLEXITY] * 6.0).round() as usize).max(1);
        let oct = v[idx::ARP_OCT].round().clamp(1.0, 4.0) as usize;
        let m = (use_n * oct).min(32);
        let rate = ARP_RATES[(v[idx::ARP_RATE].round() as usize).min(ARP_RATES.len() - 1)].1;
        let b0 = if ctx.playing { ctx.beat } else { self.free_beat };
        let b1 = b0 + frames as f64 / spb;
        let mut kk = (b0 / rate - 1e-9).ceil() as i64;
        if self.arp_last != i64::MIN && kk <= self.arp_last {
            kk = self.arp_last + 1;
        }
        let order = v[idx::ARP_ORDER].round() as usize;
        let ratchet = v[idx::ARP_RATCHET].round().max(1.0) as i64;
        let gate = v[idx::ARP_GATE] as f64;
        let seed = v[idx::SEED] as u64;
        let k = self.key();
        let energy = v[idx::ENERGY];
        let mut guard = 0;
        while (kk as f64) * rate < b1 && guard < 256 {
            guard += 1;
            let tb0 = kk as f64 * rate;
            let grid = ((tb0 * 4.0).round() as i64).rem_euclid(16) as u8;
            let on_grid = ((tb0 * 4.0) - (tb0 * 4.0).round()).abs() < 1e-6;
            let mut vs = 1.0f32;
            let sh = if on_grid { self.groove_shift(grid, &mut vs) } else { 0.0 };
            let tb = tb0 + sh;
            let off = ((tb - b0) * spb).ceil().max(0.0) as u64;
            let t = self.clock + off;
            self.arp_last = kk;
            let step = kk;
            kk += 1;
            // DENSITY below 0.6 drops weak steps
            let dens = v[idx::DENSITY];
            if dens < 0.6 && grid % 4 != 0 && unit(hash(seed, 0xA4D, step as u64)) > dens / 0.6 {
                continue;
            }
            let mut ps = [0i32; 8];
            let mut np = 0;
            let mut step_gate = gate;
            let mut step_vel = vel * if (tb0 - tb0.round()).abs() < 1e-6 { 0.8 + 0.2 * energy + 0.1 } else { 0.75 + 0.15 * energy } * vs;
            let pick = |i: usize| -> i32 { pool[i % use_n] + 12 * (i / use_n) as i32 };
            let mm = m.max(1);
            let s = step.rem_euclid(1 << 20) as usize;
            match order {
                11 => {
                    for i in 0..use_n.min(8) {
                        ps[np] = pool[i];
                        np += 1;
                    }
                }
                10 => {
                    let i = s % (n.min(use_n) * oct);
                    ps[0] = played[i % n.min(use_n)] + 12 * (i / n.min(use_n)) as i32;
                    np = 1;
                }
                16 => {
                    let r = hash(seed, 0xA11, step as u64);
                    self.arp_walk += if r & 1 == 0 { 1 } else { -1 };
                    if self.arp_walk < 0 {
                        self.arp_walk = 1.min(mm as i32 - 1);
                    }
                    if self.arp_walk >= mm as i32 {
                        self.arp_walk = (mm as i32 - 2).max(0);
                    }
                    ps[0] = pick(self.arp_walk as usize);
                    np = 1;
                }
                18 | 19 => {
                    let span = (k.len() * oct) as i32;
                    let i = (s as i32) % span.max(1);
                    ps[0] = if order == 18 { k.transpose(pool[0], i) } else { k.transpose(pool[n - 1], -i) };
                    np = 1;
                }
                20 => {
                    let g = self.grid[s % self.grid_len];
                    if g.tie || g.rows == 0 || unit(hash(seed, 0x6D1, step as u64)) >= g.chance {
                        continue;
                    }
                    for r in 0..8 {
                        if g.rows & (1 << r) != 0 && np < 8 {
                            ps[np] = pool[r % n] + 12 * (r / n) as i32 + 12 * g.octave as i32;
                            np += 1;
                        }
                    }
                    // a tie on the next step holds this one over it
                    let mut ties = 0;
                    while ties < self.grid_len && self.grid[(s + 1 + ties) % self.grid_len].tie {
                        ties += 1;
                    }
                    step_gate = (g.gate as f64 + ties as f64).min(8.0);
                    step_vel = vel * g.vel;
                }
                _ => {
                    ps[0] = pick(arp_index(order, s, mm, seed, step));
                    np = 1;
                }
            }
            if np == 0 {
                continue;
            }
            // VARIATION: some steps take a neighbour
            if order != 11 && order != 20 && unit(hash(seed, 0x707, step as u64)) < v[idx::VARIATION] * 0.3 {
                ps[0] = k.transpose(ps[0], 1);
            }
            let rn = ratchet.max(1) as u64;
            let step_len = (rate * spb) as u64;
            let piece = (step_len / rn).max(1);
            let l = ((piece as f64) * step_gate).max(1.0) as u64;
            for r in 0..rn {
                let mut rec = [(0u8, 0i32, 0u32); OUTS];
                let salt = (step as u64).wrapping_mul(16) ^ r;
                self.emit_group(
                    t + r * piece,
                    &ps[..np],
                    step_vel * if r == 0 { 1.0 } else { 0.85 },
                    Some(l),
                    SRC_ARP,
                    salt,
                    ctx,
                    spb,
                    &mut rec,
                );
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Print (off the audio thread)
    // -----------------------------------------------------------------------------------------

    /// Renders `bars` bars of this setting from the song start, with `held` keys pressed from
    /// the start, and returns what it played as notes (beats from the start). This *is* the
    /// live engine run offline, so Print equals live.
    pub fn print(values: &[f32], song_key: Option<Key>, input: PlanInput, bars: u32, bpm: f64, held: &[u8]) -> Vec<PatNote> {
        let sr = 48_000.0f32;
        let mut ks = Keystone::new();
        ks.set_values(values);
        ks.set_song_key(song_key);
        ks.input = input;
        ks.plan_dirty = true;
        let spb = sr as f64 * 60.0 / bpm;
        let total = (bars as f64 * 4.0 * spb).round() as u64;
        let mut out = Box::<NoteBuf>::default();
        let mut open: Vec<(i32, u8, f32, u64)> = Vec::new();
        let mut notes = Vec::new();
        let bs = 256usize;
        let mut pos = 0u64;
        let mut first = true;
        while pos < total {
            let n = bs.min((total - pos) as usize);
            let ctx = ProcessCtx { sample_rate: sr, bpm, beat: pos as f64 / spb, playing: true };
            let mut inp: Vec<InstEvent> = Vec::new();
            if first {
                for (i, &k) in held.iter().enumerate() {
                    inp.push(InstEvent { offset: 0, msg: InstMsg::NoteOn { key: k, vel: 0.8, id: 1_000_000 + i as i32, tuning: 0.0 } });
                }
                first = false;
            }
            ks.process(&inp, n, &ctx, &mut out);
            for e in out.events() {
                let at = pos + e.offset as u64;
                match e.msg {
                    InstMsg::NoteOn { key, vel, id, .. } => open.push((id, key, vel, at)),
                    InstMsg::NoteOff { id, .. } => {
                        if let Some(i) = open.iter().position(|o| o.0 == id) {
                            let (_, key, vel, s) = open.remove(i);
                            notes.push(PatNote { beat: s as f64 / spb, len: (at - s) as f64 / spb, key, vel });
                        }
                    }
                    _ => {}
                }
            }
            pos += n as u64;
        }
        for (_, key, vel, s) in open {
            notes.push(PatNote { beat: s as f64 / spb, len: (total - s) as f64 / spb, key, vel });
        }
        notes.sort_by(|a, b| a.beat.partial_cmp(&b.beat).unwrap().then(a.key.cmp(&b.key)));
        notes
    }
}

/// One printed note: start and length in beats, MIDI key, velocity 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PatNote {
    pub beat: f64,
    pub len: f64,
    pub key: u8,
    pub vel: f32,
}

/// The pool index an arp order plays on step `s` of a pool of `m` notes.
pub fn arp_index(order: usize, s: usize, m: usize, seed: u64, step: i64) -> usize {
    if m <= 1 {
        return 0;
    }
    let conv = |j: usize| if j % 2 == 0 { j / 2 } else { m - 1 - j / 2 };
    match order {
        1 => m - 1 - s % m,
        2 => {
            let p = 2 * m - 2;
            let i = s % p;
            if i < m {
                i
            } else {
                p - i
            }
        }
        3 => {
            let i = s % (2 * m);
            if i < m {
                i
            } else {
                2 * m - 1 - i
            }
        }
        4 => {
            let p = 2 * m - 2;
            let i = s % p;
            m - 1 - if i < m { i } else { p - i }
        }
        5 => {
            let i = s % (2 * m);
            m - 1 - if i < m { i } else { 2 * m - 1 - i }
        }
        6 => conv(s % m),
        7 => conv(m - 1 - s % m),
        8 => {
            let i = s % (2 * m);
            if i < m {
                conv(i)
            } else {
                conv(2 * m - 1 - i)
            }
        }
        9 => {
            let mid = (m - 1) / 2;
            let j = s % m;
            let o = j.div_ceil(2);
            if j % 2 == 1 {
                (mid + o).min(m - 1)
            } else {
                mid.saturating_sub(o)
            }
        }
        12 => {
            // low thumb: the lowest note between each of the others, top down
            let j = s % (2 * (m - 1));
            if j % 2 == 0 {
                0
            } else {
                m - 1 - (j / 2) % (m - 1)
            }
        }
        13 => {
            // high pinky: the top note between each of the others, bottom up
            let j = s % (2 * (m - 1));
            if j % 2 == 0 {
                m - 1
            } else {
                (j / 2) % (m - 1)
            }
        }
        14 => {
            let j = s % (2 * (m - 1));
            if j % 2 == 0 {
                0
            } else {
                1 + (j / 2) % (m - 1)
            }
        }
        15 => {
            let j = s % (2 * (m - 1));
            if j % 2 == 0 {
                m - 1
            } else {
                (m - 2) - (j / 2) % (m - 1)
            }
        }
        17 => (hash(seed, 0xA12, step as u64) % m as u64) as usize,
        _ => s % m,
    }
}

// ---------------------------------------------------------------------------------------------
// Read mode on a mixer insert
// ---------------------------------------------------------------------------------------------

/// Keystone in Read mode on a mixer insert (today's Chords insert): audio passes untouched.
/// The chord timeline it shows is `chord_coach`'s, gathered by the engine
/// (`Engine::insert_chords`), unchanged.
#[derive(Default)]
pub struct KeystoneRead;

impl Processor for KeystoneRead {
    fn prepare(&mut self, _sample_rate: f32, _max_block: usize) {}
    fn process(&mut self, _l: &mut [f32], _r: &mut [f32], _ctx: &ProcessCtx) {}
}
