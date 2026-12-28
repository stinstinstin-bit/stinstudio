#![recursion_limit = "256"]
//! `wave-engine` — everything StinStudio does with sound, independent of any window or device.

pub mod audio_midi;
pub mod automix;
pub mod autovocal;
pub mod catalog;
pub mod chanfunc;
pub mod chord_coach;
pub mod chord_loops;
pub mod chords;
mod clipmix;
pub mod comp;
pub mod content;
pub mod demo;
pub mod dig;
pub mod drum_notes;
pub mod factory;
pub mod feel;
pub mod harmonize;
pub mod live_shift;
pub mod look;
pub mod melody;
pub mod midi;
pub mod model;
pub mod music;
pub mod musicbox;
pub mod musicxml;
pub mod nebula;
pub mod notation;
pub mod note_track;
pub mod ops;
pub mod part;
pub mod pitch;
pub mod plug;
pub mod poly;
pub mod pool;
pub mod processor;
pub mod project_key;
pub mod rack;
pub mod reference;
pub mod resonator;
pub mod rider;
pub mod routing;
pub mod sample_info;
pub mod singer;
pub mod structure;
pub mod styles;
pub mod take_kind;
pub mod take_rate;
pub mod transform;
pub mod voice_fit;

pub use model::*;
pub use ops::{Dirty, Op, OpError};
pub use processor::{
    BandParams, FxData, InstEvent, InstMsg, Instrument, ParamBlock, ProcessCtx, Processor, Sidechain, MAX_INST_EVENTS, MAX_PARAMS,
};
pub mod analysis;
pub mod denoise;
pub mod dsp;
pub mod engine;
pub mod errors;
pub mod keys;
pub mod keys_chop;
pub mod masking;
pub mod mastering;
pub mod midi_file;
pub mod pitch_api;
mod project_zip;
pub use project_zip::{extract as extract_project_zip, PROJECT_EXTENSIONS};
pub mod relink;
pub mod rt;
pub mod sfz;
pub mod slices;
pub mod sources;
pub mod synth;
pub mod telemetry;
pub mod tune_edit;
pub mod tune_render;
pub mod vocal;

pub use engine::{
    consolidate_clips, consolidated_track, decay_hold_s, pattern_project, unfreeze_ops, AppliedCleanup, AuditionMix, AuditionRequest,
    AuditionSpan, AutoSample, ChopExport, ChopImport, CleanupTarget, ClipSample, Engine, EngineError, InPlace, KitReady, MadeUnique,
    NoPlugins, PlacedStems, PluginFactory, PreviewWave, Relink, RelinkSearch, Relinked, RenderProgress, RenderTail, SlotBounce,
    SoundAudition, SoundFallback, SoundMode, SoundPlayed, StateDto, StemFile, StemRegion, TailReport, TransportDto, AUTO_TAIL_MAX_S,
    DECAY_FLOOR, DECLICK_S, IN_PLACE_MAX_TAIL_S, PREVIEW_WAVE_PAIRS, REC_INPUT, STEMS_MAX_S,
};
pub use rt::{Rt, SessionTrackState};
/// The audio file extensions this build decodes: one list for the library, dialogs and relink.
pub use wave_audio_file::AUDIO_EXTENSIONS;
