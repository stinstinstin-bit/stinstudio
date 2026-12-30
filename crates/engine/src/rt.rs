//! The audio thread. Everything here runs inside the device callback (or the offline renderer):
//! no allocation, no blocking locks, no I/O. Structures arrive pre-built through [`Cmd`] and
//! leave through [`Garbage`] so they are freed elsewhere.

use std::sync::atomic::{
    AtomicBool, AtomicU32, AtomicU64, AtomicU8,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::Arc;
use std::time::Instant;

use crate::model::{CcCurve, FxKind, Id, MidiMap, SamplerState};
use crate::plug::{PlugBank, PlugInst};
use crate::poly::{Patch, SynthBank, SynthInst};
use crate::processor::{ParamBlock, ProcessCtx, Processor, METERS};
use crate::sources::Audio;
use crate::synth::{Dest, MetronomeSound, NoteEnd, VoiceKind, VoicePool};

pub const MAX_INSERTS: usize = 128;
pub const WATCH_SLOTS: usize = 8;
pub const TAP_CAPACITY: usize = 16384;
/// RMS meter ballistics: the one-pole time constant on the block mean-square.
const RMS_TAU: f32 = 0.15;

/// Steps the insert's stored RMS square one block toward zero mean-square — what a silent
/// block feeds the envelope. Runs on the idle/skip paths, where the fader block (and with it
/// the usual update) is skipped, so a finished sound decays instead of holding its level.
fn rms_toward_silence(shared: &Shared, k: usize, n: usize, sr: f32) {
    if k >= MAX_INSERTS {
        return;
    }
    let bt = n as f32 / sr.max(1.0);
    let a = bt / (RMS_TAU + bt);
    for q in [&shared.rms_sq[k].0, &shared.rms_sq[k].1] {
        let s = fget(q);
        q.store((s * (1.0 - a)).to_bits(), Relaxed);
    }
}

// ------------------------------------------------------------------ shared state

/// Lock-free numbers the audio thread publishes for the UI.
pub struct Shared {
    beat: AtomicU64,
    /// The beat being heard now (f64 bits): `beat` minus the mixer's playback latency.
    heard: AtomicU64,
    pub playing: AtomicBool,
    pub recording: AtomicBool,
    /// The input ring may still receive the delayed end of a take after Stop or punch-out.
    pub(crate) finishing_take: AtomicBool,
    pub stopped_at_end: AtomicBool,
    in_level: AtomicU32,
    /// Peak of every input channel since last read.
    in_levels: [AtomicU32; INPUTS],
    /// Frames a probe waited (`Cmd::InProbe`); `u32::MAX`: nothing heard yet.
    in_probe: AtomicU32,
    cpu: AtomicU32,
    /// Output underruns since the engine started: callbacks that took longer than the audio
    /// they rendered lasts (the device ran dry, a click), plus xruns the driver reported.
    underruns: AtomicU32,
    /// Separate sources of the cumulative output underrun count.
    late_callbacks: AtomicU32,
    driver_xruns: AtomicU32,
    preview_pos: AtomicU32,
    /// Reference listening is a live-output-only session. The epoch invalidates pending loads.
    reference_epoch: AtomicU64,
    reference_mode: AtomicU8,
    reference_target: AtomicU8,
    reference_revision: AtomicU64,
    chord_preview: AtomicU64,
    /// Beats into the previewed pattern (f64 bits); negative when no pattern preview runs.
    pat_beat: AtomicU64,
    /// Which loop the pattern playhead answers for (bumped on every PatPlay/PatRange): a
    /// pattern recorder armed before the switch ignores beats of the loop still running.
    pat_gen: AtomicU64,
    /// Beats of count-in left before the pattern loop starts (f64 bits; 0 = none): a pattern
    /// recording with the count-in on clicks one bar before the loop plays.
    pat_count: AtomicU64,
    /// Per insert *index*: (L, R) peak since last read.
    meters: Vec<(AtomicU32, AtomicU32)>,
    /// Per insert *index*: (L, R) smoothed mean-square (RMS²). A one-pole on the block
    /// mean-square, written by the audio callback and faded toward silence on read while
    /// nothing plays, so a stopped strip does not freeze at its last level.
    rms_sq: Vec<(AtomicU32, AtomicU32)>,
    gr: Vec<AtomicU32>,
    fx_meters: Vec<[AtomicU32; METERS]>,
    pub sample_rate: AtomicU32,
    /// Round-trip latency of the audio device in frames (what is heard → when it is
    /// captured), published by the device layer. Recordings are moved earlier by it.
    io_latency: AtomicU32,
    /// Round-trip samples the device layer measured while the current take was capturing
    /// (sum, count): the take is aligned with their mean, not with the estimate at its start.
    take_lat_sum: AtomicU64,
    take_lat_n: AtomicU32,
    /// Beat where input capture began (f64 bits; NaN until the audio thread has started it).
    rec_start: AtomicU64,
    /// The mix assistant listens (`crate::masking`): while playing, every non-master insert's
    /// post-fader output goes to its mask tap.
    pub assist: AtomicBool,
    /// The program volume (FL Studio's toolbar main volume) as a linear gain: the device layer
    /// scales everything the app plays by it — the mix, the click, sample and pattern previews —
    /// after the Master insert. Not part of the project and not applied to offline renders.
    program_gain: AtomicU32,
    metronome_sound: AtomicU8,
    /// Per CC number, the value a learned binding last LANDED on its parameter (written by
    /// the audio thread when its glide moves, packed by [`pack_cc`]; `u64::MAX` = nothing):
    /// the engine commits it to the project, so the knob on screen, the saved file and an
    /// export follow the controller (FL Studio moves the real parameter).
    cc_landed: Vec<AtomicU64>,
    /// How many `Cmd::CcReset`s (another project replaced the last one) the audio thread has
    /// processed: a landed value names the project it belongs to by this count.
    cc_epoch: AtomicU32,
    /// StinStudio Session view, per playlist track (up to [`crate::model::SESSION_TRACKS_MAX`]):
    /// the playing slot, queued and follows flags (packed, see [`Shared::session_track`]) and
    /// the beat the slot started at (f64 bits). Published once per callback.
    session: Vec<AtomicU64>,
    session_since: Vec<AtomicU64>,
    /// What the audio threads are busy with, and the parts that are switched off.
    pub parts: crate::part::Parts,
}

/// A landed CC value as one atomic word: the value's bits, the low 8 bits of the reset
/// epoch it was written in and the low 24 bits of the binding's id.
pub fn pack_cc(value: f32, epoch: u32, id: Id) -> u64 {
    ((value.to_bits() as u64) << 32) | (((epoch & 0xff) as u64) << 24) | (id & 0xff_ffff)
}

/// [`pack_cc`] taken apart: (value, epoch & 0xff, id & 0xffffff).
pub fn unpack_cc(w: u64) -> (f32, u32, Id) {
    (f32::from_bits((w >> 32) as u32), ((w >> 24) & 0xff) as u32, w & 0xff_ffff)
}

/// A callback that took longer (seconds) than the audio it rendered lasts: the device played
/// out what it had before this block arrived.
fn missed_deadline(spent: f32, period: f32) -> bool {
    spent > period
}

fn fset(a: &AtomicU32, v: f32) {
    a.store(v.to_bits(), Relaxed)
}
fn fget(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Relaxed))
}
fn fmax(a: &AtomicU32, v: f32) {
    if v > fget(a) {
        fset(a, v)
    }
}

impl Shared {
    pub fn new() -> Self {
        Self {
            parts: Default::default(),
            beat: AtomicU64::new(0f64.to_bits()),
            heard: AtomicU64::new(0f64.to_bits()),
            playing: AtomicBool::new(false),
            recording: AtomicBool::new(false),
            finishing_take: AtomicBool::new(false),
            stopped_at_end: AtomicBool::new(false),
            in_level: AtomicU32::new(0),
            in_levels: std::array::from_fn(|_| AtomicU32::new(0)),
            in_probe: AtomicU32::new(u32::MAX),
            assist: AtomicBool::new(true),
            cpu: AtomicU32::new(0),
            underruns: AtomicU32::new(0),
            late_callbacks: AtomicU32::new(0),
            driver_xruns: AtomicU32::new(0),
            preview_pos: AtomicU32::new((-1f32).to_bits()),
            reference_epoch: AtomicU64::new(0),
            reference_mode: AtomicU8::new(0),
            reference_target: AtomicU8::new(0),
            reference_revision: AtomicU64::new(0),
            chord_preview: AtomicU64::new(u64::from((-1f32).to_bits())),
            pat_beat: AtomicU64::new((-1f64).to_bits()),
            pat_gen: AtomicU64::new(0),
            pat_count: AtomicU64::new(0f64.to_bits()),
            meters: (0..MAX_INSERTS).map(|_| (AtomicU32::new(0), AtomicU32::new(0))).collect(),
            rms_sq: (0..MAX_INSERTS).map(|_| (AtomicU32::new(0), AtomicU32::new(0))).collect(),
            gr: (0..WATCH_SLOTS).map(|_| AtomicU32::new(0)).collect(),
            fx_meters: (0..WATCH_SLOTS).map(|_| std::array::from_fn(|_| AtomicU32::new(0))).collect(),
            sample_rate: AtomicU32::new(48000),
            io_latency: AtomicU32::new(0),
            take_lat_sum: AtomicU64::new(0),
            take_lat_n: AtomicU32::new(0),
            rec_start: AtomicU64::new(f64::NAN.to_bits()),
            program_gain: AtomicU32::new(1f32.to_bits()),
            metronome_sound: AtomicU8::new(MetronomeSound::default() as u8),
            cc_landed: (0..128).map(|_| AtomicU64::new(u64::MAX)).collect(),
            cc_epoch: AtomicU32::new(0),
            session: (0..crate::model::SESSION_TRACKS_MAX).map(|_| AtomicU64::new(pack_session(None, false, true))).collect(),
            session_since: (0..crate::model::SESSION_TRACKS_MAX).map(|_| AtomicU64::new(0f64.to_bits())).collect(),
        }
    }

    /// Track `track`'s Session state as last published (a track past the limit: idle).
    pub fn session_track(&self, track: usize) -> SessionTrackState {
        let Some(w) = self.session.get(track).map(|a| a.load(Relaxed)) else {
            return SessionTrackState { playing: None, queued: false, follows_arrangement: true, since: 0.0 };
        };
        let id = w & SESSION_ID_MASK;
        SessionTrackState {
            playing: (id != SESSION_ID_MASK).then_some(id),
            queued: w >> 48 & 1 == 1,
            follows_arrangement: w >> 49 & 1 == 1,
            since: f64::from_bits(self.session_since[track].load(Relaxed)),
        }
    }

    /// Whether any track does not follow the arrangement (Back to Arrangement would light).
    pub fn session_overridden(&self) -> bool {
        self.session.iter().any(|a| a.load(Relaxed) >> 49 & 1 == 0)
    }
    /// The packed value a learned binding on `cc` last landed (see [`pack_cc`]); `u64::MAX`
    /// while none has.
    pub fn cc_landed(&self, cc: u8) -> u64 {
        self.cc_landed.get(cc as usize).map_or(u64::MAX, |a| a.load(Acquire))
    }
    fn publish_cc(&self, cc: u8, id: Id, value: f32) {
        if let Some(a) = self.cc_landed.get(cc as usize) {
            a.store(pack_cc(value, self.cc_epoch.load(Relaxed), id), Release);
        }
    }
    pub fn reference_epoch(&self) -> u64 {
        self.reference_epoch.load(Acquire)
    }
    /// 0: off, 1: level-matched project, 2: reference.
    pub fn reference_mode(&self) -> u8 {
        self.reference_mode.load(Acquire)
    }
    pub(crate) fn mark_reference_revision(&self, revision: u64) {
        self.reference_revision.store(revision, Release);
    }
    pub(crate) fn invalidate_reference_revision(&self, revision: u64) {
        let old = self.reference_revision.load(Acquire);
        if old != 0 && old != revision {
            self.clear_reference();
        }
    }
    pub fn clear_reference(&self) {
        self.reference_epoch.fetch_add(1, Release);
        self.reference_revision.store(0, Release);
        self.reference_target.store(0, Release);
        self.reference_mode.store(0, Release);
    }
    pub fn select_reference(&self, side: u8) -> bool {
        if !(1..=2).contains(&side) || self.reference_mode() == 0 {
            return false;
        }
        self.reference_target.store(side, Release);
        true
    }

    /// The program volume's linear gain (see the field); the device layer reads it every callback.
    pub fn program_gain(&self) -> f32 {
        fget(&self.program_gain)
    }
    pub fn set_program_gain(&self, g: f32) {
        fset(&self.program_gain, if g.is_finite() { g.max(0.0) } else { 1.0 });
    }
    pub(crate) fn metronome_sound(&self) -> MetronomeSound {
        MetronomeSound::from_byte(self.metronome_sound.load(Relaxed))
    }
    pub(crate) fn set_metronome_sound(&self, sound: MetronomeSound) {
        self.metronome_sound.store(sound as u8, Relaxed);
    }
    /// The beat the audio thread is rendering (the timeline position of the next block).
    pub fn beat(&self) -> f64 {
        f64::from_bits(self.beat.load(Relaxed))
    }
    /// The beat coming out of the mixer now: [`Shared::beat`] minus the playback latency
    /// (plugin delay compensation + master chain), never before where playback started.
    /// This is what the playhead shows.
    pub fn heard_beat(&self) -> f64 {
        f64::from_bits(self.heard.load(Relaxed))
    }
    pub fn take_meter(&self, idx: usize) -> (f32, f32) {
        let (l, r) = &self.meters[idx];
        (f32::from_bits(l.swap(0, Relaxed)), f32::from_bits(r.swap(0, Relaxed)))
    }
    /// The insert's smoothed RMS (L, R): a one-pole mean-square envelope, read without
    /// changing it. The audio thread alone writes it, with or without the transport: a live
    /// keyboard or input sounds while stopped, and a silent strip decays on the idle/skip
    /// paths ([`rms_toward_silence`]).
    pub fn take_rms(&self, idx: usize) -> (f32, f32) {
        let (l, r) = &self.rms_sq[idx];
        (f32::from_bits(l.load(Relaxed)).sqrt(), f32::from_bits(r.load(Relaxed)).sqrt())
    }
    pub fn take_in_level(&self) -> f32 {
        f32::from_bits(self.in_level.swap(0, Relaxed))
    }
    pub(crate) fn take_probe(&self) -> Option<u32> {
        Some(self.in_probe.swap(u32::MAX, Acquire)).filter(|v| *v != u32::MAX)
    }
    pub fn take_in_levels(&self) -> [f32; INPUTS] {
        std::array::from_fn(|i| f32::from_bits(self.in_levels[i].swap(0, Relaxed)))
    }
    pub fn cpu(&self) -> f32 {
        fget(&self.cpu)
    }
    /// Output underruns counted since the engine started (late callbacks + driver xruns).
    /// Never reset here: the UI shows the count since its own reset.
    pub fn underruns(&self) -> u32 {
        self.underruns.load(Relaxed)
    }
    /// Counts one output underrun. Lock-free; the device layer calls it for an xrun the driver
    /// reports (possibly from the audio thread).
    pub fn add_underrun(&self) {
        self.driver_xruns.fetch_add(1, Relaxed);
        self.underruns.fetch_add(1, Relaxed);
    }
    /// The engine measured its render block finishing after its device deadline.
    pub fn add_callback_underrun(&self) {
        self.late_callbacks.fetch_add(1, Relaxed);
        self.underruns.fetch_add(1, Relaxed);
    }
    pub fn late_callbacks(&self) -> u32 {
        self.late_callbacks.load(Relaxed)
    }
    pub fn driver_xruns(&self) -> u32 {
        self.driver_xruns.load(Relaxed)
    }
    pub fn preview_pos(&self) -> f32 {
        fget(&self.preview_pos)
    }
    /// Last chord audition that reached the callback and its cursor (-1 when inactive).
    /// One atomic keeps the identity and the position in the same audio block.
    pub fn chord_preview(&self) -> (u32, f32) {
        let packed = self.chord_preview.load(Relaxed);
        ((packed >> 32) as u32, f32::from_bits(packed as u32))
    }
    pub(crate) fn set_chord_preview(&self, id: u32, pos: f32) {
        self.chord_preview.store((u64::from(id) << 32) | u64::from(pos.to_bits()), Relaxed);
    }
    /// Beats into the pattern the loop preview plays, or a negative number when it is stopped.
    pub fn pat_beat(&self) -> f64 {
        f64::from_bits(self.pat_beat.load(Relaxed))
    }
    /// Which loop the pattern playhead answers for (see [`Cmd::PatPlay`]). Read it before
    /// [`Shared::pat_beat`]: once a generation is seen, the beat read after it belongs to
    /// that loop (the audio thread publishes the loop's position before its generation).
    pub fn pat_gen(&self) -> u64 {
        self.pat_gen.load(Acquire)
    }

    /// Beats of count-in left before the pattern loop starts (0 = none counting).
    pub fn pat_count(&self) -> f64 {
        f64::from_bits(self.pat_count.load(Relaxed))
    }
    pub fn fx_meters(&self, slot: usize) -> [f32; METERS] {
        std::array::from_fn(|i| fget(&self.fx_meters[slot][i]))
    }
    pub fn gr(&self, slot: usize) -> f32 {
        fget(&self.gr[slot])
    }
    /// Device round trip in frames: output latency + input latency (+ any input backlog).
    pub fn set_io_latency(&self, frames: u32) {
        self.io_latency.store(frames, Relaxed)
    }
    pub fn io_latency(&self) -> u32 {
        self.io_latency.load(Relaxed)
    }
    /// One round trip (frames, calibration offset included) measured by the device layer for
    /// the input consumed in this callback. Kept only while a take is capturing (call it
    /// before [`Rt::process`]); the take is aligned with the mean of these samples, so an
    /// estimate that had not settled when the take started (input just opened) does not
    /// shift it. Lock-free; no allocation.
    pub fn add_take_latency(&self, frames: u32) {
        if self.recording.load(Relaxed) {
            self.take_lat_sum.fetch_add(frames as u64, Relaxed);
            self.take_lat_n.fetch_add(1, Relaxed);
        }
    }
    /// Forgets the samples of the previous take (a new take is about to start).
    pub fn reset_take_latency(&self) {
        self.take_lat_n.store(0, Relaxed);
        self.take_lat_sum.store(0, Relaxed);
    }
    /// Mean round trip measured while the current take captured, if anything was measured.
    pub fn take_latency(&self) -> Option<u32> {
        let n = self.take_lat_n.load(Relaxed);
        (n > 0).then(|| (self.take_lat_sum.load(Relaxed) as f64 / n as f64).round() as u32)
    }
    /// Beat where the audio thread began capturing the current take (NaN = not yet).
    pub fn rec_start(&self) -> f64 {
        f64::from_bits(self.rec_start.load(Relaxed))
    }
    pub(crate) fn set_rec_start(&self, beat: f64) {
        self.rec_start.store(beat.to_bits(), Relaxed)
    }
}

impl Default for Shared {
    fn default() -> Self {
        Self::new()
    }
}

// ------------------------------------------------------------------ graph

/// Non-finite samples (NaN, ±inf) become silence. No allocation; one pass.
#[inline]
pub(crate) fn finite_or_silent(x: &mut [f32]) {
    for v in x {
        if !v.is_finite() {
            *v = 0.0;
        }
    }
}

pub struct FxSlot {
    pub id: Id,
    /// Which effect this slot runs: a same-id rebuild of the same kind (a bypass flip, new
    /// params) keeps the running processor — its tail must not die at the graph swap.
    pub kind: FxKind,
    pub bypass: bool,
    /// Dry/wet 0..1.
    pub mix: f32,
    /// Wet scale for the bypass declick (`run_chain` ramps it over ~5 ms on a flip).
    fade: f32,
    /// Weight of the dry path's latency delay in a bypass release: 1.0 keeps it delayed
    /// (aligned with the still-late wet while the wet fades out), and `run_chain` ramps it
    /// to 0 in a second declick once the wet is gone — dropping the delay in one step would
    /// click (a phase jump of the whole latency).
    dly_fade: f32,
    /// `None` = "take the running processor with this id from the current graph".
    pub proc: Option<Box<dyn Processor>>,
    /// The slot's instance was replaced (a plugin reloaded): `proc` plays as it is, and the
    /// running processor with this id is not carried over, not even when `proc` is `None`
    /// (the new instance did not start: the slot is silent).
    pub fresh: bool,
    pub params: Option<ParamBlock>,
    /// Delays the dry path by the effect's latency, so dry/wet blends line up.
    dly_l: Vec<f32>,
    dly_r: Vec<f32>,
    dly_w: usize,
    /// Sidechain: index of the insert whose post-fader output (`Graph::keys`) this effect
    /// listens to (`Processor::process_keyed`).
    pub key: Option<usize>,
    /// A rack: how the effects after it in the list (`RackRt::span` of them) make its chains.
    pub rack: Option<Box<RackRt>>,
}

/// An effect rack on the audio thread. Its effects are ordinary slots right after its own in the
/// insert's flat list (so carrying over, resets and lookups by id treat them like any other);
/// this holds how they split into parallel chains, and what sums them.
pub struct RackRt {
    /// How many slots after the rack's own are its.
    span: usize,
    chains: Vec<ChainRt>,
    l: Vec<f32>,
    r: Vec<f32>,
    dry_l: Vec<f32>,
    dry_r: Vec<f32>,
    out_l: Vec<f32>,
    out_r: Vec<f32>,
}

struct ChainRt {
    id: Id,
    /// Slots of this chain.
    n: usize,
    /// Left and right gain: where the fader, pan and mute put them, and the smoothed value.
    to: (f32, f32),
    cur: (f32, f32),
    /// Lines the chain up with the rack's slowest one.
    pad: (Ring, Ring),
}

impl RackRt {
    /// `lat`: each chain's delay in frames (allocates; call off the audio thread).
    pub fn new(r: &crate::rack::FxRack, pb: &ParamBlock, lat: &[usize], max_block: usize) -> Self {
        let slowest = lat.iter().copied().max().unwrap_or(0);
        let chains = r.chains.iter().zip(lat).map(|(c, &d)| ChainRt {
            id: c.id,
            n: c.fx.len(),
            to: (0.0, 0.0),
            cur: (0.0, 0.0),
            pad: (Ring::new(slowest - d), Ring::new(slowest - d)),
        });
        let buf = || vec![0.0; max_block];
        let mut out = Self {
            span: r.chains.iter().map(|c| c.fx.len()).sum(),
            chains: chains.collect(),
            l: buf(),
            r: buf(),
            dry_l: buf(),
            dry_r: buf(),
            out_l: buf(),
            out_r: buf(),
        };
        out.set(pb);
        out.chains.iter_mut().for_each(|c| c.cur = c.to);
        out
    }

    /// The chains' faders, pans and mutes (`rack::fill_block`).
    fn set(&mut self, pb: &ParamBlock) {
        for (c, v) in self.chains.iter_mut().zip(pb.values.as_chunks::<3>().0) {
            let g = if v[2] >= 0.5 { 0.0 } else { crate::model::fader_gain(v[0]) };
            c.to = (g * (1.0 - v[1].max(0.0)), g * (1.0 + v[1].min(0.0)));
        }
    }

    /// Goes on from the rack it replaces: gains and what the delay lines hold, chain by chain.
    fn carry(&mut self, old: &mut RackRt) {
        for c in &mut self.chains {
            if let Some(o) = old.chains.iter_mut().find(|o| o.id == c.id) {
                c.cur = o.cur;
                c.pad.0.carry(&mut o.pad.0);
                c.pad.1.carry(&mut o.pad.1);
            }
        }
    }

    fn clear(&mut self) {
        for c in &mut self.chains {
            c.pad.0.clear();
            c.pad.1.clear();
        }
    }

    /// The delay the slowest chain has under low-latency monitoring.
    fn live_latency(&self, mut kids: &[FxSlot]) -> usize {
        let mut most = 0;
        for c in &self.chains {
            let (mine, rest) = kids.split_at(c.n);
            most = most.max(live_latency(mine));
            kids = rest;
        }
        most
    }

    /// Runs the chains on `l`/`r` in parallel and leaves their sum there.
    fn process(&mut self, mut kids: &mut [FxSlot], l: &mut [f32], r: &mut [f32], run: &mut ChainRun<'_>) {
        if self.chains.is_empty() {
            return; // nothing in it: the sound passes
        }
        let n = l.len();
        let most = if run.low_lat { self.live_latency(kids) } else { 0 };
        self.out_l[..n].fill(0.0);
        self.out_r[..n].fill(0.0);
        for c in &mut self.chains {
            let (mine, rest) = std::mem::take(&mut kids).split_at_mut(c.n);
            kids = rest;
            let (cl, cr) = (&mut self.l[..n], &mut self.r[..n]);
            cl.copy_from_slice(l);
            cr.copy_from_slice(r);
            // monitoring skips the effects with look-ahead, and with them what the line makes up for
            let early = if run.low_lat { c.pad.0.buf.len().saturating_sub(most - live_latency(mine)) } else { 0 };
            run_slots(mine, cl, cr, &mut self.dry_l[..n], &mut self.dry_r[..n], run);
            c.pad.0.run_early(cl, early);
            c.pad.1.run_early(cr, early);
            let step = ((c.to.0 - c.cur.0) / n as f32, (c.to.1 - c.cur.1) / n as f32);
            for i in 0..n {
                let k = (i + 1) as f32;
                self.out_l[i] += cl[i] * (c.cur.0 + step.0 * k);
                self.out_r[i] += cr[i] * (c.cur.1 + step.1 * k);
            }
            c.cur = c.to;
        }
        l.copy_from_slice(&self.out_l[..n]);
        r.copy_from_slice(&self.out_r[..n]);
    }
}

/// The delay of an effect list under low-latency monitoring: only what still runs then counts,
/// and of a rack only its slowest chain.
fn live_latency(mut fx: &[FxSlot]) -> usize {
    let mut sum = 0;
    while let Some((s, rest)) = fx.split_first() {
        fx = rest;
        if let Some(r) = &s.rack {
            let (kids, rest) = rest.split_at(r.span);
            fx = rest;
            if !s.bypass {
                sum += r.live_latency(kids);
            }
        } else if s.runs_monitored() {
            sum += s.dly_l.len();
        }
    }
    sum
}

/// The slots that take part: a rack that does not run (bypassed, or fully dry) leaves out its own.
fn taking_part(fx: &[FxSlot]) -> impl Iterator<Item = &FxSlot> {
    let mut skip = 0usize;
    fx.iter().filter(move |s| {
        if skip > 0 {
            skip -= 1;
            return false;
        }
        if let Some(r) = s.rack.as_ref().filter(|_| if s.bypass { s.fade <= 0.0 } else { s.mix <= 0.0005 }) {
            skip = r.span;
        }
        true
    })
}

/// What [`run_slots`] needs besides the sound.
struct ChainRun<'a> {
    ctx: &'a ProcessCtx,
    low_lat: bool,
    watch: &'a [Id],
    taps: &'a mut Taps,
    shared: &'a Shared,
    keys: &'a [KeyBuf],
}

impl FxSlot {
    /// Whether low-latency monitoring runs this slot: it adds no delay, or its processor is made
    /// for live use ([`Processor::monitors_live`]). Bypassed or not, so that the flip declicks.
    fn runs_monitored(&self) -> bool {
        // a rack always does; its own effects are asked one by one
        self.rack.is_some() || self.dly_l.is_empty() || self.proc.as_ref().is_some_and(|p| p.monitors_live())
    }

    /// `latency` in samples (allocates; call off the audio thread).
    pub fn new(
        id: Id,
        kind: FxKind,
        bypass: bool,
        mix: f32,
        proc: Option<Box<dyn Processor>>,
        params: Option<ParamBlock>,
        latency: usize,
    ) -> Self {
        Self {
            id,
            kind,
            bypass,
            mix,
            fade: if bypass { 0.0 } else { 1.0 },
            dly_fade: if bypass { 0.0 } else { 1.0 },
            proc,
            fresh: false,
            params,
            dly_l: vec![0.0; latency],
            dly_r: vec![0.0; latency],
            dly_w: 0,
            key: None,
            rack: None,
        }
    }

    pub fn with_rack(mut self, rack: Option<Box<RackRt>>) -> Self {
        self.rack = rack;
        self
    }

    pub fn with_key(mut self, key: Option<usize>) -> Self {
        self.key = key;
        self
    }

    /// `early`: frames less than the line's length (a rack under low-latency monitoring).
    fn delay_dry(&mut self, l: &mut [f32], r: &mut [f32], early: usize) {
        let n = self.dly_l.len();
        if early > 0 && n > 0 {
            let d = n - early.min(n);
            for (x, y) in l.iter_mut().zip(r.iter_mut()) {
                let w = self.dly_w;
                (self.dly_l[w], self.dly_r[w]) = (*x, *y);
                let at = (w + n - d) % n;
                (*x, *y) = (self.dly_l[at], self.dly_r[at]);
                self.dly_w = if w + 1 == n { 0 } else { w + 1 };
            }
            return;
        }
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let w = self.dly_w;
            *x = std::mem::replace(&mut self.dly_l[w], *x);
            *y = std::mem::replace(&mut self.dly_r[w], *y);
            self.dly_w = if w + 1 == n { 0 } else { w + 1 };
        }
    }

    /// Drops the dry-path delay line once its release is over: nothing reads it any more
    /// (an un-bypass rebuild swaps in a fresh, zeroed one of the effect's latency).
    fn clear_delay(&mut self) {
        self.dly_l.clear();
        self.dly_r.clear();
        self.dly_w = 0;
    }
}

pub struct InsertRt {
    pub id: Id,
    pub gain: f32,
    pub pan: f32,
    /// Stereo width (M/S side gain): 0 mono, 1 unchanged, 2 extra wide.
    pub width: f32,
    w_cur: f32,
    pub on: bool,
    pub fx: Vec<FxSlot>,
    /// The insert's own EQ and filter, after the chain (`dsp::strip_eq`).
    pub eq: crate::dsp::strip_eq::StripEqRt,
    g_cur: f32,
    pub(crate) l: Vec<f32>,
    pub(crate) r: Vec<f32>,
    /// Latency compensation: extra delay so this insert lines up with the slowest one.
    pdc_l: Vec<f32>,
    pdc_r: Vec<f32>,
    pdc_w: usize,
    /// The compensation delay is in the signal path: only while something plays (song or
    /// pattern loop), where inserts must line up. Stopped, what is played live (a step click,
    /// the typing keyboard, MIDI) is heard at once instead of waiting for the slowest insert.
    pdc_on: bool,
    /// Lines the insert's own sources up with the slowest plugin instrument playing into it
    /// (the master's: with everything that arrives there), see `routing::Latency::own`.
    own: AlignLine,
    dry_l: Vec<f32>,
    dry_r: Vec<f32>,
    /// Samples the insert's input has been exact digital silence (see [`gate`]).
    quiet: usize,
    /// The chain has been silent longer than its tail and its state is settled: it is skipped.
    parked: bool,
    /// `quiet` at which even the PDC delay line holds only zeros (valid while `parked`).
    idle_at: usize,
    /// Set for the block just processed when the insert contributed nothing.
    idle: bool,
    /// Something wrote into `l`/`r` this block (the chain, the fader, the PDC line, a track
    /// or a send): they have to be zeroed before the next one. While nothing wrote, they are
    /// known zeros and `gate` can skip its silence scan.
    pub(crate) dirty: bool,
    /// Low-latency monitoring: this insert carries the live input of the armed track. Its
    /// effects with latency are skipped (but for those made for live use, see
    /// [`Processor::monitors_live`]), its PDC delay runs *before* the chain (on the
    /// playback only, see `Graph::mon`) and the live input goes through undelayed.
    low_lat: bool,
    /// Routing (see `crate::routing`): processed after every insert sending into it.
    pub level: usize,
    /// The output goes into the master (else only where it sends).
    pub to_master: bool,
    /// Post-fader sends to other inserts.
    pub sends: Vec<SendRt>,
    /// Something sends into this insert: `sl`/`sr` collect it during the block.
    fed: bool,
    sl: Vec<f32>,
    sr: Vec<f32>,
    /// The insert's own input, delayed to line up with the slowest insert sending into it.
    in_dly: (Ring, Ring),
    /// The post-fader output (before the latency compensation) that sends and sidechains
    /// read; written in blocks where `want_post`.
    post_l: Vec<f32>,
    post_r: Vec<f32>,
    /// Some effect listens to this insert (`Graph::keys`).
    pub is_key: bool,
    /// `post_l`/`post_r` are needed this block.
    want_post: bool,
    /// A channel listens to this insert (Grove's Audio in on a channel): keep `post_l`/`post_r`
    /// next block too. Set by [`InsertRt::listen`] each block, cleared once read.
    audio_in: bool,
    /// Nothing in the project can feed this insert (its only sources are muted clips and
    /// frozen channels, see `Timeline::unfed`): once input and output have both been silent
    /// for [`UNFED_HOLD_S`], effects that report no tail (hosted plugins) may be parked too.
    pub(crate) unfed: bool,
    /// Frames the output has been below [`UNFED_FLOOR`] (counted only while `unfed`).
    quiet_out: usize,
}

/// How long an insert nothing can feed must be silent, in and out, before effects with an
/// unknown tail are parked: longer than any echo gap a plugin delay would leave.
pub const UNFED_HOLD_S: f32 = 2.0;
/// Below this an unfed insert's output counts as silent (−120 dBFS).
const UNFED_FLOOR: f32 = 1e-6;

/// One send of an insert: the target's index, its level (smoothed across a block) and the
/// delay that lines it up with the target's other inputs.
pub struct SendRt {
    pub to: usize,
    pub to_id: Id,
    pub gain: f32,
    g_cur: f32,
    dly: (Ring, Ring),
}

impl SendRt {
    /// `delay`: frames (allocates; call off the audio thread).
    pub fn new(to: usize, to_id: Id, gain: f32, delay: usize) -> Self {
        Self { to, to_id, gain, g_cur: gain, dly: (Ring::new(delay), Ring::new(delay)) }
    }
}

impl InsertRt {
    pub fn new(id: Id, gain: f32, pan: f32, width: f32, on: bool, fx: Vec<FxSlot>, max_block: usize) -> Self {
        Self {
            id,
            gain,
            pan,
            width,
            w_cur: width,
            on,
            fx,
            eq: Default::default(),
            g_cur: if on { gain } else { 0.0 },
            l: vec![0.0; max_block],
            r: vec![0.0; max_block],
            pdc_l: vec![],
            pdc_r: vec![],
            pdc_w: 0,
            pdc_on: true,
            own: AlignLine::default(),
            dry_l: vec![0.0; max_block],
            dry_r: vec![0.0; max_block],
            quiet: 0,
            parked: false,
            idle_at: usize::MAX,
            idle: false,
            dirty: false,
            low_lat: false,
            level: 0,
            to_master: true,
            sends: vec![],
            fed: false,
            sl: vec![],
            sr: vec![],
            in_dly: (Ring::default(), Ring::default()),
            post_l: vec![0.0; max_block],
            post_r: vec![0.0; max_block],
            is_key: false,
            want_post: false,
            audio_in: false,
            unfed: false,
            quiet_out: 0,
        }
    }

    /// The last block's post-fader output into `l`/`r` (silence when the insert was idle or did
    /// not keep it), for a channel listening to it, which hears it one block late: channels
    /// play before the inserts. Asks for it to be kept next block too. Audio thread: copies.
    pub(crate) fn listen(&mut self, n: usize, l: &mut [f32], r: &mut [f32]) {
        let n = n.min(l.len()).min(r.len()).min(self.post_l.len()).min(self.post_r.len());
        if self.idle || !self.want_post {
            l[..n].fill(0.0);
            r[..n].fill(0.0);
        } else {
            l[..n].copy_from_slice(&self.post_l[..n]);
            r[..n].copy_from_slice(&self.post_r[..n]);
        }
        self.audio_in = true;
    }

    /// Its strip EQ's settings (built on: no fade-in when the graph is rebuilt).
    pub fn with_eq(mut self, eq: crate::model::StripEq) -> Self {
        self.eq = crate::dsp::strip_eq::StripEqRt::new(eq);
        self
    }

    /// Wires the insert into the routing (allocates; call off the audio thread): its level,
    /// whether it goes to the master, its sends, whether anything sends into it, and the delay
    /// of its own input.
    pub fn with_routing(
        mut self,
        level: usize,
        to_master: bool,
        sends: Vec<SendRt>,
        fed: bool,
        input_delay: usize,
        max_block: usize,
    ) -> Self {
        self.level = level;
        self.to_master = to_master;
        self.sends = sends;
        self.fed = fed;
        if fed {
            self.sl = vec![0.0; max_block];
            self.sr = vec![0.0; max_block];
        }
        self.in_dly = (Ring::new(input_delay), Ring::new(input_delay));
        self
    }

    /// Before the chain: the own input delayed to its slowest source, plus what was sent in.
    fn take_sends(&mut self, n: usize) {
        // the input-delay ring re-emits what it held even after the input went silent: while
        // it is not empty (or a send fed us) the buffer is not a known zero
        self.dirty |= !self.in_dly.0.is_empty() || self.fed;
        self.in_dly.0.run(&mut self.l[..n]);
        self.in_dly.1.run(&mut self.r[..n]);
        if self.fed {
            for i in 0..n {
                self.l[i] += self.sl[i];
                self.r[i] += self.sr[i];
            }
            self.sl[..n].fill(0.0);
            self.sr[..n].fill(0.0);
        }
    }

    /// Delays this insert's own sources by `samples` (allocates; call off the audio thread).
    pub fn with_own_delay(mut self, samples: usize) -> Self {
        self.own = AlignLine::new(samples);
        self
    }

    /// Delays this insert's output by `samples` (allocates; call off the audio thread).
    pub fn with_delay(mut self, samples: usize) -> Self {
        if samples > 0 {
            self.pdc_l = vec![0.0; samples];
            self.pdc_r = vec![0.0; samples];
        }
        self
    }
}

#[derive(Clone, Copy)]
pub struct TrackRt {
    pub insert: usize,
    pub gain: f32,
    pub on: bool,
}

pub struct Graph {
    pub inserts: Vec<InsertRt>,
    pub tracks: Vec<TrackRt>,
    track_bufs: Vec<(Vec<f32>, Vec<f32>)>,
    /// Which track buffers were written during the current block: they are zeroed before the
    /// next one, and while a buffer was not written it is known zeros (readers can skip it).
    track_dirty: Vec<bool>,
    /// Block length of the block just rendered: dirty buffers are cleared over exactly this
    /// range (a short block after a long one must not leave stale samples past its end).
    cleared_n: usize,
    /// Track index whose insert receives the live input when monitoring.
    pub monitor_track: Option<usize>,
    /// Every track that takes live input, with its channels (`monitor_track` first).
    pub live: Lanes,
    /// Pre-chain PDC line of the low-latency monitored insert (`pdc` frames, see `InsertRt::low_lat`).
    mon: (Ring, Ring),
    /// Insert index currently in low-latency monitoring.
    mon_ins: Option<usize>,
    /// The plugin instruments that sound late (`PlugBank::render` fills them).
    late: Vec<LateInst>,
    /// Delays the metronome/count-in click by the playback latency, so it is heard with the music.
    click: Ring,
    /// The deepest routing level of a non-master insert (`crate::routing::Order::depth`).
    pub depth: usize,
    /// Per insert index: its post-fader output as a sidechain (mono for built-in detectors,
    /// stereo for hosted plugins' sidechain inputs), filled right after its level is processed
    /// (empty for inserts nothing listens to).
    pub keys: Vec<KeyBuf>,
    /// Per insert index: the frame offsets of this block's note-ons on channels routed to it
    /// (capacity `pump::MAX_NOTE_ONS`, only for inserts something listens to).
    pub note_ons: Vec<Vec<u32>>,
    /// Per insert index: this block's notes with their keys and velocities (velocity 0 = a
    /// note's end), for effects that follow what is played (`Processor::note_events`).
    pub note_evs: Vec<Vec<(u32, u8, f32)>>,
}

/// One sidechain source's buffers for the current block (`Graph::keys`): the insert's
/// post-fader output as a mono sum and in stereo. Allocated off the audio thread
/// (`Graph::with_keys`); empty for an insert nothing listens to.
#[derive(Default)]
pub struct KeyBuf {
    pub mono: Vec<f32>,
    pub l: Vec<f32>,
    pub r: Vec<f32>,
}

impl KeyBuf {
    /// Buffers for blocks of at most `max_block` frames (allocates: off the audio thread).
    pub fn new(max_block: usize) -> Self {
        Self { mono: vec![0.0; max_block], l: vec![0.0; max_block], r: vec![0.0; max_block] }
    }

    /// This block's key from `ins`'s post-fader output (silence while it is idle). Audio
    /// thread: copies only.
    fn fill(&mut self, ins: &InsertRt, n: usize) {
        let n = n.min(self.mono.len()).min(self.l.len()).min(self.r.len());
        if ins.idle {
            self.mono[..n].fill(0.0);
            self.l[..n].fill(0.0);
            self.r[..n].fill(0.0);
            return;
        }
        self.l[..n].copy_from_slice(&ins.post_l[..n]);
        self.r[..n].copy_from_slice(&ins.post_r[..n]);
        for ((m, a), b) in self.mono[..n].iter_mut().zip(&self.l[..n]).zip(&self.r[..n]) {
            *m = 0.5 * (a + b);
        }
    }

    /// The first `n` frames, or `None` when the buffers are shorter (an insert nothing
    /// listens to).
    pub fn block(&self, n: usize) -> Option<crate::processor::Sidechain<'_>> {
        (self.mono.len() >= n && self.l.len() >= n && self.r.len() >= n).then(|| crate::processor::Sidechain {
            mono: &self.mono[..n],
            l: &self.l[..n],
            r: &self.r[..n],
        })
    }
}

impl Graph {
    pub fn new(inserts: Vec<InsertRt>, tracks: Vec<TrackRt>, monitor_track: Option<usize>, max_block: usize) -> Self {
        let track_bufs = tracks.iter().map(|_| (vec![0.0; max_block], vec![0.0; max_block])).collect();
        let track_dirty = vec![false; tracks.len()];
        let depth = inserts.iter().skip(1).map(|i| i.level).max().unwrap_or(0);
        Self {
            inserts,
            tracks,
            track_bufs,
            track_dirty,
            cleared_n: 0,
            monitor_track,
            live: Lanes::default(),
            mon: (Ring::default(), Ring::default()),
            mon_ins: None,
            late: vec![],
            click: Ring::default(),
            depth,
            keys: vec![],
            note_ons: vec![],
            note_evs: vec![],
        }
    }

    /// Allocates the sidechain buffers (call off the audio thread): `sources` = indices of
    /// inserts some effect listens to.
    pub fn with_keys(mut self, sources: &[usize], max_block: usize) -> Self {
        self.keys =
            (0..self.inserts.len()).map(|k| if sources.contains(&k) { KeyBuf::new(max_block) } else { KeyBuf::default() }).collect();
        self.note_ons = (0..self.inserts.len())
            .map(|k| if sources.contains(&k) { Vec::with_capacity(crate::dsp::pump::MAX_NOTE_ONS) } else { vec![] })
            .collect();
        self.note_evs = (0..self.inserts.len())
            .map(|k| if sources.contains(&k) { Vec::with_capacity(2 * crate::dsp::pump::MAX_NOTE_ONS) } else { vec![] })
            .collect();
        for &k in sources {
            if let Some(ins) = self.inserts.get_mut(k) {
                ins.is_key = true;
            }
        }
        self
    }

    /// Allocates the latency lines (call off the audio thread): `pdc` = the delay every
    /// non-master insert is compensated to, `master` = the master chain's latency.
    pub fn with_latency(mut self, pdc: usize, master: usize) -> Self {
        self.mon = (Ring::new(pdc), Ring::new(pdc));
        self.click = Ring::new(pdc + master);
        self
    }

    /// Allocates the buffers of the plugin instruments that sound late, (channel, latency)
    /// (call off the audio thread, after [`Graph::with_latency`]).
    pub fn with_late(mut self, chans: &[(Id, usize)], max_block: usize) -> Self {
        let most = self.inserts.iter().map(|i| i.own.delay()).chain([self.mon.0.buf.len()]).max().unwrap_or(0);
        self.late = chans
            .iter()
            .map(|&(chan, lat)| LateInst {
                chan,
                lat,
                l: vec![0.0; max_block],
                r: vec![0.0; max_block],
                to: None,
                line: AlignLine::new(most.saturating_sub(lat)),
            })
            .collect();
        self
    }

    /// Makes every insert's own sources wait for the slowest instrument there (`aligned`: the
    /// delays are in the path, see `InsertRt::pdc_on`). The low-latency monitored insert's wait
    /// in `Graph::mon` instead. Audio thread.
    fn align_own(&mut self, n: usize, aligned: bool) {
        for (k, ins) in self.inserts.iter_mut().enumerate() {
            if self.mon_ins != Some(k) && ins.own.runs(aligned) {
                ins.dirty = true;
                let want = ins.own.delay();
                ins.own.run(&mut ins.l[..n], &mut ins.r[..n], want, aligned);
            }
        }
    }

    /// Mixes the late instruments into their inserts, each delayed by what is left of the
    /// insert's wait after its own latency. Audio thread.
    fn mix_late(&mut self, n: usize, aligned: bool) {
        for e in self.late.iter_mut() {
            let Some((k, gain)) = e.to else { continue };
            let Some(ins) = self.inserts.get_mut(k) else { continue };
            let wait = if self.mon_ins == Some(k) { self.mon.0.buf.len().saturating_sub(live_latency(&ins.fx)) } else { ins.own.delay() };
            if e.line.runs(aligned) {
                e.line.run(&mut e.l[..n], &mut e.r[..n], wait.saturating_sub(e.lat), aligned);
            }
            ins.dirty = true;
            for i in 0..n {
                ins.l[i] += e.l[i] * gain;
                ins.r[i] += e.r[i] * gain;
            }
        }
    }
}

/// A plugin instrument that reports latency: its sound of the block, on its way to an insert.
pub struct LateInst {
    pub chan: Id,
    /// What it reports, in samples.
    lat: usize,
    pub(crate) l: Vec<f32>,
    pub(crate) r: Vec<f32>,
    /// The insert it plays into and the level there (its track's fader).
    pub(crate) to: Option<(usize, f32)>,
    line: AlignLine,
}

/// A stereo delay line read at a delay that may change: a change crossfades across one block.
/// Out of the path while stopped, like `InsertRt::pdc_on`.
#[derive(Default)]
struct AlignLine {
    l: Vec<f32>,
    r: Vec<f32>,
    /// Where the next sample goes.
    w: usize,
    /// The delay the last block was read at.
    cur: usize,
    on: bool,
}

impl AlignLine {
    /// For delays up to `most` samples; 0 = no line (allocates).
    fn new(most: usize) -> Self {
        let len = if most == 0 { 0 } else { most + 1 };
        Self { l: vec![0.0; len], r: vec![0.0; len], w: 0, cur: 0, on: false }
    }

    /// The longest delay it can give.
    fn delay(&self) -> usize {
        self.l.len().saturating_sub(1)
    }

    /// Whether [`AlignLine::run`] would do anything.
    fn runs(&self, aligned: bool) -> bool {
        !self.l.is_empty() && (aligned || self.on)
    }

    fn run(&mut self, l: &mut [f32], r: &mut [f32], want: usize, aligned: bool) {
        let len = self.l.len();
        if !self.runs(aligned) {
            return;
        }
        let to = if aligned { want.min(len - 1) } else { 0 };
        // a start switches at once: the line is empty then
        let from = if self.on { self.cur } else { to };
        let n = l.len().min(r.len());
        for i in 0..n {
            let w = self.w;
            (self.l[w], self.r[w]) = (l[i], r[i]);
            let at = |d: usize| if w >= d { w - d } else { w + len - d };
            let a = at(to);
            (l[i], r[i]) = (self.l[a], self.r[a]);
            if from != to {
                let (b, k) = (at(from), (i + 1) as f32 / n as f32);
                l[i] = l[i] * k + self.l[b] * (1.0 - k);
                r[i] = r[i] * k + self.r[b] * (1.0 - k);
            }
            self.w = if w + 1 == len { 0 } else { w + 1 };
        }
        (self.cur, self.on) = (to, aligned);
        if !aligned {
            self.clear(); // the next play starts with an empty line
        }
    }

    fn clear(&mut self) {
        self.l.fill(0.0);
        self.r.fill(0.0);
    }

    /// Takes the line out of the path (monitoring moves the wait elsewhere).
    fn stop(&mut self) {
        self.clear();
        (self.cur, self.on) = (0, false);
    }

    /// Goes on where `old` was over a graph swap; `playing`: sound is running, so a line that is
    /// new fades from the undelayed signal. Audio thread: copies only.
    fn carry(&mut self, old: Option<&mut AlignLine>, playing: bool) {
        self.on = playing;
        let Some(old) = old.filter(|o| o.on && !o.l.is_empty()) else { return };
        let (len, was) = (self.l.len(), old.l.len());
        if len == 0 {
            return;
        }
        (self.on, self.cur) = (true, old.cur.min(len - 1));
        if len == was {
            std::mem::swap(&mut self.l, &mut old.l);
            std::mem::swap(&mut self.r, &mut old.r);
            self.w = old.w;
            return;
        }
        // the newest samples, ending right before `w` = 0
        for i in 1..=len.min(was) {
            let from = (old.w + was - i) % was;
            self.l[len - i] = old.l[from];
            self.r[len - i] = old.r[from];
        }
    }
}

/// A fixed delay line; an empty one passes audio through.
#[derive(Default)]
struct Ring {
    buf: Vec<f32>,
    w: usize,
}

impl Ring {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len], w: 0 }
    }
    fn run(&mut self, x: &mut [f32]) {
        let n = self.buf.len();
        if n == 0 {
            return;
        }
        for v in x {
            let w = self.w;
            *v = std::mem::replace(&mut self.buf[w], *v);
            self.w = if w + 1 == n { 0 } else { w + 1 };
        }
    }
    /// Like [`Ring::run`], `skip` frames earlier than the line's full length (at most all of it).
    fn run_early(&mut self, x: &mut [f32], skip: usize) {
        let n = self.buf.len();
        if n == 0 {
            return;
        }
        let skip = skip.min(n);
        for v in x {
            let w = self.w;
            let dry = *v;
            if skip < n {
                *v = self.buf[(w + skip) % n];
            }
            self.buf[w] = dry;
            self.w = if w + 1 == n { 0 } else { w + 1 };
        }
    }
    fn clear(&mut self) {
        self.buf.fill(0.0);
    }
    fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }
    /// Takes over what `old` still has to play (see [`carry_line`]).
    fn carry(&mut self, old: &mut Ring) {
        carry_line(&mut self.buf, &mut self.w, &mut old.buf, old.w);
    }
}

/// Moves the samples a delay line (`src`, next read at `src_w`) still has to play into a new
/// line `dst` (fresh, all zeros, write position `*dst_w` = 0). Same length: the buffers are
/// swapped (O(1)). Shorter: the newest samples are kept (the oldest are skipped). Longer: the
/// old samples come after a gap of the extra delay. Runs on the audio thread: no allocation.
fn carry_line(dst: &mut Vec<f32>, dst_w: &mut usize, src: &mut Vec<f32>, src_w: usize) {
    let (dn, d) = (dst.len(), src.len());
    if dn == 0 || d == 0 {
        return;
    }
    if dn == d {
        std::mem::swap(dst, src);
        *dst_w = src_w;
        return;
    }
    *dst_w = 0;
    if dn < d {
        let start = (src_w + d - dn) % d;
        let first = (d - start).min(dn);
        dst[..first].copy_from_slice(&src[start..start + first]);
        dst[first..].copy_from_slice(&src[..dn - first]);
    } else {
        let pad = dn - d;
        let first = d - src_w;
        dst[pad..pad + first].copy_from_slice(&src[src_w..]);
        dst[pad + first..].copy_from_slice(&src[..src_w]);
    }
}

/// Carries an insert's PDC lines over a graph swap. False when there was nothing to carry
/// (no line, a line known to hold only zeros, or the line was off for low-latency monitoring).
fn carry_pdc(new: &mut InsertRt, old: &mut InsertRt) -> bool {
    if new.pdc_l.is_empty() || old.pdc_l.is_empty() || old.low_lat || (old.parked && old.quiet >= old.idle_at) {
        return false;
    }
    let mut w = 0;
    carry_line(&mut new.pdc_l, &mut w, &mut old.pdc_l, old.pdc_w);
    carry_line(&mut new.pdc_r, &mut new.pdc_w, &mut old.pdc_r, old.pdc_w);
    true
}

/// Fader/pan/mute for everything, sent when only those changed.
/// What counts as a hardware synth's note arriving (−34 dBFS: over the hiss of a cable).
const PROBE_LEVEL: f32 = 0.02;

/// The most input channels of a device the engine takes (the first ones).
pub const INPUTS: usize = 16;
/// The most tracks recorded or heard live at once.
pub const LANES: usize = 8;

/// Which input channels a track takes, left and right (the same for a mono one).
/// [`InSrc::SETTINGS`]: the channel chosen in the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InSrc(pub u8, pub u8);

impl InSrc {
    pub const SETTINGS: InSrc = InSrc(u8::MAX, u8::MAX);
}

/// The tracks that take live input: `track` index and channels, the first `n`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lanes {
    pub n: usize,
    pub of: [(usize, InSrc); LANES],
}

impl Default for Lanes {
    fn default() -> Self {
        Self { n: 0, of: [(0, InSrc::SETTINGS); LANES] }
    }
}

impl Lanes {
    /// Adds a track; false when all lanes are taken.
    pub fn add(&mut self, track: usize, src: InSrc) -> bool {
        if self.n == LANES {
            return false;
        }
        self.of[self.n] = (track, src);
        self.n += 1;
        true
    }
    fn iter(&self) -> impl Iterator<Item = &(usize, InSrc)> {
        self.of[..self.n].iter()
    }
    fn src(&self, track: Option<usize>) -> InSrc {
        track.and_then(|t| self.iter().find(|l| l.0 == t)).map_or(InSrc::SETTINGS, |l| l.1)
    }
}

/// A block of device input, channel by channel.
#[derive(Clone, Copy)]
pub struct Inputs<'a> {
    ch: [&'a [f32]; INPUTS],
    n: usize,
    /// What [`InSrc::SETTINGS`] means.
    pick: InSrc,
}

impl<'a> Inputs<'a> {
    /// One stereo input.
    pub fn pair(l: &'a [f32], r: &'a [f32]) -> Self {
        let mut ch: [&[f32]; INPUTS] = [&[]; INPUTS];
        (ch[0], ch[1]) = (l, r);
        Self { ch, n: 2, pick: InSrc(0, 1) }
    }
    /// The first `frames` of a device's channels; `pick`: the one chosen in the settings.
    pub fn device(chans: &'a [Vec<f32>], frames: usize, pick: usize) -> Self {
        let mut ch: [&[f32]; INPUTS] = [&[]; INPUTS];
        for (o, c) in ch.iter_mut().zip(chans) {
            *o = &c[..frames.min(c.len())];
        }
        Self { ch, n: chans.len().min(INPUTS), pick: InSrc(pick as u8, pick as u8) }
    }
    fn slice(mut self, a: usize, b: usize) -> Self {
        for c in self.ch[..self.n].iter_mut() {
            *c = &c[a.min(c.len())..b.min(c.len())];
        }
        self
    }
    /// The left and right a track hears; a channel the device does not have is silence (empty).
    pub fn get(&self, src: InSrc) -> (&'a [f32], &'a [f32]) {
        let s = if src == InSrc::SETTINGS { self.pick } else { src };
        let c = |i: u8| if usize::from(i) < self.n { self.ch[usize::from(i)] } else { &[] };
        (c(s.0), c(s.1))
    }
}

pub struct MixState {
    /// (id, gain, pan, width, audible, strip EQ).
    pub inserts: Vec<(Id, f32, f32, f32, bool, crate::model::StripEq)>,
    /// Send levels: (from insert, to insert, gain).
    pub sends: Vec<(Id, Id, f32)>,
    pub tracks: Vec<(f32, bool)>,
    pub monitor_track: Option<usize>,
    /// Every track that takes live input, `monitor_track` first.
    pub live: Lanes,
    /// Channel (gain, pan, on), in the timeline's channel order.
    pub chans: Vec<(f32, f32, bool)>,
}

// ------------------------------------------------------------------ timeline

pub enum ClipSrc {
    Pat(usize),
    Audio(Arc<Audio>),
    Auto(usize),
    /// A comp, resolved off-thread (shared by every clip that plays it).
    Comp(Arc<crate::comp::CompRt>),
}

/// A resolved automation target (indices into the graph built from the same project).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TargetRt {
    Param {
        fx: Id,
        idx: usize,
        min: f32,
        max: f32,
        log: bool,
    },
    /// EQ band field: 0 freq, 1 gain, 2 Q.
    Band {
        fx: Id,
        band: usize,
        field: u8,
    },
    Mix {
        fx: Id,
    },
    InsVol(usize),
    InsPan(usize),
    /// A mixer insert's strip EQ parameter (`StripEq::PARAMS` index).
    InsEq(usize, usize),
    /// Stereo width 0..2 (the insert ramps it across the block, `process_insert`).
    InsWidth(usize),
    TrackVol(usize),
    /// Channel Rack channel (index into `Timeline::chans`): fader position, pan.
    ChanVol(usize),
    ChanPan(usize),
    /// A synth channel's patch parameter (`poly::params` index), glided by the synth.
    Synth {
        chan: Id,
        idx: usize,
        min: f32,
        max: f32,
        log: bool,
        choice: bool,
    },
    /// A hosted plugin parameter (`fx` is the effect id, `param_id` the
    /// plugin's own parameter id); the envelope value goes through as the
    /// plugin's normalized 0..1.
    PluginParam {
        fx: Id,
        param_id: u32,
    },
    /// A hosted plugin instrument's parameter (`chan` is the channel id); normalized 0..1.
    PluginInstParam {
        chan: Id,
        param_id: u32,
    },
    /// StinStudio Instruments channel (index into `Timeline::chans`): release time, dynamics.
    KeysRelease(usize),
    KeysDynamics(usize),
    KeysKnob(usize, KeysKnob),
    /// Music Box channel (index into `Timeline::chans`): its knobs, see `crate::musicbox`.
    MbRing(usize),
    MbBrightness(usize),
    MbBody(usize),
    MbMechanical(usize),
    MbSpread(usize),
    MbRelease(usize),
    /// Resonator channel (index into `Timeline::chans`): its controls, see `crate::resonator`.
    ResKnob(usize, ResKnob),
    /// An audio clip (index into `Timeline::clips`; `usize::MAX` while it does not play).
    ClipGain(usize),
    ClipPan(usize),
    /// A rack's macro knob (index into `Timeline::macros`).
    Macro(usize),
}

/// One macro knob: the parameters it moves. Built off the audio thread, never another macro.
pub struct MacroRt {
    pub maps: Vec<MacroMapRt>,
}

#[derive(Clone, Copy)]
pub struct MacroMapRt {
    pub target: TargetRt,
    pub min: f32,
    pub max: f32,
    pub curve: crate::model::CcCurve,
}

pub struct AutoRt {
    pub target: TargetRt,
    pub env: crate::model::Automation,
}

/// One enabled MIDI controller binding and its current address in the graph.
pub struct CcMapRt {
    pub binding: crate::model::MidiMap,
    pub target: Option<TargetRt>,
    pub drive: Option<usize>,
    /// What a landed value of this binding publishes as: its own id, except a
    /// selected-channel binding publishes the selection its timeline was built with —
    /// the word may sit in the slot across a selection swap, and the commit must tell a
    /// word produced for the old channel from one produced for the new one.
    pub tag: Id,
}

/// Every automation clip that drives one target (indices into `Timeline::clips`, by start).
/// Between, before and after them the target still follows them (see `drive_value`).
pub struct Drive {
    pub target: TargetRt,
    pub clips: Vec<usize>,
}

pub struct ClipRt {
    pub id: Id,
    pub track: usize,
    pub start: f64,
    pub end: f64,
    pub offset: f64,
    /// Audio clips: seconds of the audio read per second of the clip (1, or a resampled
    /// stretch: then `offset` beats of the clip are `offset * rate` beats of the audio).
    pub rate: f64,
    pub gain: f32,
    pub pan: f32,
    pub fade_in: f32,
    pub fade_out: f32,
    /// Audio clips routed past their track: the insert index they play into.
    pub insert: Option<usize>,
    pub src: ClipSrc,
    /// `gain` (dB) and `pan` as the previous block played them: an automated change glides
    /// across the block instead of stepping (a zipper at every block edge).
    pub gain0: f32,
    pub pan0: f32,
    /// Audio clips: polarity inverted; left and right swapped before the pan.
    pub invert: bool,
    pub flip: bool,
    /// Audio clips whose audio changed since the previous timeline (a time-stretch or warp
    /// render arrived, a stand-in was replaced): what they played before, faded out over
    /// [`SWAP_XFADE_S`] while the new audio fades in, so the swap does not click.
    pub swap: Option<ClipSwap>,
}

/// Length of the crossfade when a playing clip's audio is replaced.
pub const SWAP_XFADE_S: f64 = 0.03;

/// The audio a clip played before its new audio arrived (see [`ClipRt::swap`]). Never
/// dropped on the audio thread: it leaves with the timeline it belongs to.
#[derive(Clone)]
pub struct ClipSwap {
    pub audio: Arc<Audio>,
    /// The rate the clip read it at.
    pub rate: f64,
    /// The polarity and stereo swap it played with.
    pub invert: bool,
    pub flip: bool,
    /// Frames of the crossfade already played.
    pub done: u32,
}

/// A pattern note, ready to schedule: swing applied, channel resolved to an index.
#[derive(Clone)]
pub struct NoteRt {
    pub beat: f64,
    pub len: f64,
    /// A sampler's explicit trigger/held flag. Legacy notes and other instruments use release.
    pub sampler_trigger: Option<bool>,
    pub chan: usize,
    pub key: u8,
    pub vel: f32,
    /// The note's own pan (-1..=1), on top of the channel's. Sampler and Keys voices only.
    pub pan: f32,
    /// The note's fine pitch in cents (-1200..=1200, see [`crate::model::Note::fine`]).
    pub fine: f32,
    /// A slide note: it glides the channel's sounding notes to `key` over `len` (see
    /// [`crate::model::Note::slide`]) instead of starting a sound.
    pub slide: bool,
    /// The beat of the note this one was made from (see [`crate::chanfunc::apply`]): an echo
    /// repeat's source; every other note its own `beat`. A repeat plays in the pass (and the
    /// clip) its source plays in, even past the pattern's end.
    pub origin: f64,
    /// A mono channel's glide (see [`crate::model::ChanFunc::glide`]): a slide note made of a
    /// legato note glides over this many seconds instead of over `len`. 0 = over `len`.
    pub glide: f32,
    /// The note's MIDI channel 0..15 ([`crate::model::Note::mch`]): an instrument that picks by
    /// it (Chop Multi's parts) is told.
    pub mch: u8,
}

impl NoteRt {
    /// `duration` is the note's real sounding time in seconds — the caller integrates it
    /// over the note's (clipped) beat interval, so a tempo point inside a held note does
    /// not give the instrument the onset's tempo for the whole note.
    fn end(&self, duration: f32) -> NoteEnd {
        match self.sampler_trigger {
            Some(true) => NoteEnd::Natural,
            Some(false) => NoteEnd::Timed(duration),
            None => NoteEnd::Release(duration),
        }
    }
}

pub struct PatRt {
    pub id: Id,
    pub len: f64,
    /// The bar length in beats the pattern's bars use (the signature at its first clip;
    /// [`crate::model::BAR_BEATS`] standalone): where its metronome accents fall.
    pub bar: f64,
    /// Only the notes that start before `len` (later ones are kept in the project, hidden),
    /// and what the channel functions make of them (arpeggios, echoes: see
    /// [`crate::chanfunc::apply`]).
    pub notes: Vec<NoteRt>,
    /// How far past its source the latest echo repeat plays, in beats (0 without echoes).
    pub tail: f64,
    /// Insert index of the track of the first clip that plays this pattern (where auditions
    /// of track-routed channels go while no pattern loops; the loop itself skips it).
    pub home: Option<usize>,
    /// The controller lanes of channels the timeline has (see [`crate::model::CcLane`]).
    pub ccs: Vec<CcLaneRt>,
}

/// A pattern's controller lane, ready to play: its channel (index into `Timeline::chans`),
/// CC, slot (index into `Timeline::cc_slots`, what was sent last is kept per slot) and points.
pub struct CcLaneRt {
    pub chan: usize,
    pub cc: u8,
    pub slot: usize,
    pub points: Vec<crate::model::AutoPoint>,
}

/// Controller lanes: besides at its own points, a lane's value is sent on this grid of
/// pattern beats (1/128 beat: about 4 ms at 120 BPM), whenever it changed.
pub const CC_GRID: f64 = 1.0 / 128.0;
/// A lane value within this of what was sent last is not sent again.
const CC_EPS: f32 = 1e-5;
/// At most this many (channel, CC) lane slots in one timeline (one per channel and CC across
/// every pattern; more do not play).
pub const CC_SLOTS_MAX: usize = 1024;

/// A sampler channel's settings, resolved for the audio thread (see `SamplerState`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmpRt {
    /// The part that plays, as fractions of the file.
    pub start: f32,
    pub end: f32,
    pub reverse: bool,
    /// Playback-rate factor of the transpose and fine tune.
    pub rate: f64,
    /// Level of "normalise" (1 when off).
    pub gain: f32,
    /// The volume envelope: on/off, stage times in seconds, the sustain level and each curved
    /// segment's bend factor (see [`crate::synth::bend`]).
    pub env: bool,
    pub delay: f32,
    pub attack: f32,
    pub hold: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    pub attack_bend: f32,
    pub decay_bend: f32,
    pub release_bend: f32,
    /// FL's Cut (the group this channel's notes silence) and Cut by (the group that silences
    /// this channel's notes); 0 = none.
    pub cut: u8,
    pub cut_by: u8,
    pub fade_in: f64,
    pub fade_out: f64,
    /// Whether the part starts / ends inside the file (its edges are declicked). Kept apart
    /// from `start`/`end` so a time-stretched copy of the part (which spans its whole file)
    /// still fades where the original was cut.
    pub edge_in: bool,
    pub edge_out: bool,
    /// The loop: 0 once, 1 forward, 2 ping-pong; its ends as fractions of the file (inside
    /// `start..end`); the forward loop's crossfade in seconds of the file.
    pub loop_mode: u8,
    pub loop_start: f32,
    pub loop_end: f32,
    pub loop_xfade: f64,
    /// Polarity inverted, left and right swapped.
    pub invert: bool,
    pub swap: bool,
    /// How the recording is read (`keys_chop::Q_*`): Quality (cubic) on every sampler channel;
    /// Chop's Interpolation row sets it in Classic mode.
    pub interp: u8,
    /// The filter: 0 off, 1 low pass, 2 band pass, 3 high pass; cutoff in Hz and the
    /// state-variable filter's damping `k` (1/Q: √2 at no resonance).
    pub filter: u8,
    pub cutoff: f32,
    pub damping: f32,
    /// Envelopes of the cutoff and the pitch (amounts in semitones) and of the pan.
    pub filter_env: EnvRt,
    pub pitch_env: EnvRt,
    pub pan_env: EnvRt,
    /// LFOs: tremolo (amount = depth 0..1), cutoff and pitch (semitones), pan.
    pub vol_lfo: LfoRt,
    pub filter_lfo: LfoRt,
    pub pitch_lfo: LfoRt,
    pub pan_lfo: LfoRt,
    /// Fit to tempo: the part lasts `length` beats (0 = as recorded).
    pub length: f64,
    /// Whether the channel wants a pitch-keeping time-stretch for `length` (played resampled
    /// until it is rendered), and whether the audio it has is that stretch.
    pub keep_pitch: bool,
    pub stretched: bool,
}

/// A sampler modulation envelope for the audio thread: stage times in seconds, the sustain
/// level and the amount in the target's unit (semitones or pan). Off = amount 0.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EnvRt {
    pub attack: f32,
    pub hold: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    pub amount: f32,
}

impl EnvRt {
    fn new(e: &crate::model::ModEnv, scale: f32) -> Self {
        Self {
            attack: e.attack.max(0.0) / 1000.0,
            hold: e.hold.max(0.0) / 1000.0,
            decay: e.decay.max(0.0) / 1000.0,
            sustain: e.sustain.clamp(0.0, 1.0),
            release: e.release.max(1.0) / 1000.0,
            amount: if e.on && e.amount.is_finite() { e.amount.clamp(-1.0, 1.0) * scale } else { 0.0 },
        }
    }

    pub fn on(&self) -> bool {
        self.amount != 0.0
    }

    /// [`Self::level`] times the amount (0 when off).
    #[inline]
    pub fn level_by(&self, t: f32, len: u32, sr: f32) -> f32 {
        if self.on() {
            self.level(t, len, sr) * self.amount
        } else {
            0.0
        }
    }

    /// The envelope 0..1 at `t` samples into the note, whose note-off is at `len` samples
    /// (`u32::MAX` = none): attack, hold, decay to the sustain, and from the note-off a
    /// linear release from wherever it was.
    #[inline]
    pub fn level(&self, t: f32, len: u32, sr: f32) -> f32 {
        let (a, h, d) = (self.attack * sr, self.hold * sr, self.decay * sr);
        let held = |t: f32| {
            if t < a {
                t / a
            } else if t < a + h {
                1.0
            } else if t < a + h + d {
                1.0 - (1.0 - self.sustain) * (t - a - h) / d
            } else {
                self.sustain
            }
        };
        if len != u32::MAX && t >= len as f32 {
            let x = (t - len as f32) / (self.release * sr).max(1.0);
            if x >= 1.0 {
                0.0
            } else {
                held(len as f32) * (1.0 - x)
            }
        } else {
            held(t)
        }
    }
}

/// A sampler LFO for the audio thread. Off = amount 0.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LfoRt {
    pub shape: u8,
    /// Beats per cycle.
    pub beats: f64,
    /// In the target's unit (depth, semitones or pan).
    pub amount: f32,
    /// Seconds of silence after the note-on; it then fades in over half that time.
    pub delay: f32,
}

impl LfoRt {
    fn new(l: &crate::model::Lfo, scale: f32) -> Self {
        Self {
            shape: l.shape.min(3),
            beats: crate::model::RATE_BEATS[(l.rate as usize).min(crate::model::RATE_BEATS.len() - 1)],
            amount: if l.on && l.amount.is_finite() { l.amount.clamp(-1.0, 1.0) * scale } else { 0.0 },
            delay: l.delay_ms.max(0.0) / 1000.0,
        }
    }

    pub fn on(&self) -> bool {
        self.amount != 0.0
    }

    /// [`Self::value`] times the amount (0 when off).
    #[inline]
    pub fn value_by(&self, beats: f64, t: f32, sr: f32, bpm: f64) -> f32 {
        if self.on() {
            self.value(beats, t, sr, bpm) * self.amount
        } else {
            0.0
        }
    }

    /// How far the LFO has faded in `t` samples after the note-on: 0 during its delay, then
    /// up to 1 over half the delay.
    #[inline]
    pub fn ramp(&self, t: f32, sr: f32) -> f32 {
        let d = self.delay * sr;
        if d <= 0.0 {
            1.0
        } else if t < d {
            0.0
        } else {
            ((t - d) / (0.5 * d)).min(1.0)
        }
    }

    /// The LFO -1..1 (times its fade-in) `beats` beats and `t` samples after the note-on, at
    /// `bpm`. Sine and triangle start at 0 rising, the saw at +1 falling, the square at +1.
    #[inline]
    pub fn value(&self, beats: f64, t: f32, sr: f32, bpm: f64) -> f32 {
        let ramp = self.ramp(t, sr);
        if ramp <= 0.0 {
            return 0.0;
        }
        let p = (beats / self.beats).fract() as f32;
        // the jumps of the square and the saw take 1 ms (a hard step clicks)
        let w = (1e-3 * bpm / (60.0 * self.beats)).clamp(1e-6, 0.25) as f32;
        let y = match self.shape {
            0 => (std::f32::consts::TAU * p).sin(),
            1 => 4.0 * ((p + 0.75).fract() - 0.5).abs() - 1.0,
            2 => {
                if p > 1.0 - w {
                    let lo = 1.0 - 2.0 * (1.0 - w);
                    lo + (1.0 - lo) * (p - (1.0 - w)) / w
                } else {
                    1.0 - 2.0 * p
                }
            }
            _ => {
                if (p - 0.5).abs() < w {
                    (0.5 - p) / w
                } else if p < w {
                    p / w
                } else if p > 1.0 - w {
                    (p - 1.0) / w
                } else if p < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
        };
        y * ramp
    }
}

impl Default for SmpRt {
    fn default() -> Self {
        Self::new(&SamplerState::default(), None)
    }
}

impl SmpRt {
    /// `peak_db`: the file's peak, for "normalise".
    pub fn new(s: &SamplerState, peak_db: Option<f32>) -> Self {
        let gain = match peak_db {
            Some(pk) if s.norm && pk.is_finite() => crate::dsp::db_to_gain(-0.3 - pk),
            _ => 1.0,
        };
        Self {
            start: s.start.clamp(0.0, 1.0),
            end: s.end.clamp(0.0, 1.0),
            reverse: s.reverse,
            rate: 2f64.powf((s.semi as f64 + s.fine as f64 / 100.0) / 12.0),
            gain,
            env: s.env,
            delay: s.delay.max(0.0) / 1000.0,
            attack: s.attack.max(0.0) / 1000.0,
            hold: s.hold.max(0.0) / 1000.0,
            decay: s.decay.max(0.0) / 1000.0,
            sustain: s.sustain.clamp(0.0, 1.0),
            release: s.release.max(1.0) / 1000.0,
            // a rising attack bows up with a factor below 1, a falling decay or release above it
            attack_bend: crate::synth::bend(-s.attack_tension),
            decay_bend: crate::synth::bend(s.decay_tension),
            release_bend: crate::synth::bend(s.release_tension),
            cut: s.cut,
            cut_by: s.cut_by_group(),
            fade_in: s.fade_in_ms.clamp(0.0, SamplerState::FADE_MS.1) as f64 / 1000.0,
            fade_out: s.fade_out_ms.clamp(0.0, SamplerState::FADE_MS.1) as f64 / 1000.0,
            edge_in: s.start > 0.0,
            edge_out: s.end < 1.0,
            loop_mode: s.loop_mode.min(2),
            loop_start: s.loop_start.clamp(0.0, 1.0),
            loop_end: s.loop_end.clamp(0.0, 1.0),
            loop_xfade: s.loop_xfade_ms.clamp(0.0, SamplerState::LOOP_XFADE_MS.1) as f64 / 1000.0,
            invert: s.polarity,
            swap: s.swap_stereo,
            interp: crate::keys_chop::Q_QUALITY,
            filter: if s.filter_type <= 3 { s.filter_type } else { 0 },
            cutoff: s.cutoff.clamp(SamplerState::CUTOFF_HZ.0, SamplerState::CUTOFF_HZ.1),
            damping: std::f32::consts::SQRT_2 - (std::f32::consts::SQRT_2 - MIN_DAMPING) * s.res.clamp(0.0, 1.0),
            filter_env: EnvRt::new(&s.filter_env, ENV_CUTOFF_ST),
            pitch_env: EnvRt::new(&s.pitch_env, ENV_PITCH_ST),
            pan_env: EnvRt::new(&s.pan_env, 1.0),
            // tremolo depth: the sign does not matter
            vol_lfo: {
                let l = LfoRt::new(&s.vol_lfo, 1.0);
                LfoRt { amount: l.amount.abs(), ..l }
            },
            filter_lfo: LfoRt::new(&s.filter_lfo, LFO_CUTOFF_ST),
            pitch_lfo: LfoRt::new(&s.pitch_lfo, LFO_PITCH_ST),
            pan_lfo: LfoRt::new(&s.pan_lfo, 1.0),
            length: if s.length.is_finite() { s.length.clamp(0.0, SamplerState::LENGTH_BEATS.1) as f64 } else { 0.0 },
            keep_pitch: s.keep_pitch,
            stretched: false,
        }
    }

    /// Whether any modulation envelope or LFO is on (the voice then computes them per sample).
    pub fn modulated(&self) -> bool {
        self.filter_env.on()
            || self.pitch_env.on()
            || self.pan_env.on()
            || self.vol_lfo.on()
            || self.filter_lfo.on()
            || self.pitch_lfo.on()
            || self.pan_lfo.on()
    }

    /// These settings for a pitch-keeping time-stretch of the part `start..end` by `ratio`
    /// (output / input length) with the transpose rendered in: the part is now the whole
    /// file, the loop is moved into it and the transpose is not applied again.
    pub fn stretched(&self, ratio: f64) -> Self {
        let span = (self.end - self.start).max(SamplerState::MIN_SPAN);
        let at = |x: f32| ((x - self.start) / span).clamp(0.0, 1.0);
        Self {
            start: 0.0,
            end: 1.0,
            loop_start: at(self.loop_start),
            loop_end: at(self.loop_end),
            rate: 1.0,
            fade_in: self.fade_in * ratio,
            fade_out: self.fade_out * ratio,
            loop_xfade: self.loop_xfade * ratio,
            stretched: true,
            ..*self
        }
    }
}

/// Damping of the sampler filter at full resonance (Q ≈ 18).
const MIN_DAMPING: f32 = 0.055;
/// Semitones of the sampler's modulation at amount ±1 (see `SamplerState`).
pub const ENV_CUTOFF_ST: f32 = 60.0;
pub const ENV_PITCH_ST: f32 = 24.0;
pub const LFO_CUTOFF_ST: f32 = 48.0;
pub const LFO_PITCH_ST: f32 = 12.0;

/// A StinStudio Instruments knob an automation drives (besides release and dynamics).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeysKnob {
    Attack,
    Tone,
    Width,
    Tune,
    Noise,
}

/// A Resonator channel control an automation or MIDI CC drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResKnob {
    Exciter,
    Hardness,
    Grit,
    Sustain,
    Material,
    Structure,
    Position,
    Brightness,
    Decay,
    Dynamics,
    Motion,
    MotionTarget,
    Life,
    Ensemble,
    Space,
}

impl ResKnob {
    pub fn set(self, p: &mut crate::resonator::Params, v: f32) {
        let v = v.clamp(0.0, 1.0);
        match self {
            Self::Exciter => p.exciter = (v * 3.0).round().clamp(0.0, 3.0) as u8,
            Self::Hardness => p.hardness = v,
            Self::Grit => p.grit = v,
            Self::Sustain => p.sustain = v,
            Self::Material => p.material = v,
            Self::Structure => p.structure = v,
            Self::Position => p.position = v,
            Self::Brightness => p.brightness = v,
            Self::Decay => p.decay = crate::resonator::decay_from_norm(v),
            Self::Dynamics => p.dynamics = v,
            Self::Motion => p.motion = v,
            Self::MotionTarget => p.motion_target = (v * 2.0).round().clamp(0.0, 2.0) as u8,
            Self::Life => p.life = v,
            Self::Ensemble => p.ensemble = v,
            Self::Space => p.space = v,
        }
    }

    fn carry(self, dst: &mut crate::resonator::Params, src: &crate::resonator::Params) {
        match self {
            Self::Exciter => dst.exciter = src.exciter,
            Self::Hardness => dst.hardness = src.hardness,
            Self::Grit => dst.grit = src.grit,
            Self::Sustain => dst.sustain = src.sustain,
            Self::Material => dst.material = src.material,
            Self::Structure => dst.structure = src.structure,
            Self::Position => dst.position = src.position,
            Self::Brightness => dst.brightness = src.brightness,
            Self::Decay => dst.decay = src.decay,
            Self::Dynamics => dst.dynamics = src.dynamics,
            Self::Motion => dst.motion = src.motion,
            Self::MotionTarget => dst.motion_target = src.motion_target,
            Self::Life => dst.life = src.life,
            Self::Ensemble => dst.ensemble = src.ensemble,
            Self::Space => dst.space = src.space,
        }
    }
}

/// A Keys channel's attack, tone, width, tune and noise as the voices use them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeysKnobs {
    /// Seconds of fade-in at least.
    pub attack: f32,
    /// Gain of the highs over the tone shelf (1 = flat).
    pub tone: f32,
    /// Side level, 0 (mono) .. 1.5.
    pub width: f32,
    /// Playback rate factor of the fine tune.
    pub tune: f64,
    /// Gain of the key-release noises.
    pub noise: f32,
    /// How the recordings are read (`keys_chop::Q_*`): Quality (cubic) on every Keys channel;
    /// Chop Multi's Interpolation row sets it.
    pub interp: u8,
}

impl Default for KeysKnobs {
    fn default() -> Self {
        Self::from_state(&crate::model::KeysState::default())
    }
}

impl KeysKnobs {
    pub fn from_state(k: &crate::model::KeysState) -> Self {
        Self {
            attack: k.attack / 1000.0,
            tone: tone_gain(k.tone),
            width: k.width / 100.0,
            tune: 2f64.powf(k.tune as f64 / 1200.0),
            noise: k.noise / 100.0,
            interp: crate::keys_chop::Q_QUALITY,
        }
    }

    /// Sets `k` from an automation's normalized 0..1 value.
    pub fn set(&mut self, k: KeysKnob, v: f32) {
        use crate::keys::{NOISE, TONE, TUNE, WIDTH};
        let lin = |(lo, hi, _): (f32, f32, f32)| lo + (hi - lo) * v.clamp(0.0, 1.0);
        match k {
            // logarithmic over 1 ms .. max, the bottom of the travel is none
            KeysKnob::Attack => self.attack = if v <= 0.0 { 0.0 } else { attack_ms(v) / 1000.0 },
            KeysKnob::Tone => self.tone = tone_gain(lin(TONE)),
            KeysKnob::Width => self.width = lin(WIDTH) / 100.0,
            KeysKnob::Tune => self.tune = 2f64.powf(lin(TUNE) as f64 / 1200.0),
            KeysKnob::Noise => self.noise = lin(NOISE) / 100.0,
        }
    }

    fn carry(&mut self, o: &Self, k: KeysKnob) {
        match k {
            KeysKnob::Attack => self.attack = o.attack,
            KeysKnob::Tone => self.tone = o.tone,
            KeysKnob::Width => self.width = o.width,
            KeysKnob::Tune => self.tune = o.tune,
            KeysKnob::Noise => self.noise = o.noise,
        }
    }
}

/// The attack knob's travel 0..1 in ms: logarithmic from 1 ms to the maximum.
pub fn attack_ms(v: f32) -> f32 {
    let hi = crate::keys::ATTACK_MS.1;
    hi.powf(v.clamp(0.0, 1.0))
}

/// Gain of the highs for a tone of −100..100.
pub fn tone_gain(tone: f32) -> f32 {
    10f32.powf(tone / 100.0 * crate::keys::TONE_DB / 20.0)
}

/// One chain of a rack channel, for live keys.
pub struct RackChainRt {
    pub chain: crate::rack::RackChain,
    pub mode: crate::rack::RackMode,
    /// The chain channel's root key.
    pub root: u8,
}

/// A Channel Rack channel, resolved for the audio thread.
pub struct ChanRt {
    pub id: Id,
    pub kind: VoiceKind,
    /// Sampler channels: the audio (`None` when the file is missing: the channel is silent)
    /// and how it is played.
    pub sample: Option<Arc<Audio>>,
    pub smp: SmpRt,
    /// Slice mode: where each slice starts (fractions of the file, increasing), see
    /// `ChannelSrc::Sample::slices`. `None` = the sampler plays its region by pitch.
    pub slices: Option<Arc<[f32]>>,
    /// StinStudio Instruments channels: the piano (`None` until it is loaded: the channel is silent),
    /// the release time in seconds and the velocity → level amount 0..1.
    pub keys: Option<Arc<crate::keys::KeysBank>>,
    pub keys_release: f32,
    /// The channel's articulation (keyswitch key), when it chose one.
    pub keys_sw: Option<u8>,
    /// Without one: the instrument's auto articulation by note length, if it has one.
    pub keys_auto: Option<crate::keys::AutoArticulation>,
    pub keys_dynamics: f32,
    /// The rest of a Keys channel's knobs, in the units the voices use.
    pub keys_knobs: KeysKnobs,
    /// A fretted instrument's open strings (`crate::keys::InstrumentInfo::strings`), empty else.
    pub keys_strings: &'static [u8],
    /// Music Box channels: the knobs (see `crate::musicbox`; the release in seconds, the
    /// rest normalized 0..1).
    pub mb_ring: f32,
    pub mb_brightness: f32,
    pub mb_body: f32,
    pub mb_mechanical: f32,
    pub mb_spread: f32,
    pub mb_release: f32,
    /// Resonator channels: resolved real-time parameters (see `crate::resonator`).
    pub res: crate::resonator::Params,
    pub root: u8,
    /// Channel gain (1 at unity), pan −1..1, and audible (mute/solo).
    pub gain: f32,
    pub pan: f32,
    /// Gain and pan as the previous block played them (voices glide from these to `gain`/`pan`).
    pub gain0: f32,
    pub pan0: f32,
    pub on: bool,
    /// Insert index the channel plays into; `None` = the clip's track.
    pub insert: Option<usize>,
    /// Insert of the track that plays a pattern with this channel's notes (where the song
    /// hears it), if any.
    pub heard: Option<usize>,
    /// The channel plays OUT over MIDI instead of its instrument ([`crate::model::MidiOut`]):
    /// the MIDI channel number 0..15 its notes speak on. The app routes the bytes to the
    /// device by the channel's id; `None` = the built-in instrument as always.
    pub midi_out: Option<u8>,
    /// Where auditions go when nothing else decides: `insert`, else the insert of a track
    /// that plays a pattern with this channel's notes, else the master.
    pub home: usize,
    /// Key range, mono / glide, arpeggiator, echo and swing (see [`crate::chanfunc`]).
    pub func: crate::model::ChanFunc,
    /// Frozen by *Consolidate track* ([`crate::model::Channel::frozen`]): the channel plays no
    /// notes — pattern, live or audition — and a plugin instrument has no instance at all.
    pub frozen: bool,
    /// The rack channel (index) this one is a chain of: its level and pan apply on top.
    pub owner: Option<usize>,
    /// The channel's own gain and pan while a block sounds with its rack's on top.
    pub own: (f32, f32),
    /// A rack channel's chains: a live key plays them (pattern notes are already theirs).
    pub rack: Vec<RackChainRt>,
    /// The mixer insert (by index) each extra output of the channel's instrument plays into
    /// ([`crate::processor::Instrument::aux_out`]: Chop's parts with their own outputs); `None`
    /// plays it where the main output plays.
    pub outs: [Option<u32>; crate::processor::MAX_AUX_OUTS],
}

pub struct Timeline {
    /// By insert index: nothing in the project can feed it (see `graph::unfed_inserts`).
    pub unfed: Vec<bool>,
    pub bpm: f64,
    /// The compiled tempo map (constant when the project has no points): beats ↔ seconds.
    pub(crate) tempo: crate::engine::tempo::TempoMap,
    /// The compiled signature map (4/4 when the project has no points): where bars fall.
    pub(crate) sig: crate::model::SigMap,
    pub clips: Vec<ClipRt>,
    pub pats: Vec<PatRt>,
    pub chans: Vec<ChanRt>,
    pub autos: Vec<AutoRt>,
    /// The automated targets, each with its clips.
    /// Every rack's macros (`crate::rack::all_macros` order).
    pub macros: Vec<MacroRt>,
    pub drives: Vec<Drive>,
    /// The learned MIDI CC bindings (one per CC number), resolved against this graph.
    pub ccs: Vec<CcMapRt>,
    /// Every (channel id, CC) a pattern's controller lane plays, sorted, with the channel's
    /// index: [`CcLaneRt::slot`] indexes it. At most [`CC_SLOTS_MAX`].
    pub cc_slots: Vec<(Id, u8, usize)>,
    pub loop_range: Option<(f64, f64)>,
    pub song_end: f64,
    /// StinStudio Session view: every playable slot, built like a playlist clip, sorted by
    /// (track, scene order); `slot_ids` maps a slot's clip id to its index, sorted by id (a
    /// launch names a clip id: the timeline may be swapped between send and drain).
    pub slots: Vec<SlotRt>,
    pub slot_ids: Vec<(Id, u32)>,
    /// The scenes, top to bottom.
    pub scene_order: Vec<Id>,
    /// The launch quantization the project holds (`Cmd::LaunchQuantize` changes it between
    /// timelines).
    pub quantize: crate::model::LaunchQuantize,
}

impl Timeline {
    /// The index of the slot whose clip is `id` (a binary search: no allocation).
    pub fn slot_index(&self, id: Id) -> Option<u32> {
        self.slot_ids.binary_search_by_key(&id, |&(i, _)| i).ok().map(|k| self.slot_ids[k].1)
    }
}

/// A Session slot built for the audio thread (`docs/stinstudio/specs/session-view.md`).
/// Everything a launch needs exists before the launch arrives: launching only writes numbers.
pub struct SlotRt {
    pub id: Id,
    pub scene: Id,
    pub track: usize,
    /// Built with the same code as a playlist clip. `start`/`end` are written by the audio
    /// thread before each schedule: one pass of the loop region `offset..offset + loop_len`.
    pub clip: ClipRt,
    pub loop_len: f64,
}

/// No slot (in [`TrackLaunch::playing`] / [`TrackLaunch::queued`]).
pub const SLOT_NONE: u32 = u32::MAX;
/// A queued stop (in [`TrackLaunch::queued`]).
pub const SLOT_STOP: u32 = u32::MAX - 1;

/// The Session state of one playlist track on the audio thread. Beats are song beats; every
/// finite one moves with the transport when it wraps or jumps (see [`TrackLaunch::shift`]), so
/// a loop range or a seek never restarts a Session loop.
#[derive(Clone, Copy, Debug)]
pub struct TrackLaunch {
    /// The slot playing (index into [`Timeline::slots`]) or [`SLOT_NONE`].
    pub playing: u32,
    /// Its current pass of the loop region, and where it stops (∞ until a stop or another
    /// launch on the track is queued: notes scheduled from then on are cut there).
    pass_start: f64,
    pass_end: f64,
    stop_at: f64,
    /// Where the playing slot started (telemetry).
    since: f64,
    /// The instance before it, still sounding until `prev_end` (and its echo tail).
    prev: u32,
    prev_start: f64,
    prev_end: f64,
    /// What happens at `queued_at`: a slot starts ([`Timeline::slots`] index), the track
    /// stops ([`SLOT_STOP`]) or nothing ([`SLOT_NONE`]).
    pub queued: u32,
    queued_at: f64,
    /// A queued Back to Arrangement (∞ = none).
    back_at: f64,
    /// The track plays its playlist clips (Ableton's rule: a Session clip starting on the track
    /// ends that until Back to Arrangement).
    pub follows_arrangement: bool,
    /// The playlist's pattern, audio and comp clips play on this track inside
    /// `[arr_from, arr_until)` only (automation clips always play).
    arr_from: f64,
    arr_until: f64,
}

impl TrackLaunch {
    pub const IDLE: Self = Self {
        playing: SLOT_NONE,
        pass_start: 0.0,
        pass_end: 0.0,
        stop_at: f64::INFINITY,
        since: 0.0,
        prev: SLOT_NONE,
        prev_start: 0.0,
        prev_end: 0.0,
        queued: SLOT_NONE,
        queued_at: f64::INFINITY,
        back_at: f64::INFINITY,
        follows_arrangement: true,
        arr_from: f64::NEG_INFINITY,
        arr_until: f64::INFINITY,
    };

    /// Moves every beat by `d` (the transport wrapped or jumped by `d`).
    fn shift(&mut self, d: f64) {
        self.pass_start += d;
        self.pass_end += d;
        self.stop_at += d;
        self.since += d;
        self.prev_start += d;
        self.prev_end += d;
        self.queued_at += d;
        self.back_at += d;
        self.arr_from += d;
        self.arr_until += d;
    }

    /// A queued launch is dropped: the arrangement it would have cut plays on.
    fn cancel_queued_slot(&mut self) {
        if self.queued != SLOT_NONE && self.queued != SLOT_STOP {
            self.queued = SLOT_NONE;
            self.queued_at = f64::INFINITY;
            self.stop_at = f64::INFINITY;
            if self.follows_arrangement || self.back_at.is_finite() {
                self.arr_until = f64::INFINITY;
            }
        }
    }
}

/// One track's Session state as the audio thread published it (see [`Shared::session_track`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SessionTrackState {
    /// The low 48 bits of the playing slot's clip id.
    pub playing: Option<u64>,
    /// A launch, stop or Back to Arrangement waits for its quantize point.
    pub queued: bool,
    pub follows_arrangement: bool,
    /// The song beat where the playing slot started (moves with wraps and jumps).
    pub since: f64,
}

const SESSION_ID_MASK: u64 = (1 << 48) - 1;

fn pack_session(playing: Option<Id>, queued: bool, follows: bool) -> u64 {
    playing.map_or(SESSION_ID_MASK, |id| id & SESSION_ID_MASK) | (u64::from(queued) << 48) | (u64::from(follows) << 49)
}

pub struct Preview {
    pub audio: Arc<Audio>,
    pub pos: f64,
    pub end: f64,
    pub gain: f32,
    pub fade_in: f64,
    pub fade_out: f64,
    pub start: f64,
    /// Read speed: 1 = the audio's own pitch; 2 = an octave up (the sample editor's keyboard).
    pub rate: f64,
    /// Synth preset previews have no waveform UI and stop when the transport starts.
    pub preset: bool,
    /// An audio clip's polarity and stereo swap, heard as the clip plays them.
    pub invert: bool,
    pub flip: bool,
    /// Two time-aligned parts share this preview's cursor during mix changes.
    pub(crate) chord_mix: Option<ChordPreviewMix>,
}

pub(crate) struct ChordPreviewMix {
    pub parts_id: u64,
    pub audition_id: u32,
    pub token: Option<u64>,
    pub span: ChordPreviewSpan,
    pub chords: Arc<Audio>,
    pub levels: [f32; 2],
    pub target: [f32; 2],
    pub remaining: usize,
}

#[derive(PartialEq)]
pub(crate) struct ChordPreviewSpan {
    pub revision: u64,
    pub clip: Id,
    pub from: f64,
    pub to: f64,
    pub detail: crate::chords::Detail,
    pub structure: bool,
}

impl ChordPreviewMix {
    fn sample(&mut self, song: (f32, f32), pos: f64) -> (f32, f32) {
        let (left, right) = self.chords.sample(pos);
        let [a, b] = self.levels;
        if self.remaining != 0 {
            for (level, target) in self.levels.iter_mut().zip(self.target) {
                *level += (target - *level) / self.remaining as f32;
            }
            self.remaining -= 1;
        }
        (a * song.0 + b * left, a * song.1 + b * right)
    }
}

impl Preview {
    fn shorten_to_fade(&mut self) {
        let sr = self.audio.sr as f64;
        let remaining = (self.end - self.pos) / sr;
        if self.fade_out > 0.0 {
            self.gain *= (remaining / self.fade_out).min(1.0) as f32;
        }
        self.fade_out = remaining.min(0.005 * self.rate);
        self.end = self.pos + self.fade_out * sr;
    }

    fn mix(&mut self, l: &mut [f32], r: &mut [f32], sr: f32) {
        let source_sr = self.audio.sr as f64;
        let rate = self.rate * source_sr / sr as f64;
        for (l, r) in l.iter_mut().zip(r) {
            if self.pos >= self.end {
                break;
            }
            let t = (self.pos - self.start) / source_sr;
            let left = (self.end - self.pos) / source_sr;
            let mut env = self.gain as f64;
            if self.fade_in > 0.0 && t < self.fade_in {
                env *= t / self.fade_in;
            }
            if self.fade_out > 0.0 && left < self.fade_out {
                env *= left / self.fade_out;
            }
            let song = self.audio.sample(self.pos);
            let (a, b) = self.chord_mix.as_mut().map_or(song, |mix| mix.sample(song, self.pos));
            let (a, b) = if self.flip { (b, a) } else { (a, b) };
            let env = if self.invert { -env } else { env } as f32;
            *l += a * env;
            *r += b * env;
            self.pos += rate;
        }
    }
}

/// A prepared comparison buffer, constructed and reclaimed off the audio thread. The signed
/// transition passes through silence, so only one signal is ever audible, even on a switch.
pub struct ReferenceMonitor {
    pub(crate) audio: Arc<Audio>,
    pub(crate) epoch: u64,
    pub(crate) mix_gain: f32,
    pub(crate) ref_gain: f32,
    pub(crate) cursor: f64,
    pub(crate) side: f32,
    pub(crate) gain: f32,
}

impl ReferenceMonitor {
    fn process(&mut self, l: &mut [f32], r: &mut [f32], sr: f32, target: u8) {
        let goal = if target == 2 { -1.0 } else { 1.0 };
        let step = 1.0 / (sr * 0.005).max(1.0);
        let read_step = self.audio.sr as f64 / f64::from(sr);
        let len = self.audio.frames as f64;
        // The measured common gain leaves true-peak headroom. Unexpected live peaks use
        // an additional block-wide attenuation; the reference ceiling catches only a
        // numerical/interpolation excursion.
        let ceiling = 0.8912509f32;
        let peak = l.iter().chain(r.iter()).fold(0.0f32, |p, x| p.max(x.abs()));
        let guard = (ceiling / (peak * self.gain.max(self.mix_gain)).max(ceiling)).min(1.0);
        for (a, b) in l.iter_mut().zip(r) {
            self.side += (goal - self.side).clamp(-step, step);
            self.gain += (self.mix_gain - self.gain).clamp(-step, step);
            if self.side >= 0.0 {
                let g = self.gain * self.side * guard;
                *a *= g;
                *b *= g;
            } else {
                let (x, y) = self.audio.sample(self.cursor);
                let edge = (self.audio.sr as f64 * 0.005).max(1.0);
                let fade = (self.cursor / edge).min((len - self.cursor) / edge).clamp(0.0, 1.0) as f32;
                let g = self.ref_gain * -self.side * fade;
                *a = (x * g).clamp(-ceiling, ceiling);
                *b = (y * g).clamp(-ceiling, ceiling);
                self.cursor = (self.cursor + read_step).rem_euclid(len);
            }
        }
    }
}

// ------------------------------------------------------------------ messages

// `Params` is large on purpose: a parameter move is a fixed-size message the audio thread
// reads in place. Boxing it (what the lint suggests) would free memory on the audio thread.
#[allow(clippy::large_enum_variant)]
pub enum Cmd {
    Graph(Box<Graph>),
    Timeline(Box<Timeline>),
    Mix(Box<MixState>),
    Params {
        fx: Id,
        params: Option<ParamBlock>,
        mix: f32,
    },
    /// Variable-size data for one effect (Warp's maps), built off the audio thread.
    FxData {
        fx: Id,
        data: crate::processor::FxData,
    },
    /// `rec_loop`: record in passes over the loop range (one take per pass).
    Play {
        from: f64,
        count_in: f64,
        rec: bool,
        rec_loop: bool,
    },
    /// Ends the take at this transport position, then captures its delayed input.
    EndTake {
        stop: bool,
        fallback_skip: usize,
        pdc: usize,
    },
    /// Start another offline loop pass while keeping voices and effects running.
    LoopTo(f64),
    /// What the next take captures: `None` the device input, else the post-fader output of the
    /// insert with this id (0 = the master). Sent before the `Play` / `PunchIn` that records.
    RecSource(Option<Id>),
    /// Starts capturing input at the current beat while playing. `rec_loop`: wrap at the
    /// loop end in passes (one take per pass), like loop recording.
    /// Counts the frames from here until something is heard on these channels (`Shared::take_probe`).
    InProbe(InSrc),
    /// The tracks the next take records, with their channels. Sent before the `Play` / `PunchIn`.
    RecLanes(Lanes),
    PunchIn {
        rec_loop: bool,
    },
    Stop,
    /// Panic (a second Stop): everything still ringing is cut — voices, the built-in effects'
    /// tails, latency lines, the preview — with a short ramp so the cut does not click.
    Silence,
    Flags {
        metro: bool,
        monitor: bool,
        /// See `TransportDto::balance`.
        balance: f32,
    },
    Watch {
        ids: [Id; WATCH_SLOTS],
        n: u8,
    },
    Preview(Option<Box<Preview>>),
    ReferenceMonitor(Box<ReferenceMonitor>),
    /// A looping audition. When anchored, its phase follows the song playhead.
    LoopPreview(Box<Preview>, f64, Option<f64>),
    StopChordPreview(u64),
    /// Play one note of a channel now (step clicks, the piano-roll keyboard). `pattern`
    /// decides where a track-routed channel is heard (that pattern's track).
    Audition {
        chan: Id,
        key: u8,
        vel: f32,
        len: f32,
        pattern: Option<Id>,
    },
    /// Loop one pattern on its own (`None` stops), from `from` beats into it, within `range`
    /// (beats; `None` = the whole pattern). Exclusive with the song transport. `gen`: the
    /// loop's generation — the audio thread publishes it once this command runs, so a
    /// pattern-recorder armed before the switch knows when its loop is live.
    /// `count_in`: beats of clicks before the loop starts (a pattern recording's count-in;
    /// 0 = none). `grow`: the pattern plays on past its end instead of wrapping (a pattern
    /// recording that extends it).
    PatPlay {
        id: Option<Id>,
        from: f64,
        range: Option<(f64, f64)>,
        gen: u64,
        count_in: f64,
        grow: bool,
    },
    /// The pattern loop's range changed while it plays (`None` = the whole pattern): the
    /// position stays, or goes to the range's start when it falls outside it. `gen` as in
    /// [`Cmd::PatPlay`], `grow` as there.
    PatRange(Option<(f64, f64)>, u64, bool),
    /// A pattern recording began or ended while the loop plays: whether the pattern plays on
    /// past its end (`grow`). `gen` as in [`Cmd::PatPlay`].
    PatGrow(bool, u64),
    /// Live MIDI key down/up on a channel. It plays where the song plays the channel (its own
    /// insert, else the track of its pattern); `ins` (the armed track's insert) only for a
    /// channel the song does not play yet, else the master.
    MidiNote {
        chan: Id,
        key: u8,
        vel: f32,
        on: bool,
        ins: Option<usize>,
        /// The MIDI channel (0..15) the device played it on (0 for the computer keyboard): an
        /// instrument that picks by it (Chop's parts) is told.
        mch: u8,
    },
    /// Live MIDI sustain pedal.
    MidiSustain(bool),
    /// Live MIDI pitch bend in semitones.
    MidiBend(f32),
    /// Release every live note and the pedal.
    MidiOff,
    /// Live MIDI mod wheel (CC 1), 0..1.
    MidiMod(f32),
    /// Channel aftertouch 0..1 (live MIDI), for effects that follow it (Forge's source).
    MidiPressure(f32),
    /// A MIDI device's per-channel expression (channel 0..15; kind 0 pressure, 1 timbre, 2 bend),
    /// for MPE instruments ([`crate::processor::Instrument::channel_expr`]).
    MidiExpr {
        ch: u8,
        kind: u8,
        value: f32,
    },
    /// Live MIDI controller change, raw 7-bit value: a learned CC moves its parameter, any
    /// other goes to the instruments.
    MidiCc {
        cc: u8,
        val: u8,
    },
    /// The learn flow arms a binding's pickup anchor: the parameter's normalized value
    /// when it was learned (the UI reads the project; the audio thread never inverts a
    /// parameter law). Kept per CC number and consumed by the binding's first CC event.
    CcArm {
        cc: u8,
        anchor: f32,
    },
    /// Another project replaced this one: every binding's pickup starts over (no glide or
    /// pending anchor of the old one survives; all wait for a new anchor), whatever CC it
    /// rides on — the same number may drive another parameter now.
    CcReset,
    /// A manual edit superseded the controller. Pick up again at the edited value.
    CcManual {
        cc: u8,
        value: f32,
    },
    /// A synth channel's instance, made off the audio thread (replaces one of the same channel).
    SynthAdd(Box<SynthInst>),
    /// New parameter values of a synth channel.
    SynthPatch {
        chan: Id,
        patch: Box<Patch>,
    },
    /// A synth channel is gone.
    SynthRemove(Id),
    /// Replacement table of Resonator Ensemble + Space routes, built off the audio thread.
    ResFx(Vec<crate::resonator::FxSlot>),
    /// Fast-path parameter update for a Resonator channel (fixed-size, allocation-free).
    ResParams {
        chan: Id,
        params: crate::resonator::Params,
    },
    /// A plugin-instrument channel's instance, made off the audio thread (replaces one of the
    /// same channel).
    PlugAdd(Box<PlugInst>),
    /// A plugin-instrument channel is gone (or its plugin changed).
    PlugRemove(Id),
    /// New data for an instrument channel's instance, built off the audio thread (a Vertex
    /// channel's value set; see `Instrument::swap_data`).
    PlugData {
        chan: Id,
        data: crate::processor::FxData,
    },
    /// The insert an instrument channel's instance listens to (Grove's Audio in on a channel),
    /// or none.
    PlugInput {
        chan: Id,
        insert: Option<Id>,
    },
    /// StinStudio Session view: launch the slot holding clip `clip` at the next quantize point
    /// (at once while the transport has just started). Ids cross the ring, never indices.
    Launch {
        clip: Id,
    },
    /// Launch every slot of a scene; tracks with no slot in it stop their Session clip.
    LaunchScene {
        scene: Id,
    },
    /// Stop the Session clip of a playlist track (by index) at the next quantize point.
    StopTrack {
        track: u32,
    },
    StopAll,
    /// Every overridden track follows the arrangement again at the next quantize point, and
    /// every Session clip stops there.
    BackToArrangement,
    LaunchQuantize(crate::model::LaunchQuantize),
}

pub enum Garbage {
    Graph(Box<Graph>),
    Timeline(Box<Timeline>),
    Mix(Box<MixState>),
    Preview(Box<Preview>),
    ReferenceMonitor(Box<ReferenceMonitor>),
    Synth(Box<SynthInst>),
    ResFx(Vec<crate::resonator::FxSlot>),
    Plug(Box<PlugInst>),
    Patch(Box<Patch>),
    FxData(crate::processor::FxData),
}

pub struct Taps {
    /// mono (L+R)/2 into each watched effect
    pub input: Vec<rtrb::Producer<f32>>,
    /// interleaved L, R out of each watched effect
    pub output: Vec<rtrb::Producer<f32>>,
}

// ------------------------------------------------------------------ the engine

pub struct Rt {
    sr: f32,
    max_block: usize,
    cmds: rtrb::Consumer<Cmd>,
    garbage: rtrb::Producer<Garbage>,
    shared: Arc<Shared>,
    graph: Box<Graph>,
    timeline: Box<Timeline>,
    voices: VoicePool,
    /// Synth channel instances.
    synths: SynthBank,
    /// Plugin-instrument channel instances.
    plugs: PlugBank,
    click: Vec<f32>,
    tmp_l: Vec<f32>,
    tmp_r: Vec<f32>,
    comp_l: Vec<f32>,
    /// Scratch for a clip swap's crossfade (the audio before the swap; `comp_*` holds the new).
    swap_l: Vec<f32>,
    swap_r: Vec<f32>,
    comp_r: Vec<f32>,
    playing: bool,
    /// StinStudio: frames played since the transport started, modulo [`AUTO_GRID`]
    grid_phase: usize,
    /// StinStudio: the transport counts whole frames from `anchor_beat` (where it last started,
    /// wrapped or jumped) and reads the beat through the tempo map from there, so float error
    /// cannot build up block by block. A `beat` that differs from `last_beat` (something
    /// moved the playhead) or a new timeline re-anchors.
    anchor_beat: f64,
    anchor_frames: u64,
    last_beat: f64,
    beat: f64,
    rec: bool,
    rec_loop: bool,
    rec_start: f64,
    rec_drain: usize,
    /// What a take records (see `Cmd::RecLanes`).
    rec_lanes: Lanes,
    in_probe: Option<(InSrc, u32)>,
    /// Resample: the insert (by id, 0 = the master) whose output the take captures instead of
    /// the device input, and the part of the block being rendered that belongs to it.
    rec_src: Option<Id>,
    rec_tap: RecTap,
    count_end: f64,
    /// Where this playback run began (count-in included) and the loop it last wrapped
    /// around: the heard position is clamped to / wrapped by them.
    run_start: f64,
    wrapped: Option<(f64, f64)>,
    metro: bool,
    monitor: bool,
    /// The singer's own mix (`TransportDto::balance`).
    balance: f32,
    /// The level of the song and of the singer's insert as they are now (they glide).
    balance_now: (f32, f32),
    watch: [Id; WATCH_SLOTS],
    watch_n: usize,
    taps: Taps,
    record: rtrb::Producer<f32>,
    preview: Option<Box<Preview>>,
    reference: Option<Box<ReferenceMonitor>>,
    preview_tail: Option<Box<Preview>>,
    loop_preview: Option<(f64, Option<f64>)>,
    /// Pattern loop preview: pattern id, beats into it and the part of it that loops.
    pat_play: Option<Id>,
    pat_beat: f64,
    pat_range: Option<(f64, f64)>,
    /// Skip effect chains that are silent past their tails (see [`gate`]).
    skip_silent: bool,
    /// Live MIDI events (see `Engine::midi_event`).
    midi: Option<rtrb::Consumer<Cmd>>,
    /// MIDI out (issue #477): timestamped bytes leaving to the device thread. `None` (offline
    /// renders, and streams before wiring) emits nothing.
    midi_out_tx: Option<rtrb::Producer<crate::midi::MidiOutEv>>,
    /// Note-offs parked until their time comes (absolute frames): pushed into the ring only
    /// when due, so a long note never blocks the clock events behind it in the FIFO.
    /// A timed note is sent only if there is space to schedule its release.
    mout_offs: Vec<(u64, u64, [u8; 3])>,
    /// Frames this callback chain has rendered: the time base for [`Self::mout_offs`].
    abs_frames: u64,
    /// A transport flush that could not enter a full ring: retried each callback (and
    /// flushed before a new start) until the drain thread frees the room for it.
    mout_flush_pending: Option<usize>,
    /// The transport flush's messages, built once off the audio thread (see
    /// [`Self::mout_stop_flush`]).
    mout_flush_msgs: Vec<[u8; 3]>,
    /// The beat playback was asked for: MIDI clock start/continue fires when the walk
    /// reaches it (a count-in runs first, silent to the slave).
    clock_from: f64,
    /// Whether the transport start (FA, or SPP + continue) has gone out for this run.
    clock_started: bool,
    /// The callback's wall-clock start: MIDI out `due` stamps come from it, so the device
    /// thread can pace each message to its sample position.
    block_t0: std::time::Instant,
    /// Worker threads for the synth instances and insert chains (`None` = this thread only).
    pool: Option<crate::pool::RtPool>,
    /// Instant start (live streams, see [`Rt::set_instant_start`]): the share of a callback
    /// period the audio thread may fill while pre-rolling, `None` = off (offline renders
    /// drop the latency themselves).
    instant: Option<f32>,
    /// Frames still to render muted before the music at the start position is heard: the
    /// playback latency at the last Play, rendered ahead of the device clock (pre-roll).
    preroll: usize,
    /// Seconds one frame of pre-roll took at most (budget estimate), 0 = not measured yet.
    pre_cost: f64,
    /// Scratch output of pre-roll blocks.
    pre_l: Vec<f32>,
    pre_r: Vec<f32>,
    /// Declick of a transport jump: the last frame heard before it ramps to zero over
    /// [`DECLICK_S`] while the new music fades in.
    last: (f32, f32),
    dc: (f32, f32),
    dc_pos: usize,
    fade_pos: usize,
    /// Mix assistant: per insert index, its post-fader mono output while playing
    /// (`crate::masking`); empty = not listening.
    mask_taps: Vec<rtrb::Producer<f32>>,
    /// Pickup/glide state of every CC number (see [`CcState`]); re-armed when the
    /// timeline swaps so a fresh binding anchors at the parameter's true position.
    cc_state: Vec<CcState>,
    /// Controller lanes: what was sent last per slot (`Timeline::cc_slots`; NaN = nothing
    /// since the transport moved, so the next block sends the lane's value), and scratch for
    /// carrying it across a timeline swap and for the chase.
    cc_sent: Vec<f32>,
    cc_tmp: Vec<f32>,
    cc_chase: Vec<(f64, f32)>,
    /// The learn flow's pending anchor per CC number (the parameter's normalized value
    /// when that binding was learned): consumed by the binding's first CC event. One slot
    /// per CC, so learning a second parameter never drops the first anchor.
    cc_arms: Vec<Option<f32>>,
    /// Live notes through the channel functions (arpeggiator, echo, mono: see
    /// [`crate::chanfunc::Live`]), and the beat clock their arpeggios follow while stopped.
    live: crate::chanfunc::Live,
    free_beat: f64,
    /// Pattern loop passes played since it started: an echo of a pass before the first is
    /// never heard.
    pat_pass: i64,
    /// A pattern recording without a loop range: the pattern plays on past its end instead of
    /// wrapping, so the take extends it (FL's pattern recording with loop recording off).
    pat_grow: bool,
    /// Count-in before the pattern loop starts: beats left, and the whole count (one bar).
    pat_count: f64,
    pat_count_len: f64,
    /// StinStudio Session view: per playlist track (allocated once, [`crate::model::SESSION_TRACKS_MAX`]).
    launch: Vec<TrackLaunch>,
    launch_q: crate::model::LaunchQuantize,
    /// Tracks that do not follow the arrangement: while any, SONG playback wraps at
    /// [`crate::model::TOTAL_BEATS`] instead of the song's end.
    session_over: usize,
    /// The transport has just started and no segment has played yet: a launch starts at once.
    session_now: bool,
    /// An audio slot whose timeline was replaced without it while it played: it fades out over
    /// the clip-edge declick from the old timeline, which then goes to the garbage ring.
    fading: Option<SlotFade>,
}

/// See [`Rt::fading`].
struct SlotFade {
    tl: Box<Timeline>,
    slot: u32,
    start: f64,
    end: f64,
    /// Set when the fade's first segment is scheduled: where it ends.
    until: f64,
}

/// Pickup/glide state of one CC number. `glide` is the normalized value this map last
/// drove (the anchor FL-style pickup compares against), `target` where the glide heads.
#[derive(Clone)]
struct CcState {
    seen: bool,
    picked: bool,
    last_raw: u8,
    glide: f32,
    target: f32,
    active: bool,
    /// True while the binding has no anchor: it engages no controller move. Every binding
    /// starts here (a learn, a project load, a rebuilt stream, a replacement) and its
    /// anchor's arrival — the UI's `CcArm` — is what makes it pick up.
    inert: bool,
    /// The value this binding last wrote and published (NaN = nothing yet): a hosted
    /// plugin's parameter is only sent again when the glide moves, so an edit in the
    /// plugin's own editor or the generic slider is not overwritten every block.
    written: f32,
    /// An envelope drove the target during the last block: the controller's held value is
    /// written again once it stops.
    overridden: bool,
}

impl Default for CcState {
    fn default() -> Self {
        Self {
            seen: false,
            picked: false,
            last_raw: 0,
            glide: 0.5,
            target: 0.5,
            active: false,
            inert: true,
            written: f32::NAN,
            overridden: false,
        }
    }
}

/// Back to waiting for an anchor: no glide writes, no pickup, no controller move engages.
/// For a binding that changed, and for every binding when another project replaces this
/// one — the project's load path arms what it holds. `glide` stays: it is the value the
/// binding last drove.
fn rearm(st: &mut CcState) {
    st.picked = false;
    st.seen = false;
    st.last_raw = 0;
    st.active = false;
    st.inert = true;
    st.target = st.glide;
    st.written = f32::NAN;
    st.overridden = false;
}

/// Declick ramp of a transport jump while sound is coming out.
const DECLICK_S: f32 = 0.003;

impl Rt {
    pub fn new(
        sr: f32,
        max_block: usize,
        cmds: rtrb::Consumer<Cmd>,
        garbage: rtrb::Producer<Garbage>,
        shared: Arc<Shared>,
        taps: Taps,
        record: rtrb::Producer<f32>,
    ) -> Self {
        crate::clipmix::warm_clip_resampler();
        shared.sample_rate.store(sr as u32, Relaxed);
        Self {
            sr,
            max_block,
            cmds,
            garbage,
            shared,
            graph: Box::new(Graph::new(vec![], vec![], None, max_block)),
            timeline: Box::new(Timeline {
                unfed: vec![],
                bpm: 120.0,
                tempo: crate::engine::tempo::TempoMap::constant(120.0),
                sig: crate::model::SigMap::constant(),
                clips: vec![],
                pats: vec![],
                chans: vec![],
                autos: vec![],
                drives: vec![],
                macros: vec![],
                ccs: vec![],
                cc_slots: vec![],
                loop_range: None,
                song_end: 4.0,
                slots: vec![],
                slot_ids: vec![],
                scene_order: vec![],
                quantize: crate::model::LaunchQuantize::Bar,
            }),
            voices: VoicePool::new(sr),
            synths: SynthBank::default(),
            plugs: PlugBank::default(),
            click: vec![0.0; max_block],
            tmp_l: vec![0.0; max_block],
            tmp_r: vec![0.0; max_block],
            comp_l: vec![0.0; max_block],
            swap_l: vec![0.0; max_block],
            swap_r: vec![0.0; max_block],
            comp_r: vec![0.0; max_block],
            cc_state: vec![CcState::default(); 128],
            cc_sent: vec![f32::NAN; CC_SLOTS_MAX],
            cc_tmp: vec![f32::NAN; CC_SLOTS_MAX],
            cc_chase: vec![(f64::NEG_INFINITY, f32::NAN); CC_SLOTS_MAX],
            cc_arms: vec![None; 128],
            playing: false,
            grid_phase: 0,
            anchor_beat: 0.0,
            anchor_frames: 0,
            last_beat: f64::NAN,
            beat: 0.0,
            rec: false,
            rec_loop: false,
            rec_start: 0.0,
            rec_drain: 0,
            rec_lanes: Lanes::default(),
            in_probe: None,
            rec_src: None,
            rec_tap: RecTap::default(),
            count_end: f64::NEG_INFINITY,
            run_start: 0.0,
            wrapped: None,
            metro: false,
            balance: 0.0,
            balance_now: (1.0, 1.0),
            monitor: false,
            watch: [u64::MAX; WATCH_SLOTS],
            watch_n: 0,
            taps,
            record,
            preview: None,
            reference: None,
            preview_tail: None,
            loop_preview: None,
            pat_play: None,
            pat_beat: 0.0,
            pat_range: None,
            skip_silent: true,
            midi: None,
            midi_out_tx: None,
            mout_offs: Vec::with_capacity(MOUT_OFFS_MAX),
            abs_frames: 0,
            mout_flush_pending: None,
            mout_flush_msgs: {
                let mut m = Vec::with_capacity(33);
                m.push([0xFC, 0, 0]);
                for n in 0u8..16 {
                    m.push(crate::midi::MidiOutEv::all_notes_off(n));
                    m.push([0xB0 | n, 64, 0]);
                }
                m
            },
            clock_from: 0.0,
            clock_started: false,
            block_t0: std::time::Instant::now(),
            pool: None,
            instant: None,
            preroll: 0,
            pre_cost: 0.0,
            pre_l: vec![0.0; max_block],
            pre_r: vec![0.0; max_block],
            last: (0.0, 0.0),
            dc: (0.0, 0.0),
            dc_pos: usize::MAX,
            fade_pos: usize::MAX,
            mask_taps: vec![],
            live: crate::chanfunc::Live::default(),
            free_beat: 0.0,
            pat_pass: 0,
            pat_grow: false,
            pat_count: 0.0,
            pat_count_len: 0.0,
            launch: vec![TrackLaunch::IDLE; crate::model::SESSION_TRACKS_MAX],
            launch_q: crate::model::LaunchQuantize::Bar,
            session_over: 0,
            session_now: false,
            fading: None,
        }
    }

    /// Instant start for a live stream: after Play (a start, a seek, a jump of the start
    /// marker) the playback latency (plugin delay compensation: up to seconds with a
    /// look-ahead Rider) is rendered muted ahead of the device clock, as fast as the
    /// callback deadline allows, so the music at the start position is heard at once
    /// instead of after the latency, still on the timeline. `budget` is the share of each
    /// callback period the audio thread may spend in total while pre-rolling (its own
    /// frames included); `f32::INFINITY` renders the whole pre-roll in the first callback
    /// (tests). `None` (the default, offline renders) keeps silence for the latency.
    ///
    /// Bound: with a mix costing `c` of real time, a pre-roll of `L` seconds is heard after
    /// about `L · c / budget` seconds, plus at most one callback.
    pub fn set_instant_start(&mut self, budget: Option<f32>) {
        self.instant = budget;
    }

    /// Frames of the latency still being pre-rolled (0 = the music is heard).
    pub fn preroll(&self) -> usize {
        self.preroll
    }

    /// Tests: the pre-roll's cost estimate as one very slow block would leave it
    /// (seconds per frame).
    #[doc(hidden)]
    pub fn set_pre_roll_cost(&mut self, secs_per_frame: f64) {
        self.pre_cost = secs_per_frame;
    }

    /// Starts the pre-roll at a transport jump. Not while recording: a take's alignment
    /// assumes the delayed start (`RecBuf::skip` drops the playback latency).
    /// Moves every automated target to its value at the playhead at once (no glide from the
    /// previous value). Allocation-free.
    /// The index of rack channel `chan`, or `None` for an ordinary channel.
    fn rack_at(&self, chan: Id) -> Option<usize> {
        self.timeline.chans.iter().position(|c| c.id == chan && !c.rack.is_empty())
    }

    /// A chain sounds at its own level and pan under its rack's: puts the product where the
    /// instruments read it for one block; the block's end gives the
    /// channels their own back. Allocation-free.
    fn rack_levels(&mut self) {
        let ch = &mut self.timeline.chans;
        for i in 0..ch.len() {
            let Some(o) = ch[i].owner.and_then(|o| ch.get(o)).map(|o| (o.gain, o.gain0, o.pan, o.pan0)) else { continue };
            let c = &mut ch[i];
            c.own = (c.gain, c.pan);
            c.gain *= o.0;
            c.gain0 *= o.1;
            c.pan = (c.pan + o.2).clamp(-1.0, 1.0);
            c.pan0 = (c.pan0 + o.3).clamp(-1.0, 1.0);
        }
    }

    fn settle_automation(&mut self) {
        apply_automation(&mut self.timeline, &mut self.graph, &mut self.synths, &mut self.plugs, self.beat);
        for c in self.timeline.chans.iter_mut() {
            c.gain0 = c.gain;
            c.pan0 = c.pan;
        }
        for c in self.timeline.clips.iter_mut() {
            c.gain0 = c.gain;
            c.pan0 = c.pan;
        }
    }

    /// Controller lanes at a transport move to `at` (a start, a jump, the loop's wrap): every
    /// lane is sent again from its next block, and a lane whose last song clip ended before
    /// `at` sends the value it ended on now (`delay` frames into the block), so playing or
    /// bouncing from anywhere starts the instruments where playing from the start would have
    /// them (a clip under `at` sends its own value as it is scheduled). Allocation-free:
    /// bounded by the clips times their lanes.
    fn chase_ccs(&mut self, at: f64, delay: u32) {
        let tl = &*self.timeline;
        let n = tl.cc_slots.len().min(self.cc_sent.len());
        if n == 0 {
            return;
        }
        self.cc_sent[..n].fill(f32::NAN);
        let best = &mut self.cc_chase[..n];
        best.fill((f64::NEG_INFINITY, f32::NAN));
        for c in &tl.clips {
            let ClipSrc::Pat(pi) = c.src else { continue };
            let Some(pat) = tl.pats.get(pi).filter(|p| !p.ccs.is_empty() && p.len > 0.0) else { continue };
            // only what ended before the move: a clip under it plays its lanes as scheduled
            if c.end > at + 1e-9 || c.end <= c.start {
                continue;
            }
            let base = c.start - c.offset;
            // its last moment, in the pattern's beats
            let local = ((c.end - base) / pat.len).fract() * pat.len;
            let local = if local <= 1e-9 { pat.len } else { local };
            for l in &pat.ccs {
                let Some(b) = best.get_mut(l.slot) else { continue };
                if c.end > b.0 {
                    if let Some(v) = crate::model::points_value_at(&l.points, local.min(pat.len)) {
                        *b = (c.end, v);
                    }
                }
            }
        }
        let mut sink = CcSink {
            voices: &mut self.voices,
            synths: &mut self.synths,
            plugs: &mut self.plugs,
            midi_out_tx: &mut self.midi_out_tx,
            block_t0: self.block_t0,
            sr: self.sr,
            preroll: self.preroll,
        };
        for (k, &(_, v)) in best.iter().enumerate() {
            if v.is_nan() {
                continue;
            }
            let (_, cc, ci) = tl.cc_slots[k];
            if let Some(ch) = tl.chans.get(ci) {
                let v = if ch.midi_out.is_some() { (v * 127.0).round() / 127.0 } else { v };
                sink.send(ch, delay, cc, v);
                self.cc_sent[k] = v;
            }
        }
    }

    /// One controller change on a (hopefully learned) CC number: FL-style pickup — the
    /// controller only takes the parameter over once its own position crosses the value the
    /// parameter sits at, so linking never jumps the mix. Allocation-free.
    fn cc_event(&mut self, cc: u8, val: u8) {
        let Some(m) = self.timeline.ccs.iter().find(|m| m.binding.cc == cc && m.target.is_some()).map(|m| &m.binding) else {
            return;
        };
        // the binding's mapping formula (FL's presets) bends the travel before the range:
        // both this position and the last one go through the same curve, so the pickup's
        // crossing test compares like with like
        let pos = m.min + (m.max - m.min) * m.curve.apply(val as f32 / 127.0);
        let st = &mut self.cc_state[cc as usize];
        // the UI's anchor: the binding starts from the parameter's real position (read at
        // learn or load time), and this first event wakes it up. An anchor that arrives
        // LATE (a hosted plugin's value was still being fetched) re-arms an unpicked
        // binding — the next step re-records the direction against the true position
        if !st.picked {
            if let Some(anchor) = self.cc_arms[cc as usize].take() {
                st.inert = false;
                if st.glide != anchor {
                    st.glide = anchor;
                    st.target = st.glide;
                    st.seen = false;
                    st.last_raw = 0;
                }
            }
        }
        // no anchor yet: nothing engages. Until the UI says where the parameter sits, a
        // crossing of a guessed default would move it — the window between a project landing
        // and its bindings being armed (or a rebuilt stream) is closed here, on the audio
        // thread, whatever order the messages arrive in
        if st.inert {
            return;
        }
        if !st.seen {
            st.seen = true;
            st.last_raw = val;
            return;
        }
        let d = val as i16 - st.last_raw as i16;
        let old = m.min + (m.max - m.min) * m.curve.apply(st.last_raw as f32 / 127.0);
        st.last_raw = val;
        if !st.picked {
            // the controller takes over when this step swept across the parameter's value —
            // in value space, whichever way the hardware travels: an inverted map's range
            // (min > max, the mappings manager's swap) turns a rising sweep into a falling
            // value. A knob sitting below moving further down refuses; only a genuine
            // crossing engages — a repeated value (no step) engages nothing, or a far knob
            // position would drag the parameter over without ever crossing it.
            // A curve may not reach the parameter at all (First half with the fader at
            // unity: the map's span tops out at half): the crossing then reads against the
            // nearest reachable endpoint, so a deliberate sweep to the edge still hands
            // over — the glide itself keeps the true value as its starting point, so the
            // parameter travels from where it was, never jumps
            let (a, b) = (m.min + (m.max - m.min) * m.curve.apply(0.0), m.min + (m.max - m.min) * m.curve.apply(1.0));
            let (lo, hi) = (a.min(b), a.max(b));
            // only a curve whose span stops short of the range (First / Last half) reads
            // against its reachable edge; a linear partial range keeps refusing a parameter
            // outside it, as before formulas. And an edge counts only when the step ARRIVES
            // there from inside: a knob already resting at the edge that is nudged away must
            // not hand over (it would glide the parameter across the gap)
            let edge = matches!(m.curve, CcCurve::FirstHalf | CcCurve::LastHalf);
            let g = if edge { st.glide.clamp(lo, hi) } else { st.glide };
            let pass = d != 0
                && if g != st.glide {
                    (old < g && pos >= g) || (old > g && pos <= g)
                } else {
                    (old <= g && pos >= g) || (old >= g && pos <= g)
                };
            if !pass {
                return;
            }
            st.picked = true;
        }
        st.target = pos;
        st.active = true;
    }

    /// Keep pickup and glide for the same project binding even when its graph index moves.
    fn retain_cc_state(&mut self, next: &Timeline) {
        for old in &self.timeline.ccs {
            // the link's identity, not its formula or smoothing: those are read live on every
            // event and block, and comparing them would reset (and leave inert) a binding whose
            // curve an undo or a CLI edit changed, with nobody re-arming it
            if !next.ccs.iter().any(|new| {
                same_link(&new.binding, &old.binding)
                    && (!matches!(old.binding.target, crate::model::AutoTarget::SelChanVol | crate::model::AutoTarget::SelChanPan)
                        || new.target == old.target)
            }) {
                let cc = old.binding.cc as usize;
                self.cc_state[cc] = CcState::default();
                self.cc_arms[cc] = None;
            }
        }
    }

    fn jump(&mut self) {
        if self.instant.is_none() || self.rec {
            return;
        }
        self.preroll = self.graph.click.buf.len();
        self.pre_cost = 0.0; // every pre-roll measures afresh: an old estimate must not hold this one back
        if self.last.0.abs() > 1e-6 || self.last.1.abs() > 1e-6 {
            // sound was coming out: ramp it away and fade the new music in
            self.dc = self.last;
            self.dc_pos = 0;
            self.fade_pos = 0;
        }
    }

    /// Lets this Rt spread each block's synth instances and insert chains over `n` threads
    /// (the audio thread and `n - 1` workers; 0 or 1 = the audio thread only), live and
    /// offline alike. Spawns threads: call it before the Rt goes to the audio thread. The
    /// output is identical to the single-threaded one.
    pub fn set_workers(&mut self, n: usize) {
        self.set_workers_with_workgroup(n, None);
    }

    pub fn set_workers_with_workgroup(&mut self, n: usize, group: Option<crate::pool::AudioWorkgroup>) {
        self.pool = (n > 1).then(|| crate::pool::RtPool::new_for_workgroup(n - 1, self.max_block as u32, self.sr as u32, group));
    }

    /// An offline runtime has the same independent jobs but never asks the OS for realtime scheduling.
    pub(crate) fn set_offline_workers(&mut self, n: usize) {
        self.pool = (n > 1).then(|| crate::pool::RtPool::offline(n - 1));
    }

    /// Between offline blocks only: park the existing workers without changing DSP state.
    pub(crate) fn set_offline_serial(&mut self, serial: bool) {
        if let Some(pool) = self.pool.as_mut() {
            pool.set_serial(serial);
        }
    }

    /// Threads besides the audio thread that process this Rt's blocks.
    pub fn workers(&self) -> usize {
        self.pool.as_ref().map_or(0, |p| p.workers())
    }

    /// The ring live keyboard events arrive on, drained together with the command ring.
    /// The mix assistant's taps, one per insert index (master first; its tap stays unused).
    /// Call before the stream starts (off the audio thread).
    pub fn set_mask_taps(&mut self, taps: Vec<rtrb::Producer<f32>>) {
        self.mask_taps = taps;
    }

    pub fn set_midi_ring(&mut self, ring: rtrb::Consumer<Cmd>) {
        self.midi = Some(ring);
    }

    /// Wires the MIDI out ring (`Engine::create_rt`; offline renders never call this, so
    /// they emit nothing).
    pub fn set_midi_out_ring(&mut self, tx: rtrb::Producer<crate::midi::MidiOutEv>) {
        self.midi_out_tx = Some(tx);
    }

    /// Sends the parked note-offs whose frame falls within the next `n` frames, at their
    /// exact offset. A full ring stops the pass with the entries kept: the drain thread
    /// drains between callbacks, so the next callback retries them.
    fn mout_release(&mut self, n: usize) {
        if self.mout_offs.is_empty() || self.midi_out_tx.is_none() {
            return;
        }
        let end = self.abs_frames + n as u64;
        let mut i = 0;
        while i < self.mout_offs.len() {
            if self.mout_offs[i].0 >= end {
                i += 1;
                continue;
            }
            let (due, ch, bytes) = self.mout_offs[i];
            let at = due.saturating_sub(self.abs_frames).min(n as u64) as u32;
            if mout(&mut self.midi_out_tx, self.block_t0, self.sr, at, ch, bytes) {
                self.mout_offs.remove(i);
            } else {
                break;
            }
        }
    }

    /// Inserts whose chain is parked right now (silent past its tails).
    pub fn parked_inserts(&self) -> usize {
        self.graph.inserts.iter().filter(|i| i.parked).count()
    }

    /// Turns silence skipping on (the default) or off. Output is the same either way (to
    /// well below -120 dB); off is for A/B tests.
    pub fn set_skip_silent(&mut self, on: bool) {
        self.skip_silent = on;
    }

    pub fn sample_rate(&self) -> f32 {
        self.sr
    }
    pub fn max_block(&self) -> usize {
        self.max_block
    }

    fn trash(&mut self, g: Garbage) {
        // The ring is sized generously; if it is ever full we leak rather than free here.
        if let Err(rtrb::PushError::Full(g)) = self.garbage.push(g) {
            std::mem::forget(g);
        }
    }

    fn drain(&mut self) {
        while let Ok(cmd) = self.cmds.pop() {
            self.apply(cmd);
        }
        // live keyboard events arrive on their own ring (the UI side never waits for a lock)
        if let Some(mut ring) = self.midi.take() {
            while let Ok(cmd) = ring.pop() {
                self.apply(cmd);
            }
            self.midi = Some(ring);
        }
    }

    fn apply(&mut self, cmd: Cmd) {
        // Any operation changing the audible source invalidates its measured comparison.
        if matches!(
            &cmd,
            Cmd::Graph(_)
                | Cmd::Timeline(_)
                | Cmd::Mix(_)
                | Cmd::Params { .. }
                | Cmd::FxData { .. }
                | Cmd::Play { .. }
                | Cmd::PunchIn { .. }
                | Cmd::Stop
                | Cmd::Silence
                | Cmd::Flags { .. }
                | Cmd::Preview(_)
                | Cmd::LoopPreview(..)
                | Cmd::PatPlay { .. }
                | Cmd::Audition { .. }
                | Cmd::MidiNote { .. }
                | Cmd::MidiCc { .. }
                | Cmd::CcReset
                | Cmd::SynthPatch { .. }
                | Cmd::SynthAdd(_)
                | Cmd::SynthRemove(_)
                | Cmd::PlugAdd(_)
                | Cmd::PlugRemove(_)
                | Cmd::PlugData { .. }
                | Cmd::PlugInput { .. }
                | Cmd::ResParams { .. }
                | Cmd::Launch { .. }
                | Cmd::LaunchScene { .. }
                | Cmd::StopTrack { .. }
                | Cmd::StopAll
                | Cmd::BackToArrangement
        ) {
            if self.reference.is_some() {
                self.shared.clear_reference();
            }
        }
        {
            match cmd {
                Cmd::ReferenceMonitor(m) => {
                    if let Some(old) = self.reference.take() {
                        self.trash(Garbage::ReferenceMonitor(old));
                    }
                    if self.playing
                        && !self.rec
                        && !self.monitor
                        && !self.metro
                        && self.preview.is_none()
                        && self.preview_tail.is_none()
                        && m.epoch == self.shared.reference_epoch()
                    {
                        self.shared.reference_target.store(1, Release);
                        self.shared.reference_mode.store(1, Release);
                        self.reference = Some(m);
                    } else {
                        if m.epoch == self.shared.reference_epoch() {
                            self.shared.clear_reference();
                        }
                        self.trash(Garbage::ReferenceMonitor(m));
                    }
                }
                Cmd::Graph(mut g) => {
                    // carry running processors (and their tails) over by effect id
                    for ins in g.inserts.iter_mut() {
                        // silence bookkeeping follows the processors that are carried over;
                        // an insert made only of fresh processors starts settled
                        let (mut carried, mut quiet, mut parked) = (false, usize::MAX, true);
                        for slot in ins.fx.iter_mut() {
                            let found = self.graph.inserts.iter_mut().find_map(|i| {
                                let st = (i.quiet, i.parked);
                                i.fx.iter_mut().find(|s| s.id == slot.id).map(|s| (st, s))
                            });
                            let mut found_rack = None;
                            if let Some((st, old)) = found {
                                let mut took = slot.rack.is_some() && old.rack.is_some();
                                if slot.fresh {
                                    // a reloaded instance: the old processor goes with the old graph
                                } else if slot.proc.is_none() {
                                    // "take the running processor with this id" — but a kind
                                    // change under the same id is a different effect: the fresh
                                    // one must play (a carried Comp would process a Fet slot)
                                    if old.kind == slot.kind {
                                        slot.proc = old.proc.take();
                                        slot.fade = old.fade;
                                        slot.dly_fade = if slot.bypass { old.dly_fade } else { 1.0 };
                                        took = true;
                                    }
                                } else if old.kind == slot.kind && old.proc.is_some() {
                                    // a same-kind rebuild (a bypass flip, new params) keeps the
                                    // running processor: its tail must not die at the swap. The
                                    // fresh one now sits in `old`, freed off-thread with the old
                                    // graph (trashed below). A different kind (comp ↔ FET) keeps
                                    // the fresh one.
                                    std::mem::swap(&mut slot.proc, &mut old.proc);
                                    slot.fade = old.fade;
                                    slot.dly_fade = if slot.bypass { old.dly_fade } else { 1.0 };
                                    took = true;
                                }
                                if old.dly_l.len() == slot.dly_l.len() {
                                    std::mem::swap(&mut slot.dly_l, &mut old.dly_l);
                                    std::mem::swap(&mut slot.dly_r, &mut old.dly_r);
                                    slot.dly_w = old.dly_w;
                                    took = took || !slot.dly_l.is_empty();
                                } else if slot.bypass
                                    && (slot.fade > 0.0 || slot.dly_fade > 0.0)
                                    && slot.dly_l.is_empty()
                                    && !old.dly_l.is_empty()
                                {
                                    // a bypass ramp-out (or its release) with the wet still carried
                                    // on: it stays late by the plugin's latency, so the dry path must
                                    // stay delayed with it until the handoff is done — the rebuilt
                                    // slot says 0 (a bypassed effect delays nothing once it is over)
                                    std::mem::swap(&mut slot.dly_l, &mut old.dly_l);
                                    std::mem::swap(&mut slot.dly_r, &mut old.dly_r);
                                    slot.dly_w = old.dly_w;
                                    took = true;
                                }
                                if took {
                                    carried = true;
                                    quiet = quiet.min(st.0);
                                    parked &= st.1;
                                }
                                found_rack = old.rack.as_mut();
                            }
                            if let Some((new, old)) = slot.rack.as_mut().zip(found_rack) {
                                new.carry(old);
                            }
                            if let (Some(p), Some(pb)) = (slot.proc.as_mut(), slot.params.as_ref()) {
                                p.set_params(pb);
                            }
                        }
                        // the audio in flight in the PDC line goes on playing: rebuilding the graph
                        // (an effect added or bypassed anywhere) must not drop up to the whole
                        // compensation delay (seconds with a long look-ahead Rider) on every insert
                        let mut pdc_carried = false;
                        let running = self.playing || self.pat_play.is_some();
                        ins.own.carry(self.graph.inserts.iter_mut().find(|i| i.id == ins.id).map(|i| &mut i.own), running);
                        // stopped, a new line starts out of the path (see `InsertRt::pdc_on`)
                        ins.pdc_on = self.playing || self.pat_play.is_some() || self.instant.is_none();
                        if let Some(old) = self.graph.inserts.iter_mut().find(|i| i.id == ins.id) {
                            ins.g_cur = old.g_cur;
                            // the EQ's filters and crossfade go on where they were (the new settings glide in)
                            ins.eq.carry(&old.eq);
                            pdc_carried = carry_pdc(ins, old);
                            // a send that stays keeps its level ramp and what is in flight in its delay
                            for s in ins.sends.iter_mut() {
                                if let Some(o) = old.sends.iter_mut().find(|o| o.to_id == s.to_id) {
                                    s.g_cur = o.g_cur;
                                    s.dly.0.carry(&mut o.dly.0);
                                    s.dly.1.carry(&mut o.dly.1);
                                }
                            }
                            ins.in_dly.0.carry(&mut old.in_dly.0);
                            ins.in_dly.1.carry(&mut old.in_dly.1);
                        }
                        (ins.quiet, ins.parked) = if carried { (quiet, parked) } else { (usize::MAX / 2, true) };
                        // a parked chain is idle once its PDC line has played out (at once if it is empty)
                        ins.idle_at = if pdc_carried { ins.quiet.saturating_add(ins.pdc_l.len()) } else { 0 };
                    }
                    let running = self.playing || self.pat_play.is_some();
                    for e in g.late.iter_mut() {
                        e.line.carry(self.graph.late.iter_mut().find(|o| o.chan == e.chan).map(|o| &mut o.line), running);
                    }
                    g.click.carry(&mut self.graph.click);
                    mark_unfed(&mut g.inserts, &self.timeline.unfed);
                    let old = std::mem::replace(&mut self.graph, g);
                    self.trash(Garbage::Graph(old));
                }
                Cmd::Timeline(mut t) => {
                    self.voices.remap(&t.chans);
                    carry_automated(&mut t, &self.timeline);
                    carry_swaps(&mut t, &mut self.timeline, (SWAP_XFADE_S * f64::from(self.sr)) as u32);
                    let gone = carry_launch(&t, &self.timeline, &mut self.launch);
                    self.launch_q = t.quantize;
                    self.retain_cc_state(&t);
                    carry_cc_sent(&t, &self.timeline, &mut self.cc_sent, &mut self.cc_tmp);
                    mark_unfed(&mut self.graph.inserts, &t.unfed);
                    let old = std::mem::replace(&mut self.timeline, t);
                    match gone {
                        // a playing audio slot that is gone fades out from the old timeline
                        Some((slot, start, end)) if self.playing => {
                            if let Some(f) = self.fading.take() {
                                self.trash(Garbage::Timeline(f.tl));
                            }
                            self.fading = Some(SlotFade { tl: old, slot, start, end, until: f64::NAN });
                        }
                        _ => self.trash(Garbage::Timeline(old)),
                    }
                    // a new tempo map reads the frames counted so far differently: count afresh
                    self.last_beat = f64::NAN;
                }
                Cmd::Mix(m) => {
                    for (id, gain, pan, width, on, eq) in m.inserts.iter().copied() {
                        if let Some(i) = self.graph.inserts.iter_mut().find(|i| i.id == id) {
                            i.gain = gain;
                            i.pan = pan;
                            i.width = width;
                            i.on = on;
                            i.eq.set(eq);
                        }
                    }
                    for &(from, to, gain) in &m.sends {
                        if let Some(s) =
                            self.graph.inserts.iter_mut().find(|i| i.id == from).and_then(|i| i.sends.iter_mut().find(|s| s.to_id == to))
                        {
                            s.gain = gain;
                        }
                    }
                    for (t, &(gain, on)) in self.graph.tracks.iter_mut().zip(m.tracks.iter()) {
                        t.gain = gain;
                        t.on = on;
                    }
                    self.graph.monitor_track = m.monitor_track;
                    self.graph.live = m.live;
                    if m.chans.len() == self.timeline.chans.len() {
                        for (c, &(gain, pan, on)) in self.timeline.chans.iter_mut().zip(m.chans.iter()) {
                            c.gain = gain;
                            c.pan = pan;
                            c.on = on;
                        }
                    }
                    self.trash(Garbage::Mix(m));
                }
                Cmd::Params { fx, params, mix } => {
                    if let Some(s) = self.graph.inserts.iter_mut().flat_map(|i| i.fx.iter_mut()).find(|s| s.id == fx) {
                        s.mix = mix;
                        if let Some(params) = params {
                            s.params = Some(params);
                            if let Some(r) = s.rack.as_mut() {
                                r.set(&params);
                            }
                            if let Some(p) = s.proc.as_mut() {
                                p.set_params(&params);
                            }
                        }
                    }
                }
                Cmd::FxData { fx, data } => {
                    let back = match self
                        .graph
                        .inserts
                        .iter_mut()
                        .flat_map(|i| i.fx.iter_mut())
                        .find(|s| s.id == fx)
                        .and_then(|s| s.proc.as_mut())
                    {
                        Some(p) => p.swap_data(data),
                        None => Some(data),
                    };
                    if let Some(old) = back {
                        self.trash(Garbage::FxData(old));
                    }
                }
                Cmd::Play { from, count_in, rec, rec_loop } => {
                    self.stop_transport_preview();
                    self.rec_drain = 0;
                    // a stop flush still waiting on a full ring goes out BEFORE the new
                    // start, so the slave hears release-then-start in that order
                    self.mout_retry_flush();
                    self.voices.clear();
                    self.synths.stop_all();
                    self.plugs.stop_all();
                    self.live.voices_gone();
                    // the song and the pattern preview are exclusive (FL's SONG / PAT)
                    self.set_pat_play(None);
                    // a jump while playing: Session clips go on in their loop (their beats move
                    // with the playhead); a start launches what comes with it at once
                    let (was, old_beat) = (self.playing, self.beat);
                    self.beat = from - count_in;
                    if was {
                        self.session_shift(self.beat - old_beat);
                    } else {
                        self.session_now = true;
                    }
                    self.count_end = if count_in > 0.0 { from } else { f64::NEG_INFINITY };
                    self.run_start = self.beat;
                    self.wrapped = None;
                    // the slave hears the transport start at the downbeat (see the clock in
                    // the block walk), not while a count-in is still running
                    self.clock_from = from;
                    self.clock_started = false;
                    self.rec = rec;
                    self.rec_loop = rec && rec_loop;
                    self.rec_start = from;
                    if rec {
                        self.shared.set_rec_start(from);
                    }
                    self.playing = true;
                    // the automation grid counts from the downbeat, not from a count-in's start
                    // (a bar of count-in is rarely a whole number of grid steps)
                    let ci = if count_in > 0.0 {
                        (self.timeline.tempo.seconds_between(self.beat, from) * f64::from(self.sr) - crate::clipmix::EDGE_EPS)
                            .ceil()
                            .max(0.0) as usize
                    } else {
                        0
                    };
                    self.grid_phase = (AUTO_GRID - ci % AUTO_GRID) % AUTO_GRID;
                    self.shared.playing.store(true, Relaxed);
                    self.shared.stopped_at_end.store(false, Relaxed);
                    // automated targets start at their value here, without gliding from
                    // whatever the last pass (or the static value) left them at — the
                    // envelope is authoritative from the first block (a landed knob holds
                    // its parameter only while STOPPED, and is audible there through
                    // auditions and the typing piano)
                    self.settle_automation();
                    // controller lanes: the instruments start where the song is (the value of
                    // the last lane before this point), not where the last pass left them
                    self.chase_ccs(from, 0);
                    self.jump();
                }
                Cmd::EndTake { stop, fallback_skip, pdc } => self.end_take(stop, fallback_skip, pdc),
                Cmd::RecLanes(l) => self.rec_lanes = l,
                Cmd::InProbe(src) => self.in_probe = Some((src, 0)),
                Cmd::RecSource(src) => {
                    self.rec_src = src;
                    self.rec_tap = RecTap::default();
                    self.rec_drain = 0;
                }
                Cmd::LoopTo(from) => {
                    if self.playing {
                        self.session_shift(from - self.beat);
                        self.chase_ccs(from, 0);
                    }
                    self.beat = from;
                }
                Cmd::PunchIn { rec_loop } => {
                    if self.playing {
                        self.rec = true;
                        self.rec_loop = rec_loop;
                        self.rec_start = self.beat;
                        self.rec_drain = 0;
                        self.shared.set_rec_start(self.beat);
                    }
                }
                Cmd::Stop => {
                    self.stop_transport_preview();
                    self.stop_and_release_keys();
                }
                Cmd::Silence => self.silence(),
                Cmd::Flags { metro, monitor, balance } => {
                    self.metro = metro;
                    self.monitor = monitor;
                    self.balance = balance;
                }
                Cmd::Watch { ids, n } => {
                    self.watch = ids;
                    self.watch_n = n as usize;
                }
                Cmd::Preview(p) => self.replace_preview(p),
                Cmd::StopChordPreview(token) => {
                    if self.preview.as_ref().and_then(|p| p.chord_mix.as_ref()).and_then(|m| m.token) == Some(token) {
                        self.replace_preview(None);
                    }
                }
                Cmd::LoopPreview(mut p, beats, anchor) => {
                    if self.loop_preview.is_some() && anchor.is_none() {
                        if let Some(old) = self.preview.as_mut() {
                            match (&mut old.chord_mix, &mut p.chord_mix) {
                                (Some(active), Some(next)) if active.parts_id == next.parts_id && active.token == next.token => {
                                    active.audition_id = next.audition_id;
                                    self.shared.set_chord_preview(active.audition_id, (old.pos / old.audio.sr as f64) as f32);
                                    if active.target != next.target {
                                        active.target = next.target;
                                        active.remaining = (self.sr * 0.005).round().max(1.0) as usize;
                                    }
                                    self.trash(Garbage::Preview(p));
                                    return;
                                }
                                (Some(active), Some(next)) if active.span == next.span && active.token == next.token => {
                                    p.pos = (old.pos / old.audio.sr as f64 * p.audio.sr as f64).rem_euclid(p.end);
                                    next.levels = [0.0; 2];
                                    next.remaining = (self.sr * 0.005).round().max(1.0) as usize;
                                }
                                (None, None) => p.pos = (old.pos / old.end) * p.end,
                                _ => {}
                            }
                        }
                    }
                    self.replace_preview(Some(p));
                    self.loop_preview = Some((beats, anchor));
                }
                Cmd::Audition { chan, key, vel, len, pattern } => {
                    if let Some(r) = self.rack_at(chan) {
                        let v = crate::chanfunc::voice(&self.timeline.chans[r].func, key, vel);
                        for &(key, vel) in v.as_slice() {
                            for k in 0..self.timeline.chans[r].rack.len() {
                                let x = &self.timeline.chans[r].rack[k];
                                if let Some(key) = x.chain.plays(x.mode, key, vel, x.root) {
                                    let chan = x.chain.chan;
                                    self.apply(Cmd::Audition { chan, key, vel, len, pattern });
                                }
                            }
                        }
                        return;
                    }
                    let tl = &*self.timeline;
                    // a frozen channel's instrument is off: its sound is the consolidated clip
                    if let Some(i) = tl.chans.iter().position(|c| c.id == chan && !c.frozen) {
                        let ch = &tl.chans[i];
                        // the channel plays OUT: a short blip over MIDI (held sounds audition
                        // as a 0.35 s note, like the local one)
                        if let Some(och) = ch.midi_out {
                            for &(key, vel) in crate::chanfunc::voice(&ch.func, key, vel).as_slice() {
                                let v = (vel * 127.0).round().clamp(1.0, 127.0) as u8;
                                if self.mout_offs.len() < MOUT_OFFS_MAX
                                    && mout(
                                        &mut self.midi_out_tx,
                                        self.block_t0,
                                        self.sr,
                                        0,
                                        chan,
                                        crate::midi::MidiOutEv::note_on(och, key, v),
                                    )
                                {
                                    self.mout_offs.push((
                                        self.abs_frames + (len * self.sr) as u64,
                                        chan,
                                        crate::midi::MidiOutEv::note_off(och, key),
                                    ));
                                }
                            }
                            return;
                        }
                        let home = pattern.and_then(|id| tl.pats.iter().find(|p| p.id == id)).and_then(|p| p.home);
                        // over a pattern loop it sounds like the loop: no playlist track's insert
                        let ins = if self.pat_play.is_some() { ch.insert.unwrap_or(0) } else { ch.insert.or(home).unwrap_or(ch.home) };
                        if crate::chanfunc::follows(&ch.func) {
                            let bps = self.live_bps();
                            let mut o = crate::chanfunc::Out {
                                voices: &mut self.voices,
                                synths: &mut self.synths,
                                plugs: &mut self.plugs,
                                sr: self.sr,
                            };
                            if self.live.key_down(&mut o, &tl.chans, i, Dest::Insert(ins), key, vel, Some(len), 0, bps) {
                                return;
                            }
                        }
                        play(
                            &mut self.voices,
                            &mut self.synths,
                            &mut self.plugs,
                            ch,
                            i,
                            Dest::Insert(ins),
                            0,
                            NoteEnd::Release(len),
                            key,
                            vel,
                            1.0,
                            0.0,
                            0.0,
                            0,
                            self.sr,
                        );
                    }
                }
                Cmd::MidiNote { chan, key, vel, on, ins, mch } => {
                    if let Some(r) = self.rack_at(chan) {
                        // the rack's own Scale and Chord, then its chains; a key-up ends what its
                        // key-down started, whatever they became since
                        let notes = if on {
                            if self.live.holds(chan, key) {
                                self.apply(Cmd::MidiNote { chan, key, vel, on: false, ins, mch });
                            }
                            self.live.hold(chan, &self.timeline.chans[r].func, key, vel)
                        } else {
                            self.live.let_go(chan, key)
                        };
                        for &(key, vel) in notes.as_slice() {
                            for k in 0..self.timeline.chans[r].rack.len() {
                                let x = &self.timeline.chans[r].rack[k];
                                // a key-up carries no velocity: it reaches every chain of its key
                                let v = if on { vel } else { x.chain.vel_lo };
                                if let Some(key) = x.chain.plays(x.mode, key, v, x.root) {
                                    let chan = x.chain.chan;
                                    self.apply(Cmd::MidiNote { chan, key, vel, on, ins, mch });
                                }
                            }
                        }
                        return;
                    }
                    let tl = &*self.timeline;
                    if on {
                        if let Some(i) = tl.chans.iter().position(|c| c.id == chan && !c.frozen) {
                            let ch = &tl.chans[i];
                            // the channel plays OUT: the key leaves as MIDI instead of a voice
                            if let Some(och) = ch.midi_out {
                                if self.live.holds(chan, key) {
                                    for &(key, _) in self.live.let_go(chan, key).as_slice() {
                                        let off = crate::midi::MidiOutEv::note_off(och, key);
                                        mout(&mut self.midi_out_tx, self.block_t0, self.sr, 0, chan, off);
                                    }
                                }
                                for &(key, vel) in self.live.hold(chan, &ch.func, key, vel).as_slice() {
                                    let v = (vel * 127.0).round().clamp(1.0, 127.0) as u8;
                                    let ev = crate::midi::MidiOutEv::note_on(och, key, v);
                                    mout(&mut self.midi_out_tx, self.block_t0, self.sr, 0, chan, ev);
                                }
                                return;
                            }
                            // never through an unrelated armed track: a vocal chain (compressor, pitch
                            // correction) mangles chords that sound right in the piano roll
                            let ins = if self.pat_play.is_some() {
                                ch.insert.unwrap_or(0)
                            } else {
                                ch.insert.or(ch.heard).or(ins).unwrap_or(ch.home)
                            };
                            if crate::chanfunc::follows(&ch.func) {
                                let bps = self.live_bps();
                                let mut o = crate::chanfunc::Out {
                                    voices: &mut self.voices,
                                    synths: &mut self.synths,
                                    plugs: &mut self.plugs,
                                    sr: self.sr,
                                };
                                if self.live.key_down(&mut o, &tl.chans, i, Dest::Insert(ins), key, vel, None, mch, bps) {
                                    return;
                                }
                            }
                            if !crate::chanfunc::in_range(&ch.func, key) {
                                return;
                            }
                            self.voices.taps.push(Dest::Insert(ins), 0, key, vel);
                            if ch.kind == VoiceKind::Synth {
                                if let Some(s) = self.synths.get(chan) {
                                    s.key_down(key, vel, Dest::Insert(ins));
                                }
                            } else if ch.kind == VoiceKind::Plugin {
                                if let Some(s) = self.plugs.get(chan) {
                                    s.key_down_on(key, vel, Dest::Insert(ins), mch);
                                }
                            } else {
                                self.voices.note_on(ch, i, Dest::Insert(ins), key, vel);
                            }
                        }
                    } else {
                        // a routed channel's key-up leaves as MIDI (no local voice to release)
                        if let Some(ch) = tl.chans.iter().find(|c| c.id == chan) {
                            if let Some(och) = ch.midi_out {
                                for &(key, _) in self.live.let_go(chan, key).as_slice() {
                                    let off = crate::midi::MidiOutEv::note_off(och, key);
                                    mout(&mut self.midi_out_tx, self.block_t0, self.sr, 0, chan, off);
                                }
                                return;
                            }
                            // the key's end, where its note-on went, for effects following held notes
                            let to = if self.pat_play.is_some() {
                                ch.insert.unwrap_or(0)
                            } else {
                                ch.insert.or(ch.heard).or(ins).unwrap_or(ch.home)
                            };
                            if !self.live.owns(chan) {
                                self.voices.taps.push_off(Dest::Insert(to), 0, key);
                            }
                        }
                        if self.live.owns(chan) {
                            let mut o = crate::chanfunc::Out {
                                voices: &mut self.voices,
                                synths: &mut self.synths,
                                plugs: &mut self.plugs,
                                sr: self.sr,
                            };
                            self.live.key_up(&mut o, &tl.chans, chan, key);
                        } else {
                            self.voices.note_off(&tl.chans, chan, key);
                            self.synths.key_up(chan, key);
                            self.plugs.key_up(chan, key);
                        }
                    }
                }
                Cmd::MidiSustain(down) => {
                    self.voices.set_cc(64, if down { 1.0 } else { 0.0 });
                    self.voices.sustain(&self.timeline.chans, down);
                    self.synths.sustain(down);
                    self.plugs.sustain(down);
                }
                Cmd::MidiBend(st) => {
                    self.voices.set_bend(st);
                    self.synths.set_bend(st);
                    self.plugs.set_bend(st);
                }
                Cmd::MidiOff => self.release_keys(),
                Cmd::MidiMod(v) => {
                    self.voices.set_cc(1, v);
                    self.synths.set_wheel(v);
                    self.plugs.set_wheel(v);
                    self.fx_midi(Some(1), v);
                }
                Cmd::MidiPressure(v) => self.fx_midi(None, v),
                Cmd::MidiExpr { ch, kind, value } => self.plugs.channel_expr(ch, kind, value),
                Cmd::MidiCc { cc, val } => {
                    // a learned CC moves its parameter; any other reaches the instruments (a
                    // Chop Multi's or a Keys channel's `*_onccN` zones, a plugin's own CC map)
                    if self.timeline.ccs.iter().any(|m| m.binding.cc == cc && m.target.is_some()) {
                        self.cc_event(cc, val);
                    } else {
                        let v = val.min(127) as f32 / 127.0;
                        self.voices.set_cc(cc, v);
                        self.plugs.set_cc(cc, v);
                        self.fx_midi(Some(cc), v);
                    }
                }
                Cmd::CcArm { cc, anchor } => self.cc_arms[cc as usize] = Some(anchor),
                Cmd::CcManual { cc, value } => {
                    let st = &mut self.cc_state[cc as usize];
                    st.glide = value;
                    // Keep the controller's last physical position so its next movement
                    // can pick up immediately if it actually crosses the manual value.
                    st.target = value;
                    st.picked = false;
                    st.active = false;
                    st.inert = false;
                    st.written = f32::NAN;
                    self.cc_arms[cc as usize] = None;
                }
                Cmd::CcReset => {
                    // nothing of the replaced project's pickups survives it — not a glide
                    // still writing its value, not a pending anchor: every binding of the
                    // new project waits for its own anchor (inert, even one it holds
                    // unchanged) until the load path arms it
                    for st in self.cc_state.iter_mut() {
                        rearm(st);
                    }
                    self.cc_arms.fill(None);
                    // what lands from now on belongs to the new project
                    self.shared.cc_epoch.fetch_add(1, Relaxed);
                }
                Cmd::PlugAdd(s) => {
                    if let Some(old) = self.plugs.add(s) {
                        self.trash(Garbage::Plug(old));
                    }
                }
                Cmd::Launch { clip } => {
                    // a launch while stopped comes after the Play that starts it (`Engine::session_launch`)
                    if let (true, Some(si)) = (self.playing, self.timeline.slot_index(clip)) {
                        let at = self.launch_at();
                        self.queue_slot(si, at);
                    }
                }
                Cmd::LaunchScene { scene } => {
                    if self.playing {
                        let at = self.launch_at();
                        let mut hit = [false; crate::model::SESSION_TRACKS_MAX];
                        for si in 0..self.timeline.slots.len() {
                            let sl = &self.timeline.slots[si];
                            if sl.scene == scene {
                                hit[sl.track] = true;
                                self.queue_slot(si as u32, at);
                            }
                        }
                        for (k, h) in hit.iter().enumerate() {
                            if !h {
                                self.queue_stop(k, at);
                            }
                        }
                    }
                }
                Cmd::StopTrack { track } => {
                    if self.playing {
                        let at = self.launch_at();
                        self.queue_stop(track as usize, at);
                    }
                }
                Cmd::StopAll => {
                    if self.playing {
                        let at = self.launch_at();
                        for k in 0..self.launch.len() {
                            self.queue_stop(k, at);
                        }
                    }
                }
                Cmd::BackToArrangement => self.back_to_arrangement(),
                Cmd::LaunchQuantize(q) => self.launch_q = q,
                Cmd::PlugRemove(id) => {
                    if let Some(old) = self.plugs.remove(id) {
                        self.trash(Garbage::Plug(old));
                    }
                }
                Cmd::PlugData { chan, data } => {
                    if let Some(old) = self.plugs.swap_data(chan, data) {
                        self.trash(Garbage::FxData(old));
                    }
                }
                Cmd::PlugInput { chan, insert } => {
                    if let Some(p) = self.plugs.get(chan) {
                        p.input = insert;
                    }
                }
                Cmd::SynthAdd(s) => {
                    if let Some(old) = self.synths.add(s) {
                        self.trash(Garbage::Synth(old));
                    }
                }
                Cmd::SynthPatch { chan, patch } => {
                    if let Some(s) = self.synths.get(chan) {
                        s.set_patch(&patch);
                    }
                    self.trash(Garbage::Patch(patch));
                }
                Cmd::SynthRemove(id) => {
                    if let Some(old) = self.synths.remove(id) {
                        self.trash(Garbage::Synth(old));
                    }
                }
                Cmd::ResFx(fx) => {
                    let old = self.voices.replace_res_fx(fx);
                    self.trash(Garbage::ResFx(old));
                }
                Cmd::ResParams { chan, params } => {
                    if let Some(c) = self.timeline.chans.iter_mut().find(|c| c.id == chan) {
                        c.res = params;
                    }
                }
                Cmd::PatPlay { id, from, range, gen, count_in, grow } => {
                    if id.is_some() && self.playing {
                        self.stop(false);
                    }
                    // the pattern loop's own transport change: its clock and held notes
                    // must go (a pat→pat jump and pat→none leave `playing` false, where
                    // stop() would not flush)
                    if self.pat_play.is_some() && !self.playing {
                        self.mout_stop_flush();
                    }
                    // the loop stops (Space in PAT mode): every held key is let go, as on Stop
                    if id.is_none() && self.pat_play.is_some() {
                        self.release_keys();
                    }
                    if id.is_some() && self.pat_play == id {
                        // a jump inside a playing loop: what sounds now must not ring on
                        self.voices.clear();
                        self.synths.stop_all();
                        self.plugs.stop_all();
                        self.live.voices_gone();
                    }
                    self.set_pat_play(id);
                    self.pat_range = range;
                    self.pat_grow = id.is_some() && grow;
                    let count = if id.is_some() && count_in.is_finite() && count_in > 0.0 { count_in } else { 0.0 };
                    self.pat_count = count;
                    self.pat_count_len = count;
                    self.shared.pat_count.store(count.to_bits(), Relaxed);
                    if id.is_some() {
                        self.stop_transport_preview();
                        // the loop's controller lanes send their value at its first block
                        let n = self.timeline.cc_slots.len().min(self.cc_sent.len());
                        self.cc_sent[..n].fill(f32::NAN);
                        self.pat_beat = if from.is_finite() { from.max(0.0) } else { 0.0 };
                        self.shared.pat_beat.store(self.pat_beat.to_bits(), Relaxed);
                        // the pattern loop starts its own clock (a jump inside re-sends it)
                        self.clock_started = false;
                        self.jump();
                    }
                    // last, and Release: a reader that sees this generation also sees the
                    // new loop's position, never the previous loop's beat under the new name
                    self.shared.pat_gen.store(gen, Release);
                }
                Cmd::PatRange(range, gen, grow) => {
                    self.pat_range = range;
                    self.pat_grow = self.pat_play.is_some() && grow;
                    // a position outside the new range moves to its start now (as the next
                    // block would), so the beat published with the generation is in range
                    let len = self.pat_play.and_then(|pid| self.timeline.pats.iter().find(|p| p.id == pid)).map(|p| p.len);
                    if let Some(len) = len.filter(|l| *l > 0.0) {
                        let (la, lb) = pat_span(range, len, self.pat_grow);
                        if !(la..lb).contains(&self.pat_beat) {
                            self.pat_beat = la;
                            self.shared.pat_beat.store(self.pat_beat.to_bits(), Relaxed);
                        }
                    }
                    self.shared.pat_gen.store(gen, Release);
                }
                Cmd::PatGrow(grow, gen) => {
                    self.pat_grow = self.pat_play.is_some() && grow;
                    self.shared.pat_gen.store(gen, Release);
                }
            }
        }
    }

    // ---------------------------------------------------------- Session view (StinStudio)

    /// The song beat a launch, stop or Back to Arrangement drained now takes effect at: the
    /// next quantize point at or after the playhead (at once on the transport's first
    /// segment, or with quantize off). A point at or past the wrap is the wrap itself, which
    /// [`Self::session_shift`] turns into the wrap target.
    fn launch_at(&self) -> f64 {
        use crate::model::LaunchQuantize as Q;
        let beat = self.beat;
        if self.session_now {
            return beat;
        }
        let sig = &self.timeline.sig;
        let at = match self.launch_q {
            Q::None => beat,
            Q::Bar => sig.next_bar_start(beat).1,
            Q::TwoBars | Q::FourBars => {
                let m = if self.launch_q == Q::TwoBars { 2.0 } else { 4.0 };
                let (k, _) = sig.next_bar_start(beat);
                sig.beat_at_bar((k / m).ceil() * m)
            }
            q => {
                let step = q.step().unwrap_or(1.0);
                (beat / step - 1e-9).ceil() * step
            }
        };
        at.min(self.wrap_range().1)
    }

    /// Slot `si` starts on its track at `at`: what plays there is cut at `at` (notes scheduled
    /// from now on end there), and so is the arrangement of a track that still follows it.
    fn queue_slot(&mut self, si: u32, at: f64) {
        let Some(k) = self.timeline.slots.get(si as usize).map(|s| s.track) else { return };
        let Some(t) = self.launch.get_mut(k) else { return };
        t.queued = si;
        t.queued_at = at;
        if t.playing != SLOT_NONE {
            t.stop_at = at;
        }
        if t.follows_arrangement || t.back_at.is_finite() {
            t.arr_until = at;
        }
    }

    /// Track `k`'s Session clip stops at `at` (a queued launch is dropped instead). The track
    /// stays as it is: overridden tracks stay silent until Back to Arrangement.
    fn queue_stop(&mut self, k: usize, at: f64) {
        let Some(t) = self.launch.get_mut(k) else { return };
        t.cancel_queued_slot();
        if t.playing != SLOT_NONE {
            t.queued = SLOT_STOP;
            t.queued_at = at;
            t.stop_at = at;
        }
    }

    /// Back to Arrangement: every Session clip stops at the next quantize point and every
    /// overridden track plays its playlist clips from there. Stopped: at once.
    fn back_to_arrangement(&mut self) {
        if !self.playing {
            for t in self.launch.iter_mut() {
                t.follows_arrangement = true;
                t.back_at = f64::INFINITY;
                t.arr_from = f64::NEG_INFINITY;
                t.arr_until = f64::INFINITY;
            }
            self.session_over = 0;
            return;
        }
        let at = self.launch_at();
        for k in 0..self.launch.len() {
            self.queue_stop(k, at);
            let t = &mut self.launch[k];
            if !t.follows_arrangement {
                t.back_at = at;
                t.arr_from = at;
                t.arr_until = f64::INFINITY;
            }
        }
    }

    /// Nothing of the Session can be pending or playing (the per-segment walks are skipped).
    fn session_idle(&self) -> bool {
        self.timeline.slots.is_empty() && self.session_over == 0 && self.fading.is_none()
    }

    /// The transport moved by `d` beats (a wrap, a jump): every Session beat moves with it.
    fn session_shift(&mut self, d: f64) {
        if self.session_idle() {
            return;
        }
        for t in self.launch.iter_mut() {
            t.shift(d);
        }
        if let Some(f) = self.fading.as_mut() {
            f.start += d;
            f.end += d;
            f.until += d;
        }
    }

    /// The transport stopped: every Session clip stops and nothing stays queued; overridden
    /// tracks stay overridden (Ableton), silent until Back to Arrangement.
    fn session_halt(&mut self) {
        for t in self.launch.iter_mut() {
            t.playing = SLOT_NONE;
            t.prev = SLOT_NONE;
            t.queued = SLOT_NONE;
            t.queued_at = f64::INFINITY;
            t.back_at = f64::INFINITY;
            t.stop_at = f64::INFINITY;
            t.arr_from = f64::NEG_INFINITY;
            t.arr_until = if t.follows_arrangement { f64::INFINITY } else { f64::NEG_INFINITY };
        }
        self.session_now = false;
        if let Some(f) = self.fading.take() {
            self.trash(Garbage::Timeline(f.tl));
        }
    }

    /// Applies what is queued before `b1` (the segment about to be scheduled ends there): the
    /// new slot starts at its beat in this very segment, so its first notes and audio land on
    /// their exact frames (`delay_of`), and the slot before it ends there.
    fn session_advance(&mut self, b1: f64) {
        if self.session_idle() {
            return;
        }
        for t in self.launch.iter_mut() {
            if t.back_at < b1 {
                t.back_at = f64::INFINITY;
                if !t.follows_arrangement {
                    t.follows_arrangement = true;
                    self.session_over -= 1;
                }
            }
            if t.queued == SLOT_NONE || t.queued_at >= b1 {
                continue;
            }
            let at = t.queued_at;
            if t.playing != SLOT_NONE {
                t.prev = t.playing;
                t.prev_start = t.pass_start;
                t.prev_end = t.pass_end.min(at);
            }
            t.playing = SLOT_NONE;
            if let Some(slot) = self.timeline.slots.get(t.queued as usize).filter(|_| t.queued != SLOT_STOP) {
                t.playing = t.queued;
                t.pass_start = at;
                t.pass_end = at + slot.loop_len;
                t.stop_at = f64::INFINITY;
                t.since = at;
                t.arr_until = t.arr_until.min(at);
                if t.follows_arrangement {
                    t.follows_arrangement = false;
                    self.session_over += 1;
                }
            }
            t.queued = SLOT_NONE;
            t.queued_at = f64::INFINITY;
        }
    }

    /// Publishes every track's Session state (once per callback).
    fn publish_session(&self) {
        for (k, t) in self.launch.iter().enumerate() {
            let playing = self.timeline.slots.get(t.playing as usize).map(|s| s.id);
            let queued = t.queued != SLOT_NONE || t.back_at.is_finite();
            self.shared.session[k].store(pack_session(playing, queued, t.follows_arrangement), Relaxed);
            self.shared.session_since[k].store(t.since.to_bits(), Relaxed);
        }
    }

    /// Beats per sample of the clock live notes follow now (see [`Self::live_clock`]).
    fn live_bps(&self) -> f64 {
        self.live_clock().bps
    }

    /// The clock live arpeggios and echoes follow: the song position while it plays, the
    /// pattern loop's while that plays (at the base tempo, as it does), else a free-running
    /// count at the base tempo. (beat now, beats per sample, steps locked to its grid)
    fn live_clock(&self) -> crate::chanfunc::LiveClock {
        let sr = f64::from(self.sr);
        let (beat, bpm, grid, wrap) = if self.playing {
            (self.beat, self.timeline.tempo.bpm_at(self.beat), true, Some(self.wrap_range()))
        } else if let Some(id) = self.pat_play {
            let pat = self.timeline.pats.iter().find(|p| p.id == id);
            (self.pat_beat, self.timeline.bpm, true, pat.map(|p| pat_span(self.pat_range, p.len, self.pat_grow)))
        } else {
            (self.free_beat, self.timeline.bpm, false, None)
        };
        crate::chanfunc::LiveClock { beat, bps: bpm / 60.0 / sr, grid, wrap }
    }

    fn set_pat_play(&mut self, id: Option<Id>) {
        self.pat_play = id;
        self.pat_pass = 0;
        self.pat_beat = 0.0;
        self.pat_range = None;
        self.pat_grow = false;
        self.pat_count = 0.0;
        self.pat_count_len = 0.0;
        self.shared.pat_count.store(0f64.to_bits(), Relaxed);
        self.shared.pat_beat.store((if id.is_some() { 0f64 } else { -1f64 }).to_bits(), Relaxed);
    }

    /// The pattern loop preview: schedules the notes of `[pat_beat, +n samples)` and wraps at
    /// the end of the loop range (the whole pattern without one). Notes starting before the
    /// range are not played; one starting inside it plays its full length. A count-in plays
    /// its clicks first (the loop starts inside the block where it ends); a growing pattern
    /// (a recording extending it) plays on past its end.
    fn schedule_pattern(&mut self, n: usize, bps: f64, spb: f64) {
        let Some(pid) = self.pat_play else { return };
        if self.timeline.pats.iter().all(|p| p.id != pid) {
            self.set_pat_play(None);
            return;
        }
        // the count-in: a click on each of its beats (the first accented), nothing of the
        // pattern until it is over; `skip` = the samples of this block it still takes
        let mut skip = 0u32;
        if self.pat_count > 0.0 {
            let total = self.pat_count_len;
            let (e0, e1) = (total - self.pat_count, total - self.pat_count + n as f64 * bps);
            let mut k = (e0 - 1e-9).ceil().max(0.0);
            while k < e1 && k < total - 1e-9 {
                self.voices.click(k < 0.5, ((k - e0) / bps).max(0.0) as u32, self.shared.metronome_sound());
                k += 1.0;
            }
            if e1 < total {
                self.pat_count = total - e1;
                self.shared.pat_count.store(self.pat_count.to_bits(), Relaxed);
                return;
            }
            skip = (((total - e0) / bps).ceil() as u32).min(n as u32);
            self.pat_count = 0.0;
            self.shared.pat_count.store(0f64.to_bits(), Relaxed);
        }
        let n = n - skip as usize;
        let tl = &*self.timeline;
        let Some(pat) = tl.pats.iter().find(|p| p.id == pid) else { return };
        if pat.len <= 0.0 || n == 0 {
            return;
        }
        let (la, lb) = pat_span(self.pat_range, pat.len, self.pat_grow);
        let span = lb - la;
        // a growing pattern that reached the end of the song stops there: wrapping would put
        // the take's next notes at its start
        if self.pat_grow && self.pat_beat >= lb {
            return;
        }
        if !(la..lb).contains(&self.pat_beat) {
            self.pat_beat = la;
        }
        // positions in the loop, from its start
        let b0 = self.pat_beat - la;
        let b1 = if self.pat_grow { (b0 + n as f64 * bps).min(span) } else { b0 + n as f64 * bps };
        let (r0, r1) = ((b0 / span).floor() as i64, (b1 / span).floor() as i64);
        // echo repeats of the passes before this one (never of a pass before the first)
        let r_echo = ((b0 - pat.tail) / span).floor() as i64;
        let first = -self.pat_pass;
        // the controller lanes first (a note starting with a move hears it), each pass's
        // window of the loop range
        if !pat.ccs.is_empty() {
            let mut sink = CcSink {
                voices: &mut self.voices,
                synths: &mut self.synths,
                plugs: &mut self.plugs,
                midi_out_tx: &mut self.midi_out_tx,
                block_t0: self.block_t0,
                sr: self.sr,
                preroll: self.preroll,
            };
            for r in r0..=r1 {
                let off = r as f64 * span - la; // pattern beat `p` is at loop position `off + p`
                let (p0, p1) = ((b0 - off).max(la), (b1 - off).min(lb));
                for l in &pat.ccs {
                    let (Some(ch), Some(sent)) = (tl.chans.get(l.chan), self.cc_sent.get_mut(l.slot)) else { continue };
                    lane_moves(l, p0, p1, sent, ch.midi_out.is_some(), |t, v| {
                        sink.send(ch, skip + ((off + t - b0) / bps).max(0.0) as u32, l.cc, v)
                    });
                }
            }
        }
        // slide notes after the notes they bend (a slide moves what has started by then)
        for slides in [false, true] {
            for r in r_echo.min(r0).max(first)..=r1 {
                for nt in pat.notes.iter().filter(|nt| nt.slide == slides) {
                    // a note plays in the loop when its source is inside the range
                    if nt.origin < la || nt.origin >= lb {
                        continue;
                    }
                    let nb = r as f64 * span + nt.beat - la;
                    if nb < b0 || nb >= b1 {
                        continue;
                    }
                    let Some(ch) = tl.chans.get(nt.chan) else { continue };
                    if !ch.on {
                        continue;
                    }
                    // PAT mode plays the pattern itself, not its place in the song: a channel without
                    // an insert of its own goes to the master, not through the insert (and effects) of
                    // the playlist track its clip is on
                    let ins = ch.insert.unwrap_or(0);
                    let delay = skip + ((nb - b0) / bps) as u32;
                    // the channel plays OUT: note-on now, note-off at the end of its notated
                    // length, no local voice
                    if let Some(och) = ch.midi_out {
                        if self.preroll == 0 {
                            let vel = (nt.vel * 127.0).round().clamp(1.0, 127.0) as u8;
                            if self.mout_offs.len() < MOUT_OFFS_MAX
                                && mout(
                                    &mut self.midi_out_tx,
                                    self.block_t0,
                                    self.sr,
                                    delay,
                                    ch.id,
                                    crate::midi::MidiOutEv::note_on(och, nt.key, vel),
                                )
                            {
                                self.mout_offs.push((
                                    self.abs_frames + delay as u64 + ((nt.len * spb) * f64::from(self.sr)) as u64,
                                    ch.id,
                                    crate::midi::MidiOutEv::note_off(och, nt.key),
                                ));
                            }
                        }
                        continue;
                    }
                    if slides {
                        let len = if nt.glide > 0.0 { nt.glide * self.sr } else { (nt.len * spb) as f32 * self.sr };
                        slide(&mut self.voices, &mut self.synths, ch, delay, nt.key, len);
                        continue;
                    }
                    play(
                        &mut self.voices,
                        &mut self.synths,
                        &mut self.plugs,
                        ch,
                        nt.chan,
                        Dest::Insert(ins),
                        delay,
                        nt.end((nt.len * spb) as f32),
                        nt.key,
                        nt.vel,
                        1.0,
                        nt.pan,
                        nt.fine,
                        nt.mch,
                        self.sr,
                    );
                }
            }
        }
        // MIDI clock in PAT mode too: the transport start (a pattern loop always begins at
        // its start), then pulses on the looped pattern phase
        if !self.clock_started && self.mout_flush_pending.is_none() {
            self.clock_started = mout(&mut self.midi_out_tx, self.block_t0, self.sr, skip, crate::midi::MIDI_OUT_ALL, [0xFA, 0, 0]);
        }
        if self.clock_started {
            let mut k = (b0 * crate::midi::CLOCK_PPQ).ceil();
            while k / crate::midi::CLOCK_PPQ < b1 {
                let at = skip + (((k / crate::midi::CLOCK_PPQ) - b0) / bps) as u32;
                mout(&mut self.midi_out_tx, self.block_t0, self.sr, at, crate::midi::MIDI_OUT_ALL, [0xF8, 0, 0]);
                k += 1.0;
            }
        }
        // the metronome counts the pattern's beats (accent on each of its bars — `pat.bar`,
        // which may land off the beat: 7/8's second bar starts at local beat 3.5), as in the song
        if self.metro {
            // `pat.bar` is sanitized when the timeline is built (`Pattern::bar_beats`: at
            // least 1/16 and whole steps). Both walks cover only this block's window of each
            // pass, so a block's work is bounded by its length, not the pattern's.
            let bar = pat.bar;
            for r in r0..=r1 {
                let off = r as f64 * span - la; // pattern beat `p` plays at `off + p`
                let (lo, hi) = ((b0 - off).max(la), (b1 - off).min(lb));
                let mut p = lo.ceil();
                while p < hi {
                    let k = (p / bar).round();
                    let accent = (k * bar - p).abs() < 1e-6;
                    self.voices.click(accent, skip + ((off + p - b0) / bps).max(0.0) as u32, self.shared.metronome_sound());
                    p += 1.0;
                }
                // the fractional bar starts the beat walk misses (7/8's 3.5)
                let mut k = (lo / bar - 1e-9).ceil();
                while k * bar < hi {
                    let s = k * bar;
                    if (s - s.round()).abs() > 1e-6 {
                        self.voices.click(true, skip + ((off + s - b0) / bps).max(0.0) as u32, self.shared.metronome_sound());
                    }
                    k += 1.0;
                }
            }
        }
        self.pat_pass += r1;
        self.pat_beat = if self.pat_grow { la + b1 } else { la + b1.rem_euclid(span) };
        self.shared.pat_beat.store(self.pat_beat.to_bits(), Relaxed);
    }

    /// The transport stop for MIDI out: `FC`, all-notes-off on all 16 channels, the parked
    /// note-offs die (the flush released the gear), the clock stops. The caller decides
    /// whether this transport was running (the song's `playing` is already false by the
    /// time a stop lands here; the pattern loop never sets it).
    fn mout_stop_flush(&mut self) {
        self.mout_flush_pending = Some(0);
        self.mout_retry_flush();
        self.mout_offs.clear();
        self.clock_started = false;
    }

    /// Sends the transport flush a full ring refused, best effort at the callback's start.
    fn mout_retry_flush(&mut self) {
        let Some(mut next) = self.mout_flush_pending else { return };
        while let Some(&bytes) = self.mout_flush_msgs.get(next) {
            if !mout(&mut self.midi_out_tx, self.block_t0, self.sr, 0, crate::midi::MIDI_OUT_ALL, bytes) {
                self.mout_flush_pending = Some(next);
                return;
            }
            next += 1;
        }
        self.mout_flush_pending = None;
    }

    /// Every held key is let go (live keys, the pedal): what sounds goes into its release.
    /// A live MIDI controller to every insert effect (Forge's mod wheel, expression and
    /// aftertouch sources).
    fn fx_midi(&mut self, cc: Option<u8>, v: f32) {
        for ins in self.graph.inserts.iter_mut() {
            for slot in ins.fx.iter_mut() {
                if let Some(p) = slot.proc.as_mut() {
                    p.midi_ctl(cc, v);
                }
            }
        }
    }

    fn release_keys(&mut self) {
        self.live.all_off();
        self.voices.all_notes_off();
        self.synths.all_notes_off();
        self.plugs.all_notes_off();
    }

    /// An explicit transport Stop (including during a take) lets go of held keys.
    /// Releases and effects still ring out rather than being cut.
    fn stop_and_release_keys(&mut self) {
        self.stop(false);
        self.release_keys();
    }

    fn stop(&mut self, at_end: bool) {
        let was = self.playing || self.pat_play.is_some();
        if was {
            self.mout_stop_flush();
        }
        if matches!(self.loop_preview, Some((_, Some(_)))) {
            self.replace_preview(None);
        }
        self.playing = false;
        self.session_halt();
        self.rec = false;
        self.rec_loop = false;
        self.shared.playing.store(false, Relaxed);
        self.shared.recording.store(false, Relaxed);
        if at_end {
            self.shared.stopped_at_end.store(true, Relaxed);
        }
        // tails of instruments keep ringing; effect tails too (a second Stop: `silence`)
    }

    fn stop_transport_preview(&mut self) {
        if self.preview.as_ref().is_some_and(|p| p.preset || p.chord_mix.is_some()) {
            self.replace_preview(None);
        }
    }

    fn replace_preview(&mut self, next: Option<Box<Preview>>) {
        if let Some((p, m)) = next.as_ref().and_then(|p| p.chord_mix.as_ref().map(|m| (p, m))) {
            self.shared.set_chord_preview(m.audition_id, (p.pos / p.audio.sr as f64) as f32);
        } else {
            self.shared.set_chord_preview(self.shared.chord_preview().0, -1.0);
        }
        let was_looping = self.loop_preview.take().is_some();
        let next_is_preset = next.as_ref().is_some_and(|p| p.preset);
        if let Some(mut old) = std::mem::replace(&mut self.preview, next) {
            if (was_looping || old.preset || old.chord_mix.is_some() || next_is_preset) && old.pos > old.start {
                old.shorten_to_fade();
                if let Some(tail) = self.preview_tail.replace(old) {
                    self.trash(Garbage::Preview(tail));
                }
            } else {
                self.trash(Garbage::Preview(old));
            }
        }
        if next_is_preset || self.preview.is_none() {
            fset(&self.shared.preview_pos, -1.0);
        }
    }

    /// See [`Cmd::Silence`]. Allocation-free: buffers are zeroed in place, the preview goes to
    /// the garbage queue. Hosted plugins get note-offs (their own effect tails are theirs).
    fn silence(&mut self) {
        self.loop_preview = None;
        self.live.all_off();
        self.voices.clear();
        self.synths.silence();
        self.plugs.stop_all();
        self.stop_transport_preview();
        if let Some(old) = self.preview.take() {
            fset(&self.shared.preview_pos, -1.0);
            self.trash(Garbage::Preview(old));
        }
        for ins in self.graph.inserts.iter_mut() {
            for slot in ins.fx.iter_mut() {
                if let Some(p) = slot.proc.as_mut() {
                    p.reset();
                }
                slot.dly_l.fill(0.0);
                slot.dly_r.fill(0.0);
                if let Some(r) = slot.rack.as_mut() {
                    r.clear();
                }
            }
            ins.pdc_l.fill(0.0);
            ins.pdc_r.fill(0.0);
            ins.own.clear();
        }
        for e in self.graph.late.iter_mut() {
            e.line.clear();
        }
        // what was heard last ramps to zero instead of stopping dead
        if self.last.0.abs() > 1e-6 || self.last.1.abs() > 1e-6 {
            self.dc = self.last;
            self.dc_pos = 0;
        }
    }

    fn end_take(&mut self, stop: bool, fallback_skip: usize, pdc: usize) {
        if self.shared.recording.swap(false, Relaxed) {
            // a resample never went through the device: only the mixer's own latency is to come
            let io = self.shared.take_latency().filter(|_| self.rec_src.is_none());
            self.rec_drain = io.map_or(fallback_skip, |io| io as usize + pdc);
        }
        // While playing after punch-out, keep the run's extent until the take has landed.
        self.rec_start = f64::INFINITY;
        if stop {
            self.stop_and_release_keys();
        }
        if self.rec_drain == 0 {
            self.shared.finishing_take.store(false, Release);
        }
    }

    /// Frames `start`..`end` of every recorded track into the ring, side by side.
    fn capture_input(&mut self, input: Option<Inputs>, start: usize, end: usize) {
        let Some(input) = input else { return };
        let lanes = self.rec_lanes;
        let mut from = [(&[] as &[f32], &[] as &[f32]); LANES];
        let n = lanes.n.max(1);
        for (o, l) in from.iter_mut().zip(&lanes.of[..n]) {
            *o = input.get(l.1);
        }
        // NaN is the pass marker: never let it in from the device. A channel that is not there is silence.
        let at = |x: &[f32], i: usize| x.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0);
        for i in start..end {
            if self.record.slots() < 2 * n {
                break;
            }
            for (l, r) in &from[..n] {
                let _ = self.record.push(at(l, i));
                let _ = self.record.push(at(r, i));
            }
        }
    }

    /// Renders `out_l.len()` frames. `input` is the device input for the same period, if any.
    pub fn process(&mut self, out_l: &mut [f32], out_r: &mut [f32], input: Option<(&[f32], &[f32])>) {
        self.process_inputs(out_l, out_r, input.map(|(l, r)| Inputs::pair(l, r)));
    }

    /// [`Self::process`] with every channel of the device.
    pub fn process_inputs(&mut self, out_l: &mut [f32], out_r: &mut [f32], input: Option<Inputs>) {
        let t0 = Instant::now();
        self.block_t0 = t0;
        // device callback and offline render alike: decaying filters must not crawl through denormals
        let _no_denormals = crate::processor::NoDenormals::new();
        self.drain();
        let n = out_l.len();
        self.mout_retry_flush();
        // MIDI out note-offs whose time has come (see `mout_offs`): due ones join the ring
        // with their exact frame offset, later ones stay parked. A failed push keeps the
        // entry (the ring is FIFO-full: this pass stops, the next callback retries).
        self.mout_release(n);
        let period = n as f32 / self.sr;
        if self.instant.is_some() {
            // a live stream: what waits on another process (an isolated plugin) waits no
            // longer than the callback may take (most of the period: the rest is the device's)
            crate::processor::set_callback_deadline(t0 + std::time::Duration::from_secs_f32(period * 0.9));
        }
        let pre = self.pre_roll(t0, n, period as f64);
        let mut pos = 0;
        let own = Instant::now();
        while pos < n {
            let m = self.grid_cap((n - pos).min(self.max_block));
            let inp = input.map(|i| i.slice(pos, pos + m));
            let mute = self.preroll.min(m);
            self.block(pos, m, out_l, out_r, inp, mute, false);
            self.grid_advance(m);
            self.preroll -= mute;
            pos += m;
        }
        // Monitoring is deliberately after the ordinary mix, recording taps, meters and
        // click/preview processing. Offline renders never receive ReferenceMonitor.
        if let Some(m) = self.reference.as_mut() {
            let target = self.shared.reference_target.load(Acquire);
            if target != 0 && self.playing && !self.rec && m.epoch == self.shared.reference_epoch() {
                m.process(out_l, out_r, self.sr, target);
                if m.epoch == self.shared.reference_epoch() {
                    self.shared.reference_mode.store(target, Release);
                }
            } else {
                if m.epoch == self.shared.reference_epoch() {
                    self.shared.clear_reference();
                }
                let old = self.reference.take().unwrap();
                self.trash(Garbage::ReferenceMonitor(old));
            }
        }
        // offs parked by THIS callback's scheduling, due inside it, leave in it; only then
        // does the frame base advance, so what the walk parks is never measured against
        // the next callback's start
        self.mout_release(n);
        self.abs_frames += n as u64;
        // The pre-roll's cost estimate follows what this callback's own frames cost: one slow
        // block (a preempted thread, a cold cache, the small measuring block) raises it for a
        // few callbacks, not for good — held at its peak it would stop the pre-roll, and every
        // start after it would be silent for the whole playback latency.
        if self.preroll == 0 {
            self.pre_cost = 0.0;
        } else if self.pre_cost > 0.0 && n > 0 {
            self.pre_cost = (own.elapsed().as_secs_f64() / n as f64).max(self.pre_cost * 0.5);
        }
        self.publish_session();
        // nothing is dispatched until the next callback: the workers park instead of spinning
        if let Some(p) = self.pool.as_ref() {
            p.rest();
        }
        let spent = t0.elapsed().as_secs_f32();
        // later than the audio it rendered lasts: the device ran dry before this block arrived
        // (the pre-roll counts here: the deadline is missed all the same)
        if missed_deadline(spent, period) {
            self.shared.add_callback_underrun();
        }
        // the pre-roll is not this callback's load (the meter would only show its spike)
        let load = (spent - pre).max(0.0) / period.max(1e-6);
        let prev = fget(&self.shared.cpu);
        fset(&self.shared.cpu, if load > prev { load } else { prev * 0.95 + load * 0.05 });
    }

    /// StinStudio: while automation plays, blocks end on a fixed grid of [`AUTO_GRID`] frames
    /// counted from the transport start, so envelopes move at the same frames (and as often)
    /// whatever the device buffer size, and the export sounds like playback.
    fn grid_cap(&self, m: usize) -> usize {
        if self.playing && self.automation_ahead(m) {
            m.min(AUTO_GRID - self.grid_phase)
        } else {
            m
        }
    }

    /// Whether an automation clip may move a target in the next `frames` (outside its clips a
    /// target holds one value, so blocks there need no grid: the split costs CPU, most of all
    /// with big buffers). Errs on the side of splitting: twice the span at the current tempo,
    /// and any loop or song end inside it (the playhead may wrap into a clip).
    fn automation_ahead(&self, frames: usize) -> bool {
        let tl = &self.timeline;
        if tl.drives.is_empty() {
            return false;
        }
        let b0 = self.beat;
        // through the tempo map: a jump to a faster tempo inside the look-ahead must not hide
        // a clip just past a constant-tempo estimate
        let b1 = tl.tempo.beat_at(tl.tempo.seconds_at(b0) + 2.0 * frames as f64 / f64::from(self.sr)) + 1e-6;
        // the playback wraps where `block` does: at a loop end ahead, or at once when the
        // playhead already stands past it (a loop set behind the playhead, a recording loop)
        let (_, le) = self.wrap_range();
        if le <= b1 {
            return true;
        }
        tl.drives.iter().any(|d| {
            d.clips.iter().any(|&ci| {
                let c = &tl.clips[ci];
                c.start < b1 && c.end > b0
            })
        })
    }

    /// Where the playback wraps, `(start, end)`: a recording loop's range, or the song's
    /// whole span while recording; otherwise the loop preview, the loop range or the song.
    fn wrap_range(&self) -> (f64, f64) {
        if self.rec {
            match self.timeline.loop_range {
                Some(lr) if self.rec_loop && lr.1 > lr.0 => lr,
                _ => (0.0, crate::model::TOTAL_BEATS),
            }
        } else {
            // StinStudio: while a track plays the Session instead of the arrangement, the song
            // runs on to the timeline's end (an empty arrangement would loop every bar)
            let end = if self.session_over > 0 { crate::model::TOTAL_BEATS } else { self.timeline.song_end };
            self.loop_preview.and_then(|(beats, anchor)| anchor.map(|a| (a, a + beats))).or(self.timeline.loop_range).unwrap_or((0.0, end))
        }
    }

    fn grid_advance(&mut self, m: usize) {
        if self.playing {
            self.grid_phase = (self.grid_phase + m) % AUTO_GRID;
        }
    }

    /// Renders pre-roll frames before this callback's own `n` while the deadline allows:
    /// another block only if it and the callback's own frames still fit the budget at the
    /// slowest per-frame cost seen in this pre-roll (bounded: at most one block over the
    /// estimate). Allocation-free; the blocks go to scratch and are not heard. Returns the
    /// seconds spent.
    fn pre_roll(&mut self, t0: Instant, n: usize, period: f64) -> f32 {
        let Some(budget) = self.instant else {
            return 0.0;
        };
        if self.preroll == 0 {
            return 0.0;
        }
        let tp = Instant::now();
        let limit = period * budget as f64;
        // the first block is small: it measures what a frame costs
        let full = n.min(self.max_block);
        let mut m = if self.pre_cost > 0.0 || !limit.is_finite() { full } else { 64.min(full) };
        while self.preroll > 0 {
            let m_now = self.grid_cap(m.min(self.preroll));
            if limit.is_finite() && t0.elapsed().as_secs_f64() + self.pre_cost * (m_now + n) as f64 > limit {
                break;
            }
            let tb = Instant::now();
            let (mut l, mut r) = (std::mem::take(&mut self.pre_l), std::mem::take(&mut self.pre_r));
            self.block(0, m_now, &mut l, &mut r, None, m_now, true);
            self.grid_advance(m_now);
            (self.pre_l, self.pre_r) = (l, r);
            self.pre_cost = self.pre_cost.max(tb.elapsed().as_secs_f64() / m_now as f64);
            self.preroll -= m_now;
            m = full;
        }
        if self.preroll == 0 {
            self.pre_cost = 0.0; // the next pre-roll measures afresh
        }
        tp.elapsed().as_secs_f32()
    }

    /// One block of `n` frames into `out_*[at..]`. The first `mute` frames of the music are
    /// not heard (pre-roll); `ahead`: a pre-roll block rendered ahead of the device clock
    /// (no device input, no preview: those follow the real clock).
    #[allow(clippy::too_many_arguments)]
    fn block(&mut self, at: usize, n: usize, out_l: &mut [f32], out_r: &mut [f32], inputs: Option<Inputs>, mute: usize, ahead: bool) {
        // what the armed track hears
        let input = inputs.map(|i| i.get(self.graph.live.src(self.graph.monitor_track)));
        let sr = self.sr;
        // only buffers written during the last block have to be cleared; while nothing wrote
        // into a buffer it is known zeros, and its writers are the only ones who can say when
        // that stopped being true (write-side, see the `dirty` flags). Clear exactly what the
        // last block could have written: the current block's length would miss stale samples
        // when a short block follows a long one.
        let g = &mut *self.graph;
        for (ti, (l, r)) in g.track_bufs.iter_mut().enumerate() {
            if g.track_dirty[ti] {
                l[..g.cleared_n].fill(0.0);
                r[..g.cleared_n].fill(0.0);
                g.track_dirty[ti] = false;
            }
        }
        for ins in g.inserts.iter_mut() {
            if ins.dirty {
                ins.l[..g.cleared_n].fill(0.0);
                ins.r[..g.cleared_n].fill(0.0);
                ins.dirty = false;
            }
        }
        g.cleared_n = n;
        self.click[..n].fill(0.0);

        let block_beat = self.beat;
        // the block-start tempo: what ProcessCtx reports (the preview overrides it with its
        // own playhead's tempo below; time itself flows through the map, not this value)
        let bpm = self.timeline.tempo.bpm_at(block_beat);
        // where live arpeggios and echoes are at this block's start
        let live = self.live_clock();

        if self.rec_drain > 0 && !ahead && self.rec_src.is_none() {
            if self.shared.finishing_take.load(Acquire) {
                let frames = self.rec_drain.min(n);
                self.capture_input(inputs, 0, frames);
                self.rec_drain -= frames;
            } else {
                self.rec_drain = 0;
            }
            if self.rec_drain == 0 {
                self.shared.finishing_take.store(false, Release);
            }
        }

        // Directly routed clips bypass the track buffer and consume its gain during scheduling.
        if self.playing {
            for drive in &self.timeline.drives {
                if let TargetRt::TrackVol(i) = drive.target {
                    if let Some(v) = drive_value(&self.timeline, drive, block_beat) {
                        if let Some(track) = self.graph.tracks.get_mut(i) {
                            track.gain = crate::model::fader_gain(v);
                        }
                    }
                }
            }
        }

        // ---- schedule & render the timeline
        if self.playing {
            let mut p = 0usize;
            while p < n && self.playing {
                let (ls, le) = self.wrap_range();
                // one schedule call sees one tempo: split the block at the next tempo point.
                // Frames to every boundary are integrated through the map — with a ramp, the
                // segment-start spb is only the block-average at its very start, and freezing
                // it for the transport drifts off the real time (a beat 0.99 note would not
                // play); a constant map makes the integral exactly the old beat × spb math.
                // Each pass advances at least one sample, so dense points just make passes.
                let tempo = &self.timeline.tempo;
                let spb = 60.0 / tempo.bpm_at(self.beat);
                let bps = 1.0 / (spb * sr as f64);
                // StinStudio: a loop end that falls on a sample (to within float error) ends the
                // pass on that sample in every buffer size, not one sample late in some
                let left = (tempo.seconds_between(self.beat, le) * sr as f64 - crate::clipmix::EDGE_EPS).ceil();
                let mut seg = (left.max(1.0) as usize).min(n - p);
                if let Some(tb) = tempo.next_break_after(self.beat) {
                    let to_point = (tempo.seconds_between(self.beat, tb) * sr as f64 - crate::clipmix::EDGE_EPS).ceil().max(1.0) as usize;
                    seg = seg.min(to_point);
                }
                let b0 = self.beat;
                if b0.to_bits() != self.last_beat.to_bits() {
                    self.anchor_beat = b0;
                    self.anchor_frames = 0;
                }
                let anchor_s = tempo.seconds_at(self.anchor_beat);
                let at_frames = |k: usize| tempo.beat_at(anchor_s + (self.anchor_frames + k as u64) as f64 / sr as f64);
                let mut b1 = at_frames(seg);
                // the downbeat ends the wait: while the clock has not started (a count-in
                // runs), the pass splits at it, so the transport start and the first pulses
                // land exactly on it instead of a block late
                if !self.clock_started && self.beat < self.clock_from {
                    let to_down = (tempo.seconds_between(self.beat, self.clock_from) * f64::from(sr) - crate::clipmix::EDGE_EPS)
                        .ceil()
                        .max(1.0) as usize;
                    if to_down < seg {
                        seg = to_down;
                        b1 = at_frames(seg);
                    }
                }

                // `seg` is rounded up to whole samples, so `b1` can pass the loop end by up to a
                // sample; events in `[le, b1)` belong to the beat after the wrap (or after the
                // song end), not to this pass: a kick on the next bar's downbeat would sound
                // here as well as at the loop start
                self.session_advance(b1.min(le));
                self.schedule(b0, b1.min(le), p, seg, bps, spb);
                self.session_now = false;
                // MIDI clock (issue #477): the transport start once the downbeat is reached (a
                // count-in runs first, silent to the slave), then `F8` at every 24th of a beat
                // through the map — the slave hears the same tempo curve the audio does. The
                // pulses follow the loop phase after a wrap, so the downbeat clamp is for the
                // start gate only.
                let was_started = self.clock_started;
                // nothing leaves during a muted pre-roll: the transport is not audibly
                // running yet, and gear would hear its start before StinStudio's
                if !was_started && b0 >= self.clock_from && self.preroll == 0 && self.mout_flush_pending.is_none() {
                    // a start that waited (pending flush, or a preroll that jumped the
                    // downbeat) RESUMES from the current playback interval: song position
                    // + continue here — the gear re-syncs to where the song is now, and
                    // the skipped pulses are never retro-scheduled (miskibin's check on
                    // #481). An on-time start at the downbeat is a plain FA — including a
                    // count-in start a fraction of a frame past it (the split rounds to
                    // whole frames; the same rounding the pulse walk below forgives).
                    let late = b0 - self.clock_from;
                    let pos = if late < bps { self.clock_from } else { b0.max(self.clock_from) };
                    let at0 = {
                        let tempo = &self.timeline.tempo;
                        if b0 > pos {
                            p as u32
                        } else {
                            p as u32 + (tempo.seconds_between(b0, pos) * f64::from(sr)) as u32
                        }
                    };
                    self.clock_started = if pos > 1e-9 {
                        let spp = ((pos * 4.0).round() as i64).rem_euclid(16384) as u16;
                        // Position and Continue must both fit. The audio thread owns the only producer.
                        self.midi_out_tx.as_ref().is_none_or(|tx| tx.slots() >= 2)
                            && mout(
                                &mut self.midi_out_tx,
                                self.block_t0,
                                sr,
                                at0,
                                crate::midi::MIDI_OUT_ALL,
                                crate::midi::MidiOutEv::song_position(spp),
                            )
                            && mout(&mut self.midi_out_tx, self.block_t0, sr, at0, crate::midi::MIDI_OUT_ALL, [0xFB, 0, 0])
                    } else {
                        mout(&mut self.midi_out_tx, self.block_t0, sr, at0, crate::midi::MIDI_OUT_ALL, [0xFA, 0, 0])
                    };
                }
                if self.clock_started && self.preroll == 0 {
                    // pulses are measured from the segment's own start: a start that waited
                    // (pending flush) resumes at the CURRENT interval — the pulses between
                    // the old downbeat and here are history, not scheduled (see above) —
                    // and with the downbeat split, the first pass's pf sits inside it
                    // the downbeat split rounds to whole frames: a first pass that starts a
                    // sub-frame past the downbeat still owns the downbeat pulse (nothing
                    // fired before the clock started, so this cannot double-fire) — its
                    // lower bound snaps back to the exact downbeat. A start delayed by a
                    // pending flush resumes at the CURRENT interval (a full frame or more
                    // away): its skipped pulses stay history.
                    let (pf, base) = if was_started {
                        (b0, b0)
                    } else {
                        let late = b0 - self.clock_from;
                        let pf = if late >= 0.0 && late < bps { self.clock_from } else { b0.max(self.clock_from) };
                        (pf, pf)
                    };
                    let tempo = &self.timeline.tempo; // fresh borrow: the one above ended at `schedule`
                                                      // the pulse AT the lower bound fires here (the segment before it ended
                                                      // at `pf` and excluded it): a pulse on a callback or loop boundary is
                                                      // sent exactly once
                    let mut k = (pf * crate::midi::CLOCK_PPQ).ceil();
                    while k / crate::midi::CLOCK_PPQ < b1.min(le) {
                        let at = (tempo.seconds_between(base, k / crate::midi::CLOCK_PPQ) * f64::from(sr)) as u32 + p as u32;
                        mout(&mut self.midi_out_tx, self.block_t0, sr, at, crate::midi::MIDI_OUT_ALL, [0xF8, 0, 0]);
                        k += 1.0;
                    }
                }
                // record input
                if self.rec && b1 > self.rec_start && (input.is_some() || self.rec_src.is_some()) {
                    let first = if b0 >= self.rec_start { 0 } else { (((self.rec_start - b0) / bps).ceil() as usize).min(seg) };
                    if first < seg {
                        // The punch-in beat only gates the first pass (and the count-in).
                        self.rec_start = f64::NEG_INFINITY;
                        self.shared.recording.store(true, Relaxed);
                        if self.rec_src.is_some() {
                            // the mixer has not run yet: the block's end takes it from there
                            self.rec_tap.add(p + first, p + seg);
                        } else {
                            self.capture_input(inputs, p + first, p + seg);
                        }
                    }
                }
                self.beat = b1;
                self.last_beat = b1;
                self.anchor_frames += seg as u64;
                p += seg;
                if self.beat >= le - 1e-9 {
                    if self.rec && !self.rec_loop {
                        self.stop(true);
                    } else {
                        // back from Session clips that ran past the song's end, the playhead is far
                        // beyond `le`: the Session's beats move as far as it really jumps, or the
                        // arrangement would stay silent for the beats in between
                        let from = if self.beat - le > 2.0 * bps { self.beat } else { le };
                        self.beat = ls;
                        self.wrapped = Some((ls, le));
                        self.session_shift(ls - from);
                        // the loop's start: the lanes' values there, sent where the next pass begins
                        self.chase_ccs(ls, p as u32);
                        // loop recording: a NaN frame tells the engine a new pass (take) begins
                        if self.rec_src.is_some() {
                            if self.shared.recording.load(Relaxed) {
                                self.rec_tap.mark(p);
                            }
                        } else if self.shared.recording.load(Relaxed) && self.record.slots() >= 2 * self.rec_lanes.n.max(1) {
                            for _ in 0..2 * self.rec_lanes.n.max(1) {
                                let _ = self.record.push(f32::NAN);
                            }
                        }
                    }
                }
            }
        }
        if self.playing {
            // the clips of this block are mixed: the next one glides from what they played
            // (stopped, nothing renders from the clips, so there is nothing to glide from).
            // Before the CC pass below: the snapshot must hold what the LAST block ended
            // with (an envelope's write), never a value a CC glide writes after this point
            for c in self.timeline.clips.iter_mut() {
                c.gain0 = c.gain;
                c.pan0 = c.pan;
                // a swap's crossfade advances with the played audio (it ends, its audio
                // stays until the timeline is replaced: nothing is freed here)
                if let Some(s) = c.swap.as_mut() {
                    s.done = s.done.saturating_add(n as u32);
                }
            }
        }
        // MIDI keeps gliding while an envelope owns the target, but only the envelope writes
        // to it. The controller's held value is available when playback stops.
        apply_cc(
            &mut self.timeline,
            &mut self.graph,
            &mut self.synths,
            &mut self.plugs,
            &mut self.cc_state,
            &self.shared,
            n,
            self.sr,
            self.playing.then_some(block_beat),
        );
        if self.playing {
            apply_automation(&mut self.timeline, &mut self.graph, &mut self.synths, &mut self.plugs, block_beat);
        }
        let shared_beat = if self.playing { self.beat } else { block_beat };
        self.shared.beat.store(shared_beat.to_bits(), Relaxed);
        let heard = if self.playing { self.heard(shared_beat) } else { shared_beat };
        self.shared.heard.store(heard.to_bits(), Relaxed);
        // tempo-locked effects follow the pattern loop preview like the song
        let pat_ctx = if !self.playing && self.pat_play.is_some() { Some(self.pat_beat) } else { None };
        // PAT mode plays at one constant tempo — the project's base BPM (FL's behavior): the
        // preview's playhead wraps inside the pattern, so the song's map would re-read its
        // points on every loop pass — and the context the processors see follows the same
        // playhead as `beat` does
        let pat_bpm = self.timeline.bpm;
        let pat_spb = 60.0 / pat_bpm;
        let ctx_bpm = if pat_ctx.is_some() { pat_bpm } else { bpm };
        self.schedule_pattern(n, 1.0 / (pat_spb * sr as f64), pat_spb);
        {
            let mut o = crate::chanfunc::Out { voices: &mut self.voices, synths: &mut self.synths, plugs: &mut self.plugs, sr };
            self.live.run(&mut o, &self.timeline.chans, n, live, &self.shared.parts);
        }
        self.free_beat += n as f64 * live.bps;
        self.rack_levels();
        self.voices.render(
            n,
            &mut self.graph.track_bufs,
            &mut self.graph.inserts,
            &mut self.click[..n],
            &self.timeline.chans,
            &mut self.graph.track_dirty,
            ctx_bpm,
        );
        self.synths.render(
            n,
            &mut self.graph.track_bufs,
            &mut self.graph.inserts,
            &self.timeline.chans,
            ctx_bpm,
            self.pool.as_ref().filter(|p| p.workers() > 0),
            &mut self.graph.track_dirty,
            &self.shared.parts,
        );
        if !self.plugs.is_empty() || !self.graph.late.is_empty() {
            let ctx = match pat_ctx {
                Some(b) => ProcessCtx { sample_rate: sr, bpm: ctx_bpm, beat: b, playing: true },
                None => ProcessCtx { sample_rate: sr, bpm: ctx_bpm, beat: block_beat, playing: self.playing },
            };
            let _no_denormals = crate::processor::NoDenormals::new();
            self.plugs.render(
                n,
                &mut self.graph.track_bufs,
                &mut self.graph.inserts,
                &self.timeline.chans,
                &ctx,
                &mut self.graph.track_dirty,
                &self.graph.tracks,
                &mut self.graph.late,
                &self.shared.parts,
                self.pool.as_ref().filter(|p| p.workers() > 0),
            );
        }
        // what this block played is where the next one glides from
        for c in self.timeline.chans.iter_mut() {
            if c.owner.is_some() {
                (c.gain, c.pan) = c.own;
            }
            c.gain0 = c.gain;
            c.pan0 = c.pan;
        }

        // ---- input level + monitoring
        // low-latency monitoring: the armed track's own insert (not the master) takes the
        // live input past its PDC delay and its look-ahead effects (see `InsertRt::low_lat`)
        let mon_ins = match input {
            // a pre-roll block has no device input: the monitoring set-up stays as it is
            _ if ahead => self.graph.mon_ins,
            Some(_) if self.monitor => self
                .graph
                .monitor_track
                .and_then(|t| self.graph.tracks.get(t))
                .map(|t| t.insert)
                .filter(|&k| k > 0 && k < self.graph.inserts.len()),
            _ => None,
        };
        if mon_ins != self.graph.mon_ins {
            // the delay lines change place: start them empty (a short gap, never stale audio)
            let g = &mut *self.graph;
            for k in [g.mon_ins, mon_ins].into_iter().flatten() {
                if let Some(ins) = g.inserts.get_mut(k) {
                    ins.pdc_l.fill(0.0);
                    ins.pdc_r.fill(0.0);
                    ins.own.stop();
                    ins.low_lat = mon_ins == Some(k);
                }
            }
            g.mon.0.clear();
            g.mon.1.clear();
            g.mon_ins = mon_ins;
        }
        if let Some((il, ir)) = input {
            let pk = il.iter().chain(ir.iter()).fold(0f32, |a, b| a.max(b.abs()));
            fmax(&self.shared.in_level, pk);
        }
        if let (Some((src, waited)), Some(i)) = (self.in_probe, inputs) {
            let (il, ir) = i.get(src);
            self.in_probe = match il.iter().zip(ir).position(|(l, r)| l.abs().max(r.abs()) > PROBE_LEVEL) {
                Some(at) => {
                    self.shared.in_probe.store(waited + at as u32, Release);
                    None
                }
                None => Some((src, waited + n as u32)),
            };
        }
        if let Some(i) = inputs {
            for (c, level) in i.ch[..i.n].iter().zip(&self.shared.in_levels) {
                fmax(level, c.iter().fold(0f32, |a, b| a.max(b.abs())));
            }
        }

        // ---- tracks → inserts
        let g = &mut *self.graph;
        for (ti, t) in g.tracks.iter().enumerate() {
            let Some(ins) = g.inserts.get_mut(t.insert) else { continue };
            if !t.on || !g.track_dirty[ti] {
                // a track that wrote nothing this block would only add its zeros
                continue;
            }
            let (tl, tr) = &g.track_bufs[ti];
            ins.dirty = true;
            for i in 0..n {
                ins.l[i] += tl[i] * t.gain;
                ins.r[i] += tr[i] * t.gain;
            }
        }
        // the playback waits here for late instruments; the live input below does not
        let aligned = self.playing || pat_ctx.is_some() || self.instant.is_none();
        g.align_own(n, aligned);
        // monitoring through a track that goes straight to the master
        if let (true, None, Some((il, ir)), Some(t)) =
            (self.monitor, mon_ins, input, g.monitor_track.and_then(|t| g.tracks.get(t)).filter(|t| t.on))
        {
            if let Some(ins) = g.inserts.get_mut(t.insert) {
                ins.dirty = true;
                for i in 0..n.min(il.len()).min(ir.len()) {
                    ins.l[i] += il[i] * t.gain;
                    ins.r[i] += ir[i] * t.gain;
                }
            }
        }
        // the other armed tracks are heard through their own effects too, in step with the song
        if let (true, Some(i)) = (self.monitor, inputs) {
            for &(t, src) in g.live.iter().filter(|l| Some(l.0) != g.monitor_track) {
                let Some(tr) = g.tracks.get(t).filter(|t| t.on) else { continue };
                let (gain, (il, ir)) = (tr.gain, i.get(src));
                if let Some(ins) = g.inserts.get_mut(tr.insert) {
                    ins.dirty = true;
                    for (o, x) in ins.l[..n].iter_mut().zip(il) {
                        *o += x * gain;
                    }
                    for (o, x) in ins.r[..n].iter_mut().zip(ir) {
                        *o += x * gain;
                    }
                }
            }
        }
        // monitoring with no track to monitor through (nothing armed or being recorded): dry on the master
        if self.monitor && g.monitor_track.is_none() {
            if let (Some((il, ir)), Some(m)) = (input, g.inserts.first_mut()) {
                m.dirty = true;
                for i in 0..n.min(il.len()).min(ir.len()) {
                    m.l[i] += il[i];
                    m.r[i] += ir[i];
                }
            }
        }

        if let Some(k) = mon_ins {
            // playback on the monitored insert is compensated before the chain; the live
            // input joins after the delay, scaled and muted by its track like the playback
            let ins = &mut g.inserts[k];
            ins.dirty = true;
            // less what the chain itself still delays it by (a live tuner)
            let live: usize = live_latency(&ins.fx);
            g.mon.0.run_early(&mut ins.l[..n], live);
            g.mon.1.run_early(&mut ins.r[..n], live);
            if let (Some(t), Some((il, ir))) = (g.monitor_track.and_then(|t| g.tracks.get(t)).filter(|t| t.on), input) {
                for i in 0..n.min(il.len()).min(ir.len()) {
                    ins.l[i] += il[i] * t.gain;
                    ins.r[i] += ir[i] * t.gain;
                }
            }
        }

        g.mix_late(n, aligned);

        // ---- inserts (non-master first), then master
        let ctx = match pat_ctx {
            Some(b) => ProcessCtx { sample_rate: sr, bpm: ctx_bpm, beat: b, playing: true },
            None => ProcessCtx { sample_rate: sr, bpm: ctx_bpm, beat: block_beat, playing: self.playing },
        };
        // this block's note-ons, per insert they play into, for effects a note triggers (Pump's
        // MIDI trigger, keyed to that insert); a note scheduled past this block waits for its own
        {
            let taps = &mut self.voices.taps;
            for v in g.note_ons.iter_mut() {
                v.clear();
            }
            for v in g.note_evs.iter_mut() {
                v.clear();
            }
            let mut keep = 0;
            for e in 0..taps.n {
                let (dest, off, key, vel) = taps.ev[e];
                if (off as usize) < n {
                    // a muted track's notes do not play, so they trigger nothing either (one it
                    // was muted during still ends)
                    let k = match dest {
                        Dest::Insert(k) => Some(k),
                        Dest::Track(t) => g.tracks.get(t).filter(|t| t.on || vel <= 0.0).map(|t| t.insert),
                        Dest::Click => None,
                    };
                    if vel > 0.0 {
                        if let Some(v) = k.and_then(|k| g.note_ons.get_mut(k)) {
                            // a chord is one onset; the list is capped (allocated off the audio thread)
                            if v.len() < v.capacity() && !v.contains(&off) {
                                v.push(off);
                            }
                        }
                    }
                    if let Some(v) = k.and_then(|k| g.note_evs.get_mut(k)) {
                        if v.len() < v.capacity() {
                            v.push((off, key, vel));
                        }
                    }
                } else {
                    taps.ev[keep] = (dest, off - n as u32, key, vel);
                    keep += 1;
                }
            }
            taps.n = keep;
            // every keyed effect gets this block's list, empty included, so one that did not run
            // last block never fires on a stale note
            for ins in g.inserts.iter_mut() {
                for slot in ins.fx.iter_mut() {
                    if let (Some(k), Some(p)) = (slot.key, slot.proc.as_mut()) {
                        p.note_ons(g.note_ons.get(k).map(|v| &v[..]).unwrap_or(&[]));
                        p.note_events(g.note_evs.get(k).map(|v| &v[..]).unwrap_or(&[]));
                    }
                }
            }
        }
        let count = g.inserts.len();
        if count > 0 {
            let (enabled, watch) = (self.skip_silent, &self.watch[..self.watch_n]);
            // the mix assistant hears what plays (song or pattern loop), not live auditions
            let listen = ctx.playing && !self.mask_taps.is_empty() && self.shared.assist.load(Relaxed);
            let resampled = self.rec_src.filter(|_| self.rec || self.rec_drain > 0 || self.rec_tap.to > 0);
            for ins in g.inserts.iter_mut() {
                ins.want_post = !ins.sends.is_empty() || ins.is_key || listen || ins.audio_in || resampled == Some(ins.id);
                ins.audio_in = false;
            }
            // level by level (`crate::routing`): an insert runs once everything sending into it
            // (and every insert it takes a sidechain from) has; the inserts of one level are
            // independent of each other
            for lv in 0..=g.depth {
                for ins in g.inserts.iter_mut().skip(1).filter(|i| i.level == lv) {
                    ins.take_sends(n);
                }
                let keys = &g.keys;
                // waking the workers costs more than it saves unless at least two chains of this
                // level have work: a parked chain with nothing written into it is skipped at once
                let busy = || g.inserts[1..].iter().filter(|i| i.level == lv && (i.dirty || !i.parked)).nth(1).is_some();
                if let Some(pool) = self.pool.as_ref().filter(|p| p.workers() > 0 && count > 2 && busy()) {
                    // the pool's threads take this level's chains one by one. A chain with a
                    // watched effect writes the analysis taps: this thread runs it.
                    let shared = &*self.shared;
                    let watched = |ins: &InsertRt| !watch.is_empty() && ins.fx.iter().any(|s| watch.contains(&s.id));
                    pool.for_each_mut(&mut g.inserts[1..], &|j, ins| {
                        if ins.level == lv && !watched(ins) {
                            // allocation-free: run_chain pushes taps only for ids found in the
                            // watch slice, and this one is empty, so both Vecs stay zero-capacity
                            let mut no_taps = Taps { input: Vec::new(), output: Vec::new() };
                            process_insert(ins, j + 1, n, &ctx, aligned, enabled, &[], &mut no_taps, shared, keys);
                        }
                    });
                    if !watch.is_empty() {
                        for (k, insert) in g.inserts.iter_mut().enumerate().skip(1) {
                            if insert.level == lv && watched(insert) {
                                process_insert(insert, k, n, &ctx, aligned, enabled, watch, &mut self.taps, shared, keys);
                            }
                        }
                    }
                } else {
                    for (k, insert) in g.inserts.iter_mut().enumerate().skip(1) {
                        if insert.level == lv {
                            process_insert(insert, k, n, &ctx, aligned, enabled, watch, &mut self.taps, &self.shared, keys);
                        }
                    }
                }
                // sidechains of this level, for the deeper levels that listen to them
                for (k, ins) in g.inserts.iter().enumerate().skip(1) {
                    if ins.level == lv && ins.is_key {
                        g.keys[k].fill(ins, n);
                    }
                }
                if lv < g.depth {
                    send_level(&mut g.inserts, lv, n, &mut self.tmp_l, &mut self.tmp_r);
                }
            }
            // the singer's own mix: with a microphone heard or recorded, the beat steps back from
            // the voice or the other way round (at the ends, all the way)
            let singer =
                g.monitor_track.filter(|_| input.is_some() && (self.monitor || self.rec)).and_then(|t| g.tracks.get(t)).map(|t| t.insert);
            let lower = |b: f32| if b <= 0.0 { 1.0 } else { (1.0 - b) * (1.0 - b) };
            let want = if singer.is_some_and(|k| k > 0) { (lower(self.balance), lower(-self.balance)) } else { (1.0, 1.0) };
            let from = self.balance_now;
            self.balance_now = want;
            // every armed track is the singer's own
            let (live, tracks) = (g.live, &g.tracks);
            let mine = |k: usize| singer == Some(k) || live.iter().any(|l| tracks.get(l.0).is_some_and(|t| t.insert == k));
            let (head, tail) = g.inserts.split_at_mut(1);
            let master = &mut head[0];
            for (k, ins) in tail.iter().enumerate().filter(|(_, i)| !i.idle && i.to_master) {
                master.dirty = true;
                let (a, b) = if mine(k + 1) { (from.1, want.1) } else { (from.0, want.0) };
                if a == 1.0 && b == 1.0 {
                    for i in 0..n {
                        master.l[i] += ins.l[i];
                        master.r[i] += ins.r[i];
                    }
                } else {
                    let step = (b - a) / n.max(1) as f32;
                    for i in 0..n {
                        let v = a + step * (i + 1) as f32;
                        master.l[i] += ins.l[i] * v;
                        master.r[i] += ins.r[i] * v;
                    }
                }
            }
            process_insert(master, 0, n, &ctx, aligned, enabled, watch, &mut self.taps, &self.shared, &g.keys);
            if listen {
                for (ins, tap) in g.inserts.iter().zip(self.mask_taps.iter_mut()).skip(1) {
                    // a full ring drops the block (the detector only loses a little time)
                    if let Ok(mut chunk) = tap.write_chunk(n) {
                        let (a, b) = chunk.as_mut_slices();
                        for (i, x) in a.iter_mut().chain(b.iter_mut()).enumerate() {
                            *x = if ins.idle { 0.0 } else { 0.5 * (ins.post_l[i] + ins.post_r[i]) };
                        }
                        chunk.commit_all();
                    }
                }
            }
        }

        // ---- resample: this block's part of the take, from the chosen insert's output (the click
        // and the preview join only below, so they stay out of it)
        if let Some(src) = self.rec_src {
            let draining = self.rec_drain > 0;
            if draining {
                if self.shared.finishing_take.load(Acquire) {
                    let frames = self.rec_drain.min(n);
                    self.rec_tap.add(0, frames);
                    self.rec_drain -= frames;
                } else {
                    self.rec_drain = 0;
                }
            }
            std::mem::take(&mut self.rec_tap).capture(&mut self.record, &g.inserts, src);
            if draining && self.rec_drain == 0 {
                self.shared.finishing_take.store(false, Release);
            }
        }

        // ---- out: master + click (delayed like the music) + preview
        g.click.run(&mut self.click[..n]);
        let (ml, mr) = match g.inserts.first() {
            Some(m) => (&m.l[..n], &m.r[..n]),
            None => (&self.tmp_l[..n], &self.tmp_r[..n]),
        };
        if ahead {
            return;
        }
        let ramp = ((DECLICK_S * sr) as usize).max(1);
        for i in 0..n {
            let (mut a, mut b) = if i < mute { (0.0, 0.0) } else { (ml[i] + self.click[i] * 0.6, mr[i] + self.click[i] * 0.6) };
            if i >= mute && self.fade_pos < ramp {
                let w = self.fade_pos as f32 / ramp as f32;
                a *= w;
                b *= w;
                self.fade_pos += 1;
            }
            if self.dc_pos < ramp {
                let w = 1.0 - self.dc_pos as f32 / ramp as f32;
                a += self.dc.0 * w;
                b += self.dc.1 * w;
                self.dc_pos += 1;
            }
            out_l[at + i] = a;
            out_r[at + i] = b;
        }
        if n > 0 {
            self.last = (out_l[at + n - 1], out_r[at + n - 1]);
        }
        if let Some(tail) = self.preview_tail.as_mut() {
            tail.mix(&mut out_l[at..at + n], &mut out_r[at..at + n], sr);
            if tail.pos >= tail.end {
                let done = self.preview_tail.take().unwrap();
                self.trash(Garbage::Preview(done));
            }
        }
        let phase = self.loop_preview.and_then(|(beats, anchor)| anchor.map(|a| ((self.heard(block_beat) - a) / beats).rem_euclid(1.0)));
        if let Some(pv) = self.preview.as_mut() {
            if let Some(phase) = phase {
                pv.pos = phase * pv.end;
            }
            if self.loop_preview.is_some() {
                let step = pv.rate * pv.audio.sr as f64 / f64::from(sr);
                let mut offset = 0;
                while offset < n {
                    pv.pos = pv.pos.rem_euclid(pv.end);
                    let count = (((pv.end - pv.pos) / step).ceil() as usize).clamp(1, n - offset);
                    pv.mix(&mut out_l[at + offset..at + offset + count], &mut out_r[at + offset..at + offset + count], sr);
                    offset += count;
                }
                pv.pos = pv.pos.rem_euclid(pv.end);
            } else {
                pv.mix(&mut out_l[at..at + n], &mut out_r[at..at + n], sr);
            }
            if !pv.preset {
                fset(&self.shared.preview_pos, (pv.pos / pv.audio.sr as f64) as f32);
            }
            if let Some(m) = &pv.chord_mix {
                let pos = if pv.pos >= pv.end { -1.0 } else { (pv.pos / pv.audio.sr as f64) as f32 };
                self.shared.set_chord_preview(m.audition_id, pos);
            }
            if pv.pos >= pv.end {
                let done = self.preview.take().unwrap();
                fset(&self.shared.preview_pos, -1.0);
                self.trash(Garbage::Preview(done));
            }
        }
    }

    /// The beat leaving the mixer while `beat` is rendered: the playback latency earlier
    /// (a time, so it is subtracted in seconds and converted back through the map),
    /// wrapped back into the loop after a wrap, never before the run's start.
    fn heard(&self, beat: f64) -> f64 {
        let tempo = &self.timeline.tempo;
        // the latency is a time: subtract it in seconds and come back through the map. Before
        // beat 0 the map back-extrapolates linearly at the opening tempo, and the wrap arms
        // below fold that (negative) position back into the loop.
        let sec = tempo.seconds_at(beat) - self.graph.click.buf.len() as f64 / f64::from(self.sr);
        let h = if sec < 0.0 { sec / (60.0 / tempo.bpm_at(0.0)) } else { tempo.beat_at(sec) };

        match self.wrapped {
            Some((ls, le)) if h < ls => (h + (le - ls)).max(ls),
            Some(_) => h,
            None => h.max(self.run_start),
        }
    }

    fn schedule(&mut self, b0: f64, b1: f64, at: usize, n: usize, bps: f64, spb: f64) {
        // beat → frames goes through the map: with ramps the segment-start spb is only the
        // block's average at its start, and an event's real delay is the integrated time
        let tempo = &self.timeline.tempo;
        let sr = self.sr;
        // StinStudio: an event that falls on a sample (to within float error) plays on that
        // sample in every buffer size and in the export; plain truncation put a note on beat
        // 1.0 a sample early in some buffer sizes and not others. `tol` keeps the block's
        // half-open range [b0, b1) consistent with that rounding, so an event is never
        // scheduled at the block's own length nor twice across a block edge.
        let tol = crate::clipmix::EDGE_EPS * bps;
        let delay_of = |beat: f64| (tempo.seconds_between(b0, beat) * f64::from(sr) + crate::clipmix::EDGE_EPS).max(0.0) as u32 + at as u32;
        // metronome & count-in clicks: one per beat (the quarter grid), the accent on each
        // bar start of the signature map. A change can put bar starts between beats — 7/8's
        // second bar opens at beat 3.5 — so the fractional starts get their own pass below.
        let sig = &self.timeline.sig;
        let mut b = (b0 - tol).ceil();
        while b < b1 - tol {
            if self.metro || b < self.count_end {
                let accent = sig.is_bar_start(b);
                self.voices.click(accent, delay_of(b), self.shared.metronome_sound());
            }
            b += 1.0;
        }
        if self.metro || b0 < self.count_end {
            // from the first bar start at or after `b0` (a block that begins exactly on 7/8's
            // 3.5 accents it); bar starts strictly increase, so the walk ends within the block
            let (mut bar, mut start) = sig.next_bar_start(b0);
            while start < b1 {
                if (start - start.round()).abs() > 1e-6 && (self.metro || start < self.count_end) {
                    self.voices.click(true, delay_of(start), self.shared.metronome_sound());
                }
                bar += 1.0;
                start = sig.beat_at_bar(bar);
            }
        }
        let swap_frames = (SWAP_XFADE_S * f64::from(sr)) as u32;
        let mut s = ClipSched {
            voices: &mut self.voices,
            synths: &mut self.synths,
            plugs: &mut self.plugs,
            graph: &mut self.graph,
            midi_out_tx: &mut self.midi_out_tx,
            mout_offs: &mut self.mout_offs,
            comp_l: &mut self.comp_l,
            comp_r: &mut self.comp_r,
            swap_l: &mut self.swap_l,
            swap_r: &mut self.swap_r,
            cc_sent: &mut self.cc_sent,
            sr,
            preroll: self.preroll,
            block_t0: self.block_t0,
            abs_frames: self.abs_frames,
            b0,
            b1,
            at,
            n,
            bps,
            spb,
            swap_frames,
        };
        for i in 0..self.timeline.clips.len() {
            let c = &self.timeline.clips[i];
            // StinStudio: a track playing the Session plays its pattern, audio and comp clips
            // only inside its arrangement window (automation clips are not track-bound)
            let (from, until) = match self.launch.get(c.track) {
                Some(t) if !matches!(c.src, ClipSrc::Auto(_)) => (t.arr_from, t.arr_until),
                _ => (f64::NEG_INFINITY, f64::INFINITY),
            };
            if from <= c.start && until >= c.end {
                s.clip(&self.timeline, c);
                continue;
            }
            let (start, end) = (c.start.max(from), c.end.min(until));
            if end <= start {
                continue;
            }
            // cut to the window for this call (the phase stays: the source origin
            // `start - offset` is kept), with the clip-edge declick on a cut edge
            let c = &mut self.timeline.clips[i];
            let saved = (c.start, c.end, c.offset, c.fade_in, c.fade_out);
            if start > c.start {
                c.offset += start - c.start;
                c.start = start;
                c.fade_in = c.fade_in.max(crate::engine::DECLICK_S);
            }
            if end < c.end {
                c.end = end;
                c.fade_out = c.fade_out.max(crate::engine::DECLICK_S);
            }
            s.clip(&self.timeline, &self.timeline.clips[i]);
            let c = &mut self.timeline.clips[i];
            (c.start, c.end, c.offset, c.fade_in, c.fade_out) = saved;
        }
        // the Session: per track, the instance still ending, then the playing slot's passes
        if !self.timeline.slots.is_empty() {
            for k in 0..self.launch.len() {
                let mut t = self.launch[k];
                if t.prev != SLOT_NONE {
                    let tail = slot_tail(&self.timeline, t.prev);
                    sched_slot(&mut s, &mut self.timeline, t.prev, t.prev_start, t.prev_end);
                    if t.prev_end + tail <= b1 {
                        t.prev = SLOT_NONE;
                    }
                }
                if let Some(len) = self.timeline.slots.get(t.playing as usize).map(|x| x.loop_len) {
                    let tail = slot_tail(&self.timeline, t.playing);
                    // passes wholly behind the segment (a region shortened under the playhead)
                    if t.pass_end + tail <= b0 {
                        let skip = ((b0 - t.pass_end) / len).floor().max(0.0);
                        t.pass_start += skip * len;
                        t.pass_end += skip * len;
                    }
                    for _ in 0..SLOT_PASSES_MAX {
                        sched_slot(&mut s, &mut self.timeline, t.playing, t.pass_start, t.pass_end.min(t.stop_at));
                        if t.pass_end >= b1 || t.pass_end >= t.stop_at {
                            break;
                        }
                        // the next pass starts where this one ends (its echoes ring on as `prev`)
                        if tail > 0.0 && t.prev == SLOT_NONE {
                            (t.prev, t.prev_start, t.prev_end) = (t.playing, t.pass_start, t.pass_end);
                        }
                        t.pass_start = t.pass_end;
                        t.pass_end += len;
                    }
                }
                self.launch[k] = t;
            }
        }
        // a playing audio slot whose timeline went away fades out over the clip-edge declick
        let mut faded = false;
        if let Some(f) = self.fading.as_mut() {
            if f.until.is_nan() {
                f.until = b0 + f64::from(crate::engine::DECLICK_S) / spb;
            }
            let end = f.end.min(f.until);
            if let Some(slot) = f.tl.slots.get_mut(f.slot as usize) {
                slot.clip.start = f.start;
                slot.clip.end = end;
                slot.clip.fade_out = crate::engine::DECLICK_S;
                let tl = &*f.tl;
                s.clip(tl, &tl.slots[f.slot as usize].clip);
            }
            faded = end <= b1;
        }
        if faded {
            if let Some(f) = self.fading.take() {
                self.trash(Garbage::Timeline(f.tl));
            }
        }
    }
}

/// At most this many passes of one Session loop in one segment (a loop shorter than a block).
const SLOT_PASSES_MAX: usize = 64;

/// How far past its end slot `i`'s echo repeats ring (patterns; 0 for audio).
fn slot_tail(tl: &Timeline, i: u32) -> f64 {
    match tl.slots.get(i as usize).map(|x| &x.clip.src) {
        Some(ClipSrc::Pat(pi)) => tl.pats.get(*pi).map_or(0.0, |p| p.tail),
        _ => 0.0,
    }
}

/// Schedules slot `i` as the clip from `start` to `end` (one pass, or what is left of it).
fn sched_slot(s: &mut ClipSched<'_>, tl: &mut Timeline, i: u32, start: f64, end: f64) {
    let Some(slot) = tl.slots.get_mut(i as usize) else { return };
    slot.clip.start = start;
    slot.clip.end = end;
    let tl = &*tl;
    s.clip(tl, &tl.slots[i as usize].clip);
}

/// What scheduling one clip writes to: the audio thread's voices, instruments, buffers and
/// MIDI out, borrowed apart from [`Rt`] so the timeline can be read while they are written
/// (nothing here allocates: references and numbers only). `b0..b1` is the segment, starting
/// `at` frames into the block and `n` frames long.
struct ClipSched<'a> {
    voices: &'a mut VoicePool,
    synths: &'a mut SynthBank,
    plugs: &'a mut PlugBank,
    graph: &'a mut Graph,
    midi_out_tx: &'a mut Option<rtrb::Producer<crate::midi::MidiOutEv>>,
    mout_offs: &'a mut Vec<(u64, u64, [u8; 3])>,
    comp_l: &'a mut [f32],
    comp_r: &'a mut [f32],
    swap_l: &'a mut [f32],
    swap_r: &'a mut [f32],
    cc_sent: &'a mut [f32],
    sr: f32,
    preroll: usize,
    block_t0: Instant,
    abs_frames: u64,
    b0: f64,
    b1: f64,
    at: usize,
    n: usize,
    bps: f64,
    spb: f64,
    swap_frames: u32,
}

impl ClipSched<'_> {
    /// Schedules clip `c` of timeline `tl` for the segment: its pattern notes (with their
    /// frame offsets integrated through the tempo map), its audio or its comp.
    fn clip(&mut self, tl: &Timeline, c: &ClipRt) {
        let (b0, b1, at, n, bps, spb, swap_frames) = (self.b0, self.b1, self.at, self.n, self.bps, self.spb, self.swap_frames);
        let tempo = &tl.tempo;
        let sr = self.sr;
        // see `Rt::schedule`: the same rounding of event beats to samples
        let tol = crate::clipmix::EDGE_EPS * bps;
        let delay_of = |beat: f64| (tempo.seconds_between(b0, beat) * f64::from(sr) + crate::clipmix::EDGE_EPS).max(0.0) as u32 + at as u32;
        // a pattern's echo repeats ring on past its clip's end
        let tail = match &c.src {
            ClipSrc::Pat(pi) => tl.pats.get(*pi).map_or(0.0, |p| p.tail),
            _ => 0.0,
        };
        if c.end + tail <= b0 || c.start >= b1 {
            return;
        }
        match &c.src {
            ClipSrc::Pat(pi) => {
                let Some(pat) = tl.pats.get(*pi) else { return };
                if pat.len <= 0.0 {
                    return;
                }
                let base = c.start - c.offset;
                let lo = b0.max(c.start);
                let hi = b1.min(c.end + tail);
                let r0 = ((lo - base - tail) / pat.len).floor() as i64 - 1;
                let r1 = ((hi - base) / pat.len).floor() as i64;
                // the controller lanes first: a note starting with a move hears it (a voice reads
                // its CCs as it starts). Inside the clip only: a lane has no echo tail
                let (cl, ch_hi) = (b0.max(c.start), b1.min(c.end));
                if !pat.ccs.is_empty() && ch_hi > cl {
                    let mut sink = CcSink {
                        voices: &mut *self.voices,
                        synths: &mut *self.synths,
                        plugs: &mut *self.plugs,
                        midi_out_tx: &mut *self.midi_out_tx,
                        block_t0: self.block_t0,
                        sr,
                        preroll: self.preroll,
                    };
                    let audible = self.graph.tracks.get(c.track).is_some_and(|t| t.on);
                    for r in ((cl - base) / pat.len).floor() as i64..=((ch_hi - base) / pat.len).floor() as i64 {
                        let off = base + r as f64 * pat.len;
                        let (p0, p1) = ((cl - off).max(0.0), (ch_hi - off).min(pat.len));
                        for l in &pat.ccs {
                            let (Some(ch), Some(sent)) = (tl.chans.get(l.chan), self.cc_sent.get_mut(l.slot)) else { continue };
                            // a muted track's routed-out channel says nothing to the gear
                            if ch.midi_out.is_some() && !audible {
                                continue;
                            }
                            lane_moves(l, p0, p1, sent, ch.midi_out.is_some(), |t, v| sink.send(ch, delay_of(off + t), l.cc, v));
                        }
                    }
                }
                // slide notes after the notes they bend (a slide moves what has started by then)
                for slides in [false, true] {
                    for r in r0..=r1 {
                        for nt in pat.notes.iter().filter(|nt| nt.slide == slides) {
                            let nb = base + r as f64 * pat.len + nt.beat;
                            // where its source plays: inside the clip (an echo of a note
                            // the clip plays may sound after the clip's end)
                            let src = nb - (nt.beat - nt.origin);
                            if nb >= lo - tol && nb < hi - tol && src >= c.start - tol && src < c.end - tol {
                                let Some(ch) = tl.chans.get(nt.chan) else { continue };
                                if !ch.on {
                                    continue;
                                }
                                let delay = delay_of(nb);
                                // as long as its source plays: up to the clip's end
                                let nlen = nt.len.min(c.end - src);
                                if slides {
                                    // the glide's length is the real time across its clipped
                                    // beat interval, not its beats at the onset's tempo
                                    let len = if nt.glide > 0.0 {
                                        nt.glide * sr
                                    } else {
                                        (tempo.seconds_between(nb, nb + nlen) * f64::from(sr)) as f32
                                    };
                                    // a routed channel's slide note still plays — as a plain
                                    // note (the pitch glide itself is not part of v1)
                                    if let Some(och) = ch.midi_out {
                                        if self.preroll == 0 && self.graph.tracks.get(c.track).is_some_and(|t| t.on) {
                                            let vel = (nt.vel * 127.0).round().clamp(1.0, 127.0) as u8;
                                            let dur = tempo.seconds_between(nb, nb + nlen) as f32;
                                            if self.mout_offs.len() < MOUT_OFFS_MAX
                                                && mout(
                                                    self.midi_out_tx,
                                                    self.block_t0,
                                                    self.sr,
                                                    delay,
                                                    ch.id,
                                                    crate::midi::MidiOutEv::note_on(och, nt.key, vel),
                                                )
                                            {
                                                self.mout_offs.push((
                                                    self.abs_frames + delay as u64 + (dur * sr) as u64,
                                                    ch.id,
                                                    crate::midi::MidiOutEv::note_off(och, nt.key),
                                                ));
                                            }
                                        }
                                        continue;
                                    }
                                    slide(self.voices, self.synths, ch, delay, nt.key, len);
                                    continue;
                                }
                                let end = nt.end(tempo.seconds_between(nb, nb + nlen) as f32);
                                // the channel plays OUT: note-on now, note-off at the end
                                // of its notated length, no local voice — a slide's glide
                                // is not part of v1
                                if let Some(och) = ch.midi_out {
                                    // a muted (or gone) track silences the audio; it silences the
                                    // notes too — the mixer cannot reach an external synth
                                    let audible = self.graph.tracks.get(c.track).is_some_and(|t| t.on);
                                    // muted pre-roll says nothing to the gear (its beats are
                                    // still skipped, like the audio)
                                    if self.preroll == 0 && audible {
                                        let vel = (nt.vel * 127.0).round().clamp(1.0, 127.0) as u8;
                                        let dur = tempo.seconds_between(nb, nb + nlen) as f32;
                                        if self.mout_offs.len() < MOUT_OFFS_MAX
                                            && mout(
                                                self.midi_out_tx,
                                                self.block_t0,
                                                self.sr,
                                                delay,
                                                ch.id,
                                                crate::midi::MidiOutEv::note_on(och, nt.key, vel),
                                            )
                                        {
                                            self.mout_offs.push((
                                                self.abs_frames + delay as u64 + (dur * sr) as u64,
                                                ch.id,
                                                crate::midi::MidiOutEv::note_off(och, nt.key),
                                            ));
                                        }
                                    }
                                    continue;
                                }
                                let (dest, gain) = match ch.insert {
                                    None => (Dest::Track(c.track), 1.0),
                                    // routed past the track: the track still mutes and scales it
                                    Some(k) => match self.graph.tracks.get(c.track) {
                                        Some(t) if t.on => (Dest::Insert(k), t.gain),
                                        _ => continue,
                                    },
                                };
                                // a Resonator note latches its exciter (and starts its
                                // smoothing) from the automation at its own beat: the block's
                                // automation is applied after its notes are scheduled
                                if ch.kind == VoiceKind::Resonator {
                                    self.voices.res_onset = res_onset(tl, nt.chan, nb);
                                }
                                play(
                                    self.voices,
                                    self.synths,
                                    self.plugs,
                                    ch,
                                    nt.chan,
                                    dest,
                                    delay,
                                    end,
                                    nt.key,
                                    nt.vel,
                                    gain,
                                    nt.pan,
                                    nt.fine,
                                    nt.mch,
                                    self.sr,
                                );
                                self.voices.res_onset = None;
                            }
                        }
                    }
                }
            }
            ClipSrc::Auto(_) => {}
            ClipSrc::Comp(cp) => {
                let from = tempo.seconds_at(b0);
                let start = tempo.seconds_at(c.start);
                let sr = f64::from(sr);
                let (mut i0, i1) = crate::clipmix::clip_frame_range(c, b0, bps, n);
                // A flattened file starts at the clip's left edge. Match its source
                // boundary when floating-point rounding puts a sample just before it.
                while i0 < i1 && from - start + i0 as f64 * bps * spb < -crate::clipmix::EDGE_EPS * bps * spb {
                    i0 += 1;
                }
                if i1 <= i0 {
                    return;
                }
                let (tl_l, tl_r, track_gain) = if let Some(k) = c.insert {
                    let Some(track) = self.graph.tracks.get(c.track).filter(|t| t.on) else { return };
                    let Some(ins) = self.graph.inserts.get_mut(k) else { return };
                    ins.dirty = true;
                    (&mut ins.l, &mut ins.r, track.gain)
                } else {
                    let Some((l, r)) = self.graph.track_bufs.get_mut(c.track) else { return };
                    self.graph.track_dirty[c.track] = true;
                    (l, r, 1.0)
                };
                let m = i1 - i0;
                let (bl, br) = (&mut self.comp_l[..m], &mut self.comp_r[..m]);
                bl.fill(0.0);
                br.fill(0.0);
                let first = from + i0 as f64 / sr;
                cp.render_add(first, c.start - c.offset, sr, bl, br, tempo);
                let dur = (c.end - c.start) * spb;
                let g = track_gain * 10f32.powf(c.gain / 20.0);
                let (pl, pr) = (if c.pan > 0.0 { 1.0 - c.pan } else { 1.0 }, if c.pan < 0.0 { 1.0 + c.pan } else { 1.0 });
                for k in 0..m {
                    let t = (b0 + (i0 + k) as f64 * bps - c.start) * spb;
                    let mut env = g;
                    if c.fade_in > 0.0 && t < c.fade_in as f64 {
                        env *= (t / c.fade_in as f64).max(0.0) as f32;
                    }
                    let left = dur - t;
                    if c.fade_out > 0.0 && left < c.fade_out as f64 {
                        env *= (left / c.fade_out as f64).max(0.0) as f32;
                    }
                    tl_l[at + i0 + k] += bl[k] * env * pl;
                    tl_r[at + i0 + k] += br[k] * env * pr;
                }
            }
            ClipSrc::Audio(a) => match c.insert {
                None => {
                    let Some((tl_l, tl_r)) = self.graph.track_bufs.get_mut(c.track) else { return };
                    self.graph.track_dirty[c.track] = true;
                    // seconds already spent of the clip's source at the block start: the
                    // map's integral from the source origin (the beat `c.start - c.offset`,
                    // which both halves of a split share, so the position survives splits
                    // and left-trims at any tempo); negative before that origin
                    let origin = c.start - c.offset;
                    let sec0 = if b0 < origin { -tempo.seconds_between(b0, origin) } else { tempo.seconds_between(origin, b0) };
                    let (out_l, out_r) = (&mut tl_l[at..at + n], &mut tl_r[at..at + n]);
                    let scratch = (&mut self.comp_l[..n], &mut self.comp_r[..n], &mut self.swap_l[..n], &mut self.swap_r[..n]);
                    mix_clip(c, a, swap_frames, b0, bps, spb, sec0, out_l, out_r, 1.0, scratch);
                }
                // its own insert: past the track's insert, still muted and scaled by the track (as a routed channel)
                Some(k) => {
                    let gain = match self.graph.tracks.get(c.track) {
                        Some(t) if t.on => t.gain,
                        _ => return,
                    };
                    let Some(ins) = self.graph.inserts.get_mut(k) else { return };
                    ins.dirty = true;
                    let origin = c.start - c.offset;
                    let sec0 = if b0 < origin { -tempo.seconds_between(b0, origin) } else { tempo.seconds_between(origin, b0) };
                    let (out_l, out_r) = (&mut ins.l[at..at + n], &mut ins.r[at..at + n]);
                    let scratch = (&mut self.comp_l[..n], &mut self.comp_r[..n], &mut self.swap_l[..n], &mut self.swap_r[..n]);
                    mix_clip(c, a, swap_frames, b0, bps, spb, sec0, out_l, out_r, gain, scratch);
                }
            },
        }
    }
}

/// Adds audio clip `c` (its audio `a`) times `gain` into `out_l`/`out_r`. While a swap's
/// crossfade runs (`swap_frames` long), the clip's previous audio fades out under the new one,
/// both read at the same clip position: equal-gain, as the two are takes of the same material.
#[allow(clippy::too_many_arguments)]
fn mix_clip(
    c: &ClipRt,
    a: &Audio,
    swap_frames: u32,
    b0: f64,
    bps: f64,
    spb: f64,
    sec0: f64,
    out_l: &mut [f32],
    out_r: &mut [f32],
    gain: f32,
    (nl, nr, ol, or): (&mut [f32], &mut [f32], &mut [f32], &mut [f32]),
) {
    let swap = c.swap.as_ref().filter(|s| s.done < swap_frames);
    if swap.is_none() && gain == 1.0 {
        crate::clipmix::mix_audio_clip(c, a, b0, bps, spb, sec0, out_l, out_r);
        return;
    }
    nl.fill(0.0);
    nr.fill(0.0);
    crate::clipmix::mix_audio_clip(c, a, b0, bps, spb, sec0, nl, nr);
    let Some(s) = swap else {
        for i in 0..out_l.len() {
            out_l[i] += nl[i] * gain;
            out_r[i] += nr[i] * gain;
        }
        return;
    };
    ol.fill(0.0);
    or.fill(0.0);
    crate::clipmix::mix_audio_clip_at(c, &s.audio, s.rate, (s.invert, s.flip), b0, bps, spb, sec0, ol, or);
    let inv = 1.0 / swap_frames.max(1) as f32;
    for i in 0..out_l.len() {
        let k = ((s.done as usize + i) as f32 * inv).min(1.0);
        out_l[i] += (nl[i] * k + ol[i] * (1.0 - k)) * gain;
        out_r[i] += (nr[i] * k + or[i] * (1.0 - k)) * gain;
    }
}

/// Starts a note on a channel: the voice pool for built-ins and samplers, the channel's
/// synth instance for synth channels. `gain` is level on top of the velocity (a track
/// fader the channel's routing skips). `fine`: the note's detune in cents.
#[allow(clippy::too_many_arguments)]
pub(crate) fn play(
    voices: &mut VoicePool,
    synths: &mut SynthBank,
    plugs: &mut PlugBank,
    ch: &ChanRt,
    idx: usize,
    dest: Dest,
    delay: u32,
    end: NoteEnd,
    key: u8,
    vel: f32,
    gain: f32,
    pan: f32,
    fine: f32,
    mch: u8,
    sr: f32,
) {
    if ch.frozen || !crate::chanfunc::in_range(&ch.func, key) {
        return;
    }
    voices.taps.push(dest, delay, key, vel);
    if let Some(s) = end.seconds() {
        voices.taps.push_off(dest, delay.saturating_add((s.max(0.0) * sr) as u32), key);
    }
    // mono: the new note stops what the channel sounds (a synth or plugin channel's pattern
    // notes are cut short when the timeline is built: see `chanfunc::apply`)
    if ch.func.mono && matches!(ch.kind, VoiceKind::Sample | VoiceKind::Keys | VoiceKind::MusicBox | VoiceKind::Resonator) {
        voices.cut_chan(ch.id, delay);
    }
    if ch.kind == VoiceKind::Synth {
        if let Some(s) = synths.get(ch.id) {
            s.note_fine(delay, (end.seconds().unwrap_or_default().max(0.0) * sr) as u32, key, vel * gain, dest, pan, fine);
        }
    } else if ch.kind == VoiceKind::Plugin {
        // the level on top goes to the instance's output, not into the velocity (a plugin's
        // velocity changes its timbre)
        if let Some(s) = plugs.get(ch.id) {
            s.note_ch(delay, (end.seconds().unwrap_or_default().max(0.0) * sr) as u32, key, vel, dest, gain, fine, mch);
        }
    } else {
        voices.note(ch, idx, dest, delay, end, key, vel, gain, pan, fine);
    }
}

/// A slide note of channel `ch`: its sounding notes glide to `key` over `len` samples. Plugin
/// instruments have no way to be told (FL Studio's slide notes are native-only too).
fn slide(voices: &mut VoicePool, synths: &mut SynthBank, ch: &ChanRt, delay: u32, key: u8, len: f32) {
    match ch.kind {
        VoiceKind::Synth => {
            if let Some(s) = synths.get(ch.id) {
                s.slide(delay, key, len.max(0.0) as u32);
            }
        }
        VoiceKind::Sample | VoiceKind::Keys | VoiceKind::MusicBox | VoiceKind::Resonator => {
            voices.slide(ch.id, delay, key, len.max(0.0) as u32)
        }
        VoiceKind::Plugin | VoiceKind::Click { .. } => {}
    }
}

/// Adds what the inserts of level `lv` send into their targets' send inputs: the post-fader
/// output times the send level (ramped across the block), through the send's delay line.
/// `tl`/`tr`: scratch, at least `n` long. An idle insert sends silence (its delay lines still
/// play out what they hold).
fn send_level(inserts: &mut [InsertRt], lv: usize, n: usize, tl: &mut [f32], tr: &mut [f32]) {
    for a in 1..inserts.len() {
        if inserts[a].level != lv {
            continue;
        }
        for si in 0..inserts[a].sends.len() {
            let to = inserts[a].sends[si].to;
            let Some((src, dst)) = pair_mut(inserts, a, to) else { continue };
            let idle = src.idle;
            let s = &mut src.sends[si];
            if idle && s.dly.0.is_empty() {
                s.g_cur = s.gain;
                continue;
            }
            let (g0, g1) = (s.g_cur, s.gain);
            let step = (g1 - g0) / n as f32;
            for i in 0..n {
                let g = g0 + step * (i + 1) as f32;
                (tl[i], tr[i]) = if idle { (0.0, 0.0) } else { (src.post_l[i] * g, src.post_r[i] * g) };
            }
            s.g_cur = g1;
            s.dly.0.run(&mut tl[..n]);
            s.dly.1.run(&mut tr[..n]);
            if dst.fed {
                for i in 0..n {
                    dst.sl[i] += tl[i];
                    dst.sr[i] += tr[i];
                }
            }
        }
    }
}

/// Two different inserts, mutably.
fn pair_mut(v: &mut [InsertRt], a: usize, b: usize) -> Option<(&mut InsertRt, &mut InsertRt)> {
    if a == b || a >= v.len() || b >= v.len() {
        return None;
    }
    if a < b {
        let (x, y) = v.split_at_mut(b);
        Some((&mut x[a], &mut y[0]))
    } else {
        let (x, y) = v.split_at_mut(a);
        Some((&mut y[0], &mut x[b]))
    }
}

/// One insert's turn in a block: silence gate, effect chain, fader/pan, PDC delay. Leaves the
/// insert's output in `ins.l`/`ins.r` (or `ins.idle` set: it contributes nothing).
/// `aligned`: the PDC delay is in the path (see `InsertRt::pdc_on`): while playing, and
/// always in an offline render (its tail after the end still needs the compensation).
#[allow(clippy::too_many_arguments)]
fn process_insert(
    ins: &mut InsertRt,
    k: usize,
    n: usize,
    ctx: &ProcessCtx,
    aligned: bool,
    enabled: bool,
    watch: &[Id],
    taps: &mut Taps,
    shared: &Shared,
    keys: &[KeyBuf],
) {
    // also set here: offline renders run chains on worker threads, each with its own float mode
    let _no_denormals = crate::processor::NoDenormals::new();
    let gate = gate(ins, n, enabled, ctx.playing, watch, (UNFED_HOLD_S * ctx.sample_rate) as usize);
    ins.idle = gate == Gate::Idle;
    if ins.idle {
        // no signal in, nothing left in the effects or the delay line: nothing out
        rms_toward_silence(shared, k, n, ctx.sample_rate);
        ins.g_cur = if ins.on { ins.gain } else { 0.0 };
        return;
    }
    // the chain, the fader or the PDC line writes into the buffer this block
    ins.dirty = true;
    if gate == Gate::Run {
        run_chain(ins, n, ctx, watch, taps, shared, keys);
        // the strip EQ (FL's track EQ): after the effects, before width, pan and fader
        let InsertRt { eq, l, r, .. } = ins;
        eq.process(l, r, n, ctx.sample_rate);
    }
    // stereo width: M/S side gain, ramped across the block; exactly 1 is a bit-exact bypass
    if gate == Gate::Run && (ins.width != 1.0 || ins.w_cur != 1.0) {
        let w0 = ins.w_cur;
        let step = (ins.width - w0) / n as f32;
        for i in 0..n {
            let w = if i + 1 == n { ins.width } else { w0 + step * (i + 1) as f32 };
            let (m, s) = ((ins.l[i] + ins.r[i]) * 0.5, (ins.l[i] - ins.r[i]) * 0.5 * w);
            ins.l[i] = m + s;
            ins.r[i] = m - s;
        }
    }
    ins.w_cur = ins.width;
    // fader + pan, smoothed across the block (a skipped chain outputs zeros)
    let target = if ins.on { ins.gain } else { 0.0 };
    if gate == Gate::Run {
        let (gl, gr) = (if ins.pan > 0.0 { 1.0 - ins.pan } else { 1.0 }, if ins.pan < 0.0 { 1.0 + ins.pan } else { 1.0 });
        let g0 = ins.g_cur;
        let step = (target - g0) / n as f32;
        let (mut pl, mut pr) = (0f32, 0f32);
        let (mut sql, mut sqr) = (0f32, 0f32);
        for i in 0..n {
            let gg = g0 + step * (i + 1) as f32;
            let (l, r) = (ins.l[i] * (gg * gl), ins.r[i] * (gg * gr));
            ins.l[i] = l;
            ins.r[i] = r;
            pl = pl.max(l.abs());
            pr = pr.max(r.abs());
            sql += l * l;
            sqr += r * r;
        }
        if ins.unfed {
            ins.quiet_out = if pl.max(pr) < UNFED_FLOOR { ins.quiet_out.saturating_add(n) } else { 0 };
        }
        if k < MAX_INSERTS {
            fmax(&shared.meters[k].0, pl);
            fmax(&shared.meters[k].1, pr);
            // RMS ballistics: a one-pole on the block mean-square (bilinear coefficient,
            // allocation-free like the peak above)
            let a = {
                let bt = n as f32 / ctx.sample_rate.max(1.0);
                bt / (RMS_TAU + bt)
            };
            let (ql, qr) = (&shared.rms_sq[k].0, &shared.rms_sq[k].1);
            let sl = fget(ql);
            ql.store((sl + a * (sql / n as f32 - sl)).to_bits(), Relaxed);
            let sr = fget(qr);
            qr.store((sr + a * (sqr / n as f32 - sr)).to_bits(), Relaxed);
        }
    }
    ins.g_cur = target;
    if gate == Gate::Skip {
        // parked and silent: the fader block above only runs on Gate::Run, so the envelope
        // is advanced here instead — a finished sound decays during playback too
        rms_toward_silence(shared, k, n, ctx.sample_rate);
    }
    if ins.want_post {
        ins.post_l[..n].copy_from_slice(&ins.l[..n]);
        ins.post_r[..n].copy_from_slice(&ins.r[..n]);
    }
    if !ins.pdc_l.is_empty() && !ins.low_lat && (aligned || ins.pdc_on) {
        let d = ins.pdc_l.len();
        // a stop switches from delayed to direct output: crossfade across this block instead of
        // jumping (tails still ringing would click). A start switches at once: the line is empty
        // then, and what plays first is the pre-roll, not heard.
        let (from, to) = (if ins.pdc_on && !aligned { 1.0 } else { 0.0 }, if aligned { 1.0 } else { 0.0 });
        let from = if aligned { 1.0 } else { from };
        let step = (to - from) / n as f32;
        for i in 0..n {
            let w = ins.pdc_w;
            let (a, b) = (ins.pdc_l[w], ins.pdc_r[w]);
            ins.pdc_l[w] = ins.l[i];
            ins.pdc_r[w] = ins.r[i];
            let k = if from == to { to } else { from + step * (i + 1) as f32 };
            ins.l[i] = a * k + ins.l[i] * (1.0 - k);
            ins.r[i] = b * k + ins.r[i] * (1.0 - k);
            ins.pdc_w = if w + 1 == d { 0 } else { w + 1 };
        }
        if !aligned {
            // stopped: the line restarts empty at the next play (bounded: the line's length, once per stop)
            ins.pdc_l.fill(0.0);
            ins.pdc_r.fill(0.0);
            ins.pdc_w = 0;
        }
        ins.pdc_on = aligned;
    }
}

/// Most loop wraps of one block a resample marks (a loop shorter than a sixteenth of a block is
/// not a take anyway). Fixed, so nothing is allocated.
const TAP_MARKS: usize = 16;

/// The frames of the block being rendered that belong to a resample take. The transport walk
/// notes them; the output they stand for exists only once the mixer has run.
#[derive(Default)]
struct RecTap {
    /// `from..to`, one stretch (a take starts once in a block and then goes on). Empty: `to` 0.
    from: usize,
    to: usize,
    /// Frames where a loop pass ended, in order; `n` used.
    marks: [usize; TAP_MARKS],
    n: usize,
}

impl RecTap {
    fn add(&mut self, from: usize, to: usize) {
        if self.to == 0 {
            self.from = from;
        }
        self.to = to;
    }

    fn mark(&mut self, at: usize) {
        if self.n < TAP_MARKS {
            self.marks[self.n] = at;
            self.n += 1;
        }
    }

    /// Copies the stretch from the output of insert `src` (0 = the master) after its fader into
    /// the record ring, a NaN frame at each pass end. A full ring drops frames, as input
    /// recording does. No allocation.
    fn capture(self, ring: &mut rtrb::Producer<f32>, inserts: &[InsertRt], src: Id) {
        if self.to == 0 {
            return;
        }
        let ins = inserts.iter().position(|i| i.id == src);
        // the master has no compensation line: its buffers are its output. Another insert's
        // buffers went through its line by now, `post` did not. An idle or removed insert: silence.
        let out = match ins {
            Some(0) => Some((&inserts[0].l, &inserts[0].r)),
            Some(k) if !inserts[k].idle => Some((&inserts[k].post_l, &inserts[k].post_r)),
            _ => None,
        };
        let mut marks = self.marks[..self.n].iter().copied().peekable();
        for i in self.from..=self.to {
            while marks.next_if(|&m| m <= i).is_some() {
                if ring.slots() >= 2 {
                    let _ = ring.push(f32::NAN);
                    let _ = ring.push(f32::NAN);
                }
            }
            if i == self.to || ring.slots() < 2 {
                continue;
            }
            // NaN is the pass marker: never let one in from an effect
            let (l, r) = out.map_or((0.0, 0.0), |(l, r)| (l[i], r[i]));
            let _ = ring.push(if l.is_finite() { l } else { 0.0 });
            let _ = ring.push(if r.is_finite() { r } else { 0.0 });
        }
    }
}

/// The parked note-offs cap. Past it the newest off is not parked (the note hangs until the
/// next flush — the same class as a dropped ring push); the Vec never grows in the callback.
const MOUT_OFFS_MAX: usize = 4096;

/// Queues one MIDI out message due `at` frames into the callback (a free fn: the scheduler
/// calls it while `self.timeline` is borrowed, so only the fields it needs are taken). A
/// full ring drops the message — never blocks the callback; with no ring wired there is
/// nothing to do.
/// Where a controller lane's moves go: the channel's instrument (a plugin or Chop instance by
/// its event queue, sample-accurately; the Keys voices from the block they fall in; a synth's
/// mod wheel) or, for a channel routed out, MIDI out.
struct CcSink<'a> {
    voices: &'a mut VoicePool,
    synths: &'a mut SynthBank,
    plugs: &'a mut PlugBank,
    midi_out_tx: &'a mut Option<rtrb::Producer<crate::midi::MidiOutEv>>,
    block_t0: Instant,
    sr: f32,
    preroll: usize,
}

impl CcSink<'_> {
    fn send(&mut self, ch: &ChanRt, delay: u32, cc: u8, v: f32) {
        if ch.frozen {
            return;
        }
        if let Some(och) = ch.midi_out {
            // muted pre-roll says nothing to the gear (as with its notes)
            if self.preroll == 0 {
                let value = (v * 127.0).round().clamp(0.0, 127.0) as u8;
                mout(self.midi_out_tx, self.block_t0, self.sr, delay, ch.id, crate::midi::MidiOutEv::control(och, cc, value));
            }
            return;
        }
        match ch.kind {
            VoiceKind::Plugin => {
                if let Some(s) = self.plugs.get(ch.id) {
                    s.cc_at(delay, cc, v);
                }
            }
            VoiceKind::Synth => {
                if cc == crate::plug::CC_MOD_WHEEL {
                    if let Some(s) = self.synths.get(ch.id) {
                        s.set_wheel(v);
                    }
                }
            }
            _ => self.voices.set_cc_chan(ch.id, cc, v),
        }
    }
}

/// The moves of lane `l` over its pattern beats `[p0, p1)`: its value at each of its own
/// points and on the [`CC_GRID`] between them, handed to `emit` (pattern beat, value) when it
/// differs from what was sent last (`sent`, NaN = nothing yet: the value at `p0` goes out
/// first). `quant`: compare as 7-bit MIDI values (a channel routed out sends no repeats).
fn lane_moves(l: &CcLaneRt, p0: f64, p1: f64, sent: &mut f32, quant: bool, mut emit: impl FnMut(f64, f32)) {
    if p1.is_nan() || p0.is_nan() || p1 <= p0 || l.points.is_empty() {
        return;
    }
    let val = |t: f64| {
        let v = crate::model::points_value_at(&l.points, t).unwrap_or(0.0);
        if quant {
            (v * 127.0).round() / 127.0
        } else {
            v
        }
    };
    let mut put = |t: f64, sent: &mut f32| {
        let v = val(t);
        if sent.is_nan() || (v - *sent).abs() > CC_EPS {
            emit(t, v);
            *sent = v;
        }
    };
    if sent.is_nan() {
        put(p0, sent);
    }
    // the span is half-open: a point or grid step on `p0` is this span's (the span before
    // ended short of it)
    let mut k = (p0 / CC_GRID).ceil() as i64;
    while (k as f64) * CC_GRID < p0 {
        k += 1;
    }
    let mut i = l.points.partition_point(|q| q.t < p0);
    loop {
        let tg = k as f64 * CC_GRID;
        let tp = l.points.get(i).map_or(f64::INFINITY, |q| q.t);
        let t = tg.min(tp);
        if t >= p1 {
            break;
        }
        if tg <= t {
            k += 1;
        }
        // every point at this time (a jump's two): the value after them
        while l.points.get(i).is_some_and(|q| q.t <= t) {
            i += 1;
        }
        put(t, sent);
    }
}

/// Keeps what each controller lane slot sent across a timeline swap (matched by channel id
/// and CC; a new slot starts unsent). `tmp` is scratch as long as `sent`.
fn carry_cc_sent(new: &Timeline, old: &Timeline, sent: &mut [f32], tmp: &mut [f32]) {
    let n = new.cc_slots.len().min(sent.len()).min(tmp.len());
    for (k, &(id, cc, _)) in new.cc_slots.iter().take(n).enumerate() {
        tmp[k] = match old.cc_slots.binary_search_by(|&(i, c, _)| (i, c).cmp(&(id, cc))) {
            Ok(j) if j < sent.len() => sent[j],
            _ => f32::NAN,
        };
    }
    sent[..n].copy_from_slice(&tmp[..n]);
}

fn mout(
    tx: &mut Option<rtrb::Producer<crate::midi::MidiOutEv>>,
    t0: std::time::Instant,
    sr: f32,
    at: u32,
    chan: u64,
    bytes: [u8; 3],
) -> bool {
    // a ring with no producer counts as delivered (there is nothing to deliver to —
    // offline renders); a full ring returns false so the caller can keep the work
    let Some(tx) = tx.as_mut() else { return true };
    let due = t0 + std::time::Duration::from_secs_f64(f64::from(at) / f64::from(sr));
    tx.push(crate::midi::MidiOutEv { due, chan, bytes, len: 3 }).is_ok()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Gate {
    /// Process the chain.
    Run,
    /// The chain is parked (silent input, tails over): skip it, the PDC line may still be draining.
    Skip,
    /// Parked and the PDC line is empty too: the insert contributes nothing.
    Idle,
}

/// Which inserts nothing can feed, from the timeline (built from the same project as the
/// graph; a table of another length marks none). RT-safe: no allocation.
fn mark_unfed(inserts: &mut [InsertRt], unfed: &[bool]) {
    let fits = unfed.len() == inserts.len();
    for (k, ins) in inserts.iter_mut().enumerate() {
        let now = fits && unfed[k];
        if now != ins.unfed {
            ins.unfed = now;
            ins.quiet_out = 0;
        }
    }
}

/// Silence skipping. An insert whose input is exact digital silence for longer than the
/// tail of its chain (every effect's ring-down, summed, plus the dry-path delays) puts out
/// silence whether or not the effects run, so they are settled once (`Processor::park`)
/// and then skipped until the input is non-silent again. Chains with an effect of unknown
/// tail (`tail_samples() == None`, e.g. hosted plugins) or a watched effect never skip, except
/// on an insert nothing can feed (a frozen track's) after [`UNFED_HOLD_S`] of silence in and out.
fn gate(ins: &mut InsertRt, n: usize, enabled: bool, playing: bool, watch: &[Id], unfed_hold: usize) -> Gate {
    if !enabled {
        return Gate::Run;
    }
    // scanning the full input of every insert every block is O(inserts × block) at any project
    // size: while nothing wrote into the buffer it is known zeros, so only a written one (the
    // `dirty` writers, see [`InsertRt`]) has to be scanned at all
    let silent = if ins.dirty { ins.l[..n].iter().all(|&x| x == 0.0) && ins.r[..n].iter().all(|&x| x == 0.0) } else { true };
    if !silent {
        ins.quiet = 0;
        ins.quiet_out = 0;
        ins.parked = false;
        return Gate::Run;
    }
    // silence that has already passed *before* this block: whatever rings on into the block
    // (an effect tail, a PDC line) still has to be rendered
    let before = ins.quiet;
    ins.quiet = ins.quiet.saturating_add(n);
    // an insert nothing can feed (a frozen track's), silent in and out for long enough: a
    // hosted effect's unknown tail is over too, and it stops costing CPU
    let settled = ins.unfed && before >= unfed_hold && ins.quiet_out >= unfed_hold;
    // an effect that follows another track or the beat through silence (a keyed compressor,
    // a pump) runs on while the song plays, parked or not: waking it at the first block with
    // sound would tie its state to the buffer size. Stopped, the chain parks as before, so the
    // time spent stopped never carries into playback. A look-ahead slot that low-latency
    // monitoring skips does not count: it would not run anyway.
    let low_lat = ins.low_lat;
    let follows = |s: &FxSlot| {
        !s.bypass
            && s.mix > 0.0005
            && (!low_lat || s.runs_monitored())
            && s.proc.as_ref().is_some_and(|p| p.runs_in_silence(s.key.is_some()))
    };
    if playing && !settled && taking_part(&ins.fx).any(follows) {
        ins.parked = false;
        return Gate::Run;
    }
    if !ins.parked {
        let mut tail = 0usize;
        for s in taking_part(&ins.fx) {
            if !watch.is_empty() && watch.contains(&s.id) {
                return Gate::Run;
            }
            if s.bypass {
                // a bypass ramp-out — and the dry handoff after it — is still audible: the
                // chain keeps running until both fades settle, whatever the tails say. The
                // flip may land after the silence began, so the elapsed quiet does not cover
                // the fade; parking here would freeze it mid-ramp and cut the wet (or the
                // still-late dry) at a block boundary. run_chain only advances a slot's fades
                // where it runs the slot at all (low-latency monitoring skips delayed slots),
                // so a fade that cannot advance must not hold the chain awake either.
                let delayed = !s.dly_l.is_empty();
                let fading = (s.fade > 0.0 && (s.proc.is_some() || s.rack.is_some())) || (s.dly_fade > 0.0 && delayed);
                if fading && (!ins.low_lat || s.runs_monitored()) {
                    return Gate::Run;
                }
                continue;
            }
            tail = tail.saturating_add(s.dly_l.len());
            if s.mix > 0.0005 {
                if let Some(p) = s.proc.as_ref() {
                    match p.tail_samples() {
                        Some(t) => tail = tail.saturating_add(t),
                        None if settled => {}
                        None => return Gate::Run,
                    }
                }
            }
        }
        // the strip EQ runs after the chain and rings on too (its filters most of all)
        tail = tail.saturating_add(ins.eq.tail_samples());
        if before < tail {
            return Gate::Run;
        }
        for s in ins.fx.iter_mut() {
            if let Some(p) = s.proc.as_mut() {
                p.park();
            }
        }
        ins.eq.reset();
        ins.parked = true;
        ins.idle_at = tail.saturating_add(ins.pdc_l.len());
    }
    if before >= ins.idle_at {
        Gate::Idle
    } else {
        Gate::Skip
    }
}

fn run_chain(ins: &mut InsertRt, n: usize, ctx: &ProcessCtx, watch: &[Id], taps: &mut Taps, shared: &Shared, keys: &[KeyBuf]) {
    let mut run = ChainRun { ctx, low_lat: ins.low_lat, watch, taps, shared, keys };
    let InsertRt { fx, l, r, dry_l, dry_r, .. } = ins;
    run_slots(fx, &mut l[..n], &mut r[..n], &mut dry_l[..n], &mut dry_r[..n], &mut run);
}

/// Runs an effect list in order on `l`/`r`: an insert's, or one chain of a rack. `dry_l`/`dry_r`:
/// scratch as long as `l`. Audio thread: no allocation.
fn run_slots(mut fx: &mut [FxSlot], l: &mut [f32], r: &mut [f32], dry_l: &mut [f32], dry_r: &mut [f32], run: &mut ChainRun<'_>) {
    let n = l.len();
    // bypass declick: the wet contribution ramps over ~5 ms in either direction, so flipping
    // bypass never cuts a ringing tail (or a fed delay line) in one sample
    let declick = 1.0 / (0.005 * run.ctx.sample_rate);
    while let Some((slot, rest)) = std::mem::take(&mut fx).split_first_mut() {
        // out of the slot while it runs, so that both can be used (a pointer moves)
        let mut rack = slot.rack.take();
        let (kids, rest) = rest.split_at_mut(rack.as_ref().map_or(0, |r| r.span));
        fx = rest;
        let early = match &rack {
            Some(k) if run.low_lat => slot.dly_l.len().saturating_sub(k.live_latency(kids)),
            _ => 0,
        };
        let delayed = !slot.dly_l.is_empty();
        if run.low_lat && rack.is_none() && !slot.runs_monitored() {
            continue; // low-latency monitoring: look-ahead effects are bypassed
        }
        let w = run.watch.iter().position(|&id| id == slot.id);
        if let Some(w) = w {
            push_tap(&mut run.taps.input[w], l, r);
        }
        // the wet path runs while it is audible or still ramping out: a bypassed slot whose
        // fade has reached 0 costs nothing again
        let fading = (!slot.bypass && slot.mix > 0.0005) || (slot.bypass && slot.fade > 0.0);
        // the wet is gone, but the dry path still sits on the old latency: hand it back in a
        // second declick (dropping the delay in one step would click with a phase jump)
        let releasing = slot.bypass && slot.fade <= 0.0 && slot.dly_fade > 0.0 && delayed;
        if !slot.bypass && slot.mix <= 0.0005 && delayed {
            // fully dry: still late by the latency PDC is compensating for
            slot.delay_dry(l, r, early);
        } else if releasing {
            dry_l.copy_from_slice(l);
            dry_r.copy_from_slice(r);
            slot.delay_dry(l, r, early);
            let mut w = slot.dly_fade;
            for i in 0..n {
                w -= declick;
                if w < 0.0 {
                    w = 0.0;
                }
                l[i] += (dry_l[i] - l[i]) * (1.0 - w);
                r[i] += (dry_r[i] - r[i]) * (1.0 - w);
            }
            slot.dly_fade = w;
            if w == 0.0 {
                slot.clear_delay();
            }
        } else if fading && (slot.proc.is_some() || rack.is_some()) {
            let mix = slot.mix.min(1.0);
            let mut g = slot.fade;
            let down = slot.bypass;
            // the ramp must run whenever the wet scale is not settled: a bypass flip at
            // full Mix arrives with g == 1.0 and still has to ramp down to dry
            let blending = mix < 0.9995 || g < 0.9995 || down;
            if blending || delayed {
                dry_l.copy_from_slice(l);
                dry_r.copy_from_slice(r);
            }
            if let Some(rk) = rack.as_mut() {
                rk.process(kids, l, r, run);
            } else if let (Some(p), Some(_inside)) = (slot.proc.as_mut(), run.shared.parts.enter(slot.id)) {
                match slot.key.and_then(|k| run.keys.get(k)).and_then(|key| key.block(n)) {
                    Some(key) => p.process_sidechain(l, r, key, run.ctx),
                    None => p.process(l, r, run.ctx),
                }
            }
            // a misbehaving (hosted) effect must not poison the effects after it and the
            // mix: a filter fed one NaN stays NaN for good
            finite_or_silent(l);
            finite_or_silent(r);
            if delayed {
                // the line runs at every Mix so lowering it never plays stale audio
                slot.delay_dry(dry_l, dry_r, early);
            }
            if blending {
                for i in 0..n {
                    if down {
                        g -= declick;
                        if g < 0.0 {
                            g = 0.0;
                        }
                    } else {
                        g += declick;
                        if g > 1.0 {
                            g = 1.0;
                        }
                    }
                    let wet = mix * g;
                    l[i] = dry_l[i] + (l[i] - dry_l[i]) * wet;
                    r[i] = dry_r[i] + (r[i] - dry_r[i]) * wet;
                }
            }
            slot.fade = g;
        }
        if let Some(w) = w {
            let wet = if slot.bypass { None } else { slot.proc.as_ref().and_then(|p| p.wet_tap()) };
            match wet {
                Some(wet) if !wet.is_empty() => push_stereo(&mut run.taps.output[w], wet, wet),
                _ => push_stereo(&mut run.taps.output[w], l, r),
            }
            let gr = if slot.bypass { 0.0 } else { slot.proc.as_ref().map(|p| p.gain_reduction_db()).unwrap_or(0.0) };
            fset(&run.shared.gr[w], gr);
            let mut m = [0f32; METERS];
            if let Some(p) = slot.proc.as_ref() {
                p.meters(&mut m);
            }
            for (a, v) in run.shared.fx_meters[w].iter().zip(m) {
                fset(a, v);
            }
        }
        slot.rack = rack;
    }
}

fn push_tap(p: &mut rtrb::Producer<f32>, l: &[f32], r: &[f32]) {
    if p.slots() < l.len() {
        return;
    }
    for i in 0..l.len() {
        let _ = p.push((l[i] + r[i]) * 0.5);
    }
}

/// The output tap is stereo (interleaved L, R), for the windows that draw the stereo field.
fn push_stereo(p: &mut rtrb::Producer<f32>, l: &[f32], r: &[f32]) {
    let n = l.len().min(r.len());
    if p.slots() < 2 * n {
        return;
    }
    for i in 0..n {
        let _ = p.push(l[i]);
        let _ = p.push(r[i]);
    }
}

fn slot(g: &mut Graph, fx: Id) -> Option<&mut FxSlot> {
    g.inserts.iter_mut().flat_map(|i| i.fx.iter_mut()).find(|s| s.id == fx)
}

/// The Music Box knobs a [`TargetRt`] can drive (they carry only under a live Drive).
fn is_mb_target(t: TargetRt) -> bool {
    matches!(
        t,
        TargetRt::MbRing(_)
            | TargetRt::MbBrightness(_)
            | TargetRt::MbBody(_)
            | TargetRt::MbMechanical(_)
            | TargetRt::MbSpread(_)
            | TargetRt::MbRelease(_)
    )
}

/// Writes the Music Box knob `t` drives (Release is stored in seconds, mapped over its
/// ms range like [`TargetRt::KeysRelease`] over its own).
fn mb_set(ch: &mut ChanRt, t: &TargetRt, v: f32) {
    match t {
        TargetRt::MbRing(_) => ch.mb_ring = v,
        TargetRt::MbBrightness(_) => ch.mb_brightness = v,
        TargetRt::MbBody(_) => ch.mb_body = v,
        TargetRt::MbMechanical(_) => ch.mb_mechanical = v,
        TargetRt::MbSpread(_) => ch.mb_spread = v,
        TargetRt::MbRelease(_) => {
            let (lo, hi, _) = crate::musicbox::RELEASE_MS;
            ch.mb_release = lo * (hi / lo).powf(v) / 1000.0;
        }
        _ => {}
    }
}

/// A new timeline is built from the project's static values: the channels and clips an
/// automation drives keep the value they were playing (the next block glides from there to the
/// automated one; jumping back to the static value for a block was an audible blip on every edit
/// during playback). Allocation-free; quadratic only in the number of automations.
/// Moves an unfinished swap crossfade (see [`ClipRt::swap`]) into the timeline replacing
/// `old`: a timeline that arrives within the crossfade gives the clip the same audio with no
/// swap of its own (the engine already sent that audio), and would cut the fade short (a
/// click). Moved, not cloned: the old timeline leaves through the trash, so nothing is
/// allocated or freed here. Bounded by the swaps still running (rare, each 30 ms long).
pub(crate) fn carry_swaps(new: &mut Timeline, old: &mut Timeline, swap_frames: u32) {
    for o in old.clips.iter_mut() {
        if !o.swap.as_ref().is_some_and(|s| s.done < swap_frames) {
            continue;
        }
        let ClipSrc::Audio(oa) = &o.src else { continue };
        let Some(c) = new.clips.iter_mut().find(|c| c.id == o.id) else { continue };
        let ClipSrc::Audio(na) = &c.src else { continue };
        if c.swap.is_none() && Arc::ptr_eq(oa, na) && c.rate == o.rate {
            c.swap = o.swap.take();
        }
    }
}

/// Carries the Session state over a timeline swap: playing, ending and queued slots are found
/// again by clip id (on the same track). A playing slot keeps its phase (a region edit takes
/// the new loop length from the pass start); a slot that is gone stops — returned as (old
/// index, pass start, end) when it is audio, to fade out from the old timeline. A queued slot
/// that is gone is dropped. Allocation-free.
fn carry_launch(new: &Timeline, old: &Timeline, launch: &mut [TrackLaunch]) -> Option<(u32, f64, f64)> {
    let map = |i: u32, k: usize| -> u32 {
        let Some(s) = old.slots.get(i as usize) else { return SLOT_NONE };
        match new.slot_index(s.id) {
            Some(j) if new.slots[j as usize].track == k => j,
            _ => SLOT_NONE,
        }
    };
    let mut gone = None;
    for (k, t) in launch.iter_mut().enumerate() {
        if t.playing != SLOT_NONE {
            let j = map(t.playing, k);
            if j == SLOT_NONE {
                let audio = matches!(old.slots.get(t.playing as usize).map(|s| &s.clip.src), Some(ClipSrc::Audio(_)));
                if audio && gone.is_none() {
                    gone = Some((t.playing, t.pass_start, t.pass_end.min(t.stop_at)));
                }
                t.playing = SLOT_NONE;
                t.stop_at = f64::INFINITY;
                if t.queued == SLOT_STOP {
                    t.queued = SLOT_NONE;
                    t.queued_at = f64::INFINITY;
                }
            } else {
                t.playing = j;
                t.pass_end = t.pass_start + new.slots[j as usize].loop_len;
            }
        }
        if t.prev != SLOT_NONE {
            t.prev = map(t.prev, k);
        }
        if t.queued != SLOT_NONE && t.queued != SLOT_STOP {
            match map(t.queued, k) {
                SLOT_NONE => t.cancel_queued_slot(),
                j => t.queued = j,
            }
        }
    }
    gone
}

fn carry_automated(new: &mut Timeline, old: &Timeline) {
    for i in 0..new.autos.len() {
        let t = new.autos[i].target;
        let TargetRt::Macro(k) = t else {
            carry_target(new, old, t);
            continue;
        };
        // what an automated macro moves is automated too
        if new.drives.iter().any(|d| d.target == t) {
            for j in 0..new.macros.get(k).map_or(0, |m| m.maps.len()) {
                carry_target(new, old, new.macros[k].maps[j].target);
            }
        }
    }
}

fn carry_target(new: &mut Timeline, old: &Timeline, target: TargetRt) {
    match target {
        TargetRt::ChanVol(i)
        | TargetRt::ChanPan(i)
        | TargetRt::KeysRelease(i)
        | TargetRt::KeysDynamics(i)
        | TargetRt::KeysKnob(i, _)
        | TargetRt::MbRing(i)
        | TargetRt::MbBrightness(i)
        | TargetRt::MbBody(i)
        | TargetRt::MbMechanical(i)
        | TargetRt::MbSpread(i)
        | TargetRt::MbRelease(i)
        | TargetRt::ResKnob(i, _) => {
            let Some(c) = new.chans.get_mut(i) else { return };
            // a Music Box or Resonator envelope with no clips drives nothing: carrying the old runtime
            // value here would keep overriding a manual knob edit on every rebuild (only a
            // Drive — automation that actually plays — owns the runtime value)
            if (is_mb_target(target) || matches!(target, TargetRt::ResKnob(_, _)))
                && !new.drives.iter().any(|d| d.target == target || matches!(d.target, TargetRt::Macro(_)))
            {
                return;
            }
            let Some(o) = old.chans.iter().find(|o| o.id == c.id) else { return };
            match target {
                TargetRt::ChanVol(_) => (c.gain, c.gain0) = (o.gain, o.gain0),
                TargetRt::ChanPan(_) => (c.pan, c.pan0) = (o.pan, o.pan0),
                TargetRt::KeysRelease(_) => c.keys_release = o.keys_release,
                TargetRt::KeysKnob(_, k) => c.keys_knobs.carry(&o.keys_knobs, k),
                TargetRt::KeysDynamics(_) => c.keys_dynamics = o.keys_dynamics,
                TargetRt::MbRing(_) => c.mb_ring = o.mb_ring,
                TargetRt::MbBrightness(_) => c.mb_brightness = o.mb_brightness,
                TargetRt::MbBody(_) => c.mb_body = o.mb_body,
                TargetRt::MbMechanical(_) => c.mb_mechanical = o.mb_mechanical,
                TargetRt::MbSpread(_) => c.mb_spread = o.mb_spread,
                TargetRt::MbRelease(_) => c.mb_release = o.mb_release,
                TargetRt::ResKnob(_, k) => k.carry(&mut c.res, &o.res),
                // a new knob forgotten in this match carries nothing (it must not land in
                // some unrelated field, which a catch-all write would do)
                _ => {}
            }
        }
        TargetRt::ClipGain(k) | TargetRt::ClipPan(k) => {
            let Some(id) = new.clips.get(k).map(|c| c.id) else { return };
            let found = old.autos.iter().find_map(|oa| match oa.target {
                TargetRt::ClipGain(j) | TargetRt::ClipPan(j) => old.clips.get(j).filter(|c| c.id == id),
                _ => None,
            });
            let Some(o) = found else { return };
            let c = &mut new.clips[k];
            if matches!(target, TargetRt::ClipGain(_)) {
                (c.gain, c.gain0) = (o.gain, o.gain0);
            } else {
                (c.pan, c.pan0) = (o.pan, o.pan0);
            }
        }
        _ => {}
    }
}

/// The value a target's automation clips give it at `beat` (FL Studio / Ableton / Bitwig): the
/// clip under the playhead (the latest-starting one where clips overlap); between clips, where
/// the last one before ended; before the first clip, where that clip begins. So the value never
/// depends on what played before (a jump back to the song start used to keep the last pass's
/// value or the static one until the first clip was reached).
fn drive_value(tl: &Timeline, d: &Drive, beat: f64) -> Option<f32> {
    let env_at = |ci: usize, t: f64| {
        let c = &tl.clips[ci];
        let ClipSrc::Auto(ai) = c.src else { return None };
        tl.autos.get(ai)?.env.value_at(t - c.start + c.offset)
    };
    let mut covering = None;
    let mut ended: Option<usize> = None;
    for &ci in &d.clips {
        let c = &tl.clips[ci];
        if c.start > beat {
            break;
        }
        if beat < c.end {
            covering = Some(ci);
        } else if ended.is_none_or(|e| c.end >= tl.clips[e].end) {
            ended = Some(ci);
        }
    }
    if let Some(ci) = covering {
        return env_at(ci, beat);
    }
    if let Some(ci) = ended {
        return env_at(ci, tl.clips[ci].end);
    }
    let &first = d.clips.first()?;
    env_at(first, tl.clips[first].start)
}

/// Resonator channel `chan`'s parameters with its automation's values at `beat`, if any of its
/// controls is automated. Allocation-free.
fn res_onset(tl: &Timeline, chan: usize, beat: f64) -> Option<crate::resonator::Params> {
    let mut p = tl.chans.get(chan)?.res;
    let mut automated = false;
    for d in &tl.drives {
        let TargetRt::ResKnob(i, k) = d.target else { continue };
        if i != chan {
            continue;
        }
        if let Some(v) = drive_value(tl, d, beat) {
            k.set(&mut p, v);
            automated = true;
        }
    }
    automated.then_some(p)
}

/// StinStudio: the longest block that plays while automation drives a target, frames.
const AUTO_GRID: usize = 64;

/// Moves automated parameters to their value at `beat`. Allocation-free.
fn apply_automation(tl: &mut Timeline, g: &mut Graph, synths: &mut crate::poly::SynthBank, plugs: &mut PlugBank, beat: f64) {
    for di in 0..tl.drives.len() {
        let Some(v) = drive_value(tl, &tl.drives[di], beat) else { continue };
        write_target(tl, g, synths, plugs, tl.drives[di].target, v);
    }
}

/// Writes one target in the normalized envelope domain (0..1 over the parameter's own
/// range) — the one place a target kind's units live, shared by the automation envelopes
/// and the learned MIDI CC bindings. Allocation-free.
fn write_target(tl: &mut Timeline, g: &mut Graph, synths: &mut crate::poly::SynthBank, plugs: &mut PlugBank, target: TargetRt, v: f32) {
    match target {
        TargetRt::Param { fx, idx, min, max, log } => {
            if let Some(s) = slot(g, fx) {
                let x = if log { min * (max / min).powf(v) } else { min + (max - min) * v };
                if let Some(pb) = s.params.as_mut() {
                    if (pb.values[idx] - x).abs() > 1e-6 * x.abs().max(1.0) {
                        pb.values[idx] = x;
                        let pb = *pb;
                        if let Some(r) = s.rack.as_mut() {
                            r.set(&pb);
                        }
                        if let Some(p) = s.proc.as_mut() {
                            p.set_params(&pb);
                        }
                    }
                }
            }
        }
        TargetRt::Band { fx, band, field } => {
            if let Some(s) = slot(g, fx) {
                if let Some(pb) = s.params.as_mut() {
                    let b = &mut pb.bands[band];
                    let x = match field {
                        0 => 20.0 * 1000f32.powf(v),
                        1 => -30.0 + 60.0 * v,
                        _ => 0.1 * 180f32.powf(v),
                    };
                    let cur = match field {
                        0 => &mut b.f,
                        1 => &mut b.g,
                        _ => &mut b.q,
                    };
                    if (*cur - x).abs() > 1e-4 {
                        *cur = x;
                        let pb = *pb;
                        if let Some(p) = s.proc.as_mut() {
                            p.set_params(&pb);
                        }
                    }
                }
            }
        }
        TargetRt::Mix { fx } => {
            if let Some(s) = slot(g, fx) {
                s.mix = v;
            }
        }
        TargetRt::PluginParam { fx, param_id } => {
            if let Some(s) = slot(g, fx) {
                if let Some(p) = s.proc.as_mut() {
                    p.set_plugin_param(param_id, v.clamp(0.0, 1.0));
                }
            }
        }
        TargetRt::PluginInstParam { chan, param_id } => plugs.set_param(chan, param_id, v.clamp(0.0, 1.0)),
        TargetRt::InsVol(i) => {
            if let Some(ins) = g.inserts.get_mut(i) {
                ins.gain = crate::model::fader_gain(v);
            }
        }
        TargetRt::InsPan(i) => {
            if let Some(ins) = g.inserts.get_mut(i) {
                ins.pan = v * 2.0 - 1.0;
            }
        }
        TargetRt::InsEq(i, p) => {
            if let Some(ins) = g.inserts.get_mut(i) {
                ins.eq.set_param(p, crate::model::StripEq::denorm(p, v));
            }
        }
        TargetRt::InsWidth(i) => {
            if let Some(ins) = g.inserts.get_mut(i) {
                ins.width = v.clamp(0.0, 1.0) * 2.0;
            }
        }
        TargetRt::TrackVol(i) => {
            if let Some(t) = g.tracks.get_mut(i) {
                t.gain = crate::model::fader_gain(v);
            }
        }
        TargetRt::ChanVol(i) => {
            if let Some(ch) = tl.chans.get_mut(i) {
                ch.gain = crate::model::fader_gain(v) / crate::model::fader_gain(crate::model::VOL_UNITY);
            }
        }
        TargetRt::ChanPan(i) => {
            if let Some(ch) = tl.chans.get_mut(i) {
                ch.pan = v * 2.0 - 1.0;
            }
        }
        TargetRt::Synth { chan, idx, min, max, log, choice } => {
            if let Some(s) = synths.get(chan) {
                let x = if log { min * (max / min).powf(v) } else { min + (max - min) * v };
                s.set_param(idx, if choice { x.round() } else { x });
            }
        }
        TargetRt::KeysRelease(i) => {
            if let Some(ch) = tl.chans.get_mut(i) {
                let (lo, hi) = crate::keys::RELEASE_MS;
                ch.keys_release = lo * (hi / lo).powf(v) / 1000.0;
            }
        }
        TargetRt::KeysDynamics(i) => {
            if let Some(ch) = tl.chans.get_mut(i) {
                ch.keys_dynamics = v;
            }
        }
        TargetRt::KeysKnob(i, k) => {
            if let Some(ch) = tl.chans.get_mut(i) {
                ch.keys_knobs.set(k, v);
            }
        }
        TargetRt::MbRing(i)
        | TargetRt::MbBrightness(i)
        | TargetRt::MbBody(i)
        | TargetRt::MbMechanical(i)
        | TargetRt::MbSpread(i)
        | TargetRt::MbRelease(i) => {
            if let Some(ch) = tl.chans.get_mut(i) {
                mb_set(ch, &target, v);
            }
        }
        TargetRt::ResKnob(i, k) => {
            if let Some(ch) = tl.chans.get_mut(i) {
                k.set(&mut ch.res, v);
            }
        }
        TargetRt::Macro(k) => {
            for i in 0..tl.macros.get(k).map_or(0, |m| m.maps.len()) {
                let m = tl.macros[k].maps[i];
                // one level: a macro never controls a macro
                if !matches!(m.target, TargetRt::Macro(_)) {
                    write_target(tl, g, synths, plugs, m.target, crate::rack::map_at(m.min, m.max, m.curve, v));
                }
            }
        }
        TargetRt::ClipGain(k) => {
            if let Some(cl) = tl.clips.get_mut(k) {
                cl.gain = CLIP_GAIN_DB.0 + (CLIP_GAIN_DB.1 - CLIP_GAIN_DB.0) * v;
            }
        }
        TargetRt::ClipPan(k) => {
            if let Some(cl) = tl.clips.get_mut(k) {
                cl.pan = v * 2.0 - 1.0;
            }
        }
    }
}

/// Smooths a learned CC's value into its target (FL Studio's smoothing): a one-pole glide
/// toward the mapped position, written through the same seam automation uses. Runs every
/// block whether or not the transport plays. Each value that moves is published to
/// [`Shared`] for the engine to commit to the project. Allocation-free.
#[allow(clippy::too_many_arguments)]
fn apply_cc(
    tl: &mut Timeline,
    g: &mut Graph,
    synths: &mut crate::poly::SynthBank,
    plugs: &mut PlugBank,
    state: &mut [CcState],
    shared: &Shared,
    n: usize,
    sr: f32,
    beat: Option<f64>,
) {
    if tl.ccs.is_empty() {
        return;
    }
    for i in 0..tl.ccs.len() {
        let m = &tl.ccs[i];
        let Some(target) = m.target else { continue };
        let (cc, id) = (m.binding.cc, m.tag);
        // the tag: a selected-channel binding publishes under the selection its timeline was
        // built with (the word may sit in the slot across a selection swap, and the commit
        // must tell a word produced for the old channel from one for the new one); every
        // other binding publishes its own id
        let st = &mut state[cc as usize];
        if !st.active {
            continue;
        }
        // one-pole coefficient for this binding's smoothing over the block: its own time
        // when one is set (FL's Time field), the built-in ~30 ms declick glide otherwise
        // the time is how long the glide takes to land (about 5 time constants), not one constant
        let t = if m.binding.time_ms > 0 { m.binding.time_ms as f32 / 5000.0 } else { CC_GLIDE_S };
        let k = 1.0 - (-(n as f32) / (sr * t)).exp();
        st.glide += (st.target - st.glide) * k;
        if (st.target - st.glide).abs() < 2e-3 {
            // snap, but stay active: the controller keeps writing its value every block,
            // so its position survives envelopes (overwritten per block while they run)
            // and reasserts the parameter the moment playback stops
            st.glide = st.target;
        }
        let automated = beat.zip(m.drive).is_some_and(|(beat, i)| drive_value(tl, &tl.drives[i], beat).is_some());
        if automated {
            st.overridden = true;
            continue;
        }
        let moved = st.glide != st.written;
        // a hosted plugin is told only what changed (its parameter has other writers: its
        // own editor and the generic slider); the rest are cheap and change-checked, and
        // rewritten every block so the held value survives an engine resync
        if moved || st.overridden || !matches!(target, TargetRt::PluginParam { .. } | TargetRt::PluginInstParam { .. }) {
            write_target(tl, g, synths, plugs, target, st.glide);
        }
        st.overridden = false;
        if moved {
            st.written = st.glide;
            shared.publish_cc(cc, id, st.glide);
        }
    }
}

/// Default time constant of a CC binding's one-pole glide, seconds (a move lands well
/// within ~0.2 s: the pass holds at its target from there on). A binding with its own
/// smoothing time (FL's Time field) uses that instead.
const CC_GLIDE_S: f32 = 0.03;

/// The range an audio clip's gain automation spans, dB (the sample editor's VOL knob).
pub const CLIP_GAIN_DB: (f32, f32) = (-24.0, 12.0);

/// The part of a pattern `len` beats long that its loop preview plays: `range` kept inside the
/// pattern, or the whole pattern when there is none or it is too short to loop (< 1/64 beat).
/// The span the pattern loop plays: [`loop_span`], or — while a recording extends the
/// pattern (`grow`) — from the start on to the end of the song, never wrapping.
pub(crate) fn pat_span(range: Option<(f64, f64)>, len: f64, grow: bool) -> (f64, f64) {
    if grow {
        (0.0, crate::model::TOTAL_BEATS)
    } else {
        loop_span(range, len)
    }
}

pub(crate) fn loop_span(range: Option<(f64, f64)>, len: f64) -> (f64, f64) {
    match range {
        Some((a, b)) if a.is_finite() && b.is_finite() => {
            let (a, b) = (a.min(b).clamp(0.0, len), a.max(b).clamp(0.0, len));
            if b - a >= 1.0 / 64.0 {
                (a, b)
            } else {
                (0.0, len)
            }
        }
        _ => (0.0, len),
    }
}

/// The same CC link for pickup and glide: identity, range and on/off. The formula and the
/// smoothing are read live, so changing them keeps the controller engaged.
fn same_link(a: &MidiMap, b: &MidiMap) -> bool {
    a.id == b.id && a.cc == b.cc && a.target == b.target && a.min == b.min && a.max == b.max && a.enabled == b.enabled
}

#[cfg(test)]
mod underrun_tests {
    use super::*;

    #[test]
    fn only_a_callback_slower_than_its_audio_misses_the_deadline() {
        let period = 256.0 / 48000.0; // 5.3 ms
        assert!(!missed_deadline(0.0, period));
        assert!(!missed_deadline(period * 0.99, period));
        assert!(!missed_deadline(period, period));
        assert!(missed_deadline(period * 1.01, period));
    }

    #[test]
    fn underruns_only_count_up() {
        let s = Shared::new();
        assert_eq!(s.underruns(), 0);
        s.add_underrun();
        s.add_underrun();
        assert_eq!(s.underruns(), 2);
    }
}
