//! **Contour**: every tempo-synced or triggered movement, by mode (design:
//! `stinstudio-suite/contour.md`). One device, one clock, one set of curves.
//!
//! ```text
//!            ┌ Draw   (10 lanes, bands, Time lane)                    ┐
//! in ─ clock ┼ Pump   (32 curves, low/high)     | Classic Pump         ┼─ 30 ms crossfade ─ mix (dry delayed) ─ out ─ Guard
//!            ┼ Time   (36 + 36 slots, scratch)  | Classic Warp, Half-Speed
//!            ┼ Filter (36 types, dual)          | Classic Filter       ┤
//!            └ Trance Gate (steps, Euclid, bands)                     ┘
//! ```
//!
//! - **Modes** (`mode` row): Draw ([`draw`]), Pump ([`pump`]), Time ([`time`]), Filter
//!   ([`filt`]), Trance Gate ([`gate`]). The engine effects Contour absorbs play as compat
//!   voices ([`compat`]) picked by each mode's voice row: Pump "Classic", Time "Classic Warp"
//!   and "Half-Speed", Filter "Classic". A compat voice is the untouched engine processor,
//!   called on whole host blocks, and its output leaves Contour unchanged (MIX and Output
//!   belong to the Contour voices; the old effects keep their own mix rows), so old projects
//!   render bit for bit what they did (`tests.rs`).
//! - **Clock** ([`clock`]): Sync (the song's beat), MIDI (note-ons restart the curves; with
//!   note numbers, notes switch patterns and slots on the quantise grid) or Audio (a kick,
//!   snare, hats or custom band-pass detector on the sidechain or the own input). Swing from
//!   the row or the song ([`Contour::set_song_swing`]).
//! - **Latency**: a constant [`LAT`] (2) samples for every Contour voice, so switching modes
//!   never moves the track; a compat voice reports the old effect's own (Pump, Half, Filter 0,
//!   Warp 2). A switch between voices of different latency crossfades across that 2-sample
//!   offset (inaudible in a 30 ms fade).
//! - **Data**: values arrive as `Box<[f32; N]>` (a preset or a whole set), curves as
//!   `Box<`[`data::Patterns`]`>`, Warp's maps for the Classic Warp voice as Warp takes them, all
//!   through `swap_data`; single rows through `set_plugin_param(row, normalized)`.
//!
//! # Plugging in
//! Left for StinStudio's shared code (each already has an input here, tested with supplied
//! values):
//! - `FxKind::Contour` in the catalog / device registry and `takes_key`; the panel, faces
//!   ([`params::FACES`], [`params::TIPS`]) and score editor; Extract (worker-thread analysis
//!   that writes a [`data::Patterns`]).
//! - Project migration: an old `FxKind::Pump` / `Warp` / `Half` / `Filter` insert opens as
//!   Contour with `mode` and the voice row set, its old parameter block through
//!   [`Contour::set_classic_params`] (or `Processor::set_params` once the mode is set), Warp's
//!   maps through `swap_data`, automation remapped to the old block; "Unlock full mode".
//! - The `note_events` hook (note numbers and velocities): [`Contour::note_events`] takes them.
//!   Today the engine calls only `note_ons` (offsets), which triggers but cannot switch
//!   patterns or hold keys.
//! - The Send lane (lanes as modulators of other devices): needs an engine modulation-output
//!   route. The Draw lane values are exposed in `meters` (slots 8..17) for it.
//! - Song data: swing ([`Contour::set_song_swing`]), key and scale for the Pitch lane's snap
//!   ([`Contour::set_scale`]).
//! - Gyre's phaser / flanger cores (the Liquid lane uses a private stand-in, `util.rs`), Forge's
//!   Squash core (private compressor), Wear's noise and digital cores (private), and drive
//!   oversampling in the Drive lane (1× for now).

pub mod clock;
pub mod compat;
pub mod data;
pub mod draw;
pub mod filt;
pub mod filters;
pub mod gate;
pub mod params;
pub mod presets;
pub mod pump;
pub mod time;
pub mod util;

#[cfg(test)]
mod tests;

use crate::processor::{FxData, NoDenormals, ParamBlock, ProcessCtx, Processor, METERS};

use super::kit::{self, choice, from_normalized, sanitize, sanitize_one, Guard, Smooth};
use crate::dsp::shared::pumpcurve::DETECTORS;
use clock::{Clock, ClockSet, NoteEvent};
use compat::{Compat, Voice};
use data::Patterns;
use draw::{Draw, DrawSet};
use filt::{FilterMode, FilterSet};
use gate::{GateMode, GateSet};
use params::*;
use pump::{PumpMode, PumpSet};
use time::{TimeMode, TimeSet};
use util::Lat;

/// Latency of every Contour voice, samples.
pub const LAT: usize = draw::LAT;
/// Mode and voice changes crossfade over this.
pub const MODE_XF_MS: f32 = 30.0;

/// What renders the sound: a Contour mode or a compat voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Draw,
    Pump,
    Time,
    Filter,
    Gate,
    Classic(Voice),
}

impl Engine {
    /// The engine the rows select.
    pub fn of(v: &[f32; N]) -> Engine {
        match choice(v[idx::MODE], MODES.len()) {
            MODE_DRAW => Engine::Draw,
            MODE_PUMP => match choice(v[idx::PUMP_VOICE], PUMP_VOICES.len()) {
                0 => Engine::Pump,
                _ => Engine::Classic(Voice::Pump),
            },
            MODE_TIME => match choice(v[idx::TIME_VOICE], TIME_VOICES.len()) {
                0 => Engine::Time,
                1 => Engine::Classic(Voice::Warp),
                _ => Engine::Classic(Voice::Half),
            },
            MODE_FILTER => match choice(v[idx::FILTER_VOICE], FILTER_VOICES.len()) {
                0 => Engine::Filter,
                _ => Engine::Classic(Voice::Filter),
            },
            _ => Engine::Gate,
        }
    }
}

/// Resolved controls of every mode (rebuilt when a value changes).
#[derive(Clone, Copy, Debug)]
struct Sets {
    clock: ClockSet,
    draw: DrawSet,
    pump: PumpSet,
    time: TimeSet,
    filt: FilterSet,
    gate: GateSet,
}

/// The five Contour voices.
#[derive(Default)]
struct Modes {
    draw: Draw,
    pump: PumpMode,
    time: TimeMode,
    filt: FilterMode,
    gate: GateMode,
}

impl Modes {
    fn prepare(&mut self, sr: f32) {
        self.draw.prepare(sr);
        self.pump.prepare(sr);
        self.time.prepare(sr);
        self.filt.prepare(sr);
        self.gate.prepare(sr);
    }

    fn control(&mut self, s: &Sets) {
        self.draw.control(&s.draw);
        self.pump.control(&s.pump);
        self.filt.control(&s.filt);
        self.gate.control(&s.gate);
    }

    fn reset(&mut self, e: Engine) {
        match e {
            Engine::Draw => self.draw.reset(),
            Engine::Pump => self.pump.reset(),
            Engine::Time => self.time.reset(),
            Engine::Filter => self.filt.reset(),
            Engine::Gate => self.gate.reset(),
            Engine::Classic(_) => {}
        }
    }

    /// One frame of a Contour voice (`Classic` never comes here).
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn tick(&mut self, e: Engine, x: [f32; 2], key: f32, ck: &clock::Tick, s: &Sets, pats: &Patterns, pat: usize) -> [f32; 2] {
        match e {
            Engine::Draw => self.draw.tick(x, ck, &s.draw, pats),
            Engine::Pump => self.pump.tick(x, ck, &s.pump),
            Engine::Time => self.time.tick(x, ck, &s.time, pats),
            Engine::Filter => self.filt.tick(x, key, ck, &s.filt, pats, pat),
            Engine::Gate => self.gate.tick(x, ck, &s.gate, pats, pat),
            Engine::Classic(_) => x,
        }
    }
}

pub struct Contour {
    sr: f32,
    max_block: usize,
    v: Box<[f32; N]>,
    pats: Box<Patterns>,
    sets: Sets,
    dirty: bool,
    clock: Clock,
    modes: Modes,
    compat: Compat,
    cur: Engine,
    prev: Option<Engine>,
    xf: f32,
    xf_step: f32,
    mix: Smooth,
    out: Smooth,
    dry: Lat<LAT>,
    guard: Guard,
    song_swing: f32,
    buf: [Vec<f32>; 6],
    meter_u: [f32; 10],
}

impl Default for Contour {
    fn default() -> Self {
        Self::new()
    }
}

/// The clock settings the rows say.
fn clock_set(v: &[f32; N], song_swing: f32) -> ClockSet {
    let time = choice(v[idx::MODE], MODES.len()) == MODE_TIME;
    let swing = if v[idx::SWING_SONG] >= 0.5 { song_swing as f64 } else { v[idx::SWING] as f64 / 100.0 };
    ClockSet {
        trigger: choice(v[idx::TRIGGER], TRIGGERS.len()),
        swing: swing.clamp(0.0, 0.75),
        retrig: v[idx::RETRIG] >= 0.5,
        held: v[idx::HELD] >= 0.5,
        det: choice(v[idx::DET], DETECTORS.len()),
        det_hz: v[idx::DET_FREQ],
        thr: crate::dsp::db_to_gain(v[idx::DET_THR]),
        hold_s: v[idx::DET_HOLD] * 0.001,
        sidechain: choice(v[idx::DET_SRC], SOURCES.len()) == 0,
        switch: v[idx::SWITCH] >= 0.5,
        // C of the octave row, C-2 = note 0 (so "3" is C3 = 60)
        base_note: (12 * choice(v[idx::OCT], OCTAVES.len())) as u8,
        span: if time { data::SLOTS } else { data::PATTERNS },
        // Time quantises its own slot changes (its "Slot change" row)
        quant: if time { 0.0 } else { QUANT_BEATS[choice(v[idx::QUANT], QUANT_BEATS.len())] },
    }
}

fn sets_of(v: &[f32; N], sr: f32, song_swing: f32) -> Sets {
    Sets {
        clock: clock_set(v, song_swing),
        draw: DrawSet::from(v, sr),
        pump: PumpSet::from(v),
        time: TimeSet::from(v, sr),
        filt: FilterSet::from(v),
        gate: GateSet::from(v),
    }
}

impl Contour {
    /// Defaults and the factory patterns (off the audio thread).
    pub fn new() -> Self {
        let v = params::defaults();
        let sets = sets_of(&v, 48_000.0, 0.0);
        let cur = Engine::of(&v);
        Contour {
            sr: 48_000.0,
            max_block: 0,
            v,
            pats: Patterns::factory(),
            sets,
            dirty: true,
            clock: Clock::default(),
            modes: Modes::default(),
            compat: Compat::default(),
            cur,
            prev: None,
            xf: 1.0,
            xf_step: 1.0,
            mix: Smooth::default(),
            out: Smooth::default(),
            dry: Lat::default(),
            guard: Guard::default(),
            song_swing: 0.0,
            buf: Default::default(),
            meter_u: [0.0; 10],
        }
    }

    /// A whole value set in table order (tests, off-thread setup). A short set keeps the rest.
    pub fn set_values(&mut self, v: &[f32]) {
        let n = v.len().min(N);
        self.v[..n].copy_from_slice(&v[..n]);
        sanitize(&PARAMS, &mut self.v[..]);
        self.dirty = true;
    }

    pub fn values(&self) -> &[f32; N] {
        &self.v
    }

    /// One row by id, in its own units (tests, off-thread setup). Unknown ids are ignored.
    pub fn set(&mut self, id: &str, value: f32) {
        if let Some(i) = kit::index_of(&PARAMS, id) {
            self.v[i] = sanitize_one(&PARAMS[i], value);
            self.dirty = true;
        }
    }

    /// The curves (off the audio thread; on it, send `Box<Patterns>` through `swap_data`).
    pub fn set_patterns(&mut self, p: Box<Patterns>) {
        self.pats = p;
    }

    pub fn patterns(&self) -> &Patterns {
        &self.pats
    }

    /// The song's swing, 0..0.75 of a sixteenth (used with "Follow song swing").
    pub fn set_song_swing(&mut self, s: f32) {
        self.song_swing = if s.is_finite() { s.clamp(0.0, 0.75) } else { 0.0 };
        self.dirty = true;
    }

    /// The song's scale for the Pitch lane's snap: root 0..11 and a 12-bit mask (bit 0 = the
    /// root); `None` snaps to semitones.
    pub fn set_scale(&mut self, scale: Option<(u8, u16)>) {
        self.modes.draw.scale = scale.map(|(r, m)| (r % 12, m & 0xFFF));
    }

    /// This block's notes with numbers and velocities (velocity 0 = note-off): the
    /// `note_events` hook. Call before `process`, like `note_ons`.
    pub fn note_events(&mut self, ev: &[NoteEvent]) {
        self.clock.note_events(ev);
    }

    /// An old effect's parameter block for its compat voice (the migration path).
    pub fn set_classic_params(&mut self, voice: Voice, pb: &ParamBlock) {
        self.compat.set_params(voice, pb);
    }

    /// The engine playing now.
    pub fn engine(&self) -> Engine {
        self.cur
    }

    /// The pattern playing now (a note's choice or the row).
    pub fn pattern(&self) -> usize {
        self.clock.pattern(choice(self.v[idx::PATTERN], data::PATTERNS))
    }

    /// Time mode's slots playing now (time, volume).
    pub fn time_slots(&self) -> (usize, usize) {
        self.modes.time.slots()
    }

    fn refresh(&mut self) {
        self.sets = sets_of(&self.v, self.sr, self.song_swing);
        self.modes.control(&self.sets);
        let mix = if self.cur == Engine::Pump { 1.0 } else { self.v[idx::MIX] / 100.0 };
        self.mix.set(mix);
        self.out.set(crate::dsp::db_to_gain(self.v[idx::OUT]));
        self.dirty = false;
    }

    fn end_fade(&mut self) {
        if let Some(p) = self.prev.take() {
            match p {
                Engine::Classic(v) => self.compat.reset(v),
                e => self.modes.reset(e),
            }
        }
    }

    /// Blocks longer than `max_block` (a host breaking the contract) run in pieces.
    fn chunks(&mut self, l: &mut [f32], r: &mut [f32], key: Option<&[f32]>, ctx: &ProcessCtx) {
        let n = l.len().min(r.len());
        let mb = self.max_block.max(1);
        if n <= mb {
            return self.run(l, r, key, ctx);
        }
        let mut at = 0;
        while at < n {
            let end = (at + mb).min(n);
            let cx = ProcessCtx { beat: ctx.beat + at as f64 * ctx.bpm / 60.0 / self.sr as f64, ..*ctx };
            let k = key.filter(|k| k.len() >= end).map(|k| &k[at..end]);
            self.run(&mut l[at..end], &mut r[at..end], k, &cx);
            at = end;
        }
    }

    fn run(&mut self, l: &mut [f32], r: &mut [f32], key: Option<&[f32]>, ctx: &ProcessCtx) {
        let _ftz = NoDenormals::new();
        let n = l.len().min(r.len()).min(self.max_block);
        if n == 0 {
            return;
        }
        let (l, r) = (&mut l[..n], &mut r[..n]);
        let key = key.filter(|k| k.len() >= n).map(|k| &k[..n]);
        // engine changes crossfade
        let want = Engine::of(&self.v);
        if want != self.cur {
            self.end_fade();
            self.prev = Some(self.cur);
            self.cur = want;
            self.xf = 0.0;
            self.dirty = true;
        }
        if self.dirty {
            self.refresh();
        }
        self.modes.draw.park_idle();
        // a compat voice alone: the old effect, untouched
        if let (Engine::Classic(v), None) = (self.cur, self.prev) {
            self.compat.process(v, l, r, key, ctx);
            let _ = self.guard.process(l, r);
            return;
        }
        let [dl, dr, al, ar, bl, br] = &mut self.buf;
        dl[..n].copy_from_slice(l);
        dr[..n].copy_from_slice(r);
        // compat voices in a fade render whole blocks first
        for (e, ol, or) in [(Some(self.cur), &mut *al, &mut *ar), (self.prev, &mut *bl, &mut *br)] {
            if let Some(Engine::Classic(v)) = e {
                ol[..n].copy_from_slice(&dl[..n]);
                or[..n].copy_from_slice(&dr[..n]);
                self.compat.process(v, &mut ol[..n], &mut or[..n], key, ctx);
            }
        }
        let row = choice(self.v[idx::PATTERN], data::PATTERNS);
        self.clock.begin(ctx, &self.sets.clock, row);
        let lat_b = LAT as f64 * ctx.bpm.max(1.0) / 60.0 / self.sr as f64;
        let s = self.sets;
        let pats = &*self.pats;
        let rows = (s.time.tslot, s.time.vslot);
        for i in 0..n {
            let x = [dl[i], dr[i]];
            let mono = 0.5 * (x[0] + x[1]);
            let k = key.map_or(mono, |k| k[i]);
            let det_in = if s.clock.sidechain { k } else { mono };
            let ck = self.clock.tick(i as u32, det_in, ctx, &s.clock, lat_b);
            let pat = self.clock.pattern(row);
            self.modes.draw.set_pattern(pat);
            match self.clock.chosen {
                Some(c) => self.modes.time.request(c, c),
                None => self.modes.time.request(rows.0, rows.1),
            }
            let y_cur = match self.cur {
                Engine::Classic(_) => [al[i], ar[i]],
                e => self.modes.tick(e, x, k, &ck, &s, pats, pat),
            };
            let y = match self.prev {
                None => y_cur,
                Some(p) => {
                    let y_prev = match p {
                        Engine::Classic(_) => [bl[i], br[i]],
                        e => self.modes.tick(e, x, k, &ck, &s, pats, pat),
                    };
                    self.xf = (self.xf + self.xf_step).min(1.0);
                    let g = self.xf;
                    [y_prev[0] + (y_cur[0] - y_prev[0]) * g, y_prev[1] + (y_cur[1] - y_prev[1]) * g]
                }
            };
            let d = self.dry.tick(x);
            let m = self.mix.next();
            let o = self.out.next();
            l[i] = (d[0] + (y[0] - d[0]) * m) * o;
            r[i] = (d[1] + (y[1] - d[1]) * m) * o;
        }
        self.clock.end(n as u32);
        if self.prev.is_some() && self.xf >= 1.0 {
            self.end_fade();
        }
        self.meter_u = self.modes.draw.meter_u;
        let _ = self.guard.process(l, r);
    }
}

impl Processor for Contour {
    fn prepare(&mut self, sr: f32, max_block: usize) {
        self.sr = sr;
        self.max_block = max_block.max(1);
        for b in &mut self.buf {
            *b = vec![0.0; self.max_block];
        }
        self.clock.prepare(sr);
        self.modes.prepare(sr);
        self.compat.prepare(sr, self.max_block);
        self.xf_step = 1.0 / (MODE_XF_MS * 0.001 * sr);
        self.mix.set_time(20.0, sr);
        self.out.set_time(20.0, sr);
        self.cur = Engine::of(&self.v);
        self.prev = None;
        self.xf = 1.0;
        self.refresh();
        self.mix.snap(self.mix.target());
        self.out.snap(self.out.target());
        self.dry.reset();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        self.chunks(l, r, None, ctx);
    }

    fn process_keyed(&mut self, l: &mut [f32], r: &mut [f32], key: &[f32], ctx: &ProcessCtx) {
        self.chunks(l, r, Some(key), ctx);
    }

    /// An old effect's parameter block, for the compat voice the rows select.
    fn set_params(&mut self, p: &ParamBlock) {
        if let Engine::Classic(v) = Engine::of(&self.v) {
            self.compat.set_params(v, p);
        }
    }

    /// Row `param_id` of [`params::PARAMS`] to `normalized` 0..1.
    fn set_plugin_param(&mut self, param_id: u32, normalized: f32) {
        let i = param_id as usize;
        if i >= N || !normalized.is_finite() {
            return;
        }
        let d = &PARAMS[i];
        self.v[i] = sanitize_one(d, from_normalized(d, normalized.clamp(0.0, 1.0)));
        self.dirty = true;
    }

    /// A value set (`Box<[f32; N]>`), new curves (`Box<Patterns>`), or Warp's maps for the
    /// Classic Warp voice. The old data comes back to be dropped off the audio thread.
    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        let (changed, back) = kit::swap_values::<N>(&mut self.v, data);
        if changed {
            sanitize(&PARAMS, &mut self.v[..]);
            self.dirty = true;
            return back;
        }
        let data = back?;
        let data = match data.downcast::<crate::dsp::suite::kit::SongData>() {
            Ok(s) => {
                self.set_scale(s.key.map(|k| (k, crate::pitch::scale_mask(s.scale))));
                return Some(s);
            }
            Err(d) => d,
        };
        match data.downcast::<Patterns>() {
            Ok(p) => Some(std::mem::replace(&mut self.pats, p) as FxData),
            Err(other) => self.compat.warp.swap_data(other),
        }
    }

    fn note_ons(&mut self, offsets: &[u32]) {
        self.clock.note_ons(offsets);
        self.compat.pump.note_ons(offsets);
        self.compat.warp.note_ons(offsets);
        self.compat.half.note_ons(offsets);
        self.compat.filter.note_ons(offsets);
    }

    fn note_events(&mut self, ev: &[(u32, u8, f32)]) {
        Contour::note_events(self, ev);
        self.compat.warp.fx.note_events(ev);
    }

    fn reset(&mut self) {
        self.clock.reset();
        for e in [Engine::Draw, Engine::Pump, Engine::Time, Engine::Filter, Engine::Gate] {
            self.modes.reset(e);
        }
        for v in [Voice::Pump, Voice::Warp, Voice::Half, Voice::Filter] {
            self.compat.reset(v);
        }
        self.prev = None;
        self.xf = 1.0;
        self.dry.reset();
        self.mix.snap(self.mix.target());
        self.out.snap(self.out.target());
    }

    fn latency_samples(&self) -> usize {
        match Engine::of(&self.v) {
            Engine::Classic(v) => self.compat.latency(v),
            _ => LAT,
        }
    }

    fn tail_samples(&self) -> Option<usize> {
        let sr = self.sr as f64;
        match Engine::of(&self.v) {
            Engine::Classic(v) => self.compat.tail(v),
            // the Time lane's history plus the lane filters' ring
            Engine::Draw => Some((draw::TIME_LANE_S as f64 * sr) as usize + LAT + (0.5 * sr) as usize),
            // a held loop plays on through silence
            Engine::Time if self.sets.time.hold != 0 => None,
            Engine::Time => Some((time::TIME_S as f64 * sr) as usize + LAT),
            // resonance and the combs ring out
            Engine::Filter => Some(LAT + sr as usize),
            Engine::Pump | Engine::Gate => Some(LAT + (0.05 * sr) as usize),
        }
    }

    fn runs_in_silence(&self, keyed: bool) -> bool {
        match Engine::of(&self.v) {
            Engine::Classic(Voice::Pump) => self.compat.pump.fx.runs_in_silence(keyed),
            Engine::Classic(Voice::Warp) => self.compat.warp.fx.runs_in_silence(keyed),
            Engine::Classic(Voice::Half) => self.compat.half.fx.runs_in_silence(keyed),
            Engine::Classic(Voice::Filter) => self.compat.filter.fx.runs_in_silence(keyed),
            // tempo-synced, or listening for a trigger
            _ => true,
        }
    }

    /// 0 mode, 1 engine (0–4 Contour voices, 5–8 compat), 2 pattern, 3 time slot, 4 volume
    /// slot, 5 detector level, 6 guard faults, 8..17 Draw lane values (0..1).
    fn meters(&self, out: &mut [f32; METERS]) {
        out[0] = choice(self.v[idx::MODE], MODES.len()) as f32;
        out[1] = match self.cur {
            Engine::Draw => 0.0,
            Engine::Pump => 1.0,
            Engine::Time => 2.0,
            Engine::Filter => 3.0,
            Engine::Gate => 4.0,
            Engine::Classic(Voice::Pump) => 5.0,
            Engine::Classic(Voice::Warp) => 6.0,
            Engine::Classic(Voice::Half) => 7.0,
            Engine::Classic(_) => 8.0,
        };
        out[2] = self.pattern() as f32;
        let (t, v) = self.modes.time.slots();
        out[3] = t as f32;
        out[4] = v as f32;
        out[5] = self.clock.det_level();
        out[6] = self.guard.faults as f32;
        out[8..18].copy_from_slice(&self.meter_u);
    }
}
