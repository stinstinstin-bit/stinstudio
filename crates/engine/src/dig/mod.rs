//! Dig: StinStudio's sound browser, built around one question, "what fits this track?"
//!
//! Dig owns the per-file sound facts of the library (what a sound is for, its pitch, how bright,
//! how hard its attack, how long, how loud and a compact timbre vector; see [`facts`]) and the
//! library-wide sound map built from them ([`map`]). Everything else is answered from those
//! facts:
//!
//! - **Library** ([`search`]): words, auto tags and filters (role, key, tempo, brightness,
//!   length, loop or one-shot).
//! - **Match** ([`keys`], [`search::rank`]): DJ key codes, friendly keys, the smallest shift to
//!   the song's key, tempo fit with half and double time; results ranked by how well they fit
//!   the song or the selected track.
//! - **Map** ([`map`]): a deterministic 2-D layout, role zones (the drum part is what Pulse's
//!   Kits page shows), "near this" (Chop's Find similar, Kit's Swap).
//! - **Kit**, **Stack**, **Layer** ([`kit`], [`pair`]): drum kits rolled by Pulse's genre styles
//!   with lock and re-roll, loops that go together, a partner for a sound that fills what it
//!   lacks, with a phase and level check of the pair.
//! - **Hum** ([`hum`]): a hummed line or a tapped rhythm, matched by contour (in scale steps)
//!   or by rhythm against the library.
//! - **Make** ([`make`]): the prompt and settings for Generate audio when nothing fits.
//! - **Audition** ([`audition`]): what a preview plays (tempo, key shift, level match, the beat
//!   it starts on), prepared off the audio thread.
//!
//! [`service`] is what the app calls: one `run` taking `{ "op": … }`, over a small host trait
//! (the library's files, the analysis cache, the engine).
//!
//! The analysis itself runs where the library's analysis always ran: `sample_info::analyze`
//! (on the app's background workers, cached on disk by file size and time, versioned by
//! [`crate::sample_info::VERSION`]) now also measures the [`Facts`]. [`index`] keeps the
//! library-wide picture: which files a rescan has to analyse, which are gone, and which moved
//! (relinked by content hash).
//!
//! The song's key, tempo and energy come in through [`Song`] (Compass owns song analysis; Dig
//! only reads what the project and Compass know).

use serde::{Deserialize, Serialize};

pub mod audition;
pub mod facts;
pub mod hum;
pub mod index;
pub mod keys;
pub mod kit;
pub mod make;
pub mod map;
pub mod pair;
pub mod search;
pub mod service;

pub use crate::sample_info::Origin;

/// What a sound is for in a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    Kick,
    Snare,
    Clap,
    Hat,
    OpenHat,
    Perc,
    Ride,
    Crash,
    Bass,
    Chord,
    Lead,
    Pad,
    Vocal,
    Fx,
    /// A drum loop or a top loop (several drum sounds together).
    Drums,
    Other,
}

impl Role {
    pub const ALL: [Role; 16] = [
        Role::Kick,
        Role::Snare,
        Role::Clap,
        Role::Hat,
        Role::OpenHat,
        Role::Perc,
        Role::Ride,
        Role::Crash,
        Role::Bass,
        Role::Chord,
        Role::Lead,
        Role::Pad,
        Role::Vocal,
        Role::Fx,
        Role::Drums,
        Role::Other,
    ];

    /// The drum part of the map (what Pulse's Kits page shows).
    pub fn is_drum(self) -> bool {
        matches!(self, Role::Kick | Role::Snare | Role::Clap | Role::Hat | Role::OpenHat | Role::Perc | Role::Ride | Role::Crash)
    }

    /// Pitched material: keys and auto-pitch apply.
    pub fn is_tonal(self) -> bool {
        matches!(self, Role::Bass | Role::Chord | Role::Lead | Role::Pad | Role::Vocal)
    }

    /// The word used in tags and searches.
    pub fn word(self) -> &'static str {
        match self {
            Role::Kick => "kick",
            Role::Snare => "snare",
            Role::Clap => "clap",
            Role::Hat => "hat",
            Role::OpenHat => "open hat",
            Role::Perc => "perc",
            Role::Ride => "ride",
            Role::Crash => "crash",
            Role::Bass => "bass",
            Role::Chord => "chords",
            Role::Lead => "lead",
            Role::Pad => "pad",
            Role::Vocal => "vocal",
            Role::Fx => "fx",
            Role::Drums => "drums",
            Role::Other => "other",
        }
    }

    pub fn index(self) -> usize {
        Role::ALL.iter().position(|r| *r == self).unwrap_or(Role::ALL.len() - 1)
    }
}

/// Length of [`Facts::timbre`].
pub const TIMBRE: usize = 16;
/// Steps of a loop's rhythm ([`Facts::rhythm`]): sixteenths of one bar of 4/4.
pub const STEPS: usize = 16;
/// Most notes kept of a tonal loop's contour.
pub const CONTOUR_NOTES: usize = 24;

/// What Dig knows of one sound, measured once per file (see [`facts::measure`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Facts {
    pub role: Role,
    /// Whether the role came from the file's name or from listening.
    pub role_from: Origin,
    /// The sound's pitch (MIDI, fractional): the fundamental of a pitched sound, the lowest note
    /// of a chord, a kick's tail. `None` for noise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch: Option<f32>,
    /// How pitched it is, 0 (noise) … 1 (a clear note).
    pub tonal: f32,
    /// Several notes at once (a chord, a pad of chords).
    #[serde(default)]
    pub poly: bool,
    /// Brightness, 0 (dark, centroid ≤ 50 Hz) … 1 (centroid ≥ 12 kHz), log scale.
    pub bright: f32,
    /// Seconds from the start of the sound to its loudest moment.
    pub attack: f32,
    /// Seconds from the loudest moment until 24 dB below it (or the end).
    pub decay: f32,
    /// Spectral flatness, 0 tonal … 1 noise.
    pub noise: f32,
    /// Loudness (LUFS, K-weighted, the loudest 400 ms; the loudest 100 ms for a short hit).
    pub loud: f32,
    /// Sample peak, dBFS.
    pub peak: f32,
    /// Share of the energy below 120 Hz (sub and body).
    pub low: f32,
    /// Compact timbre vector ([`TIMBRE`] values): 12 band levels relative to their mean, then
    /// log attack, log decay, tonal and noise. Compared after standardising over the library.
    pub timbre: Vec<f32>,
    /// Loops with a tempo: onset strength per sixteenth of a bar (0–9), bars folded together.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rhythm: Vec<u8>,
    /// Tonal loops: the melody's steps in semitones from note to note.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contour: Vec<i8>,
    /// Third-octave-ish band levels in dB (10 bands, 31 Hz … 16 kHz) for layering and gap
    /// filling.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bands: Vec<f32>,
}

/// Centre frequencies of [`Facts::bands`].
pub const BAND_HZ: [f32; 10] = [31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];

/// What Dig knows of the song: the project's key and tempo, and (from Compass, when it runs)
/// the current section's energy and band levels. Everything optional; set through setters by
/// whoever knows it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Song {
    /// Tonic pitch class and minor, when the song has a key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<(u8, bool)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bpm: Option<f64>,
    /// 0 … 1, the current section's energy (Compass).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub energy: Option<f32>,
    /// The current section's band levels in dB ([`BAND_HZ`]), for Fill my mix.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bands: Vec<f32>,
}

impl Song {
    pub fn set_key(&mut self, key: Option<(u8, bool)>) {
        self.key = key.map(|(r, m)| (r % 12, m));
    }
    pub fn set_bpm(&mut self, bpm: Option<f64>) {
        self.bpm = bpm.filter(|b| b.is_finite() && *b > 0.0);
    }
    pub fn set_energy(&mut self, energy: Option<f32>) {
        self.energy = energy.filter(|e| e.is_finite()).map(|e| e.clamp(0.0, 1.0));
    }
    pub fn set_bands(&mut self, bands: &[f32]) {
        self.bands = if bands.len() == BAND_HZ.len() && bands.iter().all(|b| b.is_finite()) { bands.to_vec() } else { vec![] };
    }
}

/// One library file as Dig sees it: its path (or factory URI) and its analysis.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sound {
    pub path: String,
    pub info: crate::sample_info::SampleInfo,
}

impl Sound {
    pub fn facts(&self) -> Option<&Facts> {
        self.info.facts.as_ref()
    }
    pub fn role(&self) -> Role {
        self.facts().map_or(Role::Other, |f| f.role)
    }
    /// The file name without folders and extension.
    pub fn stem(&self) -> &str {
        let name = self.path.rsplit(['/', '\\']).next().unwrap_or(&self.path);
        name.rsplit_once('.').map_or(name, |(s, _)| s)
    }
    /// A loop's key (from its name or its audio).
    pub fn key(&self) -> Option<(u8, bool)> {
        self.info.key.map(|k| (k.root, k.minor))
    }
    /// A one-shot's single note (pitch class), when it is a pitched one-shot.
    pub fn note(&self) -> Option<u8> {
        if self.info.key.is_some() {
            return None;
        }
        let f = self.facts()?;
        (f.role.is_tonal() && f.tonal >= facts::TONAL).then_some(())?;
        f.pitch.map(|p| (p.round() as i32).rem_euclid(12) as u8)
    }
}

#[cfg(test)]
mod tests;
