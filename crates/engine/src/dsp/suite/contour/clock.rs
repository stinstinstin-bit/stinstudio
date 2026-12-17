//! The one clock every mode runs on: the song's beat (Sync), beats since the last note (MIDI) or
//! since the last transient the detector heard (Audio), with swing, and the pattern / slot a note
//! selects (switched on the next quantise point).
//!
//! The clock keeps its own beat count, advanced by the tempo every sample and re-synced only
//! when the host's playhead jumps, so its output does not depend on how the host cuts blocks.
//! Note events are placed by absolute frame (block start + offset), for the same reason.

use crate::dsp::shared::pumpcurve::{swing, TriggerDetector};
use crate::processor::ProcessCtx;

/// Most note events kept per block.
pub const MAX_EVENTS: usize = 64;

/// One note event: frame offset in the block, note number, velocity 0..1 (0 = note-off).
pub type NoteEvent = (u32, u8, f32);

/// What the clock says about one sample.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tick {
    /// Beats the curves run on: the song's (Sync) or since the last trigger (MIDI, Audio),
    /// swung, for the sample leaving the device now (the input `lat` samples ago).
    pub t: f64,
    /// The song's beat of that sample (unswung).
    pub song: f64,
    /// A trigger restarted the curves at this sample.
    pub fired: bool,
    /// Whether anything should move: playing (Sync), triggered (MIDI, Audio), a key held
    /// (Key-held).
    pub active: bool,
    /// Velocity of the last note (1 without notes).
    pub vel: f32,
    /// Samples per beat now.
    pub spb: f64,
}

/// Clock settings, from the parameter rows (control rate).
#[derive(Clone, Copy, Debug, Default)]
pub struct ClockSet {
    /// 0 Sync, 1 MIDI, 2 Audio.
    pub trigger: usize,
    /// 0..0.75 of a sixteenth.
    pub swing: f64,
    pub retrig: bool,
    pub held: bool,
    /// Detector kind, Custom's frequency, threshold (linear), hold-off (s).
    pub det: usize,
    pub det_hz: f32,
    pub thr: f32,
    pub hold_s: f32,
    /// Listen to the sidechain (else the device's own input).
    pub sidechain: bool,
    /// Notes switch patterns; the C that selects pattern 1 (MIDI note number).
    pub switch: bool,
    pub base_note: u8,
    /// How many patterns / slots notes reach (12 Draw and Gate, 36 Time).
    pub span: usize,
    /// Quantise grid for switches, beats (0 = at once).
    pub quant: f64,
}

#[derive(Clone)]
pub struct Clock {
    sr: f32,
    beat: f64,
    has_beat: bool,
    local: f64,
    triggered: bool,
    det: TriggerDetector,
    det_kind: (usize, u32),
    events: [NoteEvent; MAX_EVENTS],
    n_events: usize,
    ons: [u32; MAX_EVENTS],
    n_ons: usize,
    held_keys: u32,
    vel: f32,
    /// note-selected pattern (`None` = the row's)
    pub chosen: Option<usize>,
    pending: Option<(usize, f64)>,
    /// set when the row changes: the row wins again
    row_seen: usize,
}

impl Default for Clock {
    fn default() -> Self {
        Clock {
            sr: 48_000.0,
            beat: 0.0,
            has_beat: false,
            local: 0.0,
            triggered: false,
            det: TriggerDetector::default(),
            det_kind: (usize::MAX, 0),
            events: [(0, 0, 0.0); MAX_EVENTS],
            n_events: 0,
            ons: [0; MAX_EVENTS],
            n_ons: 0,
            held_keys: 0,
            vel: 1.0,
            chosen: None,
            pending: None,
            row_seen: usize::MAX,
        }
    }
}

impl Clock {
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.det_kind = (usize::MAX, 0);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.has_beat = false;
        self.local = 0.0;
        self.triggered = false;
        self.det.reset();
        self.n_events = 0;
        self.n_ons = 0;
        self.held_keys = 0;
        self.vel = 1.0;
        self.pending = None;
    }

    /// This block's note-on offsets (`Processor::note_ons`).
    pub fn note_ons(&mut self, offsets: &[u32]) {
        let n = offsets.len().min(MAX_EVENTS);
        self.ons[..n].copy_from_slice(&offsets[..n]);
        self.ons[..n].sort_unstable();
        self.n_ons = n;
    }

    /// This block's note events with note numbers (the `note_events` hook the studio adds).
    pub fn note_events(&mut self, ev: &[NoteEvent]) {
        let n = ev.len().min(MAX_EVENTS);
        self.events[..n].copy_from_slice(&ev[..n]);
        self.events[..n].sort_unstable_by_key(|e| e.0);
        self.n_events = n;
    }

    /// Start of a block: re-syncs the beat if the playhead jumped; `row` is the pattern row's
    /// value (a change of it drops a note's choice).
    pub fn begin(&mut self, ctx: &ProcessCtx, c: &ClockSet, row: usize) {
        let bps = ctx.bpm.max(1.0) / 60.0 / self.sr as f64;
        if !self.has_beat || (ctx.beat - self.beat).abs() > 2.0 * bps + 1e-9 {
            self.beat = ctx.beat;
            self.has_beat = true;
        }
        if self.det_kind != (c.det, c.det_hz.to_bits()) {
            self.det.set(c.det, c.det_hz, self.sr);
            self.det_kind = (c.det, c.det_hz.to_bits());
        }
        if row != self.row_seen {
            self.row_seen = row;
            self.chosen = None;
            self.pending = None;
        }
    }

    /// One sample `i` of the block. `key` is the mono signal the detector hears. `lat_b` is the
    /// device's latency in beats (curves are read for the sample leaving now).
    #[inline]
    pub fn tick(&mut self, i: u32, key: f32, ctx: &ProcessCtx, c: &ClockSet, lat_b: f64) -> Tick {
        let bpm = if ctx.bpm > 1.0 { ctx.bpm } else { 120.0 };
        let spb = 60.0 / bpm * self.sr as f64;
        let bps = 1.0 / spb;
        let mut fire = false;
        // MIDI: note-ons from either hook
        while self.n_ons > 0 && self.ons[0] <= i {
            self.ons.copy_within(1..self.n_ons, 0);
            self.n_ons -= 1;
            if c.trigger == 1 {
                fire = true;
            }
        }
        while self.n_events > 0 && self.events[0].0 <= i {
            let (_, note, vel) = self.events[0];
            self.events.copy_within(1..self.n_events, 0);
            self.n_events -= 1;
            if vel > 0.0 {
                self.held_keys = self.held_keys.saturating_add(1);
                self.vel = vel.clamp(0.0, 1.0);
                if c.trigger == 1 {
                    fire = true;
                }
                if c.switch && note >= c.base_note {
                    let k = (note - c.base_note) as usize;
                    if k < c.span {
                        let now = self.beat - lat_b;
                        let at = if c.quant > 0.0 { ((now / c.quant) - 1e-9).ceil() * c.quant } else { now };
                        self.pending = Some((k, at));
                    }
                }
            } else {
                self.held_keys = self.held_keys.saturating_sub(1);
            }
        }
        let song = self.beat - lat_b;
        if let Some((k, at)) = self.pending {
            if song >= at - 0.5 * bps {
                self.chosen = Some(k);
                self.pending = None;
            }
        }
        // Audio: the detector
        if c.trigger == 2 && self.det.tick(key, c.thr, c.hold_s as f64 * self.sr as f64) {
            fire = true;
        }
        if fire && (c.retrig || !self.triggered) {
            self.local = 0.0;
            self.triggered = true;
        } else {
            fire = false;
        }
        let raw = if c.trigger == 0 { song } else { (self.local - lat_b).max(0.0) };
        let t = swing(raw, c.swing, 0.25);
        let active = match c.trigger {
            0 => ctx.playing,
            _ => self.triggered && (!c.held || self.held_keys > 0),
        };
        self.beat += bps;
        self.local += bps;
        Tick { t, song, fired: fire, active, vel: self.vel, spb }
    }

    /// End of a block: events past its end come next block (offsets were relative to it).
    pub fn end(&mut self, n: u32) {
        for e in &mut self.events[..self.n_events] {
            e.0 = e.0.saturating_sub(n);
        }
        for o in &mut self.ons[..self.n_ons] {
            *o = o.saturating_sub(n);
        }
    }

    /// The pattern to play: a note's choice, else the row's.
    pub fn pattern(&self, row: usize) -> usize {
        self.chosen.unwrap_or(row)
    }

    /// The detector's level (meters).
    pub fn det_level(&self) -> f32 {
        self.det.level()
    }
}
