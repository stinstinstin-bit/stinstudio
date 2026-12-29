//! The one interface every effect in an insert chain implements — built-in DSP and hosted plugins (VST3, LV2) alike.

/// Live readings per effect for its visualisation.
pub const METERS: usize = 32;

/// What the audio thread knows about the moment being processed.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessCtx {
    pub sample_rate: f32,
    pub bpm: f64,
    /// Playhead at the first sample of this block, in beats.
    pub beat: f64,
    pub playing: bool,
}

/// The live device callback's deadline, for processors that wait on something outside this
/// process (a plugin running in its own process, `wave-plugin-sandbox`): every such wait in one
/// callback ends by the same instant, so several isolated plugins cannot add their waits up
/// past the period. Nanoseconds since [`deadline_epoch`], 0 = none set.
static CALLBACK_DEADLINE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn deadline_epoch() -> std::time::Instant {
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    *EPOCH.get_or_init(std::time::Instant::now)
}

/// Called by the live device callback as it starts (`Rt::process` with a live stream): the
/// moment by which the whole callback must be done.
pub fn set_callback_deadline(deadline: std::time::Instant) {
    let ns = deadline.saturating_duration_since(deadline_epoch()).as_nanos().max(1) as u64;
    CALLBACK_DEADLINE.store(ns, std::sync::atomic::Ordering::Relaxed);
}

/// Time left until the current live callback's deadline: `Some(ZERO)` when it has just
/// passed, `None` when no live callback is running (none set, or the last one ended more than
/// 20 ms ago: an offline render or a preview, which keep their own limits).
pub fn callback_time_left() -> Option<std::time::Duration> {
    let ns = CALLBACK_DEADLINE.load(std::sync::atomic::Ordering::Relaxed);
    if ns == 0 {
        return None;
    }
    let deadline = deadline_epoch() + std::time::Duration::from_nanos(ns);
    let now = std::time::Instant::now();
    if now > deadline + std::time::Duration::from_millis(20) {
        return None;
    }
    Some(deadline.saturating_duration_since(now))
}

type FailureProbe = Box<dyn Fn() -> Option<String>>;

std::thread_local! {
    /// The failure probes registered while the offline render on this thread built its graph.
    static OFFLINE_PROBES: std::cell::RefCell<Option<Vec<FailureProbe>>> = const { std::cell::RefCell::new(None) };
}

/// For a plugin factory whose offline instance can fail away from its caller (a plugin in a
/// process of its own, which then renders silence): `probe` names the failure, if any. An
/// offline render building its graph on this thread asks it as it goes, and a failure is the
/// render's error instead of a file with silence in it. Outside a render it is not kept.
pub fn watch_offline_failure(probe: impl Fn() -> Option<String> + 'static) {
    OFFLINE_PROBES.with(|p| {
        if let Some(list) = p.borrow_mut().as_mut() {
            list.push(Box::new(probe));
        }
    });
}

/// One offline render's probes ([`watch_offline_failure`]), collected on the thread that
/// builds it, from [`OfflineWatch::start`] until the watch is dropped.
pub(crate) struct OfflineWatch {
    outer: Option<Vec<FailureProbe>>,
}

impl OfflineWatch {
    pub(crate) fn start() -> Self {
        OfflineWatch { outer: OFFLINE_PROBES.with(|p| p.borrow_mut().replace(Vec::new())) }
    }

    /// The first failure a probe reports.
    pub(crate) fn failure(&self) -> Option<String> {
        OFFLINE_PROBES.with(|p| p.borrow().as_ref().and_then(|list| list.iter().find_map(|probe| probe())))
    }
}

impl Drop for OfflineWatch {
    fn drop(&mut self) {
        let outer = self.outer.take();
        OFFLINE_PROBES.with(|p| *p.borrow_mut() = outer);
    }
}

/// One block of a sidechain (`Fx::key`): another insert's post-fader output, as a mono sum
/// (`0.5 * (l + r)`, what built-in detectors listen to) and in stereo (what a hosted plugin's
/// sidechain input is fed). All three have the block's length.
#[derive(Clone, Copy, Debug)]
pub struct Sidechain<'a> {
    pub mono: &'a [f32],
    pub l: &'a [f32],
    pub r: &'a [f32],
}

impl<'a> Sidechain<'a> {
    /// Frames `from..to` of the block (a host splitting a block into chunks).
    pub fn slice(&self, from: usize, to: usize) -> Sidechain<'a> {
        Sidechain { mono: &self.mono[from..to], l: &self.l[from..to], r: &self.r[from..to] }
    }
}

/// Variable-size data for a processor, built off the audio thread (Warp's maps). The audio
/// thread only moves the box; the one it replaces goes back to be dropped off-thread.
pub type FxData = Box<dyn std::any::Any + Send>;

/// A question for a running device, asked through [`Processor::swap_data`]: a device that knows
/// `body`'s type fills it (copy only, into what is already allocated), sets `answered` and
/// hands the box back; the engine keeps the answer for `fx` (`Engine::probe`). One that does
/// not know it hands it back unanswered.
pub struct Probe {
    pub fx: u64,
    pub answered: bool,
    pub body: FxData,
}

/// A stereo, in-place audio effect.
///
/// Real-time contract for [`Processor::process`]: no allocation, no locks that
/// a non-audio thread can hold for long, no I/O, no panics. Everything that
/// needs memory happens in [`Processor::prepare`], which is called **off** the
/// audio thread before the processor is handed to it.
pub trait Processor: Send {
    /// Allocate for `sample_rate` and blocks of at most `max_block` frames.
    fn prepare(&mut self, sample_rate: f32, max_block: usize);

    /// Process `l.len()` frames in place. `l.len() == r.len() <= max_block`.
    fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx);

    /// Like [`Processor::process`], with a mono sidechain `key` (`key.len() == l.len()`): the
    /// post-fader output of another insert, of this very block. Effects without sidechain
    /// support ignore it. Same real-time contract as `process`.
    fn process_keyed(&mut self, l: &mut [f32], r: &mut [f32], _key: &[f32], ctx: &ProcessCtx) {
        self.process(l, r, ctx);
    }

    /// Like [`Processor::process_keyed`], with the key also in stereo: what the engine calls
    /// for an effect with a sidechain. Hosted plugins override it and feed `key.l` / `key.r`
    /// to their sidechain input (a VST3 aux bus, a CLAP non-main port); everything else
    /// defaults to `process_keyed` with the mono key. Same real-time contract as `process`.
    fn process_sidechain(&mut self, l: &mut [f32], r: &mut [f32], key: Sidechain<'_>, ctx: &ProcessCtx) {
        self.process_keyed(l, r, key.mono, ctx);
    }

    /// Whether this instance has a sidechain input [`Processor::process_sidechain`] feeds: a
    /// hosted plugin with a VST3 aux input bus or a CLAP non-main input port. Built-in effects
    /// say no here (they report theirs through `FxKind::takes_key`). Called off the audio
    /// thread, right after creation.
    fn has_sidechain_input(&self) -> bool {
        false
    }

    /// Apply a parameter set (built-in effects). Called on the audio thread,
    /// so it must not allocate either. Unknown ids are ignored.
    fn set_params(&mut self, _params: &ParamBlock) {}

    /// A hosted plugin's parameter, `normalized` 0..1 (`AutoTarget::Plugin`
    /// automation; the plugin's own parameter id, as `plugin_params` reports
    /// it: a VST3 parameter id, an LV2 control port index). No-op for built-in effects. Unknown ids are ignored. Audio thread:
    /// no allocation, no lock.
    fn set_plugin_param(&mut self, _param_id: u32, _normalized: f32) {}

    /// Take new variable-size data (see [`FxData`]); returns the previous data, or `data`
    /// itself when this processor does not use it. Called on the audio thread: move only.
    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        Some(data)
    }

    /// The frame offsets (sorted or not, at most `MAX_NOTE_ONS` used) of this block's note-ons on
    /// the channels routed to the effect's sidechain insert, before `process`. Effects a note can
    /// trigger (Pump) keep them for the block; the rest ignore them. Audio thread: copy only.
    fn note_ons(&mut self, _offsets: &[u32]) {}

    /// The same block's notes with their keys and velocities, in order: (frame offset, key,
    /// velocity 0..1; 0 = that key's end). For effects that follow what is played (Forge's
    /// Note follow and sources, Contour's MIDI trigger, Gyre's key tracking, Lyric's MIDI
    /// targets). Called right after `note_ons`. Audio thread: copy only.
    fn note_events(&mut self, _ev: &[(u32, u8, f32)]) {}

    /// A live MIDI controller 0..1: `Some(cc)` (1 = mod wheel, 11 = expression), `None` =
    /// channel aftertouch. For effects with MIDI modulation sources (Forge). Audio thread.
    fn midi_ctl(&mut self, _cc: Option<u8>, _value: f32) {}

    /// Forget tails and envelopes (transport jump, bypass toggled on).
    fn reset(&mut self) {}

    /// Samples by which this processor delays its input (look-ahead, linear-phase
    /// filters), for plugin delay compensation. Built-in effects report theirs through
    /// `catalog::latency`; hosted plugins report what the plugin says (VST3
    /// `getLatencySamples`, an LV2 `lv2:reportsLatency` port). Called off the audio thread
    /// right after creation, and by the engine when it re-plans the compensation.
    fn latency_samples(&self) -> usize {
        0
    }

    /// How many samples of output this processor can still produce, and how long its
    /// state needs to settle, after its input became exact digital silence (the time to
    /// fall below about -140 dB / to forget envelopes). `Some(0)` = memoryless. `None` =
    /// unknown or self-generating: the chain is never skipped. Called on the audio
    /// thread: no allocation.
    fn tail_samples(&self) -> Option<usize> {
        None
    }

    /// True when what this processor does to the next sound depends on how long it has
    /// been running through silence before it: a sidechain-keyed effect (`keyed`: its
    /// detector follows another track while its own input is silent) or a tempo-synced one.
    /// While the song plays its chain then runs through silence too, instead of waking at
    /// the first block with sound in it: a wake on a block boundary would make the result
    /// depend on the buffer size. Stopped, the chain parks as usual. Called on the audio
    /// thread: no allocation.
    fn runs_in_silence(&self, keyed: bool) -> bool {
        keyed
    }

    /// True when this processor, as it is set now, belongs in the singer's headphones although
    /// it delays its input, or for the hair it does (Lyric's Live tuner, the Saturator): low-latency monitoring keeps it running and
    /// skips every other effect with latency. Called on the audio thread: no allocation.
    fn monitors_live(&self) -> bool {
        false
    }

    /// Called once when the chain has been silent for longer than every tail and is
    /// about to be skipped: bring the state to what the tail would have left (zeros,
    /// settled envelopes and smoothers). Defaults to `reset`.
    fn park(&mut self) {
        self.reset();
    }

    /// Current gain reduction in dB (≤ 0) for meters; 0 when not a dynamics processor.
    fn gain_reduction_db(&self) -> f32 {
        0.0
    }

    /// Up to 32 live readings for the effect's visualisation (pitch, envelope, …);
    /// meaning is per effect type, documented in docs/architecture.md.
    fn meters(&self, _out: &mut [f32; METERS]) {}

    /// Mono tap of the wet signal only, for effects whose interesting output is
    /// not the mix (reverb). `None` → analysers use the processor output.
    fn wet_tap(&self) -> Option<&[f32]> {
        None
    }
}

/// What a hosted instrument is told within a block. `id` pairs a note-off with its note-on,
/// so two overlapping notes of one key end independently.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InstMsg {
    /// `vel` 0..1. `tuning`: the note's detune in cents (a pattern note's fine pitch; a VST3
    /// note-on's `tuning` â€” a plugin is free to ignore it).
    NoteOn {
        key: u8,
        vel: f32,
        id: i32,
        tuning: f32,
    },
    NoteOff {
        key: u8,
        id: i32,
    },
    /// MIDI controller `cc` (0..127) to `value` 0..1. Sustain is CC 64, the mod wheel CC 1.
    Control {
        cc: u8,
        value: f32,
    },
    /// Pitch bend, 0..1 (0.5 = centre).
    Bend(f32),
}

/// An [`InstMsg`] at frame `offset` of the block it is delivered with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InstEvent {
    pub offset: u32,
    pub msg: InstMsg,
}

/// Most events one [`Instrument::process`] call carries; the host keeps the rest for the
/// next block.
pub const MAX_INST_EVENTS: usize = 512;

/// A note-driven stereo generator: a hosted plugin instrument (VST3) playing a Channel Rack
/// channel. The same real-time contract as [`Processor`]: `process` must not allocate, lock,
/// block, do I/O or panic; memory is allocated in [`Instrument::prepare`], off the audio thread.
pub trait Instrument: Send {
    /// Allocate for `sample_rate` and blocks of at most `max_block` frames.
    fn prepare(&mut self, sample_rate: f32, max_block: usize);

    /// Render `l.len()` frames, **overwriting** `l` and `r`. `events` are sorted by `offset`,
    /// every offset `< l.len()`. `l.len() == r.len() <= max_block`.
    fn process(&mut self, events: &[InstEvent], l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx);

    /// Opt in only for built-in instruments whose processing is independent of other
    /// instruments and produces only the main stereo output. Hosted plugins remain serial.
    fn rt_parallel_main_only(&self) -> bool {
        false
    }

    /// The plugin's parameter `param_id` (its own id, as `plugin_params` reports it) to
    /// `normalized` 0..1 (`AutoTarget::PluginInst` automation, a learned controller), picked up
    /// by the next [`Instrument::process`]. Called on the audio thread: no allocation, no lock.
    /// Unknown ids are ignored.
    fn set_plugin_param(&mut self, _param_id: u32, _normalized: f32) {}

    /// Samples by which this instrument's sound comes after its notes, as a hosted plugin
    /// reports it (see [`Processor::latency_samples`]): everything else in the song waits for it
    /// (`routing::latency`). Called off the audio thread, right after creation; later changes
    /// come through `PluginFactory::latency`.
    fn latency_samples(&self) -> usize {
        0
    }

    /// Audio in for the next [`Instrument::process`] call: `l.len()` frames, as many as that call
    /// renders, of the insert the channel listens to (Grove's Audio in on a channel). Called on
    /// the audio thread right before `process`, and only on a channel that listens to an insert.
    /// Instruments that take no audio ignore it.
    fn set_audio_in(&mut self, _l: &[f32], _r: &[f32]) {}

    /// Takes variable-size data built off the audio thread (a built-in instrument's whole value
    /// set, see [`FxData`]); returns what it replaced, or `data` itself when it is not for this
    /// instrument, to be dropped off the audio thread. Move only: no allocation, no lock.
    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        Some(data)
    }

    /// The MIDI channel (0..15) a live key's note `id` was played on (a MIDI device), told
    /// before its note-on arrives; an instrument that picks by channel (Chop's parts) keeps it.
    /// Notes it is not told about count as channel 1. Audio thread: no allocation.
    fn note_channel(&mut self, _id: i32, _ch: u8) {}

    /// Expression on MIDI channel `ch` (0..15) from a MIDI device: `kind` 0 is channel pressure
    /// (0..1), 1 timbre, CC 74 (0..1), 2 pitch bend (−1..1). An MPE instrument gives a member
    /// channel's notes their own expression; others ignore it (the channel-wide bend and pressure
    /// still reach them as before). Audio thread: no allocation.
    fn channel_expr(&mut self, _ch: u8, _kind: u8, _value: f32) {}

    /// Extra stereo output `k` (`0..MAX_AUX_OUTS`) of the last [`Instrument::process`] call, as
    /// long as that block: what the instrument kept OUT of its main output for the host to route
    /// elsewhere (Chop's parts with their own outputs, each on a mixer insert). `None` when it
    /// played nothing there this block. Audio thread: no allocation.
    fn aux_out(&self, _k: usize) -> Option<(&[f32], &[f32])> {
        None
    }
}

/// Most extra outputs ([`Instrument::aux_out`]) an instrument has besides its main one.
pub const MAX_AUX_OUTS: usize = 8;

/// Most parameters a built-in effect can have (Bloom has the most).
pub const MAX_PARAMS: usize = 96;

/// Parameters of a built-in effect, already resolved to numbers on the
/// non-audio side. Fixed size so it travels through a ring buffer by value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamBlock {
    /// Built-in effect parameters, in the order of the type's parameter list (see `fx::params`).
    pub values: [f32; MAX_PARAMS],
    /// EQ bands (unused slots have `on = false`).
    pub bands: [BandParams; 24],
}

impl Default for ParamBlock {
    fn default() -> Self {
        Self { values: [0.0; MAX_PARAMS], bands: [BandParams::default(); 24] }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BandParams {
    pub on: bool,
    /// 0 lowcut, 1 lowshelf, 2 peak, 3 highshelf, 4 highcut, 5 notch, 6 bandpass, 7 tilt
    pub kind: u8,
    pub f: f32,
    pub g: f32,
    pub q: f32,
    /// biquad stages for cut filters (1..4)
    pub stages: u8,
    /// 0 stereo, 1 left, 2 right, 3 mid, 4 side
    pub place: u8,
    pub dynamic: bool,
    pub range: f32,
    pub thr: f32,
}

/// While alive, the calling thread treats denormal floats as zero (x86-64: MXCSR FTZ + DAZ,
/// AArch64: FPCR FZ); the previous mode comes back on drop.
///
/// Every recursive filter, envelope follower and feedback line decays towards zero after its
/// input stops, and passes through the denormal range (below ~1e-38) on the way. Arithmetic on
/// denormals is done in microcode, tens of times slower than normal floats: without this, the
/// seconds after a phrase ends (the chain is not parked until its tail is over) are the most
/// expensive blocks of a song, in every effect at once. The values dropped are 760 dB down.
pub struct NoDenormals(#[allow(dead_code)] u64);

impl NoDenormals {
    #[inline]
    pub fn new() -> Self {
        #[cfg(target_arch = "x86_64")]
        {
            let mut old: u32 = 0;
            // SAFETY: stmxcsr/ldmxcsr read and write the calling thread's SSE control register
            // through a valid pointer to a u32; SSE is part of the x86-64 baseline.
            unsafe {
                std::arch::asm!("stmxcsr [{}]", in(reg) &mut old, options(nostack, preserves_flags));
                let new: u32 = old | 0x8040; // FTZ (bit 15) | DAZ (bit 6)
                std::arch::asm!("ldmxcsr [{}]", in(reg) &new, options(nostack, preserves_flags, readonly));
            }
            Self(old as u64)
        }
        #[cfg(target_arch = "aarch64")]
        {
            let old: u64;
            // SAFETY: FPCR is the calling thread's floating-point control register, readable and
            // writable at EL0.
            unsafe {
                std::arch::asm!("mrs {}, fpcr", out(reg) old, options(nomem, nostack, preserves_flags));
                std::arch::asm!("msr fpcr, {}", in(reg) old | (1 << 24), options(nomem, nostack, preserves_flags));
            }
            Self(old)
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        Self(0)
    }
}

impl Default for NoDenormals {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for NoDenormals {
    #[inline]
    fn drop(&mut self) {
        #[cfg(target_arch = "x86_64")]
        {
            let old = self.0 as u32;
            // SAFETY: as in `new`; restores the value read there.
            unsafe { std::arch::asm!("ldmxcsr [{}]", in(reg) &old, options(nostack, preserves_flags, readonly)) };
        }
        #[cfg(target_arch = "aarch64")]
        // SAFETY: as in `new`; restores the value read there.
        unsafe {
            std::arch::asm!("msr fpcr, {}", in(reg) self.0, options(nomem, nostack, preserves_flags));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::NoDenormals;

    #[test]
    fn denormals_are_flushed_only_while_the_guard_lives() {
        let tiny = std::hint::black_box(1.0e-30f32);
        let scale = std::hint::black_box(1.0e-10f32);
        assert!((tiny * scale) > 0.0, "a denormal result outside the guard");
        {
            let _g = NoDenormals::new();
            if cfg!(any(target_arch = "x86_64", target_arch = "aarch64")) {
                assert_eq!(std::hint::black_box(tiny) * std::hint::black_box(scale), 0.0);
            }
        }
        assert!((std::hint::black_box(tiny) * std::hint::black_box(scale)) > 0.0, "the mode is restored");
    }
}
