//! Vertex, StinStudio's flagship synth (design: the project's `stinstudio-suite/vertex.md`).
//! Milestones M1 and M2: the voice core and the Classic engine; ten oscillator modes
//! (Wavetable, Analog, FM, Sample, Multisample, Granular, Spectral, Physical, Additive,
//! Shape) with Sub and Noise; 46 filter types in nine families; envelopes, LFOs, Steps lanes
//! and Gesture lanes; the 128-slot modulation matrix; the note modules (Arp, Steps, Acid,
//! Clips, Chord, Strum) and the Acid voice; Buses A and B, the Main bus and the voice split;
//! the Table page's engine side; the Rings snapshot; the factory presets.
//!
//! Milestone M3 adds: MPE and per-note expression ([`mpe`], [`Vertex::process_expr`]);
//! tuning tables and the key-tuning helper ([`tuning`]); Layers (Split, Stack, Velocity,
//! Channel) and Morph with Layer B as a second engine ([`Vertex::set_layer_b`],
//! [`LayerEngine`]); multi-out ([`Vertex::process_multi`]); note output
//! ([`Vertex::note_out`]); the Input mode ([`Vertex::set_input`]); Sound match
//! ([`sound_match`]); Breed, Mutate, locks, undo and Explain ([`tools`]); the Suite slot
//! ([`suite_slot`]); and a 215-preset library ([`presets::list`]), levelled and checked.
//!
//! # How it runs
//!
//! - **One parameter table** ([`params::params`]), the suite's way: the first 8 rows are the
//!   simple face's 8 big controls (Macros 1–8: Position, Warp, Cutoff, Resonance, Motion,
//!   Spread, Dirt, Space), wired to the sound through ordinary matrix rows so every patch can
//!   re-point them. Picks choose modes (engine, oscillator mode, filter family, …). Every M2
//!   row comes after M1's rows and defaults to "no change", so M1 patches keep their sound bit
//!   for bit (the tests fingerprint every M1 preset).
//! - **Two engines.** *Full* is Vertex's own voice engine ([`voice`]). *Classic* is the
//!   existing built-in synth, hosted unchanged ([`classic`]): a Synth or Hybrid channel's patch
//!   played through Vertex renders bit-identically. Switching engines crossfades (the old
//!   engine releases its notes and fades out over 30 ms while the new one takes the held keys).
//! - **Control rate.** Every 32 samples of absolute time the parameters are smoothed (20 ms,
//!   log-domain for log rows), the matrix is evaluated per voice and every continuous value
//!   ramps per sample to its new target. A note starting between two steps computes its own
//!   step at once. Discrete changes (oscillator mode, unison count, table, filter type, noise
//!   type, bus module, …) crossfade over 20 ms; a matrix row whose source or destination
//!   changes fades its amount out and back in.
//! - **Note modules** ([`arp`], [`acid`], [`notes`]) sit between the keys and the voices and
//!   run on their own sample clocks, so their steps fall on the same samples whatever the block
//!   size. The **Acid voice** (a voicing switch) reads the shared note convention: a note that
//!   starts while the last is held slides into it; velocity ≥ 0.85 is an accent.
//! - **Block-size independence.** The voice engine, the note modules and Buses A/B are exact
//!   for any block size (control steps fall on absolute sample times). The Main bus reuses the
//!   built-in synth's effect chain, fed the same pieces of at most 32 samples; the tests check
//!   that the whole output agrees across block sizes below −90 dBFS.
//! - **Quality.** Wavetables are mip-mapped; Analog waves come from band-limited tables (the
//!   acid square too); hard-sync and warp resets get a polyBLEP and polyBLAMP; FM, phase warps
//!   and hard sync run 2× / 4× oversampled at *Quality* / *High*; Additive and Spectral cut
//!   every harmonic above 0.45 × the rate. Measured: tables and Analog ≥ 60 dB alias SNR to
//!   C7, warps ≥ 55 / 65 dB at 2× / 4× to C6, Additive ≥ 60 dB.
//! - **Safety.** No allocation, lock or I/O in `process` (all mode state, grain pools,
//!   resonators, bus delays and the reverb tank are built in `prepare`, sized for the rate);
//!   state is flushed of denormals under [`NoDenormals`]; every feedback path has a soft
//!   limiter; a voice that makes a non-finite sample is dropped; the output passes the
//!   suite's [`Guard`]. Samples, banks, user tables, clip and pattern banks arrive as boxes
//!   through [`Vertex::swap_data`] and the old ones go back to be dropped off the audio thread.
//!
//! # Overlaps (built here as the brief asks, to be shared later)
//!
//! - The grain engine is `dsp::shared::grain` (owned here, for Grove and Chop's Texture).
//! - Sample playback is Vertex's own (cubic reads, slices, loops); Chop's voice core and
//!   `slices.rs` are another lane's and are not shared yet.
//! - Chord and Strum are patch-embedded versions; Keystone (another plugin) owns the full
//!   chord engine. Keystone writes slides as overlapping notes and accents as velocity ≥ 0.85,
//!   exactly what the Acid voice reads.
//! - Bus modules are Vertex's own light versions. The frequency shifter, ring modulator,
//!   flanger and rotary (Gyre's engines) and the spring and convolver (Expanse's) are not
//!   copied: the Suite slot hosts those plugins' own processors on the Main bus or a bus
//!   return, as it hosts Forge, Expanse and Contour.
//! - Arp, Chord and Strum stay the patch-embedded versions; Keystone's engine replaces them
//!   when it lands. Note output emits Keystone's convention (slides overlap, accents are
//!   velocity ≥ the threshold), so Keystone and other channels can consume it as it is.
//!
//! # Not built yet
//!
//! M2 leftovers: the ten baked spectral warps (amount steps in spare mip slots); Speak and
//! Resample on the Table page; Spectral resynthesis of free audio (an STFT of a recording;
//! Spectral resynthesises tables); Buses in Poly mode; the matrix's audio-rate path; Multisample
//! layers (the first matching zone plays).
//!
//! M3 leftovers: Input as an exciter for Physical mode (Input plays the audio through the
//! voice; it does not drive the resonators); per-note expression reaches notes played
//! directly, not those a note module makes (they follow channel pressure); Sound match fits
//! no unison, resonance or effects; scale-locked modulation; the Morph knob is its own row,
//! not a matrix destination; the M2 "Twin Acid" preset keeps its two-oscillator sound (the
//! layered version is "Twin Acid Stack"). Presets are levelled and checked by measurement
//! (level, true peak, mono lows, no look-alikes), not yet reviewed by ear.
//!
//! # Plugging in
//!
//! Vertex is not yet visible in the studio. Plugging it in needs shared studio code this lane
//! does not own:
//! - **Catalog / registry**: an instrument entry (id `vertex`) built from [`Vertex::new`] with
//!   [`params::params`] as its plugin parameter list, plus the Classic patch's parameters at
//!   ids [`classic::CLASSIC_PARAM_BASE`]` + index` when a channel runs the Classic engine.
//! - **Data swap**: [`crate::processor::Instrument`] has no `swap_data`; the host needs one
//!   (or a typed hook) to call [`Vertex::swap_data`] with a values box, a
//!   [`classic::ClassicPatch`] / [`classic::ClassicLayer`], a [`modes::VertexSamples`] (the
//!   loaded sample and multisample bank), a [`table_edit::UserTables`], an [`acid::AcidBank`]
//!   or a [`notes::ClipBank`]. Until then [`Vertex::set_values`] and `set_plugin_param` work.
//! - **Song data**: the key and scale rows (`key_root`, `key_scale`) take the song key (the
//!   Acid module, Chord in key); tempo comes from the process context.
//! - **Piano Roll**: Clips mode plays a [`notes::ClipBank`] the Piano Roll writes (record,
//!   automation lanes and MIDI out are the Piano Roll's); **Print** for Acid patterns is
//!   [`acid::print`] / [`acid::read_notes`] (slide = overlap, accent = velocity ≥ 0.85).
//! - **UI**: the face (8 macros, Rings from [`Vertex::rings`], the squelch meter from the same
//!   snapshot) and the editor pages (oscillators, Table page calling [`table_edit`], filters
//!   with the drawn bands, mod sources and lanes, matrix, note modules with Roll/Mutate,
//!   buses).
//! - **Migration**: saving a Vertex channel's values by row id, and the "open a Synth/Hybrid
//!   channel in Vertex" migration that sets Engine = Classic and hands over its patch and
//!   sample layer (which the engine side already loads as a `KeysBank`).
//! - **MPE**: the engine's `midi.rs` drops aftertouch and channels today. The host runs MIDI
//!   through [`mpe::MpeInput`] (configured from the `mpe`, `mpe_zone`, `mpe_channels` rows)
//!   and calls [`Vertex::process_expr`] with both lists; the Piano Roll's MPE lanes write the
//!   same [`mpe::ExprEvent`]s. Note ids carry the MIDI channel ([`mpe::note_channel`]), which
//!   the Channel layer mode reads.
//! - **Tuning**: the browser loads `.scl`/`.kbm`/`.tun` files with [`tuning`]'s parsers and
//!   swaps the [`tuning::TuningTable`] in; "the song's tuning" is the key-tuning helper on the
//!   `key_root` row, which the song key fills.
//! - **Layers and Morph**: a layered patch saves Layer B's values next to its own; the host
//!   builds Layer B with [`Vertex::set_layer_b`] off the audio thread, or swaps a prepared
//!   [`LayerEngine`]. Factory layered presets get theirs from [`presets::layer_b`].
//! - **Multi-out**: the channel's extra outputs (Layer A, Layer B, the voice split's lows)
//!   need multi-out channels in the mixer; [`Vertex::process_multi`] fills them.
//! - **Note output**: a "note feed" route that hands [`Vertex::note_out`] to another channel's
//!   instrument (or a hosted plugin) as its events in the same block.
//! - **Input**: the sidechain routing calls [`Vertex::set_input`] with the source track's
//!   audio before each `process`.
//! - **Suite slot**: the host builds the chosen suite processor (Forge, Expanse, Contour,
//!   Gyre), prepares it for blocks of [`TICK`] samples, swaps it in as a
//!   [`suite_slot::SuiteSlotData`], saves its values with the patch, and forwards its knobs
//!   through [`Vertex::set_suite_param`]. A hosted engine's latency is not compensated.
//! - **Sound match, Breed, Mutate, Explain**: the browser and the matrix page call
//!   [`sound_match::sound_match`] (and swap the Table candidate's user table in with its
//!   values), [`tools::breed`] / [`tools::mutate`] with the locks and an [`tools::Undo`], and
//!   show [`tools::explain`]'s lines beside the routes.

pub mod acid;
pub mod arp;
pub mod bus;
pub mod classic;
pub mod filter;
pub mod modes;
pub mod mpe;
pub mod notes;
pub mod oscs;
pub mod params;
pub mod presets;
pub mod presets_m3;
pub mod presets_m3b;
pub mod presets_rap;
pub mod rack;
pub mod sound_match;
pub mod suite_slot;
pub mod table_edit;
pub mod tools;
pub mod tuning;
pub mod voice;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_m2;
#[cfg(test)]
mod tests_m3;

use crate::catalog::ParamDef;
use crate::dsp::shared::modbank::{EnvParams, Lfo};
use crate::dsp::shared::osc::{sine_table, Halfband, SINE_N};
use crate::dsp::shared::wavetable::{factory, Table};
use crate::processor::{FxData, InstEvent, InstMsg, Instrument, NoDenormals, ProcessCtx, MAX_INST_EVENTS};

use super::kit::{self, Guard};
use acid::{AcidBank, AcidSeq, AcidSet};
use arp::{Arp, ArpOut, ArpSet};
use bus::{Bus, BusMods};
use classic::{Classic, ClassicLayer, ClassicPatch, CLASSIC_PARAM_BASE};
use filter::FiltCfg;
use modes::{ModeState, SampleBuf, VertexSamples, MAX_PARTIALS};
use notes::{ChordPlayer, ChordSet, ClipBank, ClipPlayer, StepSeq, StepsSet};
use oscs::{OscCfg, Ramp};
use params::{self as pr, dst, src, COUNT, FADE_VOICES, MAX_VOICES, N_ENV, N_FILT, N_LFO, N_OSC, N_SLOTS};
use rack::{Rack, RackMods};
use voice::{AcidCfg, Frame, FrameData, ModeShared, Route, Voice, STEAL_S};

/// Samples per control step.
pub const TICK: usize = 32;
/// Parameter smoothing time.
const SMOOTH_S: f32 = 0.02;
/// A matrix row's amount fades out and in over this when its source or destination changes.
const ROUTE_FADE_S: f32 = 0.01;
/// Engine switch: the old engine fades out over this.
const ENGINE_FADE_S: f32 = 0.03;

/// The note module running (the Full engine).
mod nm {
    pub const DIRECT: u8 = 0;
    pub const ARP: u8 = 1;
    pub const STEPS: u8 = 2;
    pub const ACID: u8 = 3;
    pub const CHORD: u8 = 4;
    pub const STRUM: u8 = 5;
    pub const CLIPS: u8 = 6;
}

/// The note module the values ask for: the note-module row, or (on its first choice, "Arp")
/// the arp row as in M1.
fn want_nmode(v: &[f32]) -> u8 {
    match v[pr::VOICE2 + pr::v2::NOTE_MODE].round() as i32 {
        1 => nm::STEPS,
        2 => nm::ACID,
        3 => nm::CLIPS,
        4 => nm::CHORD,
        5 => nm::STRUM,
        _ if v[pr::ARP + pr::a::MODE] >= 0.5 => nm::ARP,
        _ => nm::DIRECT,
    }
}

/// What a playing Vertex tells the screen: where in its table each oscillator of the newest voice
/// is, everything that moves it included. Written by the audio thread once a block, read by the UI.
#[derive(Debug, Default)]
pub struct LiveWave {
    pos: [std::sync::atomic::AtomicU32; N_OSC],
    voices: std::sync::atomic::AtomicU32,
}

impl LiveWave {
    fn set(&self, r: &RingsView) {
        use std::sync::atomic::Ordering::Relaxed;
        for (a, p) in self.pos.iter().zip(r.pos) {
            a.store(p.to_bits(), Relaxed);
        }
        self.voices.store(r.nvoices as u32, Relaxed);
    }

    /// The oscillators' positions (0..1); `None` while no voice sounds.
    pub fn get(&self) -> Option<[f32; N_OSC]> {
        use std::sync::atomic::Ordering::Relaxed;
        (self.voices.load(Relaxed) > 0).then(|| std::array::from_fn(|i| f32::from_bits(self.pos[i].load(Relaxed))))
    }
}

/// What the Rings face draws, published at the end of every block: each oscillator's
/// position and mode, the held voices (key and level), the global LFOs, the squelch meter
/// (Acid envelope, accent, accent sweep), the Gesture and Steps lanes. The host hands it to
/// the UI (a lock-free snapshot is the plugging-in work).
#[derive(Clone, Copy, Debug, Default)]
pub struct RingsView {
    pub pos: [f32; N_OSC],
    pub mode: [u8; N_OSC],
    pub voices: [(u8, f32); 16],
    pub nvoices: usize,
    pub lfo: [f32; N_LFO],
    pub acid_env: f32,
    pub accent: f32,
    pub sweep: f32,
    pub gesture: f32,
    pub lanes: [f32; pr::N_LANES],
}

/// Accent sweep: share of the way to full each accented note charges it.
const SWEEP_CHARGE: f32 = 0.4;

const ENGINE_FULL: u8 = 0;
const ENGINE_CLASSIC: u8 = 1;

/// A held host key.
#[derive(Clone, Copy, Debug, Default)]
struct Key {
    down: bool,
    vel: f32,
    id: i32,
    tuning: f32,
}

/// Controllers, smoothed at control rate.
#[derive(Clone, Copy, Debug, Default)]
struct Ctl {
    /// Targets and smoothed values: wheel, CC2, CC4, CC11, CC74.
    t: [f32; 5],
    v: [f32; 5],
    /// Pitch bend 0..1 (0.5 centre).
    bend: f32,
    pedal: bool,
    /// Channel pressure (target, smoothed).
    at_t: f32,
    at_v: f32,
}

pub struct Vertex {
    defs: &'static [ParamDef],
    sr: f32,
    ready: bool,
    values: Box<[f32; COUNT]>,
    sm: Box<[f32; COUNT]>,
    /// Per row: copied, not smoothed (picks, counts); smoothed in the log domain.
    stepped: Box<[bool; COUNT]>,
    logrow: Box<[bool; COUNT]>,
    fd: Box<FrameData>,
    voices: Vec<Voice>,
    tables: &'static [Table],
    hb: Box<Halfband>,
    sine: &'static [f32; SINE_N + 1],
    clock: u64,
    glfo: [Lfo; N_LFO],
    ctl: Ctl,
    keys: [Key; 128],
    /// The MIDI channel each recent live note came on (note id, channel), for MPE.
    chan_of: [(i32, u8); 64],
    chan_at: usize,
    /// Expression from a MIDI device waiting for the next block ([`Instrument::channel_expr`]).
    expr_q: [mpe::ExprEvent; 64],
    nexpr: usize,
    /// Mono/legato key stack (keys in press order).
    stack: [(u8, f32, i32, f32); 32],
    nstack: usize,
    last_pitch: Option<f32>,
    age: u64,
    seed: u32,
    alt: bool,
    /// Matrix rows as they sound: the slot's (src, aux, dst, pol) and the faded amount.
    route_key: [(u8, u8, u16, u8); N_SLOTS],
    route_amt: [f32; N_SLOTS],
    bus: Bus,
    rack: Rack,
    rack_on: bool,
    trim: Ramp,
    arp: Arp,
    acid_seq: AcidSeq,
    steps: StepSeq,
    chord: ChordPlayer,
    clips: ClipPlayer,
    clip_bank: Box<ClipBank>,
    acid_bank: Option<Box<AcidBank>>,
    /// The note module running.
    nmode: u8,
    /// The Acid voice's accent sweep (0..1).
    sweep: f32,
    /// Steps lanes: beats since the phrase started, each lane's step, target and value.
    lane_beats: f64,
    lane_step: [i64; pr::N_LANES],
    lane_t: [f32; pr::N_LANES],
    lane_v: [f32; pr::N_LANES],
    /// Gestures: the one playing, beats since it was picked, its value.
    gesture: usize,
    gest_beats: f64,
    gest_v: f32,
    /// M2 oscillator modes: one state per voice and oscillator, two resonators per voice
    /// (Physical), the loaded samples, the factory samples and the tables' spectra.
    ext: Vec<ModeState>,
    phys: Vec<crate::resonator::ResVoice>,
    samples: Box<VertexSamples>,
    factory: &'static [SampleBuf],
    spectra: &'static [Vec<[f32; MAX_PARTIALS]>],
    multi_fallback: Option<&'static crate::keys::KeysBank>,
    /// The user tables (table choices after the factory tables).
    user: Box<table_edit::UserTables>,
    rings: RingsView,
    live: Option<std::sync::Arc<LiveWave>>,
    classic: Classic,
    engine: u8,
    /// The engine fading out after a switch, and its level.
    old_engine: Option<u8>,
    old_g: f32,
    guard: Guard,
    bpm: f64,
    /// Instrument-wide M2 destinations this step: Bus A/B send and level.
    gmods: [f32; 4],
    /// Tuning: the loaded table, the table in use (cents per key) and what it was built from
    /// (Tuning row, key, loaded-table generation).
    tune_user: Box<tuning::TuningTable>,
    tune: [f32; 128],
    tune_from: (u8, u8, u32),
    tune_gen: u32,
    /// Note output: what the Full engine played this block (the note module's notes, or the
    /// keys themselves), for other channels and hosted plugins; the offset now; overflow count.
    note_out: Box<[InstEvent; MAX_INST_EVENTS]>,
    note_n: usize,
    note_at: u32,
    note_drop: u32,
    /// Where the current piece of the block starts, and the voice split's lows this block
    /// (multi-out's Low pair).
    seg_at: usize,
    low_tap: Vec<f32>,
    /// Input mode: the audio given for the next block ([`Vertex::set_input`]) and its length.
    input: Vec<[f32; 2]>,
    input_n: usize,
    /// Layers and Morph: Layer B's engine (built off the audio thread, see
    /// [`Vertex::set_layer_b`]), the morph targets when morphing, each key's layer mask, the
    /// buffers, the layer gains and a guard on the sum.
    layer: Option<Box<Vertex>>,
    morph_t: Box<[f32; COUNT]>,
    morphing: bool,
    key_mask: [u8; 128],
    lb: LayerBufs,
    lgain: [f32; 2],
    lguard: Guard,
    /// The Suite slots (hosted suite engines) and the block's context for them.
    suite: suite_slot::SuiteSlots,
    ctx: ProcessCtx,
}

/// Fixed buffers for the layer wrapper (built in `prepare`).
#[derive(Default)]
struct LayerBufs {
    ev_a: Vec<InstEvent>,
    ev_b: Vec<InstEvent>,
    bl: Vec<f32>,
    br: Vec<f32>,
}

/// Layer B's engine, as [`Vertex::swap_data`] takes it: a whole Vertex with its own patch,
/// prepared off the audio thread at the host's rate and block size (`None` removes Layer B).
/// The engine it replaces comes back in the same box.
pub struct LayerEngine(pub Option<Box<Vertex>>);

/// Multi-out: stereo pairs besides the main mix, each as long as the block. `a` and `b` are
/// the layers (after their level rows; they sum to the main mix in every mode), `low` is a
/// copy of the voice split's clean mono lows (already in the main mix), for a separate sub
/// bus or a sidechain.
pub struct MultiOut<'a> {
    pub a: (&'a mut [f32], &'a mut [f32]),
    pub b: (&'a mut [f32], &'a mut [f32]),
    pub low: (&'a mut [f32], &'a mut [f32]),
}

/// The layer each note goes to (bit 0 = A, bit 1 = B).
fn layer_mask(mode: u8, v: &[f32], key: u8, vel: f32, id: i32) -> u8 {
    let m3 = |k: usize| v[pr::M3 + k];
    match mode {
        1 => {
            if key as f32 >= m3(pr::m3::LAYER_SPLIT).round() {
                2
            } else {
                1
            }
        }
        3 => {
            if vel * 127.0 >= m3(pr::m3::LAYER_VEL) {
                2
            } else {
                1
            }
        }
        4 => {
            if mpe::note_channel(id) as f32 == m3(pr::m3::LAYER_CHAN).round() - 1.0 {
                2
            } else {
                1
            }
        }
        _ => 3,
    }
}

/// Morph: one value between patch `a` (0) and `b` (1) at `m`. Continuous rows interpolate
/// (log rows in the log domain); stepped rows (picks, counts) take `own`'s value, since each
/// layer keeps its own structure and the two crossfade.
fn morph_row(a: f32, b: f32, m: f32, logrow: bool, stepped: bool, own: f32) -> f32 {
    if stepped {
        own
    } else if logrow && a > 0.0 && b > 0.0 {
        (a.ln() + (b.ln() - a.ln()) * m).exp()
    } else {
        a + (b - a) * m
    }
}

fn is_log(d: &ParamDef) -> bool {
    d.log && d.min > 0.0
}

impl Default for Vertex {
    fn default() -> Self {
        Self::new()
    }
}

impl Vertex {
    /// A new instance with the default patch (allocates the parameter set; the sound engine is
    /// allocated in `prepare`).
    pub fn new() -> Self {
        let defs = pr::params();
        let values: Box<[f32; COUNT]> = kit::values_box::<COUNT>(defs);
        let mut stepped = Box::new([false; COUNT]);
        let mut logrow = Box::new([false; COUNT]);
        for (i, d) in defs.iter().enumerate() {
            let count_row = i == pr::GLOBAL + pr::g::POLY
                || (pr::OSCS..pr::SUB).contains(&i) && matches!((i - pr::OSCS) % pr::o::LEN, pr::o::UNISON | pr::o::OCT | pr::o::SEMI);
            stepped[i] = d.options.is_some() || count_row;
            logrow[i] = is_log(d);
        }
        Vertex {
            defs,
            sr: 48_000.0,
            ready: false,
            sm: values.clone(),
            values,
            stepped,
            logrow,
            fd: Box::default(),
            voices: Vec::new(),
            tables: &[],
            hb: Box::new(Halfband::new()),
            sine: sine_table(),
            clock: 0,
            glfo: [Lfo::new(0x5EED); N_LFO],
            ctl: Ctl { bend: 0.5, ..Ctl::default() },
            keys: [Key::default(); 128],
            chan_of: [(0, 0); 64],
            chan_at: 0,
            expr_q: [mpe::ExprEvent { offset: 0, id: 0, kind: mpe::ExprKind::Pressure, value: 0.0 }; 64],
            nexpr: 0,
            stack: [(0, 0.0, 0, 0.0); 32],
            nstack: 0,
            last_pitch: None,
            age: 0,
            seed: 0x1234_5678,
            alt: false,
            route_key: [(0, 0, 0, 0); N_SLOTS],
            route_amt: [0.0; N_SLOTS],
            bus: Bus::default(),
            rack: Rack::default(),
            rack_on: false,
            trim: Ramp::default(),
            arp: Arp::default(),
            acid_seq: AcidSeq::default(),
            steps: StepSeq::default(),
            chord: ChordPlayer::default(),
            clips: ClipPlayer::default(),
            clip_bank: Box::default(),
            acid_bank: None,
            nmode: nm::DIRECT,
            sweep: 0.0,
            lane_beats: 0.0,
            lane_step: [-1; pr::N_LANES],
            lane_t: [0.0; pr::N_LANES],
            lane_v: [0.0; pr::N_LANES],
            gesture: 0,
            gest_beats: 0.0,
            gest_v: 0.0,
            ext: Vec::new(),
            phys: Vec::new(),
            samples: Box::default(),
            factory: &[],
            spectra: &[],
            multi_fallback: None,
            user: Box::default(),
            rings: RingsView::default(),
            live: None,
            classic: Classic::new(0x7E47E3),
            engine: ENGINE_FULL,
            old_engine: None,
            old_g: 0.0,
            guard: Guard::default(),
            bpm: 120.0,
            gmods: [0.0; 4],
            tune_user: Box::default(),
            tune: [0.0; 128],
            tune_from: (0, 0, 0),
            tune_gen: 0,
            note_out: Box::new([InstEvent { offset: 0, msg: InstMsg::Bend(0.5) }; MAX_INST_EVENTS]),
            note_n: 0,
            note_at: 0,
            note_drop: 0,
            seg_at: 0,
            low_tap: Vec::new(),
            input: Vec::new(),
            input_n: 0,
            layer: None,
            morph_t: kit::values_box::<COUNT>(defs),
            morphing: false,
            key_mask: [0; 128],
            lb: LayerBufs::default(),
            lgain: [1.0, 1.0],
            lguard: Guard::default(),
            suite: suite_slot::SuiteSlots::default(),
            ctx: ProcessCtx::default(),
        }
    }

    /// The parameter table.
    pub fn params() -> &'static [ParamDef] {
        pr::params()
    }

    /// The current values (targets).
    pub fn values(&self) -> &[f32] {
        &self.values[..]
    }

    /// A whole value set (row order), sanitized. Off the audio thread, or between blocks.
    pub fn set_values(&mut self, v: &[f32]) {
        let n = v.len().min(COUNT);
        self.values[..n].copy_from_slice(&v[..n]);
        kit::sanitize(self.defs, &mut self.values[..]);
    }

    /// The Classic engine's patch and sample layer, before `prepare` (or between blocks).
    pub fn set_classic(&mut self, patch: crate::poly::Patch, keys: Option<std::sync::Arc<crate::keys::KeysBank>>) {
        self.classic.set(patch, keys);
    }

    /// The channel this instance plays on (the Classic engine seeds from it, as the built-in
    /// synth does). Before `prepare`.
    pub fn set_channel(&mut self, chan: crate::model::Id) {
        self.classic.set_chan(chan);
    }

    /// Takes a values box (`[f32; COUNT]`), a [`ClassicPatch`], a [`ClassicLayer`] or an
    /// [`AcidBank`]; returns
    /// what it replaced (to drop off the audio thread), or `data` itself when it is none of
    /// these. Move only.
    pub fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        let (changed, back) = kit::swap_values::<COUNT>(&mut self.values, data);
        if changed {
            kit::sanitize(self.defs, &mut self.values[..]);
            return back;
        }
        let data = back?;
        let data = match data.downcast::<table_edit::UserTables>() {
            Ok(mut b) => {
                std::mem::swap(&mut b, &mut self.user);
                return Some(b);
            }
            Err(d) => d,
        };
        let data = match data.downcast::<suite_slot::SuiteSlotData>() {
            Ok(b) => return Some(self.suite.swap(b)),
            Err(d) => d,
        };
        let data = match data.downcast::<LayerEngine>() {
            Ok(mut b) => {
                std::mem::swap(&mut b.0, &mut self.layer);
                return Some(b);
            }
            Err(d) => d,
        };
        let data = match data.downcast::<tuning::TuningTable>() {
            Ok(mut b) => {
                std::mem::swap(&mut b, &mut self.tune_user);
                self.tune_gen = self.tune_gen.wrapping_add(1);
                return Some(b);
            }
            Err(d) => d,
        };
        let data = match data.downcast::<VertexSamples>() {
            Ok(mut b) => {
                std::mem::swap(&mut b, &mut self.samples);
                return Some(b);
            }
            Err(d) => d,
        };
        let data = match data.downcast::<ClipBank>() {
            Ok(mut b) => {
                std::mem::swap(&mut b, &mut self.clip_bank);
                return Some(b);
            }
            Err(d) => d,
        };
        let data = match data.downcast::<AcidBank>() {
            Ok(b) => {
                let old = self.acid_bank.replace(b);
                return old.map(|o| o as FxData);
            }
            Err(d) => d,
        };
        let data = match data.downcast::<ClassicPatch>() {
            Ok(p) => return Some(self.classic.swap_patch(p)),
            Err(d) => d,
        };
        match data.downcast::<ClassicLayer>() {
            Ok(l) => Some(self.classic.swap_layer(l)),
            Err(d) => Some(d),
        }
    }

    /// Voices sounding in the Full engine (tests, meters).
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.on).count()
    }

    /// The newest sounding voice of the Full engine (the squelch meter, tests).
    pub fn lead_voice(&self) -> Option<&Voice> {
        self.voices.iter().filter(|v| v.on && v.fade_step == 0.0).max_by_key(|v| v.age)
    }

    /// The Rings face's snapshot as of the last block.
    pub fn rings(&self) -> &RingsView {
        &self.rings
    }

    fn publish_rings(&mut self) {
        let mut r = RingsView::default();
        for i in 0..N_OSC {
            r.mode[i] = self.sm[pr::osc(i) + pr::o::MODE] as u8;
        }
        if let Some(v) = self.lead_voice() {
            r.pos = v.pos01;
            r.acid_env = v.acid_levels().0;
            r.accent = v.acc;
        }
        for v in self.voices.iter().filter(|v| v.on) {
            if r.nvoices < r.voices.len() {
                r.voices[r.nvoices] = (v.key, v.level());
                r.nvoices += 1;
            }
        }
        r.lfo.copy_from_slice(&self.fd.glob[src::LFO1..src::LFO1 + N_LFO]);
        r.sweep = self.sweep;
        r.gesture = self.gest_v;
        r.lanes = self.lane_v;
        if let Some(live) = &self.live {
            live.set(&r);
        }
        self.rings = r;
    }

    /// Has this instance report to `live` while it plays.
    pub fn set_live(&mut self, live: std::sync::Arc<LiveWave>) {
        self.live = Some(live);
    }

    /// The Acid voice's accent sweep (0..1; the squelch meter, tests).
    pub fn accent_sweep(&self) -> f32 {
        self.sweep
    }

    /// Faults the guard has caught (tests).
    pub fn faults(&self) -> u32 {
        self.guard.faults
    }

    // ------------------------------------------------------------------ control

    /// Smooths the parameters by `n` samples' worth.
    fn smooth(&mut self, n: usize) {
        let k = 1.0 - (-(n as f32) / (SMOOTH_S * self.sr)).exp();
        for i in 0..COUNT {
            let t = if self.morphing { self.morph_t[i] } else { self.values[i] };
            let v = self.sm[i];
            if v == t {
                continue;
            }
            if self.stepped[i] {
                self.sm[i] = t;
            } else if self.logrow[i] && v > 0.0 && t > 0.0 {
                let x = v.ln() + (t.ln() - v.ln()) * k;
                self.sm[i] = if (x - t.ln()).abs() < 1e-5 { t } else { x.exp() };
            } else {
                let x = v + (t - v) * k;
                self.sm[i] = if (x - t).abs() < 1e-6 * (1.0 + t.abs()) { t } else { x };
            }
        }
        let kc = 1.0 - (-(n as f32) / (0.01 * self.sr)).exp();
        for i in 0..5 {
            self.ctl.v[i] += (self.ctl.t[i] - self.ctl.v[i]) * kc;
        }
        self.ctl.at_v += (self.ctl.at_t - self.ctl.at_v) * kc;
    }

    /// Derives this step's [`FrameData`] from the smoothed values (`n`: samples since the
    /// last step, for the global LFOs and the matrix fades).
    fn derive(&mut self, n: usize) {
        let p = &self.sm[..];
        let sr = self.sr;
        let fd = &mut *self.fd;
        fd.sr = sr;
        let ms = |v: f32| v * 0.001 * sr;
        for (i, env) in fd.env.iter_mut().enumerate().take(N_ENV + 1) {
            let b = pr::env(i);
            *env = EnvParams {
                delay: ms(p[b + pr::e::DELAY]),
                attack: ms(p[b + pr::e::ATTACK]),
                hold: ms(p[b + pr::e::HOLD]),
                decay: ms(p[b + pr::e::DECAY]),
                sustain: p[b + pr::e::SUSTAIN] * 0.01,
                release: ms(p[b + pr::e::RELEASE]),
                a_curve: p[b + pr::e::A_CURVE] * 0.01,
                d_curve: p[b + pr::e::D_CURVE] * 0.01,
                r_curve: p[b + pr::e::R_CURVE] * 0.01,
            };
        }
        let beat_hz = self.bpm.clamp(20.0, 999.0) as f32 / 60.0;
        for i in 0..N_LFO {
            let b = pr::lfo(i);
            let sync = kit::choice(p[b + pr::l::SYNC], pr::LFO_SYNC_BEATS.len());
            fd.lfo_hz[i] = if sync == 0 { p[b + pr::l::RATE] } else { beat_hz / pr::LFO_SYNC_BEATS[sync] };
            fd.lfo_shape[i] = p[b + pr::l::SHAPE] as u8;
            fd.lfo_mode[i] = p[b + pr::l::MODE] as u8;
            fd.lfo_phase[i] = p[b + pr::l::PHASE] / 360.0;
            fd.lfo_fade[i] = ms(p[b + pr::l::FADE]);
            fd.lfo_smooth[i] = p[b + pr::l::SMOOTH] * 0.01;
        }
        // instrument-wide sources
        let g = &mut fd.glob;
        *g = [0.0; src::COUNT];
        for i in 0..8 {
            g[src::MACRO1 + i] = p[pr::FACE + i] * 0.01;
            g[src::MACRO1 + 8 + i] = p[pr::GLOBAL + pr::g::MACRO9 + i] * 0.01;
        }
        g[src::WHEEL] = self.ctl.v[0];
        g[src::CC2] = self.ctl.v[1];
        g[src::CC4] = self.ctl.v[2];
        g[src::CC11] = self.ctl.v[3];
        g[src::CC74] = self.ctl.v[4];
        let bend = (self.ctl.bend - 0.5) * 2.0;
        g[src::BEND] = bend;
        g[src::AFTERTOUCH] = self.ctl.at_v;
        for i in 0..N_LFO {
            if fd.lfo_mode[i] == 0 {
                g[src::LFO1 + i] = self.glfo[i].advance(n as u32, fd.lfo_hz[i], sr, fd.lfo_shape[i], false, fd.lfo_smooth[i]);
            }
        }
        fd.bend = if bend >= 0.0 { bend * p[pr::GLOBAL + pr::g::BEND_UP] } else { bend * p[pr::GLOBAL + pr::g::BEND_DOWN] };
        // the matrix: rows fade out and back in when their source or destination changes
        let step = n as f32 / (ROUTE_FADE_S * sr);
        let mut nr = 0;
        let mut env_used = 0u8;
        let mut lfo_used = 0u16;
        let mut sync_mod = [false; N_OSC];
        for i in 0..N_SLOTS {
            let b = pr::slot(i);
            let key = (p[b + pr::m::SRC] as u8, p[b + pr::m::AUX] as u8, p[b + pr::m::DST] as u16, p[b + pr::m::POL] as u8);
            let amt = p[b + pr::m::AMT] * 0.01;
            let cur = &mut self.route_amt[i];
            if key != self.route_key[i] {
                *cur = if *cur > 0.0 { (*cur - step).max(0.0) } else { (*cur + step).min(0.0) };
                if *cur == 0.0 {
                    self.route_key[i] = key;
                }
            } else {
                *cur = if amt > *cur { (*cur + step).min(amt) } else { (*cur - step).max(amt) };
            }
            let (s, a, d, pol) = self.route_key[i];
            if s == 0 || d == 0 || *cur == 0.0 || s as usize >= src::COUNT || d as usize >= dst::COUNT || a as usize >= src::COUNT {
                continue;
            }
            fd.routes[nr] = Route { src: s, aux: a, dst: d, pol, amt: *cur };
            nr += 1;
            for x in [s as usize, a as usize] {
                if (src::ENV1..src::ENV1 + N_ENV).contains(&x) {
                    env_used |= 1 << (x - src::ENV1);
                }
                if (src::LFO1..src::LFO1 + N_LFO).contains(&x) {
                    lfo_used |= 1 << (x - src::LFO1);
                }
            }
            let d = d as usize;
            if (dst::OSC..dst::BUSA_SEND).contains(&d) && (d - dst::OSC) % dst::O_LEN == dst::O_SYNC {
                sync_mod[(d - dst::OSC) / dst::O_LEN] = true;
            }
        }
        fd.nroutes = nr;
        fd.env_used = env_used;
        fd.lfo_used = lfo_used;
        // discrete settings
        let quality = p[pr::GLOBAL + pr::g::QUALITY] as u8;
        for i in 0..N_OSC {
            let b = pr::osc(i);
            let mut c = OscCfg {
                on: p[b + pr::o::ON] >= 0.5,
                mode: p[b + pr::o::MODE] as u8,
                uni: p[b + pr::o::UNISON].round().clamp(1.0, pr::MAX_UNISON as f32) as u8,
                umode: p[b + pr::o::UMODE] as u8,
                table: p[b + pr::o::TABLE] as u8,
                stepped: p[b + pr::o::INTERP] >= 0.5,
                w1: p[b + pr::o::W1] as u8,
                w2: p[b + pr::o::W2] as u8,
                msrc: p[b + pr::o::MOD_SRC] as u8,
                wave: p[b + pr::o::WAVE] as u8,
                alg: p[b + pr::o::ALG] as u8,
                os: 1,
            };
            if modes::is_m2(c.mode) {
                // the M2 modes run one voice of their own (Shape and Granular spread inside)
                c.uni = 1;
            }
            let wants = c.wants_os(p[b + pr::o::SYNC] > 1.0 || sync_mod[i]);
            c.os = match (quality, wants) {
                (2, true) => 4,
                (1, true) => 2,
                _ => 1,
            };
            fd.osc[i] = c;
        }
        for (i, filt) in fd.filt.iter_mut().enumerate().take(N_FILT) {
            let b = pr::filt(i);
            *filt = FiltCfg {
                on: p[b + pr::f::ON] >= 0.5,
                family: p[b + pr::f::FAMILY] as u8,
                ctype: p[b + pr::f::CTYPE] as u8,
                slope: p[b + pr::f::SLOPE] as u8,
                model: p[b + pr::f::MODEL] as u8,
                amode: p[b + pr::f::AMODE] as u8,
                scream: p[b + pr::f::SCREAM] >= 0.5,
                xtype: {
                    let b2 = pr::filt2(i);
                    match p[b + pr::f::FAMILY] as u8 {
                        2 => p[b2 + pr::f2::MORPH] as u8,
                        3 => p[b2 + pr::f2::COMB] as u8,
                        4 => p[b2 + pr::f2::FORMANT] as u8,
                        5 => p[b2 + pr::f2::CHAR] as u8,
                        6 => p[b2 + pr::f2::CLUSTER] as u8,
                        7 => p[b2 + pr::f2::EQ] as u8,
                        _ => 0,
                    }
                },
            };
        }
        fd.sub = (p[pr::SUB + pr::s::ON] >= 0.5, p[pr::SUB + pr::s::WAVE] as u8, p[pr::SUB + pr::s::OCT] as u8);
        let vs_hz = p[pr::VOICE2 + pr::v2::VSPLIT_HZ].clamp(20.0, 0.45 * sr);
        fd.vsplit = (p[pr::VOICE2 + pr::v2::VSPLIT] >= 0.5, vs_hz);
        let v2 = |k: usize| p[pr::VOICE2 + k];
        fd.acid = AcidCfg {
            on: v2(pr::v2::ACID) >= 0.5,
            accent: v2(pr::v2::ACCENT) * 0.01,
            decay: ms(v2(pr::v2::DECAY)),
            acc_decay: ms(v2(pr::v2::ACC_DECAY)),
            envmod: v2(pr::v2::ENVMOD) * 0.01,
            sweep: v2(pr::v2::SWEEP) * 0.01,
            tail: ms(v2(pr::v2::TAIL)),
            muffler: v2(pr::v2::MUFFLER) * 0.01,
            ffm: v2(pr::v2::FFM) * 0.01,
        };
        fd.noise = (p[pr::NOISE + pr::n::ON] >= 0.5, p[pr::NOISE + pr::n::TYPE] as u8);
    }

    /// One control step at the current clock (a multiple of [`TICK`]).
    fn tick(&mut self, n: usize) {
        self.smooth(n);
        self.derive(n);
        self.update_tuning();
        // the accent sweep drains while the newest note is not accented (or nothing plays)
        if self.fd.acid.on || self.sweep > 0.0 {
            let acc =
                self.voices.iter().filter(|v| v.on && v.fade_step == 0.0).max_by_key(|v| v.age).is_some_and(|v| v.acc > 0.5 && v.held);
            if !acc {
                let drain = self.sm[pr::VOICE2 + pr::v2::DRAIN] * 0.01;
                let secs = 4.0 * (0.15f32 / 4.0).powf(drain);
                self.sweep = crate::dsp::flush(self.sweep * (-(n as f32) / (secs * self.sr)).exp());
            }
        }
        self.fd.glob[src::SWEEP] = self.sweep;
        self.lanes_and_gestures(n);
        let fr = Frame { p: &self.sm[..], d: &self.fd, tables: self.tables, user: &self.user.tables };
        let mut newest: Option<(usize, u64)> = None;
        for (i, v) in self.voices.iter_mut().enumerate() {
            if !v.on {
                continue;
            }
            let dn = (self.clock - v.last) as u32;
            v.last = self.clock;
            v.control(&fr, dn, TICK as u32, false);
            if v.on && v.fade_step == 0.0 && newest.is_none_or(|(_, a)| a < v.age) {
                newest = Some((i, v.age));
            }
        }
        // instrument-wide destinations, from the newest voice's sources (or the global ones)
        let srcs = newest.map_or(&self.fd.glob, |(i, _)| &self.voices[i].srcs);
        let mut d = [0f32; 10];
        for r in &self.fd.routes[..self.fd.nroutes] {
            let di = r.dst as usize;
            if !pr::dst_global(di) {
                continue;
            }
            let si = r.src as usize;
            let mut v = srcs[si];
            match r.pol {
                1 if !pr::src_bipolar(si) => v = 2.0 * v - 1.0,
                2 if pr::src_bipolar(si) => v = 0.5 * v + 0.5,
                _ => {}
            }
            if r.aux != 0 {
                v *= srcs[r.aux as usize];
            }
            let k = if di <= dst::BUS_WIDTH { di - dst::BUS_DRIVE } else { 6 + di - dst::BUSA_SEND };
            d[k] += r.amt * v;
        }
        self.gmods = [d[6], d[7], d[8], d[9]];
        let rm = RackMods { send: [d[6], d[7]], level: [d[8], d[9]] };
        self.suite.set(&self.sm[..]);
        self.rack_on =
            self.rack.active(&self.sm[..], &rm) || self.suite.busy(suite_slot::place::BUS_A) || self.suite.busy(suite_slot::place::BUS_B);
        if self.rack_on {
            let a_into_b = self.sm[pr::VOICE2 + pr::v2::BUS_ROUTE] >= 0.5;
            self.rack.set(&self.sm[..], &rm, TICK as u32, self.bpm, a_into_b);
        }
        let mods = BusMods { drive: d[0], dim: d[1], chorus: d[2], delay: d[3], reverb: d[4], width: d[5] };
        self.bus.set(&self.sm[..], &mods, TICK as u32);
        self.trim.to(crate::dsp::db_to_gain(self.sm[pr::GLOBAL + pr::g::TRIM]), TICK as u32, false);
    }

    /// Steps lanes and the Gesture lane: advance by `n` samples and publish them as sources.
    fn lanes_and_gestures(&mut self, n: usize) {
        let spb = 60.0 / self.bpm.clamp(20.0, 999.0) * self.sr as f64;
        let db = n as f64 / spb;
        let v = &self.values;
        for i in 0..pr::N_LANES {
            let b = pr::lane(i);
            let rate = pr::LANE_BEATS[(v[b + pr::ln::RATE].round() as usize).min(pr::LANE_BEATS.len() - 1)];
            let len = v[b + pr::ln::LENGTH].round().clamp(1.0, pr::LANE_STEPS as f32) as i64;
            let k = (self.lane_beats / rate + 1e-9).floor() as i64;
            if k != self.lane_step[i] {
                self.lane_step[i] = k;
                let chance = v[b + pr::ln::CHANCE];
                let roll = oscs::hash01((k as u32).wrapping_mul(2_654_435_761) ^ (i as u32 + 1).wrapping_mul(97));
                if chance >= 100.0 || roll * 100.0 < chance {
                    self.lane_t[i] = v[b + pr::ln::VALUES + k.rem_euclid(len) as usize] * 0.01;
                }
            }
            let sm = v[b + pr::ln::SMOOTH] * 0.01;
            let kk = if sm <= 0.0 { 1.0 } else { 1.0 - (-(n as f64) / (sm as f64 * rate * spb * 0.5)).exp() as f32 };
            self.lane_v[i] += (self.lane_t[i] - self.lane_v[i]) * kk;
            self.fd.glob[src::STEPS1 + i] = self.lane_v[i];
        }
        // this step's position is where the step starts; the clock then moves on
        self.lane_beats += db;
        // the Gesture lane: the picked shape, looped over its length, read between points
        if v[pr::GESTURE + pr::gs::ON] >= 0.5 {
            let len = pr::GESTURE_BEATS[(v[pr::GESTURE + pr::gs::LENGTH].round() as usize).min(pr::GESTURE_BEATS.len() - 1)];
            let ph = (self.gest_beats / len).fract() as f32 * pr::GESTURE_POINTS as f32;
            let i0 = (ph as usize).min(pr::GESTURE_POINTS - 1);
            let i1 = (i0 + 1) % pr::GESTURE_POINTS;
            let f = ph - i0 as f32;
            let g = self.gesture;
            let t = (v[pr::gesture_point(g, i0)] * (1.0 - f) + v[pr::gesture_point(g, i1)] * f) * 0.01;
            let sm = v[pr::GESTURE + pr::gs::SMOOTH] * 0.01;
            let k = if sm <= 0.0 { 1.0 } else { 1.0 - (-(n as f32) / (sm * 0.05 * self.sr)).exp() };
            self.gest_v += (t - self.gest_v) * k;
            self.gest_beats += db;
        } else {
            self.gest_v = 0.0;
        }
        self.fd.glob[src::GESTURE] = self.gest_v;
    }

    /// A Full-engine key that picks a gesture instead of playing (when gestures are on).
    fn gesture_key(&mut self, key: u8, down: bool) -> bool {
        if self.values[pr::GESTURE + pr::gs::ON] < 0.5 {
            return false;
        }
        let lo = self.values[pr::GESTURE + pr::gs::KEY_LOW].round() as i32;
        let k = key as i32 - lo;
        if !(0..pr::N_GESTURES as i32).contains(&k) {
            return false;
        }
        if down {
            self.gesture = k as usize;
            self.gest_beats = 0.0;
        }
        true
    }

    // ------------------------------------------------------------------ notes (Full engine)

    fn next_seed(&mut self) -> u32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.seed
    }

    /// A free voice slot, stealing if the voice limit is reached.
    fn alloc(&mut self) -> usize {
        let limit = (self.sm[pr::GLOBAL + pr::g::POLY].round() as usize).clamp(1, MAX_VOICES);
        let fade_step = 1.0 / (STEAL_S * self.sr);
        let live = self.voices.iter().filter(|v| v.on && v.fade_step == 0.0).count();
        if live >= limit {
            let quietest = self.sm[pr::GLOBAL + pr::g::STEAL] >= 0.5;
            let pick = self
                .voices
                .iter()
                .enumerate()
                .filter(|(_, v)| v.on && v.fade_step == 0.0)
                .min_by(|(_, a), (_, b)| {
                    let ka = if quietest { a.level() } else { a.age as f32 };
                    let kb = if quietest { b.level() } else { b.age as f32 };
                    (!a.released()).cmp(&!b.released()).then(ka.total_cmp(&kb))
                })
                .map(|(i, _)| i);
            if let Some(i) = pick {
                self.voices[i].fade_step = fade_step;
            }
        }
        if let Some(i) = self.voices.iter().position(|v| !v.on) {
            return i;
        }
        // every slot busy: cut the fading voice furthest gone (or the oldest)
        let i = match self.voices.iter().enumerate().filter(|(_, v)| v.fade_step > 0.0).min_by(|(_, a), (_, b)| a.fade.total_cmp(&b.fade)) {
            Some((i, _)) => i,
            None => self.voices.iter().enumerate().min_by_key(|(_, v)| v.age).map_or(0, |(i, _)| i),
        };
        self.voices[i].on = false;
        i
    }

    /// Note output: the notes Vertex played in the last block (the note module's output in
    /// Arp, Steps, Acid, Chord, Strum and Clips, otherwise the keys as played), with the
    /// patch's tuning in each note's `tuning` (cents). Accents are velocity ≥ the accent
    /// threshold and slides are overlapping notes, the convention Keystone and the Acid voice
    /// read. A "notes off" is a CC 123. Feed it to another channel's instrument as its events.
    pub fn note_out(&self) -> &[InstEvent] {
        &self.note_out[..self.note_n]
    }

    /// Note-output events dropped because a block played more than [`MAX_INST_EVENTS`].
    pub fn note_out_dropped(&self) -> u32 {
        self.note_drop
    }

    fn note_out_push(&mut self, msg: InstMsg) {
        if self.note_n < MAX_INST_EVENTS {
            self.note_out[self.note_n] = InstEvent { offset: self.note_at, msg };
            self.note_n += 1;
        } else {
            self.note_drop = self.note_drop.saturating_add(1);
        }
    }

    /// The note's fine pitch with the patch's tuning added (Equal leaves it untouched).
    fn tuned(&self, key: u8, tuning: f32) -> f32 {
        if self.tune_from.0 == 0 {
            return tuning;
        }
        let amt = self.sm[pr::M3 + pr::m3::TUNING_AMT] * 0.01;
        tuning + self.tune[key as usize & 127] * amt
    }

    /// Rebuilds the tuning table when the Tuning row, the key or the loaded table changed.
    fn update_tuning(&mut self) {
        let mode = self.sm[pr::M3 + pr::m3::TUNING] as u8;
        let root = self.sm[pr::VOICE2 + pr::v2::KEY_ROOT] as u8;
        let from = (mode, root, self.tune_gen);
        if from == self.tune_from {
            return;
        }
        self.tune_from = from;
        match mode {
            0 => self.tune = [0.0; 128],
            1 => self.tune = self.tune_user.cents,
            k => tuning::key_table(root, k, &mut self.tune),
        }
    }

    fn mpe_on(&self) -> bool {
        self.values[pr::M3 + pr::m3::MPE] >= 0.5
    }

    fn queue_expr(&mut self, e: mpe::ExprEvent) {
        if self.nexpr < self.expr_q.len() {
            self.expr_q[self.nexpr] = e;
            self.nexpr += 1;
        }
    }

    /// Per-note expression (or channel pressure) from [`Vertex::process_expr`].
    fn apply_expr(&mut self, e: &mpe::ExprEvent) {
        let v = if e.value.is_finite() { e.value } else { 0.0 };
        if e.id == mpe::ALL_NOTES {
            if e.kind == mpe::ExprKind::Pressure {
                self.ctl.at_t = v.clamp(0.0, 1.0);
            }
            return;
        }
        let range = self.sm[pr::M3 + pr::m3::MPE_BEND];
        for vc in self.voices.iter_mut().filter(|x| x.on && x.id == e.id) {
            match e.kind {
                mpe::ExprKind::Pressure => vc.xpress = v.clamp(0.0, 1.0),
                mpe::ExprKind::Timbre => vc.xtimb = v.clamp(0.0, 1.0),
                mpe::ExprKind::Bend => {
                    vc.xbend = v.clamp(-1.0, 1.0);
                    vc.xbend_st = vc.xbend * range;
                }
                mpe::ExprKind::ReleaseVel => vc.xrel = v.clamp(0.0, 1.0),
            }
        }
    }

    fn glide_on(&self, overlapping: bool) -> bool {
        self.sm[pr::GLOBAL + pr::g::GLIDE] > 0.0 && (self.sm[pr::GLOBAL + pr::g::GLIDE_MODE] < 0.5 || overlapping)
    }

    /// Starts a Full-engine note.
    fn voice_on(&mut self, key: u8, vel: f32, id: i32, tuning: f32) {
        let tuning = self.tuned(key, tuning);
        self.note_out_push(InstMsg::NoteOn { key, vel, id, tuning });
        let acid = self.sm[pr::VOICE2 + pr::v2::ACID] >= 0.5;
        if acid {
            return self.acid_on(key, vel, id, tuning);
        }
        let voicing = self.sm[pr::GLOBAL + pr::g::VOICING] as u8;
        let to_tick = (TICK - (self.clock as usize % TICK)) as u32;
        let seed = self.next_seed();
        self.alt = !self.alt;
        let alt = if self.alt { 1.0 } else { 0.0 };
        self.age += 1;
        if voicing == 0 {
            let overlapping = self.voices.iter().any(|v| v.on && v.held && v.fade_step == 0.0);
            let from = if self.glide_on(overlapping) { self.last_pitch } else { None };
            let i = self.alloc();
            let fr = Frame { p: &self.sm[..], d: &self.fd, tables: self.tables, user: &self.user.tables };
            let v = &mut self.voices[i];
            v.start(&fr, key, vel, id, tuning, self.age, seed, from, alt);
            v.last = self.clock;
            v.control(&fr, 0, to_tick, true);
            self.last_pitch = Some(v.goal());
            return;
        }
        // mono / legato
        if self.nstack == self.stack.len() {
            self.stack.copy_within(1.., 0);
            self.nstack -= 1;
        }
        self.stack[self.nstack] = (key, vel, id, tuning);
        self.nstack += 1;
        let lead = self.voices.iter().position(|v| v.on && v.fade_step == 0.0);
        let overlapping = lead.is_some_and(|i| self.voices[i].held);
        let glide = self.glide_on(overlapping);
        match lead {
            Some(i) if overlapping && voicing == 2 => {
                self.voices[i].retarget(key, id, tuning, glide);
                self.last_pitch = Some(self.voices[i].goal());
            }
            Some(i) => {
                let from = if glide { Some(self.voices[i].pitch()) } else { None };
                let fr = Frame { p: &self.sm[..], d: &self.fd, tables: self.tables, user: &self.user.tables };
                let v = &mut self.voices[i];
                v.retrigger(key, vel, id, tuning, from, &fr, seed);
                v.age = self.age;
                self.last_pitch = Some(v.goal());
            }
            None => {
                let from = if glide { self.last_pitch } else { None };
                let i = self.alloc();
                let fr = Frame { p: &self.sm[..], d: &self.fd, tables: self.tables, user: &self.user.tables };
                let v = &mut self.voices[i];
                v.start(&fr, key, vel, id, tuning, self.age, seed, from, alt);
                v.last = self.clock;
                v.control(&fr, 0, to_tick, true);
                self.last_pitch = Some(v.goal());
            }
        }
    }

    /// A note for the Acid voice: one line, legato. A note that starts while the last one is
    /// still held slides into it (gate held, envelopes carried on, the pitch gliding over the
    /// slide time); any other note retriggers. Velocity ≥ the accent threshold (0.85 by
    /// default, Keystone's convention) is an accent.
    fn acid_on(&mut self, key: u8, vel: f32, id: i32, tuning: f32) {
        let thr = self.sm[pr::VOICE2 + pr::v2::ACC_THRESH];
        let acc = if vel * 100.0 >= thr - 1e-3 { 1.0 } else { 0.0 };
        let to_tick = (TICK - (self.clock as usize % TICK)) as u32;
        let seed = self.next_seed();
        self.age += 1;
        if acc > 0.0 {
            self.sweep += (1.0 - self.sweep) * SWEEP_CHARGE;
        }
        if self.nstack == self.stack.len() {
            self.stack.copy_within(1.., 0);
            self.nstack -= 1;
        }
        self.stack[self.nstack] = (key, vel, id, tuning);
        self.nstack += 1;
        let lead = self.voices.iter().position(|v| v.on && v.fade_step == 0.0);
        let slide = self.sm[pr::VOICE2 + pr::v2::SLIDE] * 0.001 * self.sr;
        match lead {
            Some(i) if self.voices[i].held => {
                let v = &mut self.voices[i];
                v.slide_to(key, id, tuning, slide);
                v.set_accent(acc, false);
                v.age = self.age;
                self.last_pitch = Some(v.goal());
            }
            Some(i) => {
                let fr = Frame { p: &self.sm[..], d: &self.fd, tables: self.tables, user: &self.user.tables };
                let v = &mut self.voices[i];
                v.retrigger(key, vel, id, tuning, None, &fr, seed);
                v.set_accent(acc, true);
                v.age = self.age;
                self.last_pitch = Some(v.goal());
            }
            None => {
                let i = self.alloc();
                let fr = Frame { p: &self.sm[..], d: &self.fd, tables: self.tables, user: &self.user.tables };
                let v = &mut self.voices[i];
                v.start(&fr, key, vel, id, tuning, self.age, seed, None, 0.0);
                v.set_accent(acc, true);
                v.last = self.clock;
                v.control(&fr, 0, to_tick, true);
                self.last_pitch = Some(v.goal());
            }
        }
    }

    fn voice_off(&mut self, key: u8, id: i32) {
        self.note_out_push(InstMsg::NoteOff { key, id });
        let voicing = if self.sm[pr::VOICE2 + pr::v2::ACID] >= 0.5 { 2 } else { self.sm[pr::GLOBAL + pr::g::VOICING] as u8 };
        let pedal = self.ctl.pedal;
        if voicing == 0 {
            for v in self.voices.iter_mut().filter(|v| v.on && v.held && !v.sustained && v.key == key && v.id == id) {
                if pedal {
                    v.sustained = true;
                } else {
                    v.release();
                }
            }
            return;
        }
        let Some(pos) = self.stack[..self.nstack].iter().position(|s| s.0 == key && s.2 == id) else { return };
        self.stack.copy_within(pos + 1..self.nstack, pos);
        self.nstack -= 1;
        let Some(i) = self.voices.iter().position(|v| v.on && v.fade_step == 0.0 && v.held && !v.sustained) else { return };
        if self.voices[i].key != key || self.voices[i].id != id {
            return;
        }
        if self.nstack > 0 {
            let (k, _, nid, t) = self.stack[self.nstack - 1];
            if self.sm[pr::VOICE2 + pr::v2::ACID] >= 0.5 {
                let slide = self.sm[pr::VOICE2 + pr::v2::SLIDE] * 0.001 * self.sr;
                self.voices[i].slide_to(k, nid, t, slide);
                self.last_pitch = Some(self.voices[i].goal());
                return;
            }
            let glide = self.sm[pr::GLOBAL + pr::g::GLIDE] > 0.0;
            self.voices[i].retarget(k, nid, t, glide);
            self.last_pitch = Some(self.voices[i].goal());
        } else if pedal {
            self.voices[i].sustained = true;
        } else {
            self.voices[i].release();
        }
    }

    fn pedal(&mut self, down: bool) {
        self.ctl.pedal = down;
        if !down {
            for v in self.voices.iter_mut().filter(|v| v.on && v.sustained) {
                v.release();
            }
        }
    }

    fn release_all_voices(&mut self) {
        self.note_out_push(InstMsg::Control { cc: 123, value: 0.0 });
        for v in self.voices.iter_mut().filter(|v| v.on && v.held) {
            v.release();
        }
        self.nstack = 0;
    }

    fn arp_set(&self) -> ArpSet {
        let p = &self.sm;
        ArpSet::new(
            p[pr::ARP + pr::a::MODE] as u8,
            p[pr::ARP + pr::a::RATE] as usize,
            p[pr::ARP + pr::a::OCT] as u8 + 1,
            p[pr::ARP + pr::a::GATE] * 0.01,
            p[pr::ARP + pr::a::SWING] * 0.01,
            self.bpm,
            self.sr,
        )
    }

    fn arp_out(&mut self, o: ArpOut) {
        match o {
            ArpOut::On { key, vel, tuning, id } => self.voice_on(key, vel, id, tuning),
            ArpOut::Off { key, id } => self.voice_off(key, id),
        }
    }

    /// The note module the held keys feed: they move over to `to` (the old module's notes end).
    fn nmode_switch(&mut self, to: u8) {
        let from = self.nmode;
        if to == from {
            return;
        }
        self.nmode = to;
        self.module_stop(from);
        self.release_all_voices();
        let keys = self.keys;
        for (k, h) in keys.iter().enumerate() {
            if h.down {
                self.module_key_down(k as u8, h.vel, h.id, h.tuning);
            }
        }
    }

    /// Ends note module `from`'s phrase and its sounding notes.
    fn module_stop(&mut self, from: u8) {
        match from {
            nm::ARP => {
                if let Some(o) = self.arp.stop() {
                    self.arp_out(o);
                }
            }
            nm::STEPS => {
                while let Some(o) = self.steps.stop() {
                    self.arp_out(o);
                }
            }
            nm::ACID => {
                while let Some(o) = self.acid_seq.stop() {
                    self.arp_out(o);
                }
            }
            nm::CHORD | nm::STRUM => {
                self.chord.clear();
                while let Some(o) = self.chord.poll() {
                    self.arp_out(o);
                }
            }
            nm::CLIPS => {
                while let Some(o) = self.clips.stop() {
                    self.arp_out(o);
                }
            }
            _ => {}
        }
    }

    /// The clip playing and the samples per beat.
    fn clip_now(&self) -> (usize, f64) {
        let slot = (self.values[pr::CLIPS + pr::cl::SLOT].round() as usize).clamp(1, notes::CLIP_SLOTS) - 1;
        (slot, 60.0 / self.bpm.clamp(20.0, 999.0) * self.sr as f64)
    }

    /// A key into the running note module (or straight to a voice).
    fn module_key_down(&mut self, key: u8, vel: f32, id: i32, tuning: f32) {
        match self.nmode {
            nm::ARP => self.arp.key_down(key, vel, tuning),
            nm::STEPS => self.steps.key_down(key, vel, tuning),
            nm::ACID => self.acid_seq.key_down(key),
            nm::CLIPS => self.clips.key_down(key),
            nm::CHORD | nm::STRUM => {
                let set = ChordSet::from_values(&self.values[..], self.sr, self.nmode == nm::STRUM);
                self.chord.key_down(&set, key, vel, tuning);
            }
            _ => self.voice_on(key, vel, id, tuning),
        }
    }

    fn module_key_up(&mut self, key: u8, id: i32) {
        match self.nmode {
            nm::ARP => self.arp.key_up(key),
            nm::STEPS => self.steps.key_up(key),
            nm::ACID => self.acid_seq.key_up(key),
            nm::CLIPS => self.clips.key_up(key),
            nm::CHORD | nm::STRUM => self.chord.key_up(key),
            _ => self.voice_off(key, id),
        }
    }

    /// Plays what the running note module has due now.
    fn poll_module(&mut self) {
        match self.nmode {
            nm::ARP if self.arp.running => {
                let set = self.arp_set();
                while let Some(o) = self.arp.poll(&set) {
                    self.arp_out(o);
                }
            }
            nm::STEPS if self.steps.running => {
                let set = StepsSet::from_values(&self.values[..], self.bpm, self.sr);
                while let Some(o) = self.steps.poll(&set, &self.values[..]) {
                    self.arp_out(o);
                }
            }
            nm::ACID if self.acid_seq.running => {
                let set = AcidSet::from_values(&self.values[..], self.bpm, self.sr);
                while let Some(o) = self.acid_seq.poll(&set, &self.values[..], self.acid_bank.as_deref()) {
                    self.arp_out(o);
                }
            }
            nm::CHORD | nm::STRUM => {
                while let Some(o) = self.chord.poll() {
                    self.arp_out(o);
                }
            }
            nm::CLIPS if self.clips.running => {
                let (slot, spb) = self.clip_now();
                while let Some(o) = self.clips.poll(&self.clip_bank.clips[slot], spb) {
                    self.arp_out(o);
                }
            }
            _ => {}
        }
    }

    /// Samples until the running note module next acts.
    fn module_until_next(&self) -> Option<u32> {
        match self.nmode {
            nm::ARP => self.arp.until_next(),
            nm::STEPS => self.steps.until_next(),
            nm::ACID => self.acid_seq.until_next(),
            nm::CHORD | nm::STRUM => self.chord.until_next(),
            nm::CLIPS => {
                let (slot, spb) = self.clip_now();
                self.clips.until_next(&self.clip_bank.clips[slot], spb)
            }
            _ => None,
        }
    }

    fn module_advance(&mut self, n: u32) {
        self.arp.advance(n);
        self.steps.advance(n);
        self.acid_seq.advance(n);
        self.chord.advance(n);
        self.clips.advance(n);
    }

    fn module_clear(&mut self) {
        self.arp.clear();
        self.steps.clear();
        self.acid_seq.clear();
        self.chord.clear();
        self.clips.clear();
    }

    /// A host message for the Full engine.
    fn full_msg(&mut self, msg: &InstMsg) {
        match *msg {
            InstMsg::NoteOn { key, vel, id, tuning } => {
                let key = key & 127;
                if self.gesture_key(key, true) {
                    return;
                }
                let tuning = if tuning.is_finite() { tuning.clamp(-1200.0, 1200.0) } else { 0.0 };
                self.module_key_down(key, vel, id, tuning);
            }
            InstMsg::NoteOff { key, id } => {
                if !self.gesture_key(key & 127, false) {
                    self.module_key_up(key & 127, id)
                }
            }
            InstMsg::Control { cc, value } => match cc {
                64 => self.pedal(value >= 0.5),
                120 | 123 => {
                    self.release_all_voices();
                    self.module_clear();
                }
                _ => {}
            },
            InstMsg::Bend(_) => {}
        }
    }

    /// Bookkeeping every message gets, whatever the engine.
    fn track(&mut self, msg: &InstMsg) {
        match *msg {
            InstMsg::NoteOn { key, vel, id, tuning } => {
                self.keys[key as usize & 127] = Key { down: true, vel, id, tuning: if tuning.is_finite() { tuning } else { 0.0 } };
            }
            InstMsg::NoteOff { key, id } => {
                let k = &mut self.keys[key as usize & 127];
                if k.id == id {
                    k.down = false;
                }
            }
            InstMsg::Control { cc, value } => {
                let v = if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };
                match cc {
                    1 => self.ctl.t[0] = v,
                    2 => self.ctl.t[1] = v,
                    4 => self.ctl.t[2] = v,
                    11 => self.ctl.t[3] = v,
                    74 => self.ctl.t[4] = v,
                    120 | 123 => self.keys = [Key::default(); 128],
                    _ => {}
                }
            }
            // with MPE on the bend comes per channel (`channel_expr`): the master channel's moves everything
            InstMsg::Bend(_) if self.mpe_on() => {}
            InstMsg::Bend(v) => self.ctl.bend = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.5 },
        }
    }

    fn handle(&mut self, msg: &InstMsg) {
        let msg = match *msg {
            InstMsg::NoteOn { key, vel, id, .. } if vel <= 0.0 || !vel.is_finite() => InstMsg::NoteOff { key, id },
            m => m,
        };
        if let InstMsg::NoteOn { .. } = msg {
            // a phrase starts: the Steps lanes start over with it
            if !self.keys.iter().any(|k| k.down) {
                self.lane_beats = 0.0;
                self.lane_step = [-1; pr::N_LANES];
            }
        }
        self.track(&msg);
        if self.engine == ENGINE_CLASSIC {
            self.classic.handle(&msg);
        } else {
            self.full_msg(&msg);
        }
    }

    /// The engine row changed: start the switch.
    fn switch_engine(&mut self, to: u8) {
        if to == self.engine {
            return;
        }
        let from = self.engine;
        self.engine = to;
        self.old_engine = Some(from);
        self.old_g = 1.0;
        if from == ENGINE_CLASSIC {
            self.classic.release_all();
            // the Full engine starts from the current values at once
            self.sm.copy_from_slice(&self.values[..]);
            self.derive(0);
            self.nmode = want_nmode(&self.sm[..]);
            self.module_clear();
            let keys = self.keys;
            for (k, h) in keys.iter().enumerate() {
                if h.down {
                    self.module_key_down(k as u8, h.vel, h.id, h.tuning);
                }
            }
        } else {
            self.release_all_voices();
            self.module_stop(self.nmode);
            self.module_clear();
            let keys = self.keys;
            for (k, h) in keys.iter().enumerate() {
                if h.down {
                    self.classic.handle(&InstMsg::NoteOn { key: k as u8, vel: h.vel, id: h.id, tuning: h.tuning });
                }
            }
            self.classic.handle(&InstMsg::Bend(self.ctl.bend));
            self.classic.handle(&InstMsg::Control { cc: 1, value: self.ctl.t[0] });
        }
    }

    /// Renders the Full engine (voices, then trim, bus and width), added into `l`/`r` (at
    /// most one control step).
    fn render_full(&mut self, l: &mut [f32], r: &mut [f32], bpm: f64) {
        let n = l.len();
        debug_assert!(n <= TICK);
        let mut sl = [0f32; TICK];
        let mut sr_ = [0f32; TICK];
        let mut scratch = [0f32; 2 * TICK];
        let mut low = [0f32; TICK];
        let shared = ModeShared {
            samples: &self.samples,
            factory: self.factory,
            spectra: self.spectra,
            multi_fallback: self.multi_fallback,
            user: &self.user.tables,
            user_spectra: &self.user.spectra,
            input: self.input.get(self.seg_at..(self.seg_at + n).min(self.input_n)).unwrap_or(&[]),
        };
        for (vi, v) in self.voices.iter_mut().enumerate() {
            if v.on {
                let ext = &mut self.ext[vi * N_OSC..(vi + 1) * N_OSC];
                let phys = &mut self.phys[vi * 2..(vi + 1) * 2];
                v.render(
                    self.tables,
                    &self.hb,
                    self.sine,
                    self.sr,
                    &mut sl[..n],
                    &mut sr_[..n],
                    &mut low[..n],
                    &mut scratch,
                    ext,
                    phys,
                    &shared,
                );
            }
        }
        for i in 0..n {
            let t = self.trim.step();
            sl[i] *= t;
            sr_[i] *= t;
            low[i] *= t;
        }
        let ctx = self.ctx;
        if self.rack_on {
            self.rack.process(&mut sl[..n], &mut sr_[..n], &mut self.suite, &ctx);
        }
        let on = self.sm[pr::BUS + pr::b::ON] >= 0.5;
        self.bus.process(&mut sl[..n], &mut sr_[..n], on, bpm);
        if self.suite.busy(suite_slot::place::MAIN) {
            self.suite.process_at(suite_slot::place::MAIN, &mut sl[..n], &mut sr_[..n], &ctx);
        }
        if let Some(t) = self.low_tap.get_mut(self.seg_at..self.seg_at + n) {
            for (o, x) in t.iter_mut().zip(&low[..n]) {
                *o += *x;
            }
        }
        for i in 0..n {
            // the voice split's lows join after every effect: clean and mono
            l[i] += sl[i] + low[i];
            r[i] += sr_[i] + low[i];
        }
    }
}

impl Vertex {
    /// [`Instrument::process`] with per-note expression: `expr` sorted by offset like
    /// `events` (MPE, poly aftertouch, channel pressure; see [`mpe`]).
    pub fn process_expr(&mut self, events: &[InstEvent], expr: &[mpe::ExprEvent], l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        self.process_layers(events, expr, l, r, None, ctx);
    }

    /// [`Vertex::process_expr`] with multi-out (each pair as long as `l`).
    pub fn process_multi(
        &mut self,
        events: &[InstEvent],
        expr: &[mpe::ExprEvent],
        l: &mut [f32],
        r: &mut [f32],
        out: &mut MultiOut,
        ctx: &ProcessCtx,
    ) {
        self.process_layers(events, expr, l, r, Some(out), ctx);
    }

    /// Layer B's patch (a whole value set), built into its own engine here, off the audio
    /// thread (allocates). `None` removes Layer B.
    pub fn set_layer_b(&mut self, v: Option<&[f32]>) {
        self.layer = v.map(|v| {
            let mut b = Box::new(Vertex::new());
            b.set_values(v);
            if self.ready {
                b.prepare(self.sr, self.lb.bl.len());
            }
            b
        });
    }

    /// The audio input for the next `process` call (Input mode): another track's audio, read
    /// through the engine's sidechain routing. Up to the prepared block size; used once.
    pub fn set_input(&mut self, l: &[f32], r: &[f32]) {
        let n = l.len().min(r.len()).min(self.input.len());
        let g = crate::dsp::db_to_gain(self.values[pr::M3 + pr::m3::INPUT_GAIN]);
        for i in 0..n {
            let (a, b) = (l[i] * g, r[i] * g);
            self.input[i] = [if a.is_finite() { a } else { 0.0 }, if b.is_finite() { b } else { 0.0 }];
        }
        self.input_n = n;
    }

    /// A parameter of the engine hosted in Suite slot `slot` (0–2): its own parameter id and
    /// normalized value, as the plugin takes them. Audio thread safe.
    pub fn set_suite_param(&mut self, slot: usize, param_id: u32, normalized: f32) {
        if let Some(e) = self.suite.engine_mut(slot) {
            e.set_plugin_param(param_id, normalized);
        }
    }

    /// Layer B's engine, if any (tests, meters).
    pub fn layer_b(&self) -> Option<&Vertex> {
        self.layer.as_deref()
    }

    /// The layer levels (linear) the rows ask for.
    fn layer_gains(&self, v: &[f32]) -> [f32; 2] {
        let m = v[pr::M3 + pr::m3::MORPH] * 0.01;
        let mut g = [crate::dsp::db_to_gain(v[pr::M3 + pr::m3::LAYER_A_LEVEL]), crate::dsp::db_to_gain(v[pr::M3 + pr::m3::LAYER_B_LEVEL])];
        if v[pr::M3 + pr::m3::LAYER_MODE] as u8 == 5 {
            // morph: an equal-power crossfade between the two structures
            let x = m.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
            g[0] *= x.cos();
            g[1] *= x.sin();
        }
        g
    }

    /// The layer wrapper: Single runs the engine alone (exactly as before); the other modes
    /// route each note to Layer A (this engine), Layer B or both, morph the two patches, and
    /// mix the layers with their levels.
    fn process_layers(
        &mut self,
        events: &[InstEvent],
        expr: &[mpe::ExprEvent],
        l: &mut [f32],
        r: &mut [f32],
        out: Option<&mut MultiOut>,
        ctx: &ProcessCtx,
    ) {
        let n = l.len().min(r.len()).min(self.lb.bl.len());
        let mode = self.values[pr::M3 + pr::m3::LAYER_MODE] as u8;
        if let Some(t) = self.low_tap.get_mut(..n) {
            t.fill(0.0);
        }
        if mode == 0 || self.layer.is_none() || !self.ready || n == 0 {
            self.morphing = false;
            self.render_layer(events, expr, l, r, ctx);
            if let Some(o) = out {
                let lo = &self.low_tap[..n.min(self.low_tap.len())];
                for (k, x) in lo.iter().enumerate().take(o.a.0.len().min(n)) {
                    o.low.0[k] = *x;
                    o.low.1[k] = *x;
                }
                o.a.0[..n].copy_from_slice(&l[..n]);
                o.a.1[..n].copy_from_slice(&r[..n]);
                o.b.0[..n].fill(0.0);
                o.b.1[..n].fill(0.0);
            }
            return;
        }
        let mut b = self.layer.take().expect("layer");
        // morph targets (both layers interpolate toward each other's patch)
        let morph = mode == 5;
        let mut same = true;
        if morph {
            let m = (self.values[pr::M3 + pr::m3::MORPH] * 0.01).clamp(0.0, 1.0);
            for i in 0..COUNT {
                let (av, bv) = (self.values[i], b.values[i]);
                if self.stepped[i] && av != bv {
                    same = false;
                }
                self.morph_t[i] = morph_row(av, bv, m, self.logrow[i], self.stepped[i], av);
                b.morph_t[i] = morph_row(av, bv, m, self.logrow[i], self.stepped[i], bv);
            }
            // rows the wrapper owns stay A's
            for k in 0..pr::m3::LEN {
                b.morph_t[pr::M3 + k] = b.values[pr::M3 + k];
            }
            b.morph_t[pr::M3 + pr::m3::LAYER_MODE] = 0.0;
        }
        self.morphing = morph;
        b.morphing = morph;
        // route the notes
        let feed = mode == 2 && self.values[pr::M3 + pr::m3::NOTE_FEED] >= 0.5 && want_nmode(&self.values[..]) != nm::DIRECT;
        let run_b = !(morph && same);
        self.lb.ev_a.clear();
        self.lb.ev_b.clear();
        for e in events {
            let mask = match e.msg {
                InstMsg::NoteOn { key, vel, id, .. } if vel > 0.0 && vel.is_finite() => {
                    let m = layer_mask(mode, &self.values[..], key, vel, id);
                    self.key_mask[key as usize & 127] |= m;
                    m
                }
                InstMsg::NoteOn { key, .. } | InstMsg::NoteOff { key, .. } => {
                    let m = self.key_mask[key as usize & 127];
                    self.key_mask[key as usize & 127] = 0;
                    if m == 0 {
                        3
                    } else {
                        m
                    }
                }
                _ => 3,
            };
            let note = matches!(e.msg, InstMsg::NoteOn { .. } | InstMsg::NoteOff { .. });
            if mask & 1 != 0 || morph {
                self.lb.ev_a.push(*e);
            }
            if run_b && (mask & 2 != 0 || morph) && !(feed && note) {
                self.lb.ev_b.push(*e);
            }
        }
        if run_b && self.input_n > 0 {
            let m = self.input_n.min(b.input.len());
            b.input[..m].copy_from_slice(&self.input[..m]);
            b.input_n = m;
        }
        let ev_a = std::mem::take(&mut self.lb.ev_a);
        self.render_layer(&ev_a, expr, &mut l[..n], &mut r[..n], ctx);
        self.lb.ev_a = ev_a;
        let mut ev_b = std::mem::take(&mut self.lb.ev_b);
        if feed {
            ev_b.extend(self.note_out().iter().filter(|e| matches!(e.msg, InstMsg::NoteOn { .. } | InstMsg::NoteOff { .. })).copied());
            // a stable insertion sort: no allocation, and notes at one offset keep their order
            // (a slide is a note-on before the last note's off)
            for i in 1..ev_b.len() {
                let mut j = i;
                while j > 0 && ev_b[j - 1].offset > ev_b[j].offset {
                    ev_b.swap(j - 1, j);
                    j -= 1;
                }
            }
        }
        let (bl, br) = (&mut self.lb.bl[..n], &mut self.lb.br[..n]);
        if run_b {
            // B keeps its own low tap; add it to A's
            b.low_tap.iter_mut().for_each(|x| *x = 0.0);
            b.render_layer(&ev_b, expr, bl, br, ctx);
            for (o, x) in self.low_tap[..n].iter_mut().zip(b.low_tap.iter()) {
                *o += *x;
            }
        } else {
            bl.fill(0.0);
            br.fill(0.0);
        }
        self.lb.ev_b = ev_b;
        self.layer = Some(b);
        // mix with the layer levels (ramped over the block); a morph between two patches of
        // one structure plays on Layer A alone, at Layer A's level
        let mut want = self.layer_gains(&self.values[..]);
        if !run_b {
            want = [crate::dsp::db_to_gain(self.values[pr::M3 + pr::m3::LAYER_A_LEVEL]), 0.0];
        }
        let g0 = self.lgain;
        let inv = 1.0 / n as f32;
        let (bl, br) = (&self.lb.bl[..n], &self.lb.br[..n]);
        let mut out = out;
        for i in 0..n {
            let t = (i + 1) as f32 * inv;
            let ga = g0[0] + (want[0] - g0[0]) * t;
            let gb = g0[1] + (want[1] - g0[1]) * t;
            let (al, ar, bl_, br_) = (l[i] * ga, r[i] * ga, bl[i] * gb, br[i] * gb);
            if let Some(o) = out.as_mut() {
                o.a.0[i] = al;
                o.a.1[i] = ar;
                o.b.0[i] = bl_;
                o.b.1[i] = br_;
                o.low.0[i] = self.low_tap[i];
                o.low.1[i] = self.low_tap[i];
            }
            l[i] = al + bl_;
            r[i] = ar + br_;
        }
        self.lgain = want;
        if self.lguard.process(&mut l[..n], &mut r[..n]) == kit::GuardResult::Fault {
            if let Some(b) = self.layer.as_mut() {
                b.release_all_voices();
            }
        }
    }

    fn render_layer(&mut self, events: &[InstEvent], expr: &[mpe::ExprEvent], l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        let _nd = NoDenormals::new();
        l.fill(0.0);
        r.fill(0.0);
        self.note_n = 0;
        if !self.ready {
            return;
        }
        self.ctx = *ctx;
        self.update_tuning();
        let n = l.len().min(r.len());
        self.bpm = if ctx.bpm.is_finite() && ctx.bpm > 0.0 { ctx.bpm } else { 120.0 };
        let bpm = self.bpm;
        let want = if self.values[pr::GLOBAL + pr::g::ENGINE] >= 0.5 { ENGINE_CLASSIC } else { ENGINE_FULL };
        if want != self.engine {
            self.switch_engine(want);
        }
        // Classic alone: exactly as the built-in synth is driven
        if self.engine == ENGINE_CLASSIC && self.old_engine.is_none() {
            for e in events {
                let msg = match e.msg {
                    InstMsg::NoteOn { key, id, vel, .. } if vel <= 0.0 || !vel.is_finite() => InstMsg::NoteOff { key, id },
                    m => m,
                };
                self.track(&msg);
                if matches!(msg, InstMsg::NoteOn { .. } | InstMsg::NoteOff { .. }) {
                    self.note_at = e.offset;
                    self.note_out_push(msg);
                }
            }
            self.classic.process(events, &mut l[..n], &mut r[..n], bpm);
            // the control clock keeps time, so a switch back lands on the grid
            let t0 = self.clock;
            self.clock += n as u64;
            let ticks = (self.clock / TICK as u64) - (t0 / TICK as u64);
            if ticks > 0 {
                self.smooth(ticks as usize * TICK);
            }
            for v in self.voices.iter_mut() {
                v.last = self.clock;
            }
            if self.guard.process(&mut l[..n], &mut r[..n]) == kit::GuardResult::Fault {
                self.classic.silence();
            }
            self.input_n = 0;
            return;
        }
        let mode_want = want_nmode(&self.values[..]);
        let mut at = 0;
        let mut k = 0;
        let mut kx = 0;
        while at < n {
            self.note_at = at as u32;
            self.seg_at = at;
            while k < events.len() && (events[k].offset as usize) <= at {
                let m = events[k].msg;
                self.handle(&m);
                k += 1;
            }
            while kx < expr.len() && (expr[kx].offset as usize) <= at {
                let e = expr[kx];
                self.apply_expr(&e);
                kx += 1;
            }
            if self.clock.is_multiple_of(TICK as u64) {
                self.tick(TICK);
                if self.engine == ENGINE_FULL && mode_want != self.nmode {
                    self.nmode_switch(mode_want);
                }
            }
            if self.engine == ENGINE_FULL {
                self.poll_module();
            }
            let to_tick = TICK - (self.clock as usize % TICK);
            let mut end = (at + to_tick).min(n);
            if let Some(e) = events.get(k) {
                end = end.min((e.offset as usize).max(at + 1));
            }
            if let Some(e) = expr.get(kx) {
                end = end.min((e.offset as usize).max(at + 1));
            }
            if self.engine == ENGINE_FULL {
                if let Some(u) = self.module_until_next() {
                    end = end.min(at + u as usize);
                }
            }
            let m = end - at;
            match self.old_engine {
                None => self.render_full(&mut l[at..end], &mut r[at..end], bpm),
                Some(old) => {
                    let step = 1.0 / (ENGINE_FADE_S * self.sr);
                    let mut ol = [0f32; TICK];
                    let mut or = [0f32; TICK];
                    if old == ENGINE_CLASSIC {
                        self.classic.render(&mut ol[..m], &mut or[..m], bpm);
                        self.render_full(&mut l[at..end], &mut r[at..end], bpm);
                    } else {
                        self.render_full(&mut ol[..m], &mut or[..m], bpm);
                        self.classic.render(&mut l[at..end], &mut r[at..end], bpm);
                    }
                    let mut g = self.old_g;
                    for i in 0..m {
                        g = (g - step).max(0.0);
                        l[at + i] += ol[i] * g;
                        r[at + i] += or[i] * g;
                    }
                    self.old_g = g;
                    if g == 0.0 {
                        self.old_engine = None;
                        if old == ENGINE_CLASSIC {
                            self.classic.silence();
                        } else {
                            for v in self.voices.iter_mut() {
                                v.on = false;
                            }
                            self.bus.reset();
                            self.rack.reset();
                        }
                    }
                }
            }
            self.module_advance(m as u32);
            self.clock += m as u64;
            at = end;
        }
        // offsets are < len by contract; anything past it still counts
        self.note_at = n.saturating_sub(1) as u32;
        while kx < expr.len() {
            let e = expr[kx];
            self.apply_expr(&e);
            kx += 1;
        }
        while k < events.len() {
            let m = events[k].msg;
            self.handle(&m);
            k += 1;
        }
        self.publish_rings();
        self.input_n = 0;
        if self.guard.process(&mut l[..n], &mut r[..n]) == kit::GuardResult::Fault {
            for v in self.voices.iter_mut() {
                v.on = false;
            }
            self.bus.reset();
            self.rack.reset();
            self.classic.silence();
        }
    }
}

impl Instrument for Vertex {
    fn rt_parallel_main_only(&self) -> bool {
        true
    }

    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        self.sr = sample_rate.clamp(8_000.0, 384_000.0);
        self.tables = factory();
        self.sine = sine_table();
        self.voices = vec![Voice::default(); MAX_VOICES + FADE_VOICES];
        let nv = MAX_VOICES + FADE_VOICES;
        self.ext = vec![ModeState::default(); nv * N_OSC];
        self.phys = (0..nv * 2).map(|_| crate::resonator::ResVoice::new(self.sr)).collect();
        self.factory = modes::factory_samples();
        self.spectra = modes::table_spectra(self.tables);
        self.multi_fallback = Some(modes::factory_multi());
        self.sm.copy_from_slice(&self.values[..]);
        for i in 0..N_SLOTS {
            let b = pr::slot(i);
            let p = &self.sm;
            self.route_key[i] = (p[b + pr::m::SRC] as u8, p[b + pr::m::AUX] as u8, p[b + pr::m::DST] as u16, p[b + pr::m::POL] as u8);
            self.route_amt[i] = p[b + pr::m::AMT] * 0.01;
        }
        self.clock = 0;
        let phases: [f32; N_LFO] = std::array::from_fn(|i| self.sm[pr::lfo(i) + pr::l::PHASE] / 360.0);
        self.glfo = std::array::from_fn(|i| {
            let mut l = Lfo::new(0x5EED_0000 ^ i as u32);
            l.reset(phases[i]);
            l
        });
        self.ctl = Ctl { bend: 0.5, ..Ctl::default() };
        self.derive(0);
        self.bus.prepare(self.sr, TICK, &self.sm[..]);
        self.rack.prepare(self.sr);
        self.rack_on = false;
        self.suite.prepare(self.sr);
        self.bus.set(&self.sm[..], &BusMods::default(), 1);
        self.trim = Ramp { v: crate::dsp::db_to_gain(self.sm[pr::GLOBAL + pr::g::TRIM]), d: 0.0 };
        self.classic.prepare(self.sr);
        self.engine = if self.sm[pr::GLOBAL + pr::g::ENGINE] >= 0.5 { ENGINE_CLASSIC } else { ENGINE_FULL };
        self.old_engine = None;
        self.arp = Arp::default();
        self.acid_seq = AcidSeq::default();
        self.steps = StepSeq::default();
        self.chord = ChordPlayer::default();
        self.clips = ClipPlayer::default();
        self.nmode = want_nmode(&self.sm[..]);
        self.sweep = 0.0;
        self.keys = [Key::default(); 128];
        self.nstack = 0;
        self.last_pitch = None;
        self.tune_from = (u8::MAX, 0, 0);
        self.update_tuning();
        let mb = max_block.max(1);
        self.low_tap = vec![0.0; mb];
        self.input = vec![[0.0; 2]; mb];
        self.input_n = 0;
        self.lb = LayerBufs {
            ev_a: Vec::with_capacity(MAX_INST_EVENTS),
            ev_b: Vec::with_capacity(2 * MAX_INST_EVENTS),
            bl: vec![0.0; mb],
            br: vec![0.0; mb],
        };
        self.key_mask = [0; 128];
        self.morphing = false;
        self.lgain = self.layer_gains(&self.values[..]);
        self.lguard = Guard::default();
        if let Some(b) = self.layer.as_mut() {
            b.prepare(sample_rate, max_block);
        }
        self.ready = true;
    }

    fn process(&mut self, events: &[InstEvent], l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        let (q, n) = (self.expr_q, self.nexpr);
        self.nexpr = 0;
        self.process_expr(events, &q[..n], l, r, ctx);
    }

    /// The insert the channel listens to: what an oscillator in Input mode plays.
    fn set_audio_in(&mut self, l: &[f32], r: &[f32]) {
        self.set_input(l, r);
    }

    fn note_channel(&mut self, id: i32, ch: u8) {
        self.chan_of[self.chan_at] = (id, ch & 15);
        self.chan_at = (self.chan_at + 1) % self.chan_of.len();
    }

    /// MPE: a member channel's pressure, timbre and bend go to the notes held on it (bend scaled
    /// by MPE bend range); the master channel's bend moves every note and its pressure is the
    /// Aftertouch. With MPE off, channel pressure is the Aftertouch.
    fn channel_expr(&mut self, ch: u8, kind: u8, value: f32) {
        let v = if value.is_finite() { value } else { 0.0 };
        let all = |k| mpe::ExprEvent { offset: 0, id: mpe::ALL_NOTES, kind: k, value: v };
        if !self.mpe_on() {
            if kind == 0 {
                self.queue_expr(all(mpe::ExprKind::Pressure));
            }
            return;
        }
        let m3 = |k: usize| self.values[pr::M3 + k];
        let upper = m3(pr::m3::MPE_ZONE) >= 0.5;
        let members = m3(pr::m3::MPE_CHANNELS).round().clamp(1.0, 15.0) as u8;
        let master = if upper { 15 } else { 0 };
        let member = if upper { ch < 15 && ch >= 15 - members } else { ch >= 1 && ch <= members };
        if ch == master {
            match kind {
                0 => self.queue_expr(all(mpe::ExprKind::Pressure)),
                2 => self.ctl.bend = (0.5 + 0.5 * v).clamp(0.0, 1.0),
                _ => {}
            }
            return;
        }
        if !member {
            return;
        }
        let k = match kind {
            0 => mpe::ExprKind::Pressure,
            1 => mpe::ExprKind::Timbre,
            _ => mpe::ExprKind::Bend,
        };
        for i in 0..self.chan_of.len() {
            let (id, c) = self.chan_of[i];
            if c == ch && id != 0 {
                self.queue_expr(mpe::ExprEvent { offset: 0, id, kind: k, value: v });
            }
        }
    }

    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        Vertex::swap_data(self, data)
    }

    fn set_plugin_param(&mut self, param_id: u32, normalized: f32) {
        if param_id >= CLASSIC_PARAM_BASE {
            self.classic.set_param((param_id - CLASSIC_PARAM_BASE) as usize, normalized);
            return;
        }
        let i = param_id as usize;
        if let Some(d) = self.defs.get(i) {
            self.values[i] = kit::sanitize_one(d, kit::from_normalized(d, normalized));
        }
    }
}
