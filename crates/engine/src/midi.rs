//! Live MIDI: message parsing and the recorder that turns played notes into a pattern.
//!
//! Pure data and arithmetic, no device and no engine state, so it is unit-testable without
//! hardware. The device layer (`wave-midi-in`) parses bytes with [`MidiMsg::parse`] and hands
//! the result to `Engine::midi_event`; the engine feeds a [`MidiRecorder`] while recording.

use crate::model::{AutoPoint, CcLane, CurveShape, Id, Note};

/// Steps (1/16 notes) per beat: the pattern/piano-roll grid unit.
pub const STEPS_PER_BEAT: f64 = 4.0;
/// Pitch-bend range in semitones (the General MIDI default of ±2).
pub const BEND_RANGE: f32 = 2.0;
/// Shortest recorded note, in steps (a very quick tap still shows up and plays).
pub const MIN_NOTE_STEPS: f32 = 0.25;
/// Pulses per quarter note of MIDI beat clock (`F8`): the standard 24.
pub const CLOCK_PPQ: f64 = 24.0;
/// The `chan` of a [`MidiOutEv`] the sink sends to **every** open output port (transport
/// start/stop/song-position and the stop flush). A channel id means that channel's routed
/// port only.
pub const MIDI_OUT_ALL: u64 = u64::MAX;

/// One MIDI message leaving the engine (issue #477). The audio thread pushes these into a
/// lock-free ring; the MIDI-out thread sends each one no earlier than `due`, so gear hears
/// the same sub-block timing the audio does. `chan` is the StinStudio channel id whose route
/// carries the bytes, or [`MIDI_OUT_ALL`] for transport messages. `len` is the real byte
/// count of `bytes` (3, or 3 with trailing zeros for a two-byte message like `FA`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MidiOutEv {
    pub due: std::time::Instant,
    pub chan: u64,
    pub bytes: [u8; 3],
    pub len: u8,
}

impl MidiOutEv {
    /// `0x9n` note-on on MIDI channel `n` (0..15).
    pub fn note_on(n: u8, key: u8, vel: u8) -> [u8; 3] {
        [0x90 | n, key, vel.max(1)]
    }
    /// `0x8n` note-off on MIDI channel `n` (0..15).
    pub fn note_off(n: u8, key: u8) -> [u8; 3] {
        [0x80 | n, key, 0]
    }
    /// `F2` song position pointer at `spp` sixteenths (14-bit, little end first).
    pub fn song_position(spp: u16) -> [u8; 3] {
        [0xF2, (spp & 0x7F) as u8, ((spp >> 7) & 0x7F) as u8]
    }
    /// `0xBn` control change: CC `cc` to `value` (0..127) on MIDI channel `n` (0..15).
    pub fn control(n: u8, cc: u8, value: u8) -> [u8; 3] {
        [0xB0 | (n & 15), cc & 127, value.min(127)]
    }
    /// `0xBn` all-notes-off (CC 123) on MIDI channel `n` (0..15).
    pub fn all_notes_off(n: u8) -> [u8; 3] {
        [0xB0 | n, 123, 0]
    }
}

/// A decoded channel-voice message. `ch` is the MIDI channel 0..15.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MidiMsg {
    NoteOn {
        ch: u8,
        key: u8,
        vel: u8,
    },
    NoteOff {
        ch: u8,
        key: u8,
    },
    /// CC 64 (damper pedal): down at value ≥ 64.
    Sustain {
        ch: u8,
        down: bool,
    },
    /// Pitch bend in −8192..=8191 (0 = centre).
    PitchBend {
        ch: u8,
        value: i16,
    },
    /// CC 1 (mod wheel), 0..=127.
    ModWheel {
        ch: u8,
        value: u8,
    },
    /// CC 120 (all sound off) / CC 123 (all notes off); the number stays with the
    /// message (the app tells the UI which reserved CC it was while learn is armed).
    AllNotesOff {
        ch: u8,
        cc: u8,
    },
    /// Any other controller change (raw 7-bit); a learned CC map drives its parameter.
    Controller {
        ch: u8,
        cc: u8,
        value: u8,
    },
    /// Channel aftertouch (pressure), 0..=127.
    Pressure {
        ch: u8,
        value: u8,
    },
}

impl MidiMsg {
    /// Decodes one raw MIDI message. A note-on with velocity 0 is a note-off. Anything
    /// else (system messages, poly aftertouch, truncated data) is `None`. CC 1/64/120/123 keep
    /// their fixed meanings; every other controller decodes as [`MidiMsg::Controller`].
    pub fn parse(b: &[u8]) -> Option<Self> {
        let status = *b.first()?;
        if !(0x80..0xF0).contains(&status) {
            return None;
        }
        let ch = status & 0x0F;
        let d1 = *b.get(1)?;
        if d1 > 0x7F {
            return None;
        }
        let d2 = b.get(2).copied();
        if matches!(d2, Some(x) if x > 0x7F) {
            return None;
        }
        match status & 0xF0 {
            0x80 => Some(Self::NoteOff { ch, key: d1 }),
            0x90 => match d2? {
                0 => Some(Self::NoteOff { ch, key: d1 }),
                vel => Some(Self::NoteOn { ch, key: d1, vel }),
            },
            0xB0 => match (d1, d2?) {
                (64, v) => Some(Self::Sustain { ch, down: v >= 64 }),
                (1, v) => Some(Self::ModWheel { ch, value: v }),
                (cc @ (120 | 123), _) => Some(Self::AllNotesOff { ch, cc }),
                (cc, v) => Some(Self::Controller { ch, cc, value: v }),
            },
            0xE0 => Some(Self::PitchBend { ch, value: (((d2? as i16) << 7) | d1 as i16) - 8192 }),
            0xD0 => Some(Self::Pressure { ch, value: d1 }),
            _ => None,
        }
    }

    /// Velocity 1..127 as the linear gain the pattern format uses (0..1).
    pub fn vel_gain(vel: u8) -> f32 {
        (vel as f32 / 127.0).clamp(0.0, 1.0)
    }

    /// A pitch-bend value in semitones.
    pub fn bend_semitones(value: i16) -> f32 {
        value as f32 / 8192.0 * BEND_RANGE
    }
}

/// One finished played note, in beats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecNote {
    pub key: u8,
    pub vel: u8,
    pub start: f64,
    pub end: f64,
    /// The channel it was played on when that is not the take's (the computer keyboard
    /// plays the selected channel); `None` = the take's channel.
    pub ch: Option<Id>,
    /// The MIDI channel the device played it on, 0..15 (the computer keyboard: 0, channel 1).
    pub mch: u8,
}

#[derive(Clone, Copy, Debug)]
struct Open {
    key: u8,
    vel: u8,
    start: f64,
    ch: Option<Id>,
    mch: u8,
    /// Key released while the pedal was down: ends when the pedal comes up.
    sustained: bool,
}

/// Collects played notes with their beat positions. Absolute beats, so a loop that wraps
/// during recording just overdubs into the same range.
#[derive(Clone, Debug, Default)]
pub struct MidiRecorder {
    /// Events before this beat (count-in) are ignored.
    pub from: f64,
    open: Vec<Open>,
    done: Vec<RecNote>,
    pedal: bool,
    /// Controller moves, in the order they came.
    ccs: Vec<RecCc>,
    /// Where each controller stood before the take (`(cc, value)`; ones never moved are not
    /// here): a lane starts from it, so the notes before the first move play as they did.
    prior: Vec<(u8, u8)>,
}

/// One controller move of a take: CC `cc` went to `v` (0..127) at `beat`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecCc {
    pub beat: f64,
    pub cc: u8,
    pub v: u8,
}

/// Most controller moves one take keeps (an hour of a hand on two knobs at a busy rate); a
/// move past it is dropped (the notes still record).
pub const REC_CC_MAX: usize = 1 << 20;

impl MidiRecorder {
    pub fn new(from: f64) -> Self {
        Self { from, ..Default::default() }
    }

    /// The recorder knowing where the controllers stood before it (`seen[cc]`, 255 = never
    /// moved): the lanes it makes hold that value up to each controller's first move.
    pub fn with_prior(mut self, seen: &[u8; 128]) -> Self {
        self.prior =
            (0..128u8).filter(|&c| seen[c as usize] <= 127 && crate::model::cc_lane_ok(c)).map(|c| (c, seen[c as usize])).collect();
        self
    }

    pub fn is_empty(&self) -> bool {
        self.open.is_empty() && self.done.is_empty()
    }

    /// The notes finished so far, in the order they ended (new ones are only ever appended).
    pub fn done(&self) -> &[RecNote] {
        &self.done
    }

    /// The notes still held (a key down, or let go under the pedal), each ending where it starts.
    pub fn held(&self) -> impl Iterator<Item = RecNote> + '_ {
        self.open.iter().map(|o| RecNote { key: o.key, vel: o.vel, start: o.start, end: o.start, ch: o.ch, mch: o.mch })
    }

    pub fn note_on(&mut self, beat: f64, key: u8, vel: u8) {
        self.note_on_ch(beat, key, vel, None);
    }

    /// A note played on channel `ch` (`None` = the take's channel).
    pub fn note_on_ch(&mut self, beat: f64, key: u8, vel: u8, ch: Option<Id>) {
        self.note_on_from(beat, key, vel, ch, 0);
    }

    /// [`Self::note_on_ch`] from MIDI channel `mch` (0..15) of the device: the note keeps it.
    pub fn note_on_from(&mut self, beat: f64, key: u8, vel: u8, ch: Option<Id>, mch: u8) {
        if beat < self.from {
            return;
        }
        let mch = mch & 15;
        // the same key struck again (on the same MIDI channel) ends its previous note first
        self.close(beat, key, ch, mch);
        self.open.push(Open { key, vel, start: beat, ch, mch, sustained: false });
    }

    pub fn note_off(&mut self, beat: f64, key: u8) {
        self.note_off_ch(beat, key, None);
    }

    pub fn note_off_ch(&mut self, beat: f64, key: u8, ch: Option<Id>) {
        self.note_off_from(beat, key, ch, 0);
    }

    /// A key let go on MIDI channel `mch`: ends that channel's note of the key.
    pub fn note_off_from(&mut self, beat: f64, key: u8, ch: Option<Id>, mch: u8) {
        let mch = mch & 15;
        if self.pedal {
            if let Some(o) = self.open.iter_mut().find(|o| o.key == key && o.ch == ch && o.mch == mch && !o.sustained) {
                o.sustained = true;
            }
        } else {
            self.close(beat, key, ch, mch);
        }
    }

    /// A controller moved (`value` 0..127). The ones a controller lane may hold
    /// ([`crate::model::cc_lane_ok`]) are kept; the pedal goes through [`Self::sustain`].
    pub fn cc(&mut self, beat: f64, cc: u8, value: u8) {
        if !crate::model::cc_lane_ok(cc) || self.ccs.len() >= REC_CC_MAX {
            return;
        }
        if beat < self.from {
            // the count-in: where the controller stands when the take begins
            match self.prior.iter_mut().find(|p| p.0 == cc) {
                Some(p) => p.1 = value.min(127),
                None => self.prior.push((cc, value.min(127))),
            }
            return;
        }
        self.ccs.push(RecCc { beat, cc, v: value.min(127) });
    }

    /// The controller moves so far.
    pub fn ccs(&self) -> &[RecCc] {
        &self.ccs
    }

    pub fn sustain(&mut self, beat: f64, down: bool) {
        self.pedal = down;
        if !down {
            let ending: Vec<(u8, Option<Id>, u8)> = self.open.iter().filter(|o| o.sustained).map(|o| (o.key, o.ch, o.mch)).collect();
            for (k, ch, mch) in ending {
                self.close(beat, k, ch, mch);
            }
        }
    }

    /// Closes the open note of `key` on `ch` and MIDI channel `mch`.
    fn close(&mut self, beat: f64, key: u8, ch: Option<Id>, mch: u8) {
        if let Some(i) = self.open.iter().position(|o| o.key == key && o.ch == ch && o.mch == mch) {
            let o = self.open.remove(i);
            self.done.push(RecNote { key: o.key, vel: o.vel, start: o.start, end: beat.max(o.start), ch: o.ch, mch: o.mch });
        }
    }

    /// Ends the take at `beat`: every note still held stops there. Returns the notes in
    /// start order.
    pub fn finish(self, beat: f64) -> Vec<RecNote> {
        self.finish_all(beat).0
    }

    /// [`Self::finish`], with the controller moves (in time order).
    pub fn finish_all(mut self, beat: f64) -> (Vec<RecNote>, Vec<RecCc>) {
        for o in std::mem::take(&mut self.open) {
            self.done.push(RecNote { key: o.key, vel: o.vel, start: o.start, end: beat.max(o.start), ch: o.ch, mch: o.mch });
        }
        self.done.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.key.cmp(&b.key)));
        // in the order they came: a song loop recording's passes go back in time, and each
        // pass overdubs the one before ([`cc_lanes`])
        let mut ccs = self.ccs;
        ccs.retain(|c| c.beat.is_finite());
        // a controller that stood elsewhere before its first move holds that value up to it
        // (a pedal pressed in bar 3 switches there, not from the take's first bar)
        for &(cc, v) in &self.prior {
            if let Some(i) = ccs.iter().position(|c| c.cc == cc) {
                if ccs[i].v != v {
                    let beat = (ccs[i].beat - 1e-6).max(self.from);
                    ccs.insert(i, RecCc { beat, cc, v });
                }
            }
        }
        (self.done, ccs)
    }
}

/// Moves further apart than this (beats) are a controller standing still between them: the
/// later one is a jump ([`CurveShape::Hold`]), not the end of a slow sweep from the earlier.
pub const CC_RUN_GAP: f64 = 0.125;
/// How far (in value, 0..1) a thinned lane may stray from what was played: half a MIDI step.
pub const CC_THIN_TOL: f32 = 0.5 / 127.0;

/// Controller values played (beat, 0..1; in time order) as controller lane points, thinned to
/// what it takes to keep within [`CC_THIN_TOL`] of them: a sweep becomes a few straight
/// segments, a still stretch none, a jump after one a `Hold` point (FL and Live thin recorded
/// automation the same way). Two moves on one beat keep the later.
pub fn cc_points(ev: &[(f64, f32)]) -> Vec<AutoPoint> {
    let mut raw: Vec<(f64, f32)> = Vec::with_capacity(ev.len());
    for &(t, v) in ev.iter().filter(|e| e.0.is_finite() && e.1.is_finite()) {
        let v = v.clamp(0.0, 1.0);
        match raw.last_mut() {
            Some(last) if (t - last.0).abs() < 1e-9 => last.1 = v,
            _ => raw.push((t, v)),
        }
    }
    let mut out: Vec<AutoPoint> = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        // one run: moves no further apart than the gap
        let mut j = i + 1;
        while j < raw.len() && raw[j].0 - raw[j - 1].0 <= CC_RUN_GAP {
            j += 1;
        }
        let run = &raw[i..j];
        let first = out.len();
        for k in thin(run) {
            out.push(AutoPoint::at(run[k].0, run[k].1));
        }
        // a run after a still stretch: held until it, then a jump (not a slow ramp)
        if first > 0 {
            if let Some(p) = out.get_mut(first) {
                p.shape = CurveShape::Hold;
            }
        }
        i = j;
    }
    out.truncate(crate::model::CC_LANE_POINTS_MAX);
    out
}

/// The indices of `run` a straight-line approximation keeps (Ramer–Douglas–Peucker on the
/// value: a point stays when the line between its neighbours misses it by more than the
/// tolerance). Always the first and the last.
fn thin(run: &[(f64, f32)]) -> Vec<usize> {
    if run.len() <= 2 {
        return (0..run.len()).collect();
    }
    let mut keep = vec![false; run.len()];
    keep[0] = true;
    keep[run.len() - 1] = true;
    let mut stack = vec![(0usize, run.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (ta, va, tb, vb) = (run[a].0, f64::from(run[a].1), run[b].0, f64::from(run[b].1));
        let (mut worst, mut at) = (0f64, a);
        for (k, &(t, v)) in run.iter().enumerate().take(b).skip(a + 1) {
            let line = if tb > ta { va + (vb - va) * (t - ta) / (tb - ta) } else { va };
            let d = (f64::from(v) - line).abs();
            if d > worst {
                (worst, at) = (d, k);
            }
        }
        if worst > f64::from(CC_THIN_TOL) {
            keep[at] = true;
            stack.push((a, at));
            stack.push((at, b));
        }
    }
    (0..run.len()).filter(|&k| keep[k]).collect()
}

/// Writes recorded points `new` (from their first to their last beat) over the lane's `old`
/// points: what the lane held there goes, what it held around it stays. The new stretch
/// starts with a jump from the old value and ends with one back to it (an overdub touches only
/// where the controller moved, as Live's and FL's automation overdub).
pub fn overdub_cc(old: &[AutoPoint], mut new: Vec<AutoPoint>) -> Vec<AutoPoint> {
    let (Some(a), Some(b)) = (new.first().map(|p| p.t), new.last().map(|p| p.t)) else { return old.to_vec() };
    let mut out: Vec<AutoPoint> = old.iter().copied().filter(|p| p.t < a).collect();
    if let (Some(last), Some(v)) = (out.last().copied(), crate::model::points_value_at(old, a)) {
        // the old curve up to the stretch, held there, then the jump to what was played
        let t = (a - 1e-6).max(last.t);
        if t > last.t {
            out.push(AutoPoint { t, v, tension: 0.0, shape: CurveShape::Curve });
        }
        new[0].shape = CurveShape::Hold;
    }
    out.extend(new);
    let after: Vec<AutoPoint> = old.iter().copied().filter(|p| p.t > b).collect();
    if let Some(back) = after.first().and(crate::model::points_value_at(old, b)) {
        // back to the old value just after the stretch (held, then the jump)
        let t = (b + 1e-6).min(after[0].t);
        out.push(AutoPoint { t, v: back, tension: 0.0, shape: CurveShape::Hold });
    }
    out.extend(after);
    out.truncate(crate::model::CC_LANE_POINTS_MAX);
    out
}

/// The take's controller moves as lanes of channel `ch`, each CC its own, at the beat `at`
/// gives each move (`None` drops it): pattern beats.
/// `ccs` in the order they came; a move further back in time than [`CC_PASS_BACK`] beats
/// starts a new pass (a song loop recording wrapped), which overdubs the passes before it.
pub fn cc_lanes(ccs: &[RecCc], ch: Id, at: impl Fn(f64) -> Option<f64>) -> Vec<CcLane> {
    let mut by: Vec<(u8, Vec<Pass>)> = Vec::new();
    for c in ccs {
        let Some(t) = at(c.beat).filter(|t| t.is_finite() && *t >= 0.0) else { continue };
        let v = f32::from(c.v) / 127.0;
        let passes = match by.iter_mut().find(|(cc, _)| *cc == c.cc) {
            Some((_, p)) => p,
            None => {
                by.push((c.cc, vec![vec![]]));
                &mut by.last_mut().unwrap().1
            }
        };
        let cur = passes.last_mut().unwrap();
        match cur.last().map(|e| e.0) {
            Some(prev) if t < prev - CC_PASS_BACK => passes.push(vec![(t, v)]),
            // a position read a moment before the last one: no step back
            Some(prev) => cur.push((t.max(prev), v)),
            None => cur.push((t, v)),
        }
    }
    by.sort_by_key(|(cc, _)| *cc);
    by.into_iter()
        .map(|(cc, passes)| {
            let mut points: Vec<AutoPoint> = vec![];
            for p in passes {
                points = if points.is_empty() { cc_points(&p) } else { overdub_cc(&points, cc_points(&p)) };
            }
            CcLane { ch, cc, points }
        })
        .filter(|l| !l.points.is_empty())
        .collect()
}

/// A controller lane's moves over its beats `[from, to)` as 7-bit MIDI values `(beat, value)`:
/// the value at `from`, then each change at the lane's own points and on a 1/128-beat grid
/// between them (as playback sends it to MIDI gear), for a MIDI file. Off the audio thread.
pub fn cc_lane_events(points: &[AutoPoint], from: f64, to: f64) -> Vec<(f64, u8)> {
    const GRID: f64 = 1.0 / 128.0;
    let mut out: Vec<(f64, u8)> = vec![];
    if points.is_empty() || from.is_nan() || to.is_nan() || to <= from {
        return out;
    }
    let val = |t: f64| (crate::model::points_value_at(points, t).unwrap_or(0.0).clamp(0.0, 1.0) * 127.0).round() as u8;
    let put = |t: f64, out: &mut Vec<(f64, u8)>| {
        let v = val(t);
        if out.last().is_none_or(|l| l.1 != v) {
            out.push((t, v));
        }
    };
    put(from, &mut out);
    let mut k = (from / GRID).floor() as i64 + 1;
    let mut i = points.partition_point(|q| q.t <= from);
    loop {
        let tg = k as f64 * GRID;
        let tp = points.get(i).map_or(f64::INFINITY, |q| q.t);
        let t = tg.min(tp);
        if t >= to {
            break;
        }
        if tg <= t {
            k += 1;
        }
        while points.get(i).is_some_and(|q| q.t <= t) {
            i += 1;
        }
        put(t, &mut out);
    }
    out
}

/// The controller moves of a MIDI file's part as lanes of channel `ch`, in the file's beats
/// (a pattern that starts where the file does), each CC its own lane, thinned as a take's are.
pub fn file_cc_lanes(ccs: &[crate::midi_file::SmfCc], ch: Id) -> Vec<CcLane> {
    let mut rec: Vec<RecCc> =
        ccs.iter().filter(|c| crate::model::cc_lane_ok(c.cc)).map(|c| RecCc { beat: c.beat, cc: c.cc, v: c.value.min(127) }).collect();
    rec.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    let mut lanes = cc_lanes(&rec, ch, Some);
    lanes.truncate(crate::model::CC_LANES_MAX);
    lanes
}

/// One pass of a controller's recorded moves: (beat, 0..1) in the order they came.
type Pass = Vec<(f64, f32)>;

/// How far back (beats) a controller move must land to start a new pass of a loop recording.
pub const CC_PASS_BACK: f64 = 0.25;

/// Input quantize (FL: notes recorded with the snap on Step / Beat): each note's start moves
/// to the nearest multiple of `grid` beats, its length kept. `grid` ≤ 0 leaves them as played.
pub fn quantize(notes: &mut [RecNote], grid: f64) {
    if grid <= 0.0 || !grid.is_finite() {
        return;
    }
    for n in notes {
        let s = (n.start / grid).round() * grid;
        n.end += s - n.start;
        n.start = s;
    }
}

/// A recorded take laid out as a pattern clip.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedClip {
    /// Clip start on the timeline, beats (snapped down to a bar).
    pub start: f64,
    /// Pattern and clip length in beats (whole bars of `bar`).
    pub len: f64,
    /// The bar length the pattern keeps: the signature where the take starts.
    pub bar: f64,
    pub notes: Vec<Note>,
    /// The take's controller lanes (beats from the clip start).
    pub cc: Vec<CcLane>,
}

/// Places `notes` (absolute beats) into a pattern for channel `ch`: the clip starts on the
/// bar of `sig` that holds the first note (7/8's second bar opens at beat 3.5) and covers
/// whole bars of that bar's signature to the last note's end — the pattern keeps that grid,
/// like any pattern created at a place. Note positions are in steps from the clip start,
/// velocity is linear gain.
pub fn layout(notes: &[RecNote], ch: Id, sig: &crate::model::SigMap) -> Option<RecordedClip> {
    layout_cc(notes, &[], ch, sig)
}

/// [`layout`] with the take's controller moves: the clip also covers them (a take of knob
/// moves alone is a clip too), and they become the pattern's controller lanes of `ch`.
pub fn layout_cc(notes: &[RecNote], ccs: &[RecCc], ch: Id, sig: &crate::model::SigMap) -> Option<RecordedClip> {
    let first = notes.iter().map(|n| n.start).chain(ccs.iter().map(|c| c.beat)).fold(f64::INFINITY, f64::min);
    let last = notes.iter().map(|n| n.end).chain(ccs.iter().map(|c| c.beat)).fold(f64::NEG_INFINITY, f64::max);
    if !first.is_finite() || !last.is_finite() {
        return None;
    }
    let start = sig.beat_at_bar(sig.bar_at(first));
    let bar = sig.bar_beats_at(start.max(0.0));
    let len = ((last - start) / bar - 1e-9).ceil().max(1.0) * bar;
    let notes = notes
        .iter()
        .map(|n| Note {
            pan: 0.0,
            fine: 0.0,
            ch: n.ch.unwrap_or(ch),
            step: ((n.start - start) * STEPS_PER_BEAT) as f32,
            len: (((n.end - n.start) * STEPS_PER_BEAT) as f32).max(MIN_NOTE_STEPS),
            p: Some(n.key),
            v: MidiMsg::vel_gain(n.vel),
            trig: Some(false),
            slide: false,
            muted: false,
            lyric: None,
            mch: n.mch,
        })
        .collect();
    let cc = cc_lanes(ccs, ch, |b| Some(b - start));
    Some(RecordedClip { start, len, bar, notes, cc })
}

/// Notes played over a looping pattern, their beats counted on from the loop's first pass
/// (`la` + passes × `span`), folded back into the loop `[la, la + span)`: each lands where it
/// was heard in the pattern; one held longer than the loop is cut to its length. For overdub
/// recording into a pattern (FL's pattern-mode recording).
pub fn fold_loop(notes: &[RecNote], ch: Id, la: f64, span: f64) -> Vec<Note> {
    if span <= 0.0 {
        return vec![];
    }
    notes.iter().map(|n| pattern_note(n, ch, la + (n.start - la).rem_euclid(span), (n.end - n.start).clamp(0.0, span))).collect()
}

/// Notes played into a pattern that grew while they were played (pattern recording without a
/// loop range): each lands at the pattern beat it was played on, as long as it was held.
/// Notes are kept within the song ([`crate::model::TOTAL_BEATS`]): one starting past it is
/// dropped, one running past it is cut there.
pub fn place(notes: &[RecNote], ch: Id) -> Vec<Note> {
    let end = crate::model::TOTAL_BEATS - MIN_NOTE_STEPS as f64 / STEPS_PER_BEAT;
    notes
        .iter()
        .filter(|n| n.start.is_finite() && n.start < end)
        .map(|n| {
            let at = n.start.max(0.0);
            pattern_note(n, ch, at, (n.end - at).clamp(0.0, crate::model::TOTAL_BEATS - at))
        })
        .collect()
}

/// One recorded note in a pattern at beat `at`, `len` beats long (at least [`MIN_NOTE_STEPS`]).
fn pattern_note(n: &RecNote, ch: Id, at: f64, len: f64) -> Note {
    Note {
        pan: 0.0,
        fine: 0.0,
        ch: n.ch.unwrap_or(ch),
        step: (at * STEPS_PER_BEAT) as f32,
        len: ((len * STEPS_PER_BEAT) as f32).max(MIN_NOTE_STEPS),
        p: Some(n.key),
        v: MidiMsg::vel_gain(n.vel),
        trig: Some(false),
        slide: false,
        muted: false,
        lyric: None,
        mch: n.mch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn input_quantize_moves_starts_to_the_grid_and_keeps_lengths() {
        let mut n = vec![
            RecNote { key: 60, vel: 100, start: 1.1, end: 1.6, ch: None, mch: 0 },
            RecNote { key: 62, vel: 100, start: 2.13, end: 2.2, ch: Some(9), mch: 0 },
        ];
        quantize(&mut n, 0.25);
        assert!((n[0].start - 1.0).abs() < 1e-9 && (n[0].end - 1.5).abs() < 1e-9);
        assert!((n[1].start - 2.25).abs() < 1e-9 && (n[1].end - 2.32).abs() < 1e-9);
        // off: as played
        let mut m = vec![RecNote { key: 60, vel: 100, start: 1.1, end: 1.6, ch: None, mch: 0 }];
        quantize(&mut m, 0.0);
        assert_eq!(m[0].start, 1.1);
        // a note on another channel keeps it in the pattern
        let laid = layout(&n, 5, &crate::model::SigMap::constant()).unwrap();
        assert_eq!((laid.notes[0].ch, laid.notes[1].ch), (5, 9));
    }

    #[test]
    fn notes_played_over_a_looping_pattern_fold_back_into_it() {
        let rn = |start: f64, end: f64| RecNote { key: 60, vel: 127, start, end, ch: None, mch: 0 };
        // a 4-beat loop from beat 0: beat 5.5 (second pass) is beat 1.5 of the pattern; a note
        // held over the wrap keeps its length; one longer than the loop is cut to it
        let n = fold_loop(&[rn(1.0, 2.0), rn(5.5, 6.0), rn(3.5, 4.5), rn(0.0, 9.0)], 7, 0.0, 4.0);
        let at: Vec<(f32, f32)> = n.iter().map(|x| (x.step, x.len)).collect();
        assert_eq!(at, vec![(4.0, 4.0), (6.0, 2.0), (14.0, 4.0), (0.0, 16.0)]);
        assert!(n.iter().all(|x| x.ch == 7 && x.p == Some(60) && x.trig == Some(false)));
        // a loop range inside the pattern: beats [2, 4), the third pass's beat 6.5 is beat 2.5
        let n = fold_loop(&[rn(6.5, 7.0)], 7, 2.0, 2.0);
        assert_eq!(n[0].step, 10.0);
    }

    #[test]
    fn parses_note_on_off() {
        assert_eq!(MidiMsg::parse(&[0x90, 60, 100]), Some(MidiMsg::NoteOn { ch: 0, key: 60, vel: 100 }));
        assert_eq!(MidiMsg::parse(&[0x93, 61, 1]), Some(MidiMsg::NoteOn { ch: 3, key: 61, vel: 1 }));
        assert_eq!(MidiMsg::parse(&[0x80, 60, 64]), Some(MidiMsg::NoteOff { ch: 0, key: 60 }));
        assert_eq!(MidiMsg::parse(&[0x8F, 60, 0]), Some(MidiMsg::NoteOff { ch: 15, key: 60 }));
    }

    #[test]
    fn note_on_velocity_zero_is_note_off() {
        assert_eq!(MidiMsg::parse(&[0x90, 60, 0]), Some(MidiMsg::NoteOff { ch: 0, key: 60 }));
    }

    #[test]
    fn parses_sustain_with_threshold() {
        assert_eq!(MidiMsg::parse(&[0xB0, 64, 127]), Some(MidiMsg::Sustain { ch: 0, down: true }));
        assert_eq!(MidiMsg::parse(&[0xB0, 64, 64]), Some(MidiMsg::Sustain { ch: 0, down: true }));
        assert_eq!(MidiMsg::parse(&[0xB2, 64, 63]), Some(MidiMsg::Sustain { ch: 2, down: false }));
        assert_eq!(MidiMsg::parse(&[0xB0, 64, 0]), Some(MidiMsg::Sustain { ch: 0, down: false }));
    }

    #[test]
    fn parses_channel_aftertouch() {
        assert_eq!(MidiMsg::parse(&[0xD3, 100]), Some(MidiMsg::Pressure { ch: 3, value: 100 }));
    }

    #[test]
    fn parses_pitch_bend() {
        assert_eq!(MidiMsg::parse(&[0xE0, 0x00, 0x40]), Some(MidiMsg::PitchBend { ch: 0, value: 0 }));
        assert_eq!(MidiMsg::parse(&[0xE0, 0x00, 0x00]), Some(MidiMsg::PitchBend { ch: 0, value: -8192 }));
        assert_eq!(MidiMsg::parse(&[0xE1, 0x7F, 0x7F]), Some(MidiMsg::PitchBend { ch: 1, value: 8191 }));
        assert!((MidiMsg::bend_semitones(-8192) + 2.0).abs() < 1e-6);
        assert_eq!(MidiMsg::bend_semitones(0), 0.0);
    }

    #[test]
    fn parses_all_notes_off_and_the_other_controllers() {
        assert_eq!(MidiMsg::parse(&[0xB0, 123, 0]), Some(MidiMsg::AllNotesOff { ch: 0, cc: 123 }));
        assert_eq!(MidiMsg::parse(&[0xB0, 120, 0]), Some(MidiMsg::AllNotesOff { ch: 0, cc: 120 }));
        // the volume CC now decodes (a learned map may drive a parameter with it)…
        assert_eq!(MidiMsg::parse(&[0xB0, 7, 100]), Some(MidiMsg::Controller { ch: 0, cc: 7, value: 100 }));
        assert_eq!(MidiMsg::parse(&[0xB2, 10, 0]), Some(MidiMsg::Controller { ch: 2, cc: 10, value: 0 }));
        // …while system and other non-channel-voice messages stay out
        assert_eq!(MidiMsg::parse(&[0xC0, 5]), None); // program change
        assert_eq!(MidiMsg::parse(&[0xF8]), None); // clock
        assert_eq!(MidiMsg::parse(&[0xFE]), None);
    }

    #[test]
    fn rejects_malformed() {
        assert_eq!(MidiMsg::parse(&[]), None);
        assert_eq!(MidiMsg::parse(&[0x90]), None);
        assert_eq!(MidiMsg::parse(&[0x90, 60]), None);
        assert_eq!(MidiMsg::parse(&[0x90, 200, 10]), None);
        assert_eq!(MidiMsg::parse(&[0x90, 60, 200]), None);
        assert_eq!(MidiMsg::parse(&[0x40, 60, 100]), None); // data byte first
    }

    #[test]
    fn velocity_maps_to_unit_gain() {
        assert_eq!(MidiMsg::vel_gain(127), 1.0);
        assert!((MidiMsg::vel_gain(64) - 0.5039).abs() < 1e-3);
    }

    #[test]
    fn a_recorded_sweep_thins_to_a_few_points_within_half_a_step() {
        // a knob turned from 0 to 127 over a beat, then left, then jumped down two beats later
        let mut r = MidiRecorder::new(0.0);
        for k in 0..=127u8 {
            r.cc(1.0 + f64::from(k) / 127.0, 74, k);
        }
        r.cc(4.0, 74, 20);
        r.cc(4.0, 74, 10); // two on one beat: the later
        r.cc(1.5, 64, 127); // the pedal is the notes' business
        r.cc(1.5, 121, 0); // and channel-mode messages are not moves
        let (_, ccs) = r.finish_all(8.0);
        assert_eq!(ccs.len(), 130);
        let lanes = cc_lanes(&ccs, 3, Some);
        assert_eq!(lanes.len(), 1);
        let l = &lanes[0];
        assert_eq!((l.ch, l.cc), (3, 74));
        assert!(l.points.len() <= 4, "a straight sweep is a straight segment: {:?}", l.points);
        for k in 0..=127u8 {
            let v = l.value_at(1.0 + f64::from(k) / 127.0).unwrap();
            assert!((v - f32::from(k) / 127.0).abs() <= CC_THIN_TOL + 1e-6, "step {k}: {v}");
        }
        // still between: the full value holds until the jump, which lands at once
        assert!((l.value_at(3.9).unwrap() - 1.0).abs() < 1e-6);
        assert!((l.value_at(4.0).unwrap() - 10.0 / 127.0).abs() < 1e-6);
        assert_eq!(l.points.last().unwrap().shape, CurveShape::Hold);
    }

    #[test]
    fn an_overdub_replaces_only_where_the_controller_moved() {
        let old = vec![AutoPoint::at(0.0, 0.2), AutoPoint::at(8.0, 0.6)];
        let new = cc_points(&[(2.0, 1.0), (2.05, 0.9), (2.1, 0.8)]);
        let out = overdub_cc(&old, new);
        let v = |t: f64| crate::model::points_value_at(&out, t).unwrap();
        assert!((v(1.0) - 0.25).abs() < 1e-6, "before: the old ramp");
        assert!((v(1.99) - (0.2 + 0.4 * 1.99 / 8.0)).abs() < 1e-3, "up to the stretch: {}", v(1.99));
        assert!((v(2.0) - 1.0).abs() < 1e-6 && (v(2.1) - 0.8).abs() < 1e-6);
        assert!((v(2.2) - (0.2 + 0.4 * 2.2 / 8.0)).abs() < 1e-3, "back on the old ramp after it: {}", v(2.2));
        assert!((v(8.0) - 0.6).abs() < 1e-6);
    }

    #[test]
    fn a_take_of_knob_moves_alone_is_a_clip() {
        let ccs = [RecCc { beat: 5.0, cc: 1, v: 64 }, RecCc { beat: 6.0, cc: 1, v: 127 }];
        let laid = layout_cc(&[], &ccs, 4, &crate::model::SigMap::constant()).unwrap();
        assert_eq!((laid.start, laid.len), (4.0, 4.0));
        assert!(laid.notes.is_empty());
        assert_eq!(laid.cc[0].points[0].t, 1.0);
    }

    #[test]
    fn records_a_simple_note() {
        let mut r = MidiRecorder::new(0.0);
        r.note_on(1.0, 60, 100);
        r.note_off(1.5, 60);
        assert_eq!(r.finish(4.0), vec![RecNote { key: 60, vel: 100, start: 1.0, end: 1.5, ch: None, mch: 0 }]);
    }

    #[test]
    fn held_notes_end_at_stop() {
        let mut r = MidiRecorder::new(0.0);
        r.note_on(2.0, 64, 90);
        let n = r.finish(3.25);
        assert_eq!(n, vec![RecNote { key: 64, vel: 90, start: 2.0, end: 3.25, ch: None, mch: 0 }]);
    }

    #[test]
    fn count_in_events_are_dropped() {
        let mut r = MidiRecorder::new(0.0);
        r.note_on(-2.0, 60, 100);
        r.note_off(-1.0, 60);
        assert!(r.is_empty());
        assert!(r.finish(1.0).is_empty());
    }

    #[test]
    fn sustain_extends_notes_until_pedal_up() {
        let mut r = MidiRecorder::new(0.0);
        r.sustain(0.0, true);
        r.note_on(0.5, 60, 100);
        r.note_off(1.0, 60);
        r.note_on(1.5, 62, 100);
        r.note_off(1.75, 62);
        r.sustain(3.0, false);
        let n = r.finish(8.0);
        assert_eq!(n[0], RecNote { key: 60, vel: 100, start: 0.5, end: 3.0, ch: None, mch: 0 });
        assert_eq!(n[1], RecNote { key: 62, vel: 100, start: 1.5, end: 3.0, ch: None, mch: 0 });
    }

    #[test]
    fn restriking_a_key_ends_the_previous_note() {
        let mut r = MidiRecorder::new(0.0);
        r.note_on(0.0, 60, 100);
        r.note_on(1.0, 60, 80);
        r.note_off(1.5, 60);
        let n = r.finish(4.0);
        assert_eq!(n.len(), 2);
        assert_eq!(n[0].end, 1.0);
        assert_eq!(n[1], RecNote { key: 60, vel: 80, start: 1.0, end: 1.5, ch: None, mch: 0 });
    }

    #[test]
    fn loop_wrap_does_not_produce_negative_length() {
        let mut r = MidiRecorder::new(0.0);
        r.note_on(7.9, 60, 100);
        r.note_off(0.1, 60); // loop wrapped back to the start
        let n = r.finish(8.0);
        assert!(n[0].end >= n[0].start);
    }

    #[test]
    fn a_take_keeps_each_notes_midi_channel_and_one_key_on_two_channels_is_two_notes() {
        let mut r = MidiRecorder::new(0.0);
        r.note_on_from(1.0, 60, 100, None, 2);
        r.note_on_from(1.5, 60, 90, None, 0);
        r.note_off_from(2.0, 60, None, 0);
        r.note_off_from(3.0, 60, None, 2);
        let n = r.finish(4.0);
        assert_eq!(n.iter().map(|x| (x.mch, x.start, x.end)).collect::<Vec<_>>(), [(2, 1.0, 3.0), (0, 1.5, 2.0)]);
        // into a song take, a pattern loop and a growing pattern alike
        let c = layout(&n, 7, &crate::model::SigMap::constant()).unwrap();
        assert_eq!(c.notes.iter().map(|x| x.mch).collect::<Vec<_>>(), [2, 0]);
        assert_eq!(fold_loop(&n, 7, 0.0, 4.0).iter().map(|x| x.mch).collect::<Vec<_>>(), [2, 0]);
        assert_eq!(place(&n, 7).iter().map(|x| x.mch).collect::<Vec<_>>(), [2, 0]);
        // the pedal holds each channel's key apart too
        let mut r = MidiRecorder::new(0.0);
        r.sustain(0.0, true);
        r.note_on_from(1.0, 62, 100, None, 4);
        r.note_off_from(1.5, 62, None, 4);
        r.sustain(2.5, false);
        assert_eq!(r.finish(4.0), vec![RecNote { key: 62, vel: 100, start: 1.0, end: 2.5, ch: None, mch: 4 }]);
    }

    #[test]
    fn layout_snaps_to_bars_and_converts_to_steps() {
        let notes = [
            RecNote { key: 60, vel: 127, start: 4.5, end: 5.0, ch: None, mch: 0 },
            RecNote { key: 64, vel: 64, start: 5.0, end: 6.25, ch: None, mch: 0 },
        ];
        let c = layout(&notes, 7, &crate::model::SigMap::constant()).unwrap();
        assert_eq!(c.start, 4.0);
        assert_eq!(c.len, 4.0); // up to 6.25 → 2.25 beats in → one bar
        assert_eq!(c.notes.len(), 2);
        assert_eq!(
            c.notes[0],
            Note {
                ch: 7,
                step: 2.0,
                len: 2.0,
                p: Some(60),
                v: 1.0,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            }
        );
        assert_eq!(c.notes[1].step, 4.0);
        assert_eq!(c.notes[1].len, 5.0);
        assert!((c.notes[1].v - 64.0 / 127.0).abs() < 1e-6);
    }

    #[test]
    fn layout_spans_extra_bars_and_enforces_min_length() {
        let notes = [
            RecNote { key: 60, vel: 100, start: 3.9, end: 3.9, ch: None, mch: 0 },
            RecNote { key: 62, vel: 100, start: 8.0, end: 9.5, ch: None, mch: 0 },
        ];
        let c = layout(&notes, 1, &crate::model::SigMap::constant()).unwrap();
        assert_eq!(c.start, 0.0);
        assert_eq!(c.len, 12.0);
        assert_eq!(c.notes[0].len, MIN_NOTE_STEPS);
        assert_eq!(c.notes[1].step, 32.0);
    }

    #[test]
    fn layout_of_nothing_is_none() {
        assert!(layout(&[], 1, &crate::model::SigMap::constant()).is_none());
    }
}
