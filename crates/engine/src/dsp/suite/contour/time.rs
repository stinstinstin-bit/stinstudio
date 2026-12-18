//! Time mode: a time map and a volume map (36 + 36 slots, see `data.rs`) over a rolling buffer
//! (the shared time engine, [`crate::dsp::shared::timefx`], 16 s of history): stutters,
//! repeats, reverses, tape stops, half and quarter speed, plus a scratch head and Hold.
//!
//! - **Maps**: Warp's law. A time map's value `v` reads `(1 − v) · 8` beats back per bar of
//!   LENGTH, so maps drawn for Warp play the same here; the volume map is a gain with ATTACK
//!   (0–500 ms) and RELEASE (0–1000 ms) and its own tension. TIME MIX and VOLUME MIX blend each.
//! - **Position**: Song (the clock's beat: the song's, or since the last trigger) or Trigger
//!   (since the slot last changed).
//! - **Slots** change when the rows change or a note picks one (C of the pattern octave = slot
//!   1, up to 36 keys), on the next quantise point (Slot change); One-shot plays a slot for one
//!   LENGTH, then slot 1.
//! - **Hold**: Last bar loops the bar before (if it was heard), Next bar records the coming bar
//!   and loops it; the buffer stops writing while it loops.
//! - **Scratch**: the SCRATCH row held away from 0 drives the head at −2…2× speed with inertia;
//!   back at 0 the head returns to the grid (a 3 ms crossfade).
//! - Stopped (Sync): the input passes, [`super::draw::LAT`] samples late; the buffer forgets.

use super::clock::Tick;
use super::data::{self, Patterns, SLOTS};
use super::params::*;
use super::util::{k_ms, Lat};
use crate::dsp::shared::timefx::{Scratch, TimeFx, LATENCY};
use crate::dsp::suite::kit::choice;
use crate::model::{WARP_BAR, WARP_DEPTH};

/// History, seconds.
pub const TIME_S: f32 = 16.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct TimeSet {
    pub tslot: usize,
    pub vslot: usize,
    pub len: f64,
    pub hold: usize,
    pub scratch: Option<f32>,
    pub k_att: f32,
    pub k_rel: f32,
    pub tmix: f32,
    pub vmix: f32,
    pub vtension: f32,
    pub quant: f64,
    pub song_pos: bool,
    pub oneshot: bool,
    pub protect: bool,
    pub inertia_ms: f32,
}

impl TimeSet {
    pub fn from(v: &[f32; N], sr: f32) -> Self {
        let sc = v[idx::T_SCRATCH];
        TimeSet {
            tslot: choice(v[idx::T_SLOT], SLOTS),
            vslot: choice(v[idx::V_SLOT], SLOTS),
            len: TIME_LEN_BEATS[choice(v[idx::T_LEN], TIME_LEN_BEATS.len())],
            hold: choice(v[idx::T_HOLD], HOLDS.len()),
            scratch: if sc.abs() > 0.5 { Some(sc / 50.0) } else { None },
            k_att: k_ms(v[idx::T_ATT].max(1.0), sr),
            k_rel: k_ms(v[idx::T_REL].max(1.0), sr),
            tmix: v[idx::T_TMIX] / 100.0,
            vmix: v[idx::T_VMIX] / 100.0,
            vtension: v[idx::T_TENSION] / 100.0,
            quant: QUANT_BEATS[choice(v[idx::T_SYNC], QUANT_BEATS.len())],
            song_pos: choice(v[idx::T_POS], 2) == 0,
            oneshot: v[idx::T_ONESHOT] >= 0.5,
            protect: v[idx::T_PROTECT] >= 0.5,
            inertia_ms: v[idx::T_INERTIA],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hold {
    Off,
    Recording { until: f64 },
    Looping { start: f64, len: f64 },
}

pub struct TimeMode {
    pub fx: TimeFx,
    scratch: Scratch,
    dry: Lat<LATENCY>,
    sr: f32,
    abs: u64,
    gain: f32,
    /// slots playing, the slots asked for, when they change
    t_cur: usize,
    v_cur: usize,
    want: (usize, usize),
    pending: Option<f64>,
    slot_start: f64,
    hold: Hold,
    hold_row: usize,
    was_active: bool,
    inertia: f32,
    pub meter_x: f32,
}

impl Default for TimeMode {
    fn default() -> Self {
        TimeMode {
            fx: TimeFx::default(),
            scratch: Scratch::default(),
            dry: Lat::default(),
            sr: 48_000.0,
            abs: 0,
            gain: 1.0,
            t_cur: 0,
            v_cur: 0,
            want: (0, 0),
            pending: None,
            slot_start: 0.0,
            hold: Hold::Off,
            hold_row: 0,
            was_active: false,
            inertia: 0.0,
            meter_x: 0.0,
        }
    }
}

impl TimeMode {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.fx.prepare(sr, TIME_S);
        self.inertia = 0.0;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.fx.reset();
        self.scratch.reset();
        self.dry.reset();
        self.abs = 0;
        self.gain = 1.0;
        self.pending = None;
        self.hold = Hold::Off;
        self.hold_row = 0;
        self.was_active = false;
    }

    /// The slots asked for (rows, or a note's choice for both).
    pub fn request(&mut self, t: usize, v: usize) {
        if (t, v) != self.want {
            self.want = (t, v);
            self.pending = Some(f64::NAN);
        }
    }

    pub fn slots(&self) -> (usize, usize) {
        (self.t_cur, self.v_cur)
    }

    #[inline]
    pub fn tick(&mut self, x: [f32; 2], ck: &Tick, s: &TimeSet, pats: &Patterns) -> [f32; 2] {
        if s.inertia_ms != self.inertia {
            self.inertia = s.inertia_ms;
            self.scratch.set(s.inertia_ms, self.sr);
        }
        let dry = self.dry.tick(x);
        let beat = ck.song;
        if !ck.active {
            if self.was_active {
                self.fx.forget();
                self.fx.ring.set_frozen(false);
                self.hold = Hold::Off;
                self.hold_row = 0;
                self.was_active = false;
            }
            self.abs += 1;
            let y = self.fx.tick(x, LATENCY as f64, s.protect);
            self.gain += (1.0 - self.gain) * s.k_rel;
            return [y[0] * self.gain, y[1] * self.gain];
        }
        if !self.was_active || ck.fired {
            self.was_active = true;
            if ck.fired {
                self.slot_start = ck.song;
            }
        }
        // slot changes on the grid
        if let Some(at) = self.pending {
            let at = if at.is_nan() {
                if s.quant > 0.0 {
                    ((beat / s.quant) - 1.0 / 128.0).ceil() * s.quant
                } else {
                    beat
                }
            } else {
                at
            };
            self.pending = Some(at);
            if beat >= at {
                self.t_cur = self.want.0;
                self.v_cur = self.want.1;
                self.slot_start = at;
                self.pending = None;
            }
        }
        if s.oneshot && self.t_cur + self.v_cur != 0 && beat - self.slot_start >= s.len {
            self.t_cur = 0;
            self.v_cur = 0;
        }
        // hold
        let spb = ck.spb;
        if s.hold != self.hold_row {
            self.hold_row = s.hold;
            match s.hold {
                0 => {
                    if self.fx.ring.frozen() {
                        self.fx.ring.set_frozen(false);
                    }
                    self.hold = Hold::Off;
                }
                1 => {
                    let bar0 = (beat / WARP_BAR).floor() * WARP_BAR;
                    let start = self.abs as f64 - 1.0 - (beat - (bar0 - WARP_BAR)) * spb;
                    if self.fx.ring.readable(start) && self.fx.ring.readable(start + WARP_BAR * spb - 4.0) {
                        self.fx.ring.set_frozen(true);
                        self.hold = Hold::Looping { start, len: WARP_BAR * spb };
                    } else {
                        self.hold = Hold::Recording { until: bar0 + 2.0 * WARP_BAR };
                    }
                }
                _ => {
                    let bar1 = (beat / WARP_BAR).ceil() * WARP_BAR;
                    self.hold = Hold::Recording { until: bar1 + WARP_BAR };
                }
            }
        }
        if let Hold::Recording { until } = self.hold {
            if beat >= until {
                let len = WARP_BAR * spb;
                let start = self.abs as f64 - len;
                self.fx.ring.set_frozen(true);
                self.hold = Hold::Looping { start, len };
            }
        }
        // where the maps are
        let pos_beats = if s.song_pos { ck.t } else { (beat - self.slot_start).max(0.0) };
        let xm = (pos_beats / s.len).rem_euclid(1.0);
        self.meter_x = xm as f32;
        let delay = match (self.hold, s.scratch) {
            (Hold::Looping { start, len }, _) => {
                let pos = start + (beat / WARP_BAR).rem_euclid(1.0) * len;
                self.abs as f64 - pos
            }
            (_, Some(sp)) => self.scratch.next(Some(sp), self.fx.max_delay()),
            _ => {
                self.scratch.next(None, self.fx.max_delay());
                let v = data::at(pats.time_slot(self.t_cur), xm, 0.0).clamp(0.0, 1.0) as f64;
                LATENCY as f64 + (1.0 - v) * WARP_DEPTH * s.len / WARP_BAR * spb
            }
        };
        self.abs += 1;
        let wet = self.fx.tick(x, delay, s.protect);
        // TIME MIX blends the read head with the dry (as Warp's)
        let tm = s.tmix.clamp(0.0, 1.0);
        let (yl, yr) = (dry[0] + (wet[0] - dry[0]) * tm, dry[1] + (wet[1] - dry[1]) * tm);
        let gv = data::at(pats.vol_slot(self.v_cur), xm, s.vtension).clamp(0.0, 1.0);
        let k = if gv > self.gain { s.k_att } else { s.k_rel };
        self.gain = crate::dsp::flush(self.gain + (gv - self.gain) * k);
        let g = 1.0 + (self.gain - 1.0) * s.vmix.clamp(0.0, 1.0);
        [yl * g, yr * g]
    }
}
