//! What Chop plays: one recording and everything worked out about it off the audio thread
//! (slices, pitch marks, onsets, key, a pre-rendered stretch), delivered whole through
//! [`super::Chop::swap_data`] as a boxed [`ChopData`].

use std::sync::Arc;

use super::multi::MultiInfo;
use super::parts::{BuiltPart, Parts};
use crate::keys::KeysBank;
use crate::model::SamplerState;
use crate::rt::{ChanRt, KeysKnobs, SmpRt};
use crate::sources::Audio;
use crate::synth::VoiceKind;

/// Most slices one Chop holds (keys from the base key up).
pub const MAX_SLICES: usize = 128;

/// One slice and its own settings (the Slice table). Positions are frames of the recording.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliceDef {
    pub start: usize,
    pub end: usize,
    pub gain_db: f32,
    /// −1..1, added to the channel pan.
    pub pan: f32,
    /// Semitones, added to the Pitch knob.
    pub pitch: f32,
    /// Semitones, added to the Formant knob.
    pub formant: f32,
    /// Playback speed factor (Tape: pitch and time together).
    pub speed: f32,
    pub reverse: bool,
    /// Start offset inside the slice, 0..1.
    pub offset: f32,
    /// Delay before it sounds, ms.
    pub delay_ms: f32,
    /// Own attack / release (ms), or below 0 for the knobs.
    pub attack_ms: f32,
    pub release_ms: f32,
    /// Own low-pass cutoff (Hz), or 0 for none.
    pub cutoff: f32,
    /// Choke group 1..16 (0 none): a slice of a group silences the others of it.
    pub choke: u8,
    /// One-way: this slice is silenced when a slice of choke group `cut_by` starts.
    pub cut_by: u8,
    /// Detected note (MIDI, fractional), NaN when it has none.
    pub note: f32,
    /// The last syllable before a pause (Vocal mode's Throw "word ends").
    pub word_end: bool,
}

impl SliceDef {
    pub fn new(start: usize, end: usize) -> Self {
        SliceDef {
            start,
            end,
            gain_db: 0.0,
            pan: 0.0,
            pitch: 0.0,
            formant: 0.0,
            speed: 1.0,
            reverse: false,
            offset: 0.0,
            delay_ms: 0.0,
            attack_ms: -1.0,
            release_ms: -1.0,
            cutoff: 0.0,
            choke: 0,
            cut_by: 0,
            note: f32::NAN,
            word_end: false,
        }
    }
}

/// A pitch-keeping stretch of the loop rendered off the thread (Tonal / Studio).
pub struct Variant {
    /// The tempo and transposition it was rendered for.
    pub bpm: f64,
    pub semis: f32,
    pub studio: bool,
    /// The stretched loop: exactly one loop at `bpm`.
    pub audio: Arc<Audio>,
}

/// The existing sampler, hosted: the channel as the engine resolves it (Classic plays index 0,
/// an old slice channel's slices play index 1).
pub struct Hosted {
    pub chans: Vec<ChanRt>,
    /// The resolved settings as saved, before Chop's face offsets.
    pub base: SmpRt,
    /// The data came from an old slice channel: Slice mode plays its slices through the
    /// existing engine, bit-identically, until a slice is edited.
    pub compat_slices: bool,
}

/// Everything about the recording, built off the audio thread.
pub struct ChopData {
    pub audio: Option<Arc<Audio>>,
    pub slices: Vec<SliceDef>,
    /// The key that plays slice 0 (the next keys play the next slices).
    pub base_key: u8,
    /// The recording's own note (MIDI), for Classic and chromatic play.
    pub root: u8,
    /// Detected key (pitch class 0..11) of the recording, if any.
    pub key: Option<u8>,
    /// PSOLA analysis marks (frames, increasing): one per pitch period in voiced parts.
    pub marks: Vec<f64>,
    /// Hits (frames, increasing, the first at 0) for Loop's Beats stretch.
    pub onsets: Vec<usize>,
    /// The recording's length in beats as a loop (0 = unknown: read at 120 BPM).
    pub loop_beats: f64,
    pub variant: Option<Variant>,
    pub hosted: Option<Hosted>,
    /// Multi mode's zone map, when the channel has one: `hosted` then plays the map through the
    /// engine's multisample voice ([`super::multi`]).
    pub multi: Option<MultiInfo>,
    /// Multi's parts: their settings, and each part's map facts (`hosted.chans[i]` plays part
    /// `i`); empty `part_info` for a single map (part 1 is `multi`).
    pub parts: Parts,
    pub part_info: Vec<MultiInfo>,
}

impl Default for ChopData {
    fn default() -> Self {
        ChopData {
            audio: None,
            slices: Vec::new(),
            base_key: 36,
            root: 60,
            key: None,
            marks: Vec::new(),
            onsets: Vec::new(),
            loop_beats: 0.0,
            variant: None,
            hosted: None,
            multi: None,
            parts: Parts::default(),
            part_info: Vec::new(),
        }
    }
}

/// A hosted channel resolved the way the engine's graph resolves a sampler channel.
pub fn hosted_chan(id: crate::model::Id, audio: Option<Arc<Audio>>, smp: SmpRt, slices: Option<Arc<[f32]>>, root: u8) -> ChanRt {
    ChanRt {
        id,
        kind: VoiceKind::Sample,
        sample: audio,
        smp,
        slices,
        keys: None,
        keys_release: -1.0,
        keys_sw: None,
        keys_auto: None,
        keys_dynamics: 1.0,
        keys_knobs: KeysKnobs::from_state(&crate::model::KeysState::default()),
        keys_strings: &[],
        mb_ring: 0.0,
        mb_brightness: 0.0,
        mb_body: 0.0,
        mb_mechanical: 0.0,
        mb_spread: 0.0,
        mb_release: 0.0,
        res: crate::resonator::Params::default(),
        root,
        gain: 1.0,
        pan: 0.0,
        gain0: 1.0,
        pan0: 0.0,
        on: true,
        insert: None,
        heard: None,
        midi_out: None,
        home: 0,
        func: crate::model::ChanFunc::default(),
        frozen: false,
        owner: None,
        own: (1.0, 0.0),
        rack: vec![],
        outs: [None; crate::processor::MAX_AUX_OUTS],
    }
}

impl ChopData {
    /// A recording with no slices yet (Classic plays it through the existing sampler with
    /// default settings).
    pub fn from_audio(audio: Arc<Audio>) -> Self {
        Self::from_sampler(audio, &SamplerState::default(), &[], 60, None)
    }

    /// An existing sampler channel opened in Chop: its settings (`SamplerState`, the file's
    /// peak for "normalise"), its old slice points (fractions, the first at 0) and root.
    pub fn from_sampler(audio: Arc<Audio>, s: &SamplerState, slices: &[f32], root: u8, peak_db: Option<f32>) -> Self {
        let smp = SmpRt::new(s, peak_db);
        let mut chans = vec![hosted_chan(1, Some(audio.clone()), smp, None, root)];
        let compat = !slices.is_empty();
        if compat {
            chans.push(hosted_chan(2, Some(audio.clone()), smp, Some(Arc::<[f32]>::from(slices)), root));
        }
        let frames = audio.frames;
        let defs: Vec<SliceDef> = slices
            .iter()
            .enumerate()
            .map(|(i, &s)| {
                let e = slices.get(i + 1).copied().unwrap_or(1.0);
                SliceDef::new((s.clamp(0.0, 1.0) * frames as f32) as usize, (e.clamp(0.0, 1.0) * frames as f32) as usize)
            })
            .collect();
        ChopData {
            audio: Some(audio),
            slices: defs,
            base_key: root,
            root,
            hosted: Some(Hosted { chans, base: smp, compat_slices: compat }),
            ..ChopData::default()
        }
    }

    /// A Multi map (built by [`super::multi::build`]) played through the hosted multisample
    /// voice; `audio` is the channel's own recording (what Classic would play), kept for the
    /// other modes.
    pub fn from_multi(audio: Option<Arc<Audio>>, bank: KeysBank, info: MultiInfo) -> Self {
        let smp = SmpRt::new(&SamplerState::default(), None);
        let mut ch = hosted_chan(1, None, smp, None, 60);
        ch.kind = VoiceKind::Keys;
        ch.keys = Some(Arc::new(bank));
        ch.keys_knobs = KeysKnobs { attack: 0.0, tone: 1.0, width: 1.0, tune: 1.0, noise: 1.0, interp: crate::keys_chop::Q_QUALITY };
        ChopData {
            audio,
            hosted: Some(Hosted { chans: vec![ch], base: smp, compat_slices: false }),
            multi: Some(info),
            ..ChopData::default()
        }
    }

    /// Multi with parts ([`super::parts::build`]): each part plays through its own hosted
    /// multisample channel (`chans[i]` is part `i`, empty for a part without zones), mixed
    /// into Chop's output at the part's level and pan.
    pub fn from_parts(audio: Option<Arc<Audio>>, built: Vec<BuiltPart>, parts: Parts) -> Self {
        let smp = SmpRt::new(&SamplerState::default(), None);
        let mut chans = Vec::with_capacity(built.len());
        let mut part_info = Vec::with_capacity(built.len());
        let mut zones = 0;
        for (i, b) in built.into_iter().enumerate() {
            let mut ch = hosted_chan(i as crate::model::Id + 1, None, smp, None, 60);
            ch.kind = VoiceKind::Keys;
            ch.keys_knobs = KeysKnobs { attack: 0.0, tone: 1.0, width: 1.0, tune: 1.0, noise: 1.0, interp: crate::keys_chop::Q_QUALITY };
            let p = parts.p.get(i).copied().unwrap_or_default();
            ch.gain = parts.target_gain(i);
            ch.gain0 = ch.gain;
            ch.pan = p.pan;
            ch.pan0 = p.pan;
            let info = match b {
                Some((bank, info)) => {
                    ch.keys = Some(Arc::new(bank));
                    info
                }
                None => MultiInfo::default(),
            };
            zones += info.zones;
            chans.push(ch);
            part_info.push(info);
        }
        let first = part_info.first().copied().unwrap_or_default();
        ChopData {
            audio,
            hosted: Some(Hosted { chans, base: smp, compat_slices: false }),
            multi: Some(MultiInfo { zones, ..first }),
            parts,
            part_info,
            ..ChopData::default()
        }
    }

    /// Checks before the swap: finite audio no louder than +24 dBFS, slices inside the file,
    /// marks and onsets in order. A refused set never reaches the audio thread.
    pub fn check(&self) -> Result<(), String> {
        let Some(a) = &self.audio else { return Ok(()) };
        let lim = 15.85f32; // +24 dBFS
        if a.data.len() < (a.frames + wave_audio_file::PAD_LEAD) * 2 || a.sr == 0 {
            return Err("audio buffer is shorter than its frame count".into());
        }
        if a.data.iter().any(|x| !x.is_finite() || x.abs() > lim) {
            return Err("audio has non-finite samples or peaks over +24 dBFS".into());
        }
        if self.slices.len() > MAX_SLICES {
            return Err(format!("{} slices (most {MAX_SLICES})", self.slices.len()));
        }
        for (i, s) in self.slices.iter().enumerate() {
            let fin = [s.gain_db, s.pan, s.pitch, s.formant, s.speed, s.offset, s.delay_ms, s.attack_ms, s.release_ms, s.cutoff];
            if s.start >= s.end || s.end > a.frames || fin.iter().any(|x| !x.is_finite()) || s.speed <= 0.0 {
                return Err(format!("slice {i} is empty, outside the file or has a bad value"));
            }
        }
        if self.marks.windows(2).any(|w| !(w[1] > w[0])) || self.marks.iter().any(|m| !m.is_finite()) {
            return Err("pitch marks out of order".into());
        }
        if self.onsets.windows(2).any(|w| w[1] <= w[0]) || self.onsets.last().is_some_and(|&o| o >= a.frames) {
            return Err("onsets out of order or outside the file".into());
        }
        if !self.loop_beats.is_finite() || self.loop_beats < 0.0 {
            return Err("bad loop length".into());
        }
        if let Some(v) = &self.variant {
            if v.audio.data.iter().any(|x| !x.is_finite()) || !v.bpm.is_finite() || v.bpm <= 0.0 {
                return Err("bad stretch variant".into());
            }
        }
        Ok(())
    }

    /// The loop's length in beats: `row` when set, else the data's, else the recording at 120.
    pub fn beats(&self, row: f32) -> f64 {
        if row > 0.0 {
            return row as f64;
        }
        if self.loop_beats > 0.0 {
            return self.loop_beats;
        }
        match &self.audio {
            Some(a) => (a.frames as f64 / a.sr.max(1) as f64 * 2.0).max(0.25),
            None => 4.0,
        }
    }
}
