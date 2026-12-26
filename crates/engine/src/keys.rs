//! StinStudio Instruments: the sampled instruments behind Channel Rack channels of kind `keys`.
//!
//! Each instrument of the [`CATALOG`] is an SFZ mapping (embedded in the program, see
//! `crates/engine/instruments`) over the recordings of a library kit: the grand piano ships
//! inside the app, the others are downloaded on demand. [`KeysBank::load`] parses the
//! mapping ([`crate::sfz`]), decodes the recordings on a few threads and keeps them as 16-bit
//! PCM (half the memory of `f32`; the recordings' own noise is far above 16-bit's).
//!
//! A note picks every region its key, velocity, round robin and keyswitch select (layers
//! crossfaded by velocity sound together), resampled to the key with cubic interpolation;
//! release regions sound when the key (or the pedal) lets it go. Banks are built off the
//! audio thread and shared as an `Arc`; voices live in [`crate::synth::VoicePool`] and only
//! read the bank.

use std::path::Path;
use std::sync::Arc;

use crate::keys_chop::{FlexRun, LoopRun, ZFlex, ZLoop};
use crate::sfz::{self, CcMod, Eg, LoopMode, ModEg, NoteMod, Target, Trigger};
use crate::sources::Audio;

/// Instrument a Keys channel plays when its project does not say (projects made before
/// there was more than one).
pub const DEFAULT_INSTRUMENT: &str = "grand-piano";
/// Library kit of the bundled grand piano (also its folder in the app's resources).
pub const KIT_ID: &str = "salamander-piano";
/// Recordings are cut to this length (with a fade): the longest a note can ring. Samples a
/// region loops are left whole.
pub const MAX_SECONDS: f64 = 9.0;
const FADE_SECONDS: f64 = 1.5;

/// Release override, ms (min, max); `None` in the project = the instrument's own.
pub const RELEASE_MS: (f32, f32) = (40.0, 3000.0);
pub const DYNAMICS: (f32, f32, f32) = (0.0, 100.0, 100.0);
/// Attack, ms (min, max, default): a fade-in added to every note (0 = as recorded). Slower
/// than the instrument's own attack only: a region's own fade is never shortened.
pub const ATTACK_MS: (f32, f32, f32) = (0.0, 2000.0, 0.0);
/// Tone, −100 (dark) .. +100 (bright): a shelf over the highs, ±[`TONE_DB`] at the ends.
pub const TONE: (f32, f32, f32) = (-100.0, 100.0, 0.0);
pub const TONE_DB: f32 = 9.0;
/// Corner of the tone shelf, Hz.
pub const TONE_HZ: f32 = 1800.0;
/// Stereo width of the recordings, % (0 = mono, 100 = as recorded, 150 = wider).
pub const WIDTH: (f32, f32, f32) = (0.0, 150.0, 100.0);
/// Fine tune, cents.
pub const TUNE: (f32, f32, f32) = (-100.0, 100.0, 0.0);
/// Level of the key-release noises (dampers, string squeaks), %.
pub const NOISE: (f32, f32, f32) = (0.0, 100.0, 100.0);

/// What kind of instrument it is (the browser groups by it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Piano,
    Electric,
    Strings,
    Guitar,
    Winds,
    Mallets,
}

/// One instrument StinStudio Instruments can play.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstrumentInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub category: Category,
    /// One line on what it is and what it suits.
    pub description: &'static str,
    /// Library kit whose files the mapping plays.
    pub kit: &'static str,
    /// Ships inside the app (no download needed).
    pub bundled: bool,
    /// Credit owed under the recordings' licence (shown in the window and in the notices).
    pub credit: &'static str,
    pub license: &'static str,
    /// Playable range, MIDI keys (for the keyboard's shading).
    pub range: (u8, u8),
    /// The articulation chosen by note length when the channel picks none (strings).
    pub auto: Option<AutoArticulation>,
    /// The recordings are stereo (Width widens or narrows them; a mono recording has no image).
    pub stereo: bool,
    /// A fretted instrument's open strings, low to high (MIDI keys); empty for the rest. Each
    /// note is played on one of them, and a new note on a string stops the one it was ringing
    /// (see [`pick_string`]).
    pub strings: &'static [u8],
    #[serde(skip)]
    pub sfz: &'static str,
}

/// Auto articulation, as in modern string libraries: a note shorter than `seconds` plays the
/// `short` keyswitch's articulation (spiccato), a longer one the `long` one (arco). A live note,
/// whose length is not known when it starts, plays `long`.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct AutoArticulation {
    pub short: u8,
    pub long: u8,
    pub seconds: f32,
}

/// Strings: spiccato (D#1) under 0.13 s (a sixteenth at about 115 BPM), sustain / arco (C1) above.
const STRINGS_AUTO: Option<AutoArticulation> = Some(AutoArticulation { short: 27, long: 24, seconds: 0.13 });

/// Guitars: a note shorter than 0.15 s (a sixteenth at 100 BPM) plays the staccato
/// recordings (C#2), a longer one the sustained pick (C2).
const GUITAR_AUTO: Option<AutoArticulation> = Some(AutoArticulation { short: 37, long: 36, seconds: 0.15 });
/// The flute: staccato (D1) under 0.13 s, sustain (C1) above.
const FLUTE_AUTO: Option<AutoArticulation> = Some(AutoArticulation { short: 26, long: 24, seconds: 0.13 });
/// A guitar in standard tuning: E2 A2 D3 G3 B3 E4.
const GUITAR_STRINGS: &[u8] = &[40, 45, 50, 55, 59, 64];
/// The highest fret a note is placed on.
pub const FRETS: u8 = 22;

/// Every instrument, in the order the browser lists them.
pub const CATALOG: &[InstrumentInfo] = &[
    InstrumentInfo {
        id: "grand-piano",
        name: "Grand Piano",
        category: Category::Piano,
        description: "Yamaha C5 concert grand: four dynamic layers, key-release noises",
        kit: KIT_ID,
        bundled: true,
        credit: "Salamander Grand Piano V3 by Alexander Holm",
        license: "CC-BY-3.0",
        range: (21, 108),
        auto: None,
        stereo: true,
        strings: &[],
        sfz: include_str!("../instruments/grand-piano.sfz"),
    },
    InstrumentInfo {
        id: "upright-piano",
        name: "Upright Piano",
        category: Category::Piano,
        description: "Intimate upright with felt and wood: three dynamics, two round robins",
        kit: "upright-piano",
        bundled: false,
        credit: "VSCO 2 Community Edition by Versilian Studios",
        license: "CC0-1.0",
        range: (21, 108),
        auto: None,
        stereo: true,
        strings: &[],
        sfz: include_str!("../instruments/upright-piano.sfz"),
    },
    InstrumentInfo {
        id: "wurlitzer",
        name: "Wurlitzer EP200",
        category: Category::Electric,
        description: "Reedy, barking electric piano of soul and pop records",
        kit: "e-pianos",
        bundled: false,
        credit: "Wurlitzer EP200 by Greg Sullivan (SFZ mapping by kinwie)",
        license: "CC-BY-3.0",
        range: (33, 96),
        auto: None,
        stereo: false,
        strings: &[],
        sfz: include_str!("../instruments/wurlitzer.sfz"),
    },
    InstrumentInfo {
        id: "cp80",
        name: "Electric Grand CP80",
        category: Category::Electric,
        description: "Yamaha's stringed electric grand: bright, glassy 80s ballads",
        kit: "e-pianos",
        bundled: false,
        credit: "Yamaha CP80 by Greg Sullivan (SFZ mapping by kinwie)",
        license: "CC-BY-3.0",
        range: (21, 108),
        auto: None,
        stereo: false,
        strings: &[],
        sfz: include_str!("../instruments/cp80.sfz"),
    },
    InstrumentInfo {
        id: "pianet",
        name: "Pianet T",
        category: Category::Electric,
        description: "Hohner's plucked-reed piano: soft, woody, short",
        kit: "e-pianos",
        bundled: false,
        credit: "Hohner Pianet T by Greg Sullivan (SFZ mapping by kinwie)",
        license: "CC-BY-3.0",
        range: (29, 88),
        auto: None,
        stereo: false,
        strings: &[],
        sfz: include_str!("../instruments/pianet.sfz"),
    },
    InstrumentInfo {
        id: "fm-piano",
        name: "FM Electric Piano",
        category: Category::Electric,
        description: "Glassy digital electric piano of 80s ballads and R&B: three dynamics",
        kit: "fm-piano",
        bundled: false,
        credit: "VCSL by Versilian Studios",
        license: "CC0-1.0",
        range: (24, 96),
        auto: None,
        stereo: false,
        strings: &[],
        sfz: include_str!("../instruments/fm-piano.sfz"),
    },
    InstrumentInfo {
        id: "strings",
        name: "String Section",
        category: Category::Strings,
        description: "Violins, violas and cellos sustaining with vibrato, blended across the keyboard",
        kit: "string-section",
        bundled: false,
        credit: "VSCO 2 Community Edition by Versilian Studios",
        license: "CC0-1.0",
        range: (33, 93),
        auto: STRINGS_AUTO,
        stereo: true,
        strings: &[],
        sfz: include_str!("../instruments/strings.sfz"),
    },
    InstrumentInfo {
        id: "solo-violin",
        name: "Solo Violin",
        category: Category::Strings,
        description: "One violin for melodies and runs: arco with vibrato, tremolo, pizzicato, spiccato",
        kit: "solo-violin",
        bundled: false,
        credit: "VSCO 2 Community Edition by Versilian Studios",
        license: "CC0-1.0",
        range: (55, 103),
        auto: STRINGS_AUTO,
        stereo: true,
        strings: &[],
        sfz: include_str!("../instruments/solo-violin.sfz"),
    },
    InstrumentInfo {
        id: "harp",
        name: "Concert Harp",
        category: Category::Strings,
        description: "Plucked concert harp for arpeggios and glissandi",
        kit: "harp",
        bundled: false,
        credit: "VSCO 2 Community Edition by Versilian Studios",
        license: "CC0-1.0",
        range: (21, 105),
        auto: None,
        stereo: true,
        strings: &[],
        sfz: include_str!("../instruments/harp.sfz"),
    },
    InstrumentInfo {
        id: "flute",
        name: "Flute",
        category: Category::Winds,
        description: "Concert flute for melodies and counter-lines: sustain, vibrato, staccato",
        kit: "flute",
        bundled: false,
        credit: "VSCO 2 Community Edition by Versilian Studios",
        license: "CC0-1.0",
        range: (59, 98),
        auto: FLUTE_AUTO,
        stereo: true,
        strings: &[],
        sfz: include_str!("../instruments/flute.sfz"),
    },
    InstrumentInfo {
        id: "hollow-body-guitar",
        name: "Hollow Body Guitar",
        category: Category::Guitar,
        description: "Gretsch Anniversary hollow body, clean: chords, rhythm and lines; staccato for short notes",
        kit: "hollow-body-guitar",
        bundled: false,
        credit: "Black And Green Guitars by Karoryfer Samples",
        license: "CC0-1.0",
        range: (40, 86),
        auto: GUITAR_AUTO,
        stereo: false,
        strings: GUITAR_STRINGS,
        sfz: include_str!("../instruments/hollow-body-guitar.sfz"),
    },
    InstrumentInfo {
        id: "jazz-guitar",
        name: "Jazz Club Guitar",
        category: Category::Guitar,
        description: "Höfner Club archtop, warm and round: jazz comping and mellow melodies",
        kit: "jazz-guitar",
        bundled: false,
        credit: "Black And Green Guitars by Karoryfer Samples",
        license: "CC0-1.0",
        range: (40, 86),
        auto: GUITAR_AUTO,
        stereo: false,
        strings: GUITAR_STRINGS,
        sfz: include_str!("../instruments/jazz-guitar.sfz"),
    },
    InstrumentInfo {
        id: "vibraphone",
        name: "Vibraphone",
        category: Category::Mallets,
        description: "Soft-mallet vibraphone with the motor off: two dynamics",
        kit: "vibraphone",
        bundled: false,
        credit: "VCSL by Versilian Studios",
        license: "CC0-1.0",
        range: (48, 91),
        auto: None,
        stereo: true,
        strings: &[],
        sfz: include_str!("../instruments/vibraphone.sfz"),
    },
    InstrumentInfo {
        id: "marimba",
        name: "Marimba",
        category: Category::Mallets,
        description: "Warm wooden bars with a round, short tone: three dynamics",
        kit: "marimba-keys",
        bundled: false,
        credit: "VCSL by Versilian Studios",
        license: "CC0-1.0",
        range: (36, 96),
        auto: None,
        stereo: true,
        strings: &[],
        sfz: include_str!("../instruments/marimba.sfz"),
    },
    InstrumentInfo {
        id: "glockenspiel",
        name: "Glockenspiel",
        category: Category::Mallets,
        description: "Bright steel bars for high, sparkling melodies: three dynamics",
        kit: "glockenspiel-keys",
        bundled: false,
        credit: "VCSL by Versilian Studios",
        license: "CC0-1.0",
        range: (77, 108),
        auto: None,
        stereo: true,
        strings: &[],
        sfz: include_str!("../instruments/glockenspiel.sfz"),
    },
    InstrumentInfo {
        id: "tubular-bells",
        name: "Tubular Bells",
        category: Category::Mallets,
        description: "Orchestral chimes with a long, dark ring, best one note at a time: two dynamics",
        kit: "tubular-bells",
        bundled: false,
        credit: "VCSL by Versilian Studios",
        license: "CC0-1.0",
        range: (55, 82),
        auto: None,
        stereo: true,
        strings: &[],
        sfz: include_str!("../instruments/tubular-bells.sfz"),
    },
    InstrumentInfo {
        id: "kalimba",
        name: "Kalimba",
        category: Category::Mallets,
        description: "Thumb piano from Tanzania: plucked metal tines, soft and woody",
        kit: "kalimba",
        bundled: false,
        credit: "VCSL by Versilian Studios",
        license: "CC0-1.0",
        range: (43, 100),
        auto: None,
        stereo: true,
        strings: &[],
        sfz: include_str!("../instruments/kalimba.sfz"),
    },
];

/// The string a fretted instrument plays `key` on (index into `strings`, low to high): the
/// highest string that reaches it, which is the lowest fret, as a guitarist voices a chord; a
/// string still `held` by another note goes to the next one down. When every string that reaches
/// it is held, the highest of them (its note is stopped). `None` when no string reaches the key.
pub fn pick_string(strings: &[u8], key: u8, held: impl Fn(usize) -> bool) -> Option<usize> {
    let reach = |s: &usize| key >= strings[*s] && key - strings[*s] <= FRETS;
    let mut on = (0..strings.len()).rev().filter(reach);
    let first = on.clone().next()?;
    Some(on.find(|s| !held(*s)).unwrap_or(first))
}

pub fn instrument(id: &str) -> Option<&'static InstrumentInfo> {
    CATALOG.iter().find(|i| i.id == id)
}

/// An articulation of an instrument: the keyswitch that picks it and its name.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Articulation {
    pub key: u8,
    pub name: String,
}

/// What a catalog instrument's mapping says about it, parsed once.
struct Mapped {
    articulations: Vec<Articulation>,
    release_noise: bool,
}

fn mapped(id: &str) -> Option<&'static Mapped> {
    static ALL: std::sync::OnceLock<Vec<Mapped>> = std::sync::OnceLock::new();
    let all = ALL.get_or_init(|| {
        CATALOG
            .iter()
            .map(|i| match sfz::parse(i.sfz, Path::new(".")) {
                Ok(inst) => Mapped {
                    release_noise: inst.regions.iter().any(|r| r.trigger == Trigger::Release),
                    articulations: inst.articulations().into_iter().map(|(key, name)| Articulation { key, name }).collect(),
                },
                Err(_) => Mapped { articulations: vec![], release_noise: false },
            })
            .collect()
    });
    CATALOG.iter().position(|i| i.id == id).map(|i| &all[i])
}

/// The articulations of a catalog instrument (empty for most), parsed once from its mapping.
pub fn articulations(id: &str) -> &'static [Articulation] {
    mapped(id).map_or(&[], |m| &m.articulations)
}

/// True when the instrument plays key-release noises (the Noise knob has something to do).
pub fn release_noise(id: &str) -> bool {
    mapped(id).is_some_and(|m| m.release_noise)
}

/// Interleaved 16-bit PCM with interpolation padding (one frame before, two after).
pub struct Pcm {
    pub(crate) data: Box<[i16]>,
    pub frames: usize,
    pub sr: u32,
    /// 1 or 2: a mono recording is stored once and plays on both sides.
    pub channels: u16,
    /// Frames `data` holds (every frame, unless Chop's Stream mode streams the rest: see
    /// `dsp::suite::chop::stream`).
    pub(crate) resident: usize,
    /// Chop's Purge dropped the recording: it holds no frames.
    pub(crate) purged: bool,
}

const PAD_LEAD: usize = 1;
const PAD_TRAIL: usize = 2;

impl Pcm {
    pub fn from_audio(a: &Audio) -> Self {
        let ch = if a.channels == 1 { 1 } else { 2 };
        let src = a.content();
        let mut data = Vec::with_capacity((a.frames + PAD_LEAD + PAD_TRAIL) * ch);
        data.extend(std::iter::repeat_n(0i16, PAD_LEAD * ch));
        let q = |x: f32| (x * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
        for f in src.as_chunks::<2>().0 {
            data.push(q(f[0]));
            if ch == 2 {
                data.push(q(f[1]));
            }
        }
        data.extend(std::iter::repeat_n(0i16, PAD_TRAIL * ch));
        Self::from_parts(data.into_boxed_slice(), a.frames, a.frames, a.sr, ch as u16)
    }

    /// `data`: frames from one before the first, `resident` of them and their taps (see
    /// [`Self::resident`]).
    pub(crate) fn from_parts(data: Box<[i16]>, frames: usize, resident: usize, sr: u32, channels: u16) -> Self {
        Self { data, frames, sr, channels, resident, purged: false }
    }

    pub fn bytes(&self) -> usize {
        self.data.len() * 2
    }

    /// Frame `pos` (fractional), cubic-interpolated, as (left, right). RT-safe.
    #[inline]
    pub fn sample(&self, pos: f64) -> (f32, f32) {
        if pos < 0.0 || pos >= self.resident as f64 {
            return (0.0, 0.0);
        }
        let i = pos as usize;
        let x = (pos - i as f64) as f32;
        let ch = self.channels as usize;
        let tap = |c: usize| -> f32 {
            let b = i * ch + c;
            let s = 1.0 / 32768.0;
            let t =
                [self.data[b] as f32 * s, self.data[b + ch] as f32 * s, self.data[b + 2 * ch] as f32 * s, self.data[b + 3 * ch] as f32 * s];
            wave_audio_file::cubic(t, x)
        };
        let l = tap(0);
        (l, if ch == 2 { tap(1) } else { l })
    }
}

/// A region ready to play: [`sfz::Region`] with its sample resolved and its level in linear gain.
pub struct Zone {
    pub lokey: u8,
    pub hikey: u8,
    pub lovel: u8,
    pub hivel: u8,
    pub keycenter: f32,
    pub keytrack: f32,
    pub tune: f32,
    /// `volume` and `amplitude` as one factor.
    pub gain: f32,
    pub pan: f32,
    pub amp_veltrack: f32,
    /// 128 gains when the region has its own velocity curve.
    pub velcurve: Option<Box<[f32; 128]>>,
    pub xfin_vel: (u8, u8),
    pub xfout_vel: (u8, u8),
    pub xfin_key: (u8, u8),
    pub xfout_key: (u8, u8),
    pub xf_power: bool,
    pub trigger: Trigger,
    pub seq_length: u8,
    pub seq_position: u8,
    pub lorand: f32,
    pub hirand: f32,
    pub eg: Eg,
    pub rt_decay: f32,
    pub offset: f64,
    /// One past the last frame played.
    pub end: f64,
    pub loop_mode: LoopMode,
    /// Loop points in frames (`end` exclusive); `loop_len` 0 = no loop.
    pub loop_start: f64,
    pub loop_len: f64,
    pub group: i64,
    pub off_by: i64,
    pub sw_last: Option<u8>,
    pub note_mods: Box<[NoteMod]>,
    pub sample: u32,
    /// `gain` before the amplitude CC modulations' default factors, and those factors' product
    /// (1 without any).
    pub gain_free: f32,
    pub amp_def: f32,
    pub filter: Option<sfz::Filter>,
    pub fileg: ModEg,
    pub pitcheg: ModEg,
    /// CC modulations for the CCs' live values, and the CCs they read (a bit per CC).
    pub cc_mods: Box<[CcMod]>,
    pub cc_mask: u128,
    /// Chop maps (`sfz::parse_chop`; neutral on every other bank): live CC conditions (the
    /// Layer-select axis, CC-range groups), the MIDI channels it answers (1..16), the keyswitch
    /// that must be held, the loop list (`None`: the single loop above, as Keys channels loop)
    /// and the drawn envelopes.
    pub cc_conds: Box<[sfz::CcCond]>,
    pub lochan: u8,
    pub hichan: u8,
    pub sw_down: Option<u8>,
    pub loops: Option<Box<[ZLoop]>>,
    pub flex: Box<[ZFlex]>,
}

impl Zone {
    /// Has amplitude CC modulations.
    pub fn amp_cc(&self) -> bool {
        self.cc_mods.iter().any(|m| m.target == Target::Amplitude)
    }
}

/// The MIDI CCs a multisample voice has been sent (0..1 each), and which of them have arrived.
/// A CC that never arrived reads as the instrument's default, so the voice plays exactly as an
/// instrument nobody turns a knob on.
#[derive(Clone, Copy, Debug)]
pub struct CcState {
    pub v: [f32; 128],
    pub set: u128,
    /// The note's MIDI channel (0..15) and the keyswitch keys held down (Chop maps' `lochan`/
    /// `hichan` and `sw_down`; a Keys channel's map has neither).
    pub chan: u8,
    pub down: u128,
}

impl Default for CcState {
    fn default() -> Self {
        CcState { v: [0.0; 128], set: 0, chan: 0, down: 0 }
    }
}

impl CcState {
    pub fn set(&mut self, cc: u8, x: f32) {
        if cc < 128 && x.is_finite() {
            self.v[cc as usize] = x.clamp(0.0, 1.0);
            self.set |= 1u128 << cc;
        }
    }

    /// Every CC back to the instrument's default (reset all controllers).
    pub fn reset(&mut self) {
        self.set = 0;
    }

    #[inline]
    pub fn live(&self, cc: u8) -> bool {
        cc < 128 && self.set & (1u128 << cc) != 0
    }

    /// True when a CC of `mask` has arrived.
    #[inline]
    pub fn any(&self, mask: u128) -> bool {
        self.set & mask != 0
    }
}

/// What a note of a zone starts with: the gain, the rate's pitch part (semitones) and the
/// envelope after the note's own modulations.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub zone: u16,
    pub gain: f32,
    pub semis: f32,
    pub eg: Eg,
    pub pan: f32,
    /// The amplitude CC factor inside `gain` (1 when none, or when the zone's default factor is
    /// zero and the voice applies the live one alone), and the first frame played.
    pub amp_base: f32,
    pub offset: f64,
    /// Velocity Morph: how far (0..1) the note blends toward its zone's louder layer.
    pub morph: f32,
}

pub struct KeysBank {
    zones: Vec<Zone>,
    pub(crate) samples: Vec<Pcm>,
    /// Zones whose key range covers each key, attack and release separately.
    attack: Vec<Vec<u16>>,
    release: Vec<Vec<u16>>,
    pub sw_range: Option<(u8, u8)>,
    pub sw_default: Option<u8>,
    /// The curves the CC modulations name.
    pub curves: sfz::Curves,
    /// Velocity Morph (Chop Multi): each attack zone's louder neighbour by key, with the EQ and
    /// level that turn it into that neighbour; empty until [`KeysBank::analyze_morph`].
    morph: Vec<Option<Box<[MorphRun]>>>,
    /// Zones a softer zone's crossfade morphs into.
    morph_fed: Vec<bool>,
    /// Chop Multi's Stream mode and Purge (`dsp::suite::chop::stream`); `None` for every other bank.
    pub(crate) stream: Option<crate::dsp::suite::chop::stream::BankStream>,
    /// A zone at volume 0 plays at its recording's own level (Chop Multi maps made from build 5
    /// on, [`crate::model::ChopMulti::unity`]); otherwise under the voice's fixed headroom
    /// ([`crate::synth::KEYS_HEADROOM`]), as Keys channels and older Chop maps always have.
    unity: bool,
}

/// Velocity Morph for the keys `lo..=hi` of a zone: the louder layer that follows it there, and
/// the EQ (dB per band, the interaction between bands solved) and level that take the zone's
/// opening to that layer's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MorphRun {
    pub lo: u8,
    pub hi: u8,
    pub partner: u16,
    pub eq: [f32; MORPH_BANDS],
    pub level_db: f32,
    /// What the EQ at `t` × `eq` does to this zone's own level (dB of its opening's power), at
    /// `t` = 0, ¼, ½, ¾ and 1: taken off so the morphed note is as loud as `level_db` says.
    pub eq_net: [f32; MORPH_NET],
}

/// Points of [`MorphRun::eq_net`] (`t` = 0 to 1 in quarters).
pub const MORPH_NET: usize = 5;

impl MorphRun {
    /// The level (linear) a note `t` (0..1) of the way to the louder layer starts at: the
    /// layers' level difference that far along, less what the EQ adds there. RT-safe.
    pub fn gain(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        let x = t * (MORPH_NET - 1) as f32;
        let i = (x as usize).min(MORPH_NET - 2);
        let f = x - i as f32;
        let net = self.eq_net[i] + (self.eq_net[i + 1] - self.eq_net[i]) * f;
        10f32.powf((self.level_db * t - net) / 20.0)
    }
}

/// What the morph EQ `eq` at `t` does to the power of `opening` (a zone's mono opening, at
/// `sr`, its own pitch), in dB: the opening run through the EQ. Off the audio thread.
fn morph_eq_net(eq: &[f32; MORPH_BANDS], t: f32, opening: &[f32], sr: f32) -> f32 {
    if t <= 0.0 || opening.is_empty() {
        return 0.0;
    }
    let mut x = opening.to_vec();
    for (j, g) in eq.iter().enumerate() {
        let [b0, b1, b2, a1, a2] = morph_band(j, g * t, 1.0, sr);
        let (mut z1, mut z2) = (0f64, 0f64);
        for v in x.iter_mut() {
            let i = f64::from(*v);
            let y = f64::from(b0) * i + z1;
            z1 = f64::from(b1) * i - f64::from(a1) * y + z2;
            z2 = f64::from(b2) * i - f64::from(a2) * y;
            *v = y as f32;
        }
    }
    let p = |a: &[f32]| a.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>();
    let (before, after) = (p(opening), p(&x));
    if before <= 1e-30 || after <= 1e-30 {
        return 0.0;
    }
    (10.0 * (after / before).log10()) as f32
}

/// Velocity Morph's bands: edges of the six measured bands (Hz) and the EQ that moves them: a
/// low shelf, four bells at the inner bands' centres and a high shelf.
pub const MORPH_BANDS: usize = 6;
pub const MORPH_EDGES: [f32; MORPH_BANDS + 1] = [20.0, 200.0, 500.0, 1250.0, 3150.0, 8000.0, 20_000.0];
pub const MORPH_HZ: [f32; MORPH_BANDS] = [200.0, 316.0, 791.0, 1984.0, 5020.0, 8000.0];
pub const MORPH_Q: f32 = 1.2;
/// Length of a zone's opening that Morph measures, seconds.
pub const MORPH_OPENING: f64 = 0.2;
/// The most a band or the level moves, dB.
pub const MORPH_MAX_DB: f32 = 24.0;

/// One biquad's coefficients (b0, b1, b2, a1, a2; a0 = 1).
pub type Biquad = [f32; 5];

/// The EQ's band `j` at `gain_db`, its frequency scaled by `shift`, at `sr`. A band at 0 dB is
/// exactly flat (b0 = 1, the rest 0).
pub fn morph_band(j: usize, gain_db: f32, shift: f32, sr: f32) -> Biquad {
    if gain_db == 0.0 {
        return [1.0, 0.0, 0.0, 0.0, 0.0];
    }
    let f = (MORPH_HZ[j] * shift).clamp(10.0, 0.45 * sr) as f64;
    let a = 10f64.powf(gain_db as f64 / 40.0);
    let w = std::f64::consts::TAU * f / sr as f64;
    let (sn, cs) = w.sin_cos();
    let c = if j == 0 || j == MORPH_BANDS - 1 {
        // shelves, slope 1
        let al = sn / 2.0 * std::f64::consts::SQRT_2;
        let ra = 2.0 * a.sqrt() * al;
        if j == 0 {
            let a0 = (a + 1.0) + (a - 1.0) * cs + ra;
            [
                a * ((a + 1.0) - (a - 1.0) * cs + ra) / a0,
                2.0 * a * ((a - 1.0) - (a + 1.0) * cs) / a0,
                a * ((a + 1.0) - (a - 1.0) * cs - ra) / a0,
                -2.0 * ((a - 1.0) + (a + 1.0) * cs) / a0,
                ((a + 1.0) + (a - 1.0) * cs - ra) / a0,
            ]
        } else {
            let a0 = (a + 1.0) - (a - 1.0) * cs + ra;
            [
                a * ((a + 1.0) + (a - 1.0) * cs + ra) / a0,
                -2.0 * a * ((a - 1.0) + (a + 1.0) * cs) / a0,
                a * ((a + 1.0) + (a - 1.0) * cs - ra) / a0,
                2.0 * ((a - 1.0) - (a + 1.0) * cs) / a0,
                ((a + 1.0) - (a - 1.0) * cs - ra) / a0,
            ]
        }
    } else {
        let al = sn / (2.0 * MORPH_Q as f64);
        let a0 = 1.0 + al / a;
        [(1.0 + al * a) / a0, -2.0 * cs / a0, (1.0 - al * a) / a0, -2.0 * cs / a0, (1.0 - al / a) / a0]
    };
    c.map(|x| x as f32)
}

/// A biquad's response at `f` Hz, dB.
pub fn biquad_db(c: &Biquad, f: f32, sr: f32) -> f32 {
    let w = std::f64::consts::TAU * f as f64 / sr as f64;
    let (s1, c1) = (-w).sin_cos();
    let (s2, c2) = (-2.0 * w).sin_cos();
    let [b0, b1, b2, a1, a2] = c.map(|x| x as f64);
    let num = ((b0 + b1 * c1 + b2 * c2).powi(2) + (b1 * s1 + b2 * s2).powi(2)).sqrt();
    let den = ((1.0 + a1 * c1 + a2 * c2).powi(2) + (a1 * s1 + a2 * s2).powi(2)).sqrt();
    (20.0 * (num / den.max(1e-30)).max(1e-30).log10()) as f32
}

/// How a 1 dB move of each EQ band moves each measured band (mean dB over the band), inverted:
/// band gains = this × wanted band changes.
fn morph_solver() -> &'static [[f32; MORPH_BANDS]; MORPH_BANDS] {
    static M: std::sync::OnceLock<[[f32; MORPH_BANDS]; MORPH_BANDS]> = std::sync::OnceLock::new();
    M.get_or_init(|| {
        let sr = 48_000.0;
        let mut m = [[0f64; MORPH_BANDS]; MORPH_BANDS];
        for (j, col) in (0..MORPH_BANDS).map(|j| (j, morph_band(j, 6.0, 1.0, sr))) {
            for (i, row) in m.iter_mut().enumerate() {
                let (lo, hi) = (MORPH_EDGES[i].ln(), MORPH_EDGES[i + 1].ln());
                let n = 24;
                let mean: f64 =
                    (0..n).map(|k| biquad_db(&col, (lo + (hi - lo) * (k as f32 + 0.5) / n as f32).exp(), sr) as f64).sum::<f64>()
                        / n as f64;
                row[j] = mean / 6.0;
            }
        }
        // Gauss-Jordan inverse
        let mut inv = [[0f64; MORPH_BANDS]; MORPH_BANDS];
        for (i, r) in inv.iter_mut().enumerate() {
            r[i] = 1.0;
        }
        for c in 0..MORPH_BANDS {
            let p = (c..MORPH_BANDS).max_by(|&a, &b| m[a][c].abs().total_cmp(&m[b][c].abs())).unwrap_or(c);
            m.swap(c, p);
            inv.swap(c, p);
            let d = m[c][c];
            for k in 0..MORPH_BANDS {
                m[c][k] /= d;
                inv[c][k] /= d;
            }
            for r in 0..MORPH_BANDS {
                if r != c {
                    let f = m[r][c];
                    for k in 0..MORPH_BANDS {
                        m[r][k] -= f * m[c][k];
                        inv[r][k] -= f * inv[c][k];
                    }
                }
            }
        }
        inv.map(|r| r.map(|x| x as f32))
    })
}

/// A zone's opening as mono samples ([`MORPH_OPENING`] long at most); `None` when too short.
fn opening_mono(p: &Pcm, z: &Zone) -> Option<Vec<f32>> {
    let start = z.offset as usize;
    let len = ((MORPH_OPENING * p.sr as f64) as usize).min((z.end as usize).saturating_sub(start));
    if len < 256 {
        return None;
    }
    Some(
        (start..start + len)
            .map(|i| {
                let (l, r) = p.sample(i as f64);
                0.5 * (l + r)
            })
            .collect(),
    )
}

/// A zone's opening: its six bands' share of the power (dB), and its level (dBFS of the
/// opening's RMS with the zone's gain). `None` for an opening too short to measure.
fn opening(p: &Pcm, z: &Zone, planner: &mut realfft::RealFftPlanner<f32>) -> Option<([f32; MORPH_BANDS], f32)> {
    let start = z.offset as usize;
    let len = ((MORPH_OPENING * p.sr as f64) as usize).min((z.end as usize).saturating_sub(start));
    if len < 256 {
        return None;
    }
    let mono = opening_mono(p, z)?;
    let rms = (mono.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / len as f64).sqrt();
    if rms < 1e-7 {
        return None;
    }
    let n = 2048usize.min(len.next_power_of_two() / 2).max(256);
    let fft = planner.plan_fft_forward(n);
    let mut inp = fft.make_input_vec();
    let mut out = fft.make_output_vec();
    let mut pow = vec![0f64; n / 2 + 1];
    let hop = n / 2;
    let mut at = 0;
    while at + n <= len {
        for (k, x) in inp.iter_mut().enumerate() {
            let w = 0.5 - 0.5 * (std::f32::consts::TAU * k as f32 / n as f32).cos();
            *x = mono[at + k] * w;
        }
        if fft.process(&mut inp, &mut out).is_err() {
            return None;
        }
        for (pw, c) in pow.iter_mut().zip(&out) {
            *pw += c.norm_sqr() as f64;
        }
        at += hop;
    }
    let bin = p.sr as f32 / n as f32;
    let total: f64 = pow.iter().skip(1).sum::<f64>().max(1e-30);
    let mut bands = [0f32; MORPH_BANDS];
    let mut last = -120.0f32;
    for (b, out) in bands.iter_mut().enumerate() {
        let (lo, hi) = (MORPH_EDGES[b], MORPH_EDGES[b + 1].min(p.sr as f32 * 0.5));
        let e: f64 = pow.iter().enumerate().filter(|(k, _)| (*k as f32 * bin) >= lo && (*k as f32 * bin) < hi).map(|(_, x)| *x).sum();
        // a band past the recording's Nyquist keeps the one below's level
        *out = if hi <= lo { last } else { (10.0 * (e / total).max(1e-12).log10()) as f32 };
        last = *out;
    }
    Some((bands, (20.0 * rms.log10()) as f32 + 20.0 * z.gain.max(1e-9).log10()))
}

/// The recording, cut to [`MAX_SECONDS`] with a fade so the cut is not heard. A recording
/// already this short is returned as is, so the release build can apply it ahead of time
/// (`wave-keys-prep`) and loading then leaves the file untouched.
pub fn trimmed(a: Audio) -> Audio {
    let max = (MAX_SECONDS * a.sr as f64) as usize;
    if a.frames <= max {
        return a;
    }
    let mut data = a.content()[..max * 2].to_vec();
    let fade = ((FADE_SECONDS * a.sr as f64) as usize).min(max);
    for i in 0..fade {
        let g = 1.0 - (i as f32 + 1.0) / fade as f32;
        let f = max - fade + i;
        data[f * 2] *= g * g;
        data[f * 2 + 1] *= g * g;
    }
    Audio::from_stereo(data, a.sr, a.channels)
}

fn db(x: f32) -> f32 {
    10f32.powf(x / 20.0)
}

/// The fade-in (`lo..hi` rising) or fade-out weight of `x`.
fn xf(x: u8, (lo, hi): (u8, u8), rising: bool, power: bool) -> f32 {
    let w = if hi <= lo {
        if rising {
            if x >= hi {
                1.0
            } else {
                0.0
            }
        } else if x <= lo {
            1.0
        } else {
            0.0
        }
    } else {
        let t = ((x as f32 - lo as f32) / (hi - lo) as f32).clamp(0.0, 1.0);
        if rising {
            t
        } else {
            1.0 - t
        }
    };
    if power {
        w.sqrt()
    } else {
        w
    }
}

/// Whether zone `z` answers a note of velocity `v` (1..127), round robin `rr`, random `rand`,
/// keyswitch `sw` and the playing context `cc` (live CC conditions, MIDI channel, held keys).
#[inline]
fn plays(z: &Zone, v: u8, rr: u32, rand: f32, sw: Option<u8>, cc: &CcState) -> bool {
    if v < z.lovel || v > z.hivel {
        return false;
    }
    for c in z.cc_conds.iter() {
        let x = if cc.live(c.cc) { cc.v[c.cc as usize] } else { c.def };
        if x < c.lo - 1e-6 || x > c.hi + 1e-6 {
            return false;
        }
    }
    let chan = cc.chan.min(15) + 1;
    if chan < z.lochan || chan > z.hichan {
        return false;
    }
    if z.sw_down.is_some_and(|k| cc.down & (1u128 << (k & 127)) == 0) {
        return false;
    }
    if z.seq_length > 1 && (rr % z.seq_length as u32) + 1 != z.seq_position as u32 {
        return false;
    }
    if rand < z.lorand || (rand >= z.hirand && z.hirand < 1.0) {
        return false;
    }
    !(z.sw_last.is_some() && z.sw_last != sw)
}

/// The zone fades out by velocity (a crossfade into a louder layer).
fn crossfades_out(z: &Zone) -> bool {
    z.xfout_vel.0 < z.xfout_vel.1 && z.xfout_vel.0 < z.hivel
}

/// The velocities over which Morph takes a zone to its louder layer: its velocity crossfade,
/// or its whole range.
fn morph_span(z: &Zone) -> (u8, u8) {
    if crossfades_out(z) {
        (z.xfout_vel.0, z.xfout_vel.1)
    } else {
        (z.lovel, z.hivel.max(z.lovel + 1))
    }
}

impl KeysBank {
    /// Builds a bank from a parsed instrument and its decoded samples (`sample(path)`
    /// returns the index into `samples`).
    pub fn build(inst: sfz::Instrument, samples: Vec<Pcm>, index: impl Fn(&str) -> Option<usize>) -> Result<Self, String> {
        let curves = inst.curves;
        let mut zones = vec![];
        for r in inst.regions {
            let Some(si) = index(&r.sample) else { continue };
            let p = &samples[si];
            let frames = p.frames as f64;
            let end = r.end.map_or(frames, |e| (e as f64 + 1.0).min(frames));
            let offset = (r.offset as f64).min(end);
            let looping = matches!(r.loop_mode, LoopMode::Continuous | LoopMode::Sustain);
            let loops = crate::keys_chop::loops_of(&r, p.sr, end);
            let flex = crate::keys_chop::flex_of(&r);
            let (loop_start, loop_len) = match r.loop_end {
                Some(le) if looping => {
                    let le = (le as f64 + 1.0).min(end);
                    let ls = (r.loop_start as f64).min(le);
                    (ls, if le - ls >= 2.0 { le - ls } else { 0.0 })
                }
                _ => (0.0, 0.0),
            };
            let velcurve = (!r.velcurve.is_empty()).then(|| {
                let pts: Vec<(usize, f32)> = r.velcurve.iter().map(|&(v, g)| (v as usize, g)).collect();
                let mut t = Box::new([0f32; 128]);
                for (i, slot) in t.iter_mut().enumerate() {
                    *slot = match pts.iter().position(|p| p.0 >= i) {
                        Some(0) => pts[0].1 * i as f32 / pts[0].0.max(1) as f32,
                        None => pts[pts.len() - 1].1,
                        Some(j) => {
                            let (a, b) = (pts[j - 1], pts[j]);
                            a.1 + (b.1 - a.1) * (i - a.0) as f32 / (b.0 - a.0).max(1) as f32
                        }
                    };
                }
                t
            });
            zones.push(Zone {
                lokey: r.lokey,
                hikey: r.hikey,
                lovel: r.lovel,
                hivel: r.hivel,
                keycenter: r.keycenter,
                keytrack: r.keytrack,
                tune: r.tune,
                gain: db(r.volume) * r.amplitude,
                pan: r.pan,
                amp_veltrack: r.amp_veltrack,
                velcurve,
                xfin_vel: r.xfin_vel,
                xfout_vel: r.xfout_vel,
                xfin_key: r.xfin_key,
                xfout_key: r.xfout_key,
                xf_power: r.xf_power,
                trigger: r.trigger,
                seq_length: r.seq_length,
                seq_position: r.seq_position,
                lorand: r.lorand,
                hirand: r.hirand,
                eg: r.eg,
                rt_decay: r.rt_decay,
                offset,
                end,
                loop_mode: r.loop_mode,
                loop_start,
                loop_len,
                group: r.group,
                off_by: r.off_by,
                sw_last: r.sw_last,
                note_mods: r.note_mods.into_boxed_slice(),
                sample: si as u32,
                gain_free: db(r.volume) * r.amplitude_free,
                amp_def: r.cc_mods.iter().filter(|m| m.target == Target::Amplitude).fold(1.0, |g, m| g * (m.amount * m.def / 100.0)),
                filter: r.filter,
                fileg: r.fileg,
                pitcheg: r.pitcheg,
                cc_mask: r.cc_mods.iter().fold(0u128, |b, m| b | 1u128 << (m.cc & 127)),
                cc_mods: r.cc_mods.into_boxed_slice(),
                cc_conds: r.cc_conds.into_boxed_slice(),
                lochan: r.lochan,
                hichan: r.hichan,
                sw_down: r.sw_down,
                loops,
                flex,
            });
        }
        if zones.is_empty() {
            return Err("none of the instrument's samples could be found".into());
        }
        // Best's sinc table, made here off the audio thread
        let _ = crate::keys_chop::sinc();
        if zones.len() > u16::MAX as usize {
            return Err("the instrument has too many regions".into());
        }
        let mut attack = vec![vec![]; 128];
        let mut release = vec![vec![]; 128];
        for (i, z) in zones.iter().enumerate() {
            for k in z.lokey..=z.hikey.min(127) {
                let list = if z.trigger == Trigger::Release { &mut release } else { &mut attack };
                list[k as usize].push(i as u16);
            }
        }
        Ok(Self {
            zones,
            samples,
            attack,
            release,
            sw_range: inst.sw_range,
            sw_default: inst.sw_default,
            curves,
            morph: vec![],
            morph_fed: vec![],
            stream: None,
            unity: false,
        })
    }

    /// One recording played across the whole keyboard, its own pitch at C4: a Hybrid's texture
    /// or the user's own sample. `looped`: the whole recording loops while the key is held
    /// (the recording must loop without a seam, as the textures do). Velocity does not pick or
    /// scale it (the Hybrid's voice applies its own velocity curve).
    pub fn single(a: &Audio, looped: bool) -> Self {
        let pcm = Pcm::from_audio(a);
        let frames = pcm.frames;
        let region = sfz::Region {
            sample: "s".into(),
            amp_veltrack: 0.0,
            loop_mode: if looped && frames > 1 { LoopMode::Continuous } else { LoopMode::NoLoop },
            loop_end: if looped && frames > 1 { Some(frames as u64 - 1) } else { None },
            ..Default::default()
        };
        let inst = sfz::Instrument {
            regions: vec![region],
            sw_range: None,
            sw_default: None,
            ignored: vec![],
            curves: Default::default(),
            layer: None,
        };
        Self::build(inst, vec![pcm], |_| Some(0)).expect("one region over one recording")
    }

    /// Loads a catalog instrument whose recordings are in `dir`.
    pub fn load_instrument(info: &InstrumentInfo, dir: &Path) -> Result<Self, String> {
        let inst = sfz::parse(info.sfz, dir)?;
        Self::load_parsed(inst, dir)
    }

    /// Loads an `.sfz` file and the recordings it names (relative to its folder).
    pub fn load_sfz(path: &Path) -> Result<Self, String> {
        let inst = sfz::load(path)?;
        Self::load_parsed(inst, &sfz::sample_root(path))
    }

    fn load_parsed(inst: sfz::Instrument, dir: &Path) -> Result<Self, String> {
        let mut names: Vec<String> = inst.regions.iter().map(|r| r.sample.clone()).collect();
        names.sort();
        names.dedup();
        // a looped recording plays past the cut
        let looped: Vec<bool> = names
            .iter()
            .map(|n| inst.regions.iter().any(|r| &r.sample == n && matches!(r.loop_mode, LoopMode::Continuous | LoopMode::Sustain)))
            .collect();
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 6);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let out: Vec<std::sync::Mutex<Option<Result<Pcm, String>>>> = names.iter().map(|_| std::sync::Mutex::new(None)).collect();
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(name) = names.get(i) else { break };
                    let path = dir.join(name);
                    let r = Audio::load(&path)
                        .map(|a| if looped[i] { a } else { trimmed(a) })
                        .map(|a| Pcm::from_audio(&a))
                        .map_err(|e| format!("{}: {e}", path.display()));
                    *out[i].lock().unwrap() = Some(r);
                });
            }
        });
        let mut samples = Vec::with_capacity(names.len());
        for slot in out {
            samples.push(slot.into_inner().unwrap().unwrap_or_else(|| Err("not decoded".into()))?);
        }
        Self::build(inst, samples, |n| names.binary_search_by(|x| x.as_str().cmp(n)).ok())
    }

    /// True when every recording the instrument names is in `dir`.
    pub fn present(info: &InstrumentInfo, dir: &Path) -> bool {
        match sfz::parse(info.sfz, dir) {
            Ok(inst) => inst.regions.iter().all(|r| dir.join(&r.sample).is_file()),
            Err(_) => false,
        }
    }

    pub fn zone(&self, i: u16) -> Option<&Zone> {
        self.zones.get(i as usize)
    }

    pub fn pcm(&self, z: &Zone) -> &Pcm {
        &self.samples[z.sample as usize]
    }

    pub fn zones(&self) -> usize {
        self.zones.len()
    }

    pub fn samples(&self) -> usize {
        self.samples.len()
    }

    /// Memory the recordings take.
    pub fn bytes(&self) -> usize {
        self.samples.iter().map(Pcm::bytes).sum()
    }

    pub fn has_release(&self, key: u8) -> bool {
        !self.release[key as usize & 127].is_empty()
    }

    /// Velocity Morph of zone `zone` on `key`: the louder layer it blends toward there, if any.
    /// RT-safe.
    pub fn morph(&self, zone: u16, key: u8) -> Option<&MorphRun> {
        self.morph.get(zone as usize)?.as_deref()?.iter().find(|r| (r.lo..=r.hi).contains(&key))
    }

    /// Whether a zone at volume 0 plays at its recording's level ([`KeysBank::unity`]).
    pub fn unity(&self) -> bool {
        self.unity
    }

    /// Plays the zones at their recordings' level (a Chop Multi map that says so) instead of
    /// under the voice's headroom. Off the audio thread.
    pub fn set_unity(&mut self, on: bool) {
        self.unity = on;
    }

    /// True when [`Self::analyze_morph`] found layers to blend.
    pub fn has_morph(&self) -> bool {
        self.morph.iter().any(Option::is_some)
    }

    /// Measures every attack zone's opening (six bands and its level) and pairs each zone with
    /// the next louder velocity layer on each key it covers (starting higher, ending no lower; the
    /// same keyswitch; the same round robin slot, group and random range where the louder layer
    /// has one), for Velocity Morph. Off the audio thread.
    pub fn analyze_morph(&mut self) {
        let solve = morph_solver();
        let mut planner = realfft::RealFftPlanner::<f32>::new();
        let open: Vec<Option<([f32; MORPH_BANDS], f32)>> = self
            .zones
            .iter()
            .map(|z| if z.trigger == Trigger::Attack { opening(&self.samples[z.sample as usize], z, &mut planner) } else { None })
            .collect();
        let mut morph: Vec<Option<Box<[MorphRun]>>> = Vec::with_capacity(self.zones.len());
        for (zi, z) in self.zones.iter().enumerate() {
            let Some(mine) = open[zi].filter(|_| z.trigger == Trigger::Attack) else {
                morph.push(None);
                continue;
            };
            let partner_on = |k: u8| -> Option<u16> {
                self.attack[k as usize]
                    .iter()
                    .copied()
                    .filter(|&p| p as usize != zi && open[p as usize].is_some())
                    .filter(|&p| {
                        let o = &self.zones[p as usize];
                        o.lovel > z.lovel && o.hivel >= z.hivel && o.sw_last == z.sw_last
                    })
                    .min_by_key(|&p| {
                        let o = &self.zones[p as usize];
                        let seq = z.seq_length > 1 && (o.seq_length != z.seq_length || o.seq_position != z.seq_position);
                        let rnd = o.lorand != z.lorand || o.hirand != z.hirand;
                        (o.lovel, seq, o.group != z.group, rnd, p)
                    })
            };
            let mut runs: Vec<MorphRun> = vec![];
            for k in z.lokey..=z.hikey.min(127) {
                let Some(p) = partner_on(k) else { continue };
                if let Some(last) = runs.last_mut().filter(|r| r.partner == p && r.hi + 1 == k) {
                    last.hi = k;
                    continue;
                }
                let (theirs, their_level) = open[p as usize].unwrap_or(mine);
                let want: [f32; MORPH_BANDS] = std::array::from_fn(|b| theirs[b] - mine.0[b]);
                let eq: [f32; MORPH_BANDS] = std::array::from_fn(|j| {
                    (0..MORPH_BANDS).map(|b| solve[j][b] * want[b]).sum::<f32>().clamp(-MORPH_MAX_DB, MORPH_MAX_DB)
                });
                // the EQ moves the bands' shares, and with them the zone's own level (more so where
                // a band of the softer take is nearly empty): what it adds is taken off again
                let pcm = &self.samples[z.sample as usize];
                let own = opening_mono(pcm, z).unwrap_or_default();
                let eq_net: [f32; MORPH_NET] =
                    std::array::from_fn(|i| morph_eq_net(&eq, i as f32 / (MORPH_NET - 1) as f32, &own, pcm.sr as f32));
                runs.push(MorphRun {
                    lo: k,
                    hi: k,
                    partner: p,
                    eq,
                    level_db: (their_level - mine.1).clamp(-MORPH_MAX_DB, MORPH_MAX_DB),
                    eq_net,
                });
            }
            morph.push((!runs.is_empty()).then(|| runs.into_boxed_slice()));
        }
        let mut fed = vec![false; self.zones.len()];
        for (zi, runs) in morph.iter().enumerate() {
            if crossfades_out(&self.zones[zi]) {
                for r in runs.iter().flat_map(|r| r.iter()) {
                    fed[r.partner as usize] = true;
                }
            }
        }
        self.morph = morph;
        self.morph_fed = fed;
    }

    /// True when `key` is a keyswitch of the instrument (it switches, it does not sound).
    pub fn is_switch(&self, key: u8) -> bool {
        self.sw_range.is_some_and(|(lo, hi)| (lo..=hi).contains(&key))
    }

    /// Calls `f` for every zone a note starts: `trigger` picks attack or release zones,
    /// `rr` is the key's round-robin count, `rand` 0..1, `sw` the active keyswitch,
    /// `dynamics` 0..1 scales the velocity tracking, `held` the seconds the key was down
    /// (release zones lose `rt_decay` dB per second). RT-safe: no allocation.
    #[allow(clippy::too_many_arguments)]
    pub fn pick(
        &self,
        trigger: Trigger,
        key: u8,
        vel: f32,
        rr: u32,
        rand: f32,
        sw: Option<u8>,
        dynamics: f32,
        held: f32,
        f: impl FnMut(Hit),
    ) {
        self.pick_cc(trigger, key, vel, rr, rand, sw, dynamics, held, &CcState::default(), 0.0, f)
    }

    /// [`Self::pick`] with the CCs the voice has been sent and Velocity Morph's amount (0..1).
    /// A CC that arrived moves what the zones' CC modulations put on a note's start (level, pan,
    /// pitch, envelope, `offset`, `amp_veltrack`). Morph (on a bank [`Self::analyze_morph`]
    /// measured) gives each hit how far it blends toward its louder layer ([`Hit::morph`]): over
    /// a zone's velocity crossfade into that layer, or over its whole velocity range when it has
    /// none; through a crossfade, at full Morph, the softer zone plays alone up to the louder
    /// one's full velocity (the louder one takes over there) instead of the two sounding
    /// together. With no CC arrived and Morph 0 it is exactly `pick`. RT-safe: no allocation.
    #[allow(clippy::too_many_arguments)]
    pub fn pick_cc(
        &self,
        trigger: Trigger,
        key: u8,
        vel: f32,
        rr: u32,
        rand: f32,
        sw: Option<u8>,
        dynamics: f32,
        held: f32,
        cc: &CcState,
        morph: f32,
        mut f: impl FnMut(Hit),
    ) {
        let list = match trigger {
            Trigger::Attack => &self.attack,
            Trigger::Release => &self.release,
        };
        let v = ((vel.clamp(0.0, 1.0) * 127.0).round() as u8).max(1);
        let sw = sw.or(self.sw_default);
        for &zi in &list[key as usize & 127] {
            let z = &self.zones[zi as usize];
            if !plays(z, v, rr, rand, sw, cc) {
                continue;
            }
            // a zone whose amplitude CC is at zero by default starts at its own level, and the
            // voice applies the CC's live factor alone (a layer the mod wheel fades in)
            let (mut gain, amp_base) = if z.amp_def == 0.0 && z.amp_cc() { (z.gain_free, 1.0) } else { (z.gain, z.amp_def) };
            let mut eg = z.eg;
            let mut pan = z.pan;
            let mut tune = z.tune;
            let mut veltrack = z.amp_veltrack;
            let mut vol = 0.0;
            let mut offset = z.offset;
            if cc.any(z.cc_mask) {
                // what a note takes at its start from the CCs that arrived (level, pan and pitch
                // are the voice's, which moves them while the note plays)
                for m in z.cc_mods.iter().filter(|m| !m.target.live() && cc.live(m.cc)) {
                    let x = m.amount * (self.curves.eval(m.curve, cc.v[m.cc as usize]) - m.def);
                    match m.target {
                        Target::AmpVeltrack => veltrack = (veltrack + x / 100.0).clamp(-1.0, 1.0),
                        Target::Delay => eg.delay = (eg.delay + x).max(0.0),
                        Target::Attack => eg.attack = (eg.attack + x).max(0.0),
                        Target::Hold => eg.hold = (eg.hold + x).max(0.0),
                        Target::Decay => eg.decay = (eg.decay + x).max(0.0),
                        Target::Sustain => eg.sustain = (eg.sustain + x / 100.0).clamp(0.0, 1.0),
                        Target::Release => eg.release = (eg.release + x).max(0.0),
                        Target::Offset => offset = (offset + x as f64).clamp(0.0, z.end),
                        _ => {}
                    }
                }
            }
            for m in z.note_mods.iter() {
                let x = sfz::note_mod_value(m, key, v);
                match m.target {
                    Target::Volume => vol += x,
                    Target::Amplitude => gain *= x / 100.0,
                    Target::Pan => pan = (pan + x / 100.0).clamp(-1.0, 1.0),
                    Target::Tune => tune += x,
                    Target::AmpVeltrack => veltrack = (veltrack + x / 100.0).clamp(-1.0, 1.0),
                    Target::Delay => eg.delay = (eg.delay + x).max(0.0),
                    Target::Attack => eg.attack = (eg.attack + x).max(0.0),
                    Target::Hold => eg.hold = (eg.hold + x).max(0.0),
                    Target::Decay => eg.decay = (eg.decay + x).max(0.0),
                    Target::Sustain => eg.sustain = (eg.sustain + x / 100.0).clamp(0.0, 1.0),
                    Target::Release => eg.release = (eg.release + x).max(0.0),
                    Target::Offset | Target::Cutoff | Target::Resonance => {}
                }
            }
            let d = dynamics.clamp(0.0, 1.0);
            let x = v as f32 / 127.0;
            let vg = match &z.velcurve {
                Some(c) => 1.0 - d + d * c[v as usize],
                None => {
                    let t = veltrack * d;
                    let curve = if t >= 0.0 { x * x } else { (1.0 - x) * (1.0 - x) };
                    1.0 - t.abs() + t.abs() * curve
                }
            };
            let mut morph_t = 0.0;
            let xg = if morph > 0.0 && !self.morph.is_empty() {
                let mut xin = xf(v, z.xfin_vel, true, z.xf_power);
                let mut xout = xf(v, z.xfout_vel, false, z.xf_power);
                let m = morph.min(1.0);
                if self.morph(zi, key).is_some() {
                    let (lo, hi) = morph_span(z);
                    if v > lo {
                        morph_t = m * ((v.min(hi) - lo) as f32 / (hi - lo) as f32);
                    }
                    if crossfades_out(z) && v >= z.xfout_vel.0 {
                        xout = (1.0 - m) * xout + if v < z.xfout_vel.1 { m } else { 0.0 };
                    }
                }
                // the louder side of a crossfade a softer zone morphs through: it waits for its
                // full velocity
                if self.morph_fed.get(zi as usize).copied().unwrap_or(false) && z.xfin_vel.0 < z.xfin_vel.1 && v < z.xfin_vel.1 {
                    let fed = list[key as usize & 127].iter().any(|&o| {
                        let oz = &self.zones[o as usize];
                        o != zi
                            && plays(oz, v, rr, rand, sw, cc)
                            && crossfades_out(oz)
                            && self.morph(o, key).is_some_and(|r| r.partner == zi)
                    });
                    if fed {
                        xin *= 1.0 - m;
                    }
                }
                xin * xout * xf(key, z.xfin_key, true, z.xf_power) * xf(key, z.xfout_key, false, z.xf_power)
            } else {
                xf(v, z.xfin_vel, true, z.xf_power)
                    * xf(v, z.xfout_vel, false, z.xf_power)
                    * xf(key, z.xfin_key, true, z.xf_power)
                    * xf(key, z.xfout_key, false, z.xf_power)
            };
            if xg <= 0.0 {
                continue;
            }
            let rt = if z.trigger == Trigger::Release { db(-z.rt_decay * held.max(0.0)) } else { 1.0 };
            gain *= vg * xg * rt * db(vol);
            if gain <= 1e-5 {
                continue;
            }
            let semis = (key as f32 - z.keycenter) * z.keytrack / 100.0 + tune / 100.0;
            f(Hit { zone: zi, gain, semis, eg, pan, amp_base, offset, morph: morph_t });
        }
    }
}

/// Live CC changes glide over this when the map gives no `*_smoothccN` (a 7-bit CC steps).
pub const CC_SMOOTH: f32 = 0.01;
/// The shortest glide a `*_smoothccN` may ask for.
pub const CC_SMOOTH_MIN: f32 = 0.002;

/// A modulation envelope as a voice runs it: stage (0 delay, 1 attack, 2 hold, 3 decay,
/// 4 sustain, 5 release), samples into it, its level, and the level its release started from.
#[derive(Clone, Copy, Debug, Default)]
pub struct EgRun {
    stage: u8,
    t: u32,
    lvl: f32,
    from: f32,
}

impl EgRun {
    /// One sample of `e`; `released`: the note has ended. Linear segments in time.
    #[inline]
    pub fn tick(&mut self, e: &ModEg, sr: f32, released: bool) -> f32 {
        if released && self.stage < 5 {
            self.stage = 5;
            self.t = 0;
            self.from = self.lvl;
        }
        let n = |s: f32| (s * sr) as u32;
        loop {
            match self.stage {
                0 => {
                    self.lvl = e.start;
                    if self.t < n(e.delay) {
                        break;
                    }
                    self.stage = 1;
                    self.t = 0;
                }
                1 => {
                    let len = n(e.attack);
                    if self.t < len {
                        self.lvl = e.start + (1.0 - e.start) * self.t as f32 / len as f32;
                        break;
                    }
                    self.lvl = 1.0;
                    self.stage = 2;
                    self.t = 0;
                }
                2 => {
                    self.lvl = 1.0;
                    if self.t < n(e.hold) {
                        break;
                    }
                    self.stage = 3;
                    self.t = 0;
                }
                3 => {
                    let len = n(e.decay);
                    if self.t < len {
                        self.lvl = 1.0 + (e.sustain - 1.0) * self.t as f32 / len as f32;
                        break;
                    }
                    self.lvl = e.sustain;
                    self.stage = 4;
                    self.t = 0;
                }
                4 => {
                    self.lvl = e.sustain;
                    break;
                }
                _ => {
                    let len = n(e.release);
                    self.lvl = if self.t < len { self.from * (1.0 - self.t as f32 / len as f32) } else { 0.0 };
                    break;
                }
            }
        }
        self.t = self.t.saturating_add(1);
        self.lvl
    }
}

/// What a multisample voice plays beyond the recording and its amplitude envelope: the
/// zone's filter with its envelope, the pitch envelope, live CC modulation (level, pan, pitch,
/// cutoff, resonance; smoothed) and Velocity Morph's EQ. Plain data, set when the note starts
/// ([`VoiceX::start`]); `on` false (no such opcode, no CC arrived, Morph off) leaves the voice
/// exactly as it was. RT-safe: no allocation.
#[derive(Clone, Copy, Debug, Default)]
pub struct VoiceX {
    pub on: bool,
    fil: Option<sfz::FilType>,
    /// The cutoff at the note's start (Hz: key and velocity tracking in) and the resonance (dB).
    fc: f32,
    reso: f32,
    /// The damping `k` (1/Q) the filter runs at, worked out with the cutoff.
    pub fk: f32,
    /// One-pole states (left low, left high, right low, right high).
    p1: [f32; 4],
    fileg: EgRun,
    fil_depth: f32,
    /// The filter envelope's level now.
    feg: f32,
    pitcheg: EgRun,
    pitch_depth: f32,
    /// Live CC: the zone has modulations to follow, the amplitude factor in the note's gain,
    /// whether the live amplitude factor always applies (a zone silent at its CC's default),
    /// the smoothed values (gain factor, pan, cents, cutoff cents, resonance dB), their goals and
    /// the glide per sample.
    live: bool,
    amp_base: f32,
    amp_always: bool,
    pub sm: [f32; 5],
    to: [f32; 5],
    glide: f32,
    /// Morph's EQ (six bands) and its states (left x1, x2, right x1, x2 per band; transposed
    /// direct form II).
    eq_on: bool,
    eq: [Biquad; MORPH_BANDS],
    eqs: [[f32; 4]; MORPH_BANDS],
    /// Morph's level factor, for the voice's gain.
    pub morph_gain: f32,
    /// Chop maps: the voice's place in its zone's loop list ([`LoopRun`]), and its drawn
    /// envelopes' runs with what they put on pan (−1..1), pitch (cents, inside `tick`'s result)
    /// and the cutoff (cents) now, and the amplitude envelope's level.
    pub lp: LoopRun,
    pub loops_on: bool,
    flex: [FlexRun; sfz::MAX_FLEX],
    nflex: u8,
    pub flex_amp: bool,
    pub amp_lvl: f32,
    pub flex_pan: f32,
    flex_cut: f32,
}

impl VoiceX {
    /// The extras of a note of zone `z` started by `h` (velocity `vel` 0..1).
    #[allow(clippy::too_many_arguments)]
    pub fn start(bank: &KeysBank, z: &Zone, h: &Hit, key: u8, vel: f32, rel: bool, cc: &CcState, sr: f32) -> VoiceX {
        let mut x = VoiceX {
            amp_base: h.amp_base,
            morph_gain: 1.0,
            sm: [1.0, 0.0, 0.0, 0.0, 0.0],
            to: [1.0, 0.0, 0.0, 0.0, 0.0],
            ..Default::default()
        };
        let v = ((vel.clamp(0.0, 1.0) * 127.0).round() as u8).max(1);
        if let Some(f) = z.filter {
            x.fil = Some(f.kind);
            let cents = (key as f32 - f.keycenter) * f.keytrack + f.veltrack * v as f32 / 127.0;
            x.fc = f.cutoff * (cents / 1200.0).exp2();
            x.reso = f.resonance;
            if z.fileg.on() {
                x.fil_depth = z.fileg.depth_at(v);
            }
        }
        if z.pitcheg.on() {
            x.pitch_depth = z.pitcheg.depth_at(v);
        }
        x.amp_always = z.amp_def == 0.0 && z.amp_cc();
        x.live = z
            .cc_mods
            .iter()
            .any(|m| m.target.live() && (m.target != Target::Cutoff && m.target != Target::Resonance || z.filter.is_some()));
        if x.live {
            x.eval(z, &bank.curves, cc, sr);
            x.sm = x.to;
        }
        if h.morph > 0.0 && !rel {
            if let Some(run) = bank.morph(h.zone, key) {
                let t = h.morph.min(1.0);
                // the bands follow the note's transposition (they were measured on the recording)
                let shift = (h.semis / 12.0).exp2();
                for (j, c) in x.eq.iter_mut().enumerate() {
                    *c = morph_band(j, run.eq[j] * t, shift, sr);
                }
                x.eq_on = run.eq.iter().any(|g| *g != 0.0);
                x.morph_gain = run.gain(t);
            }
        }
        if let Some(l) = &z.loops {
            x.lp = LoopRun::start(l, h.offset);
            x.loops_on = true;
        }
        for (r, e) in x.flex.iter_mut().zip(z.flex.iter()) {
            *r = FlexRun::start(e);
        }
        x.nflex = z.flex.len().min(sfz::MAX_FLEX) as u8;
        x.flex_amp = z.flex.first().is_some_and(|e| e.amp);
        x.amp_lvl = x.flex.first().map_or(0.0, |r| r.lvl);
        x.on = x.fil.is_some() || z.pitcheg.on() || x.live || x.eq_on || x.nflex > 0;
        x
    }

    /// The drawn amplitude envelope has played to its end after the release.
    pub fn flex_done(&self) -> bool {
        self.flex_amp && self.flex[0].done
    }

    /// The live CC goals from the CCs now (once per block).
    pub fn eval(&mut self, z: &Zone, curves: &sfz::Curves, cc: &CcState, sr: f32) {
        if !self.live {
            return;
        }
        let (mut vol, mut pan, mut tune, mut cut, mut reso) = (0f32, 0f32, 0f32, 0f32, 0f32);
        let (mut amp, mut amp_live) = (1f32, false);
        let mut smooth = 0f32;
        for m in z.cc_mods.iter().filter(|m| m.target.live()) {
            let live = cc.live(m.cc);
            let c = if live { curves.eval(m.curve, cc.v[m.cc as usize]) } else { m.def };
            if m.target == Target::Amplitude {
                amp *= m.amount * c / 100.0;
                amp_live |= live;
            }
            if !live {
                continue;
            }
            smooth = smooth.max(if m.smooth > 0.0 { m.smooth.max(CC_SMOOTH_MIN) } else { CC_SMOOTH });
            let d = m.amount * (c - m.def);
            match m.target {
                Target::Volume => vol += d,
                Target::Pan => pan += d / 100.0,
                Target::Tune => tune += d,
                Target::Cutoff => cut += d,
                Target::Resonance => reso += d,
                _ => {}
            }
        }
        let mut g = if amp_live || self.amp_always { amp / self.amp_base } else { 1.0 };
        if vol != 0.0 {
            g *= 10f32.powf(vol / 20.0);
        }
        self.to = [if g.is_finite() { g.max(0.0) } else { 0.0 }, pan, tune, cut, reso];
        self.glide = 1.0 - (-1.0 / (smooth.max(CC_SMOOTH_MIN) * sr)).exp();
    }

    /// One sample of the live values' glide.
    #[inline]
    fn glide(&mut self) {
        if !self.live {
            return;
        }
        let glide = self.glide;
        for (s, t) in self.sm.iter_mut().zip(self.to) {
            let d = t - *s;
            *s = if d.abs() < 1e-6 { t } else { *s + d * glide };
        }
    }

    /// One sample of the envelopes and the live glide; returns the pitch offset now, cents
    /// (the pitch envelope and the live CC). `released`: the note has ended.
    #[inline]
    pub fn tick(&mut self, z: &Zone, sr: f32, released: bool) -> f32 {
        self.glide();
        if self.fil_depth != 0.0 {
            self.feg = self.fileg.tick(&z.fileg, sr, released);
        }
        let mut c = self.sm[2];
        if self.pitch_depth != 0.0 {
            c += self.pitcheg.tick(&z.pitcheg, sr, released) * self.pitch_depth;
        }
        if self.nflex > 0 {
            let (mut pan, mut cut) = (0f32, 0f32);
            for (r, e) in self.flex.iter_mut().zip(z.flex.iter()).take(self.nflex as usize) {
                let l = r.tick(e, sr, released);
                if e.amp {
                    self.amp_lvl = l;
                }
                pan += l * e.pan / 100.0;
                c += l * e.pitch;
                cut += l * e.cutoff;
            }
            self.flex_pan = pan;
            self.flex_cut = cut;
        }
        c
    }

    pub fn has_filter(&self) -> bool {
        self.fil.is_some()
    }

    /// The filter's cutoff now (Hz, before the voice's limits) and its damping `k` (1/Q).
    #[inline]
    pub fn cutoff(&self) -> (f32, f32) {
        let c = self.sm[3] + self.feg * self.fil_depth + self.flex_cut;
        let q = 10f32.powf((self.reso + self.sm[4]).clamp(0.0, 40.0) / 20.0);
        (self.fc * (c / 1200.0).exp2(), 1.0 / q)
    }

    /// One stereo sample through the filter: `g` is the prewarped cutoff (`tan(π·fc/sr)`), `k`
    /// the damping, `svf` the two-pole states (left ic1, ic2, right ic1, ic2).
    #[inline]
    pub fn filter(&mut self, x: f32, y: f32, g: f32, k: f32, svf: &mut [f32; 4]) -> (f32, f32) {
        let Some(t) = self.fil else { return (x, y) };
        if t.one_pole() {
            let gg = g / (1.0 + g);
            let lp = |x: f32, s: &mut f32| -> f32 {
                let v = (x - *s) * gg;
                let o = v + *s;
                *s = o + v;
                if s.abs() < 1e-20 {
                    *s = 0.0;
                }
                o
            };
            let [a, b, c, d] = &mut self.p1;
            let one = |x: f32, s0: &mut f32, s1: &mut f32| match t {
                sfz::FilType::Lpf1p => lp(x, s0),
                sfz::FilType::Hpf1p => x - lp(x, s0),
                _ => {
                    let h = x - lp(x, s0);
                    lp(h, s1)
                }
            };
            return (one(x, a, b), one(y, c, d));
        }
        let a1 = 1.0 / (1.0 + g * (g + k));
        let (a2, a3) = (g * a1, g * g * a1);
        let tick = |x: f32, s: &mut [f32]| -> f32 {
            let v3 = x - s[1];
            let v1 = a1 * s[0] + a2 * v3;
            let v2 = s[1] + a2 * s[0] + a3 * v3;
            s[0] = 2.0 * v1 - s[0];
            s[1] = 2.0 * v2 - s[1];
            if s[0].abs() < 1e-20 {
                s[0] = 0.0;
            }
            if s[1].abs() < 1e-20 {
                s[1] = 0.0;
            }
            match t {
                sfz::FilType::Lpf2p => v2,
                sfz::FilType::Hpf2p => x - k * v1 - v2,
                sfz::FilType::Bpf2p => k * v1,
                _ => x - k * v1,
            }
        };
        let (sl, sr2) = svf.split_at_mut(2);
        (tick(x, sl), tick(y, sr2))
    }

    /// One stereo sample through Morph's EQ.
    #[inline]
    pub fn eq(&mut self, mut x: f32, mut y: f32) -> (f32, f32) {
        if !self.eq_on {
            return (x, y);
        }
        for (c, s) in self.eq.iter().zip(self.eqs.iter_mut()) {
            let [b0, b1, b2, a1, a2] = *c;
            if b0 == 1.0 && b1 == 0.0 && b2 == 0.0 && a1 == 0.0 && a2 == 0.0 {
                continue;
            }
            let ox = b0 * x + s[0];
            s[0] = b1 * x - a1 * ox + s[1];
            s[1] = b2 * x - a2 * ox;
            let oy = b0 * y + s[2];
            s[2] = b1 * y - a1 * oy + s[3];
            s[3] = b2 * y - a2 * oy;
            for v in s.iter_mut() {
                if v.abs() < 1e-20 {
                    *v = 0.0;
                }
            }
            (x, y) = (ox, oy);
        }
        (x, y)
    }
}

/// A bank from SFZ text and in-memory recordings (tests and examples).
pub fn bank_from(text: &str, samples: Vec<(&str, Audio)>) -> Result<KeysBank, String> {
    let inst = sfz::parse(text, Path::new("."))?;
    let names: Vec<String> = samples.iter().map(|(n, _)| n.to_string()).collect();
    let pcm = samples.iter().map(|(_, a)| Pcm::from_audio(a)).collect();
    KeysBank::build(inst, pcm, |n| names.iter().position(|x| x == n))
}

/// The bank shared by many voices.
pub type Bank = Arc<KeysBank>;

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(v: f32, frames: usize) -> Audio {
        Audio::from_stereo(vec![v; frames * 2], 48000, 2)
    }

    fn hits(b: &KeysBank, t: Trigger, key: u8, vel: f32, rr: u32) -> Vec<Hit> {
        let mut v = vec![];
        b.pick(t, key, vel, rr, 0.3, None, 1.0, 0.0, |h| v.push(h));
        v
    }

    #[test]
    fn the_catalog_parses_and_names_its_samples() {
        for i in CATALOG {
            let inst = sfz::parse(i.sfz, Path::new(".")).unwrap_or_else(|e| panic!("{}: {e}", i.id));
            assert!(!inst.regions.is_empty(), "{}", i.id);
            assert!(inst.ignored.is_empty(), "{}: unsupported opcodes {:?}", i.id, inst.ignored);
            let (lo, hi) = (inst.regions.iter().map(|r| r.lokey).min().unwrap(), inst.regions.iter().map(|r| r.hikey).max().unwrap());
            assert!(lo <= i.range.0 && hi >= i.range.1, "{}: regions cover {lo}..{hi}, catalog says {:?}", i.id, i.range);
        }
        let mut ids: Vec<&str> = CATALOG.iter().map(|i| i.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), CATALOG.len());
        assert!(instrument(DEFAULT_INSTRUMENT).is_some_and(|i| i.bundled));
    }

    #[test]
    fn a_chord_spreads_over_the_strings_as_a_guitarist_voices_it() {
        let strings = instrument("hollow-body-guitar").unwrap().strings;
        // assign the notes of a chord one by one, each taking its string
        let voice = |chord: &[u8]| {
            let mut taken: Vec<usize> = vec![];
            chord
                .iter()
                .map(|&k| {
                    let s = pick_string(strings, k, |s| taken.contains(&s)).unwrap();
                    taken.push(s);
                    s
                })
                .collect::<Vec<_>>()
        };
        // open C: A3 D2 G0 B1 e0; G major: E3 A2 D0 G0 B0 e3; an F barre: every string
        assert_eq!(voice(&[48, 52, 55, 60, 64]), [1, 2, 3, 4, 5]);
        assert_eq!(voice(&[43, 47, 50, 55, 59, 67]), [0, 1, 2, 3, 4, 5]);
        assert_eq!(voice(&[41, 48, 53, 57, 60, 65]), [0, 1, 2, 3, 4, 5]);
        // played top down (an upstroke), the same strings
        assert_eq!(voice(&[64, 60, 55, 52, 48]), [5, 4, 3, 2, 1]);
        // a cluster: the second note moves down a string
        assert_eq!(voice(&[60, 62]), [4, 3]);
        // a melody note takes the lowest fret
        assert_eq!(pick_string(strings, 71, |_| false), Some(5));
        // below the low E, or every string held: still a string (it is stopped), or none
        assert_eq!(pick_string(strings, 39, |_| false), None);
        assert_eq!(pick_string(strings, 64, |_| true), Some(5));
    }

    #[test]
    fn velocity_layers_crossfade() {
        let b = bank_from(
            "<region> sample=soft lokey=50 hikey=70 pitch_keycenter=60 hivel=80 xfout_lovel=40 xfout_hivel=80 amp_veltrack=0
             <region> sample=loud lokey=50 hikey=70 pitch_keycenter=60 lovel=40 xfin_lovel=40 xfin_hivel=80 amp_veltrack=0",
            vec![("soft", tone(0.1, 100)), ("loud", tone(0.9, 100))],
        )
        .unwrap();
        let soft = hits(&b, Trigger::Attack, 62, 20.0 / 127.0, 0);
        assert_eq!(soft.len(), 1);
        assert_eq!(soft[0].zone, 0);
        assert!((soft[0].semis - 2.0).abs() < 1e-6);
        let mid = hits(&b, Trigger::Attack, 60, 60.0 / 127.0, 0);
        assert_eq!(mid.len(), 2, "both layers sound in the crossfade");
        // equal power: the two gains' squares add to one
        let p: f32 = mid.iter().map(|h| h.gain * h.gain).sum();
        assert!((p - 1.0).abs() < 1e-3, "{p}");
        let loud = hits(&b, Trigger::Attack, 60, 1.0, 0);
        assert_eq!(loud.iter().map(|h| h.zone).collect::<Vec<_>>(), [1]);
        assert!(hits(&b, Trigger::Attack, 80, 1.0, 0).is_empty(), "outside every key range");
    }

    #[test]
    fn round_robins_rotate_and_release_zones_decay_with_the_hold() {
        let b = bank_from(
            "<group> seq_length=2 <region> sample=a key=60 seq_position=1 <region> sample=b key=60 seq_position=2
             <group> trigger=release rt_decay=6 <region> sample=r key=60",
            vec![("a", tone(0.5, 10)), ("b", tone(0.5, 10)), ("r", tone(0.5, 10))],
        )
        .unwrap();
        assert_eq!(hits(&b, Trigger::Attack, 60, 0.5, 0)[0].zone, 0);
        assert_eq!(hits(&b, Trigger::Attack, 60, 0.5, 1)[0].zone, 1);
        assert_eq!(hits(&b, Trigger::Attack, 60, 0.5, 2)[0].zone, 0);
        assert!(b.has_release(60) && !b.has_release(61));
        let mut short = vec![];
        let mut long = vec![];
        b.pick(Trigger::Release, 60, 1.0, 0, 0.0, None, 1.0, 0.0, |h| short.push(h));
        b.pick(Trigger::Release, 60, 1.0, 0, 0.0, None, 1.0, 1.0, |h| long.push(h));
        assert!((long[0].gain / short[0].gain - db(-6.0)).abs() < 1e-4);
    }

    #[test]
    fn dynamics_scales_velocity_tracking() {
        let b = bank_from("<region> sample=a key=60", vec![("a", tone(0.5, 10))]).unwrap();
        let g = |vel: f32, dynamics: f32| {
            let mut g = 0.0;
            b.pick(Trigger::Attack, 60, vel, 0, 0.0, None, dynamics, 0.0, |h| g = h.gain);
            g
        };
        assert!(g(0.3, 1.0) < g(0.9, 1.0));
        assert_eq!(g(0.3, 0.0), g(0.9, 0.0));
        assert!((g(1.0, 1.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn keyswitches_pick_the_articulation() {
        let b = bank_from(
            "<global> sw_lokey=c1 sw_hikey=d1 sw_default=c1 <group> sw_last=c1 <region> sample=a key=60
             <group> sw_last=d1 <region> sample=b key=60",
            vec![("a", tone(0.5, 10)), ("b", tone(0.5, 10))],
        )
        .unwrap();
        assert!(b.is_switch(24) && b.is_switch(26) && !b.is_switch(60));
        let zone = |sw| {
            let mut z = vec![];
            b.pick(Trigger::Attack, 60, 0.5, 0, 0.0, sw, 1.0, 0.0, |h| z.push(h.zone));
            z
        };
        assert_eq!(zone(None), [0]);
        assert_eq!(zone(Some(26)), [1]);
    }

    #[test]
    fn note_modulations_shape_the_envelope_per_key() {
        let b = bank_from("<region> sample=a ampeg_hold=5 ampeg_holdcc133=-5", vec![("a", tone(0.5, 10))]).unwrap();
        let hold = |key| {
            let mut h = 0.0;
            b.pick(Trigger::Attack, key, 0.5, 0, 0.0, None, 1.0, 0.0, |x| h = x.eg.hold);
            h
        };
        assert!(hold(20) > hold(100));
    }

    fn tone_mix(parts: &[(f32, f32)], frames: usize) -> Audio {
        let d = (0..frames)
            .flat_map(|i| {
                let y: f32 = parts.iter().map(|&(f, a)| a * (std::f32::consts::TAU * f * i as f32 / 48000.0).sin()).sum();
                [y, y]
            })
            .collect();
        Audio::from_stereo(d, 48000, 2)
    }

    #[test]
    fn morph_plays_one_layer_through_a_crossfade() {
        let mut b = bank_from(
            "<global> amp_veltrack=0 key=60
             <region> sample=a hivel=85 xfout_lovel=42 xfout_hivel=85
             <region> sample=b lovel=42 xfin_lovel=42 xfin_hivel=85",
            vec![("a", tone_mix(&[(220.0, 0.1)], 9600)), ("b", tone_mix(&[(220.0, 0.3), (880.0, 0.2)], 9600))],
        )
        .unwrap();
        b.analyze_morph();
        assert!(b.has_morph());
        let hits = |vel: u8, morph: f32| {
            let mut v = vec![];
            b.pick_cc(Trigger::Attack, 60, vel as f32 / 127.0, 0, 0.3, None, 1.0, 0.0, &CcState::default(), morph, |h| {
                v.push((h.zone, h.gain, h.morph))
            });
            v
        };
        // Morph off: both layers in the crossfade, equal power
        let off = hits(60, 0.0);
        assert_eq!(off.len(), 2);
        assert!((off.iter().map(|h| h.1 * h.1).sum::<f32>() - 1.0).abs() < 1e-3);
        // full Morph: the soft layer alone, at its own level, 18/43 of the way to the loud one
        let on = hits(60, 1.0);
        assert_eq!(on.len(), 1);
        assert_eq!(on[0].0, 0);
        assert!((on[0].1 - 1.0).abs() < 1e-6 && (on[0].2 - 18.0 / 43.0).abs() < 1e-6, "{on:?}");
        // the loud layer takes over at its full velocity
        let top = hits(85, 1.0);
        assert_eq!(top.iter().map(|h| (h.0, h.2)).collect::<Vec<_>>(), [(1, 0.0)]);
        // half Morph: halfway between
        let half = hits(60, 0.5);
        assert_eq!(half.len(), 2);
        let a = (60.0f32 - 42.0) / 43.0;
        assert!((half[0].1 - (0.5 * (1.0 - a).sqrt() + 0.5)).abs() < 1e-5, "{half:?}");
        assert!((half[1].1 - 0.5 * a.sqrt()).abs() < 1e-5, "{half:?}");
        // and the same pick without Morph is the plain pick, bit for bit
        let mut plain = vec![];
        b.pick(Trigger::Attack, 60, 60.0 / 127.0, 0, 0.3, None, 1.0, 0.0, |h| plain.push((h.zone, h.gain, h.morph)));
        assert_eq!(plain, off);
    }

    #[test]
    fn a_cc_that_arrived_moves_what_a_note_starts_with() {
        let b = bank_from(
            "<control> set_cc72=0
             <region> sample=a key=60 ampeg_release=0.1 ampeg_release_oncc72=2 offset_oncc20=100 amplitude_oncc1=100",
            vec![("a", tone_mix(&[(220.0, 0.5)], 9600))],
        )
        .unwrap();
        let hit = |cc: &CcState| {
            let mut h = None;
            b.pick_cc(Trigger::Attack, 60, 1.0, 0, 0.0, None, 1.0, 0.0, cc, 0.0, |x| h = Some(x));
            h.unwrap()
        };
        let none = hit(&CcState::default());
        // amplitude_oncc1 at its default 0: the zone still starts (the voice applies the wheel)
        assert_eq!((none.amp_base, none.eg.release, none.offset), (1.0, 0.1, 0.0));
        let mut cc = CcState::default();
        cc.set(72, 1.0);
        cc.set(20, 0.5);
        let moved = hit(&cc);
        assert!((moved.eg.release - 2.1).abs() < 1e-6 && (moved.offset - 50.0).abs() < 1e-6, "{moved:?}");
        cc.reset();
        assert_eq!(hit(&cc).eg.release, 0.1);
    }

    #[test]
    fn pcm_keeps_mono_once_and_reads_both_sides() {
        let a = Audio::from_stereo(vec![0.5; 20], 48000, 1);
        let p = Pcm::from_audio(&a);
        assert_eq!(p.channels, 1);
        let (l, r) = p.sample(3.0);
        assert!((l - 0.5).abs() < 1e-3 && l == r);
        assert_eq!(p.sample(10.0), (0.0, 0.0));
    }

    #[test]
    fn long_recordings_are_cut_with_a_fade() {
        let sr = 1000u32;
        let a = trimmed(Audio::from_stereo(vec![1.0; (sr as usize) * 2 * 20], sr, 2));
        assert_eq!(a.frames, (MAX_SECONDS * sr as f64) as usize);
        assert!(a.content()[a.frames * 2 - 1].abs() < 1e-3);
        assert_eq!(a.content()[0], 1.0);
    }
}
