//! Chop, StinStudio's one sampler (design: the project's `stinstudio-suite/chop.md`). Every
//! recording played from keys or pads, behind a mode switch, with one parameter table.
//!
//! # Modes
//!
//! - **Slice** ([`voice`]): one recording cut into slices (transient, beat grid snapped to
//!   hits, even, manual, syllable, embedded markers: [`analysis`]); each key plays a slice with
//!   its own level, pan, pitch, formant, speed, reverse, start, delay, envelope, cutoff, choke
//!   group and one-way cut. Play modes Choke, Poly, Thru (plays on to the end of the recording)
//!   and Legato (the held voice moves to the new slice where it is), glide, roll (1/4 to 1/32 with
//!   a ramp, re-reading the voice while the key is held), Tape or Hold pitch, formant by buffer
//!   PSOLA, filter with envelope, pitch envelope, LFO, modulation oscillator (FM, AM, ring),
//!   Snap ↔ Swell, Era and Vary (fake round robin: seeded start, pitch, tone and level per hit).
//!   Re-chop ([`analysis::rechop`]) slices a print of the output again.
//! - **Multi** ([`multi`]): many recordings mapped by key and velocity (an SFZ zone map whose
//!   zones name project sources), played through the engine's multisample voice (`sfz.rs` and
//!   `keys.rs`, as Keys channels play them) hosted by the Classic engine: crossfades, round
//!   robin (Forward, or Chop's seeded Random and No repeat), release samples, keyswitches,
//!   loops, the SFZ filter, envelopes and live CCs. Pitch/Tune, Snap ↔ Swell, Velocity and
//!   Velocity Morph (a note between two velocity layers blended toward the louder one by a
//!   per-note EQ and level measured off the audio thread) reach the voice; Tone, Era, Level and Pan act
//!   after it. Without a map Multi plays the recording as Classic. [`autosample`] makes maps
//!   from any instrument channel (the engine renders it offline: `engine/autosample.rs`);
//!   [`import`] reads SFZ, SoundFont 2/3 ([`sf2`]) and Decent Sampler ([`dspreset`]) files and
//!   maps folders by file name ([`folder`]) into maps, and writes a map back out as a portable
//!   `.sfz` (`engine/chop_import.rs` makes the sources). [`stream`]: Stream mode (big
//!   recordings play from disk past their heads through per-voice lock-free rings) and Purge
//!   (only the recordings the song's notes reach are held). [`parts`]: up to eight maps, each a
//!   part chosen by MIDI channel and key range, edited in the zone editor. [`kits`]: the factory
//!   instruments the Multi presets play (Felt Keys, Choir Ahh), made by the engine itself
//!   (`engine/chop_kits.rs` renders them once into a cache and loads them as project media).
//! - **Classic** ([`classic`]): the engine's existing sampler hosted unchanged, so a sampler
//!   channel opened in Chop sounds bit-identical (tested); Start, Pitch/Tune, Snap ↔ Swell,
//!   Trigger (Gate / One-shot), Tone, Era and Level act on it only away from their neutral
//!   values. Old slice channels open with their slices played through the same engine
//!   (bit-identical) until a slice is edited.
//! - **Loop** ([`looper`]): tempo-following loop (bar-locked or from the note), six stretch
//!   algorithms, key follow and the perform keys.
//! - **Vocal**: Slice voices with the vocal face: Key fit (each hit snapped to the song key from
//!   its detected note), Character (formant and pitch together), per-hit Spread and Formant
//!   range (seeded by the hit), Throw (a per-hit send at word ends, every hit or 1 in 2 / 4, on
//!   [`Chop::throw_bus`]) and Scatter ([`analysis::scatter`], the pattern writer: allowed grid,
//!   density, avoid windows, locks, sections, seeded).
//!
//! - **Voice core for other instruments** ([`lanes::LaneSampler`]): Chop's voices as a sample
//!   layer per lane, with the same methods as Pulse's `SampleLayer` hook (Grove's sample layers
//!   can use it the same way).
//!
//! # How it runs
//!
//! Values arrive as a whole set through [`Chop::swap_data`] (a boxed `[f32; COUNT]`) or one by
//! one through `set_plugin_param`; the recording and its analysis as a boxed [`ChopData`] (built
//! and checked with [`ChopData::check`] off the audio thread). Chop's own engines run per
//! sample in voice-local or song-beat time, so the output does not depend on the block size
//! (exact; Classic matches the existing sampler, which renders in the same event pieces).
//! Continuous rows are smoothed per sample (20 ms); a mode switch releases the old engine and
//! fades it out over 30 ms; Era and play changes crossfade; every output passes [`Guard`]. No
//! allocation, lock or I/O in `process`. A data swap stops Chop's own voices at once (the
//! host swaps between notes or fades the channel).
//!
//! # Plugging in
//!
//! Chop is not visible in the studio yet. Plugging it in needs shared studio code:
//! - **Catalog / registry and channel kind**: an instrument entry (id `chop`) built from
//!   [`Chop::new`] with [`params::params`] as its plugin parameters; `ChannelSrc::Sample` gaining
//!   a `ChopState` (mode, slice table) saved by row id.
//! - **Data swap**: [`crate::processor::Instrument`] has no `swap_data`; the host needs one (or a
//!   typed hook) to hand [`Chop::swap_data`] a values box or a [`ChopData`], and the garbage
//!   ring to drop what comes back.
//! - **Workers**: running [`analysis`] (slicing, marks, key, variants via
//!   [`analysis::render_variant`] whenever tempo or key changes, Re-chop of a print) off the
//!   audio thread, and the migration that opens every sampler channel as Classic
//!   ([`ChopData::from_sampler`], old slice points included).
//! - **Song data**: the song key and scale rows (`song_key`, `scale`) and the tempo map's beat
//!   (`ProcessCtx::beat`) are inputs; Compass section tags and Lyric/Pulse busy windows go into
//!   [`analysis::Scatter`] (the engine's `chop_scatter` writes it as a pattern); Throw's bus
//!   ([`Chop::throw_bus`]) plays through Chop's own echo ([`ThrowEcho`]).
//! - **Pulse**: `impl SampleLayer for LaneSampler` (each method forwards one for one) and
//!   `Pulse::set_sample_hook(Box::new(lanes))`, with each lane's recording loaded through
//!   [`lanes::LaneSampler::set_lane`] off the audio thread.
//! - **Grove**: Loop's Texture stretch runs on a private grain reader ([`read::Texture`]); when
//!   Grove's shared grain engine lands, `looper` calls it in its place (one call site).
//! - **UI**: the tape strip, pads, Shelf, slice table, Dump to the Piano Roll, drag out MIDI,
//!   "Send slices to Pulse", multi-out per slice, Kind filter (the `kind` row is stored only),
//!   Tidy on load, Find hits, Record and Resample buttons.
//!
//! # Left to others or later
//!
//! Multi's Layer-select axis, group conditions (CC range, MIDI channel, key held), loop list
//! (ping-pong, release loops, counts, crossfades), drawn zone envelopes and interpolation are
//! played by the hosted voice (`keys_chop`, `sfz::parse_chop`); the Layer knob is row `layer`.
//! Pre-verb is Expanse's; pitch
//! correction and vocal chains Lyric's; drum kits Pulse's; the shared grain engine Grove's; the
//! roll clock Pulse's (Chop's roll is a private note-level clock); the shared mod matrix and
//! filter bank Vertex's (Chop has its own single filter, envelopes and LFO).

pub mod analysis;
pub mod autosample;
pub mod classic;
pub mod data;
pub mod dspreset;
pub mod folder;
pub mod import;
pub mod kits;
pub mod lanes;
pub mod looper;
pub mod multi;
pub mod params;
pub mod parts;
pub mod presets;
pub mod read;
pub mod sf2;
pub mod stream;
pub mod voice;

#[cfg(test)]
mod multi_tests;
#[cfg(test)]
mod parts_tests;
#[cfg(test)]
mod tests;

use crate::dsp::db_to_gain;
use crate::dsp::shared::svf::{Svf, SvfCoefs};
use crate::processor::{FxData, InstEvent, InstMsg, Instrument, NoDenormals, ProcessCtx};

use super::kit::{self, Guard, GuardResult, Smooth};
pub use data::ChopData;
use params::{self as pr, COUNT};

/// Parameter smoothing time.
const SMOOTH_MS: f32 = 20.0;
/// A mode switch fades the old engine out over this.
const MODE_FADE_S: f32 = 0.03;
/// Era and Tone changes crossfade over this.
const POST_FADE_S: f32 = 0.02;

/// Rows smoothed per sample (log-domain for the log ones).
const SMOOTHED: [usize; 18] = [
    pr::PITCH,
    pr::FORMANT,
    pr::TUNE,
    pr::CHARACTER,
    pr::GAIN,
    pr::PAN,
    pr::CUTOFF,
    pr::RESO,
    pr::FENV_AMT,
    pr::PENV_AMT,
    pr::LFO_PITCH,
    pr::LFO_CUT,
    pr::LFO_AMP,
    pr::LFO_PAN,
    pr::MOD_AMT,
    pr::MOD_RATIO,
    pr::TONE,
    pr::THROW,
];

/// Engines: Chop's voices (Slice, Vocal), the hosted sampler (Classic, Multi for now, old
/// slice channels), the loop player.
const E_VOICES: usize = 0;
const E_CLASSIC: usize = 1;
const E_LOOP: usize = 2;

/// The Era stage (vintage converter character): sample-and-hold to the era's rate, its bit
/// depth, a gentle low-pass at its band edge; crossfades between eras.
#[derive(Clone, Copy, Debug, Default)]
struct Era {
    cur: usize,
    mix: f32,
    phase: f64,
    held: [f32; 2],
    lp: [Svf; 2],
    c: SvfCoefs,
}

impl Era {
    fn spec(e: usize) -> (f64, f32) {
        match e {
            1 => (26_040.0, 12.0),
            2 => (40_000.0, 12.0),
            _ => (22_050.0, 8.0),
        }
    }

    #[inline]
    fn tick(&mut self, x: [f32; 2], target: usize, sr: f32) -> [f32; 2] {
        let step = 1.0 / (POST_FADE_S * sr);
        if target != self.cur {
            self.mix -= step;
            if self.mix <= 0.0 {
                self.mix = 0.0;
                self.cur = target;
                self.lp = [Svf::default(); 2];
                self.held = [0.0; 2];
                self.phase = 0.0;
                let (rate, _) = Self::spec(target.max(1));
                self.c = SvfCoefs::new((0.45 * rate as f32).min(0.45 * sr), 0.707, sr);
            }
        } else if self.cur != 0 && self.mix < 1.0 {
            self.mix = (self.mix + step).min(1.0);
        }
        if self.cur == 0 && self.mix <= 0.0 {
            return x;
        }
        let (rate, bits) = Self::spec(self.cur);
        self.phase += rate / sr as f64;
        if self.phase >= 1.0 {
            self.phase -= self.phase.floor();
            let q = (bits - 1.0).exp2();
            self.held = [(x[0] * q).round() / q, (x[1] * q).round() / q];
        }
        let m = self.mix;
        let mut y = [0f32; 2];
        for c in 0..2 {
            let (lp, _, _) = self.lp[c].tick(&self.c, self.held[c]);
            y[c] = x[c] * (1.0 - m) + lp * m;
        }
        y
    }
}

/// The post stage (Tone, Era) of one of Multi's parts with its own output: the same face as
/// Main's, with its own filter and converter state.
#[derive(Clone, Copy, Debug, Default)]
struct OutPost {
    tone: [[Svf; 2]; 2],
    era: Era,
    guard: Guard,
}

/// Tone at one sample: the low- or high-pass blended in as the knob leaves centre.
#[derive(Clone, Copy)]
struct ToneAt {
    lp: SvfCoefs,
    hp: SvfCoefs,
    moving: bool,
    low: bool,
    w: f32,
}

impl ToneAt {
    #[inline]
    fn tick(&self, st: &mut [[Svf; 2]; 2], y: &mut [f32; 2]) {
        for (ch, x) in y.iter_mut().enumerate() {
            let (lp, _, _) = st[0][ch].tick(&self.lp, *x);
            let (_, _, hp) = st[1][ch].tick(&self.hp, *x);
            if self.moving {
                // blended in over the first 5 % of travel: the open filters are not quite
                // transparent near Nyquist, so a hard switch would step
                let f = if self.low { lp } else { hp };
                *x += (f - *x) * self.w;
            }
        }
    }
}

pub struct Chop {
    vals: Box<[f32; COUNT]>,
    data: Box<ChopData>,
    sr: f32,
    max_block: usize,
    prepared: bool,
    sm: [Smooth; COUNT],
    pool: Option<Box<voice::Pool>>,
    looper: Option<Box<looper::Looper>>,
    classic: classic::Classic,
    sinc: Option<Box<read::Sinc>>,
    /// The engine notes go to, and each engine's fade gain and step.
    engine: usize,
    eg: [f32; 3],
    eg_step: [f32; 3],
    cl_l: Vec<f32>,
    cl_r: Vec<f32>,
    throw_l: Vec<f32>,
    throw_r: Vec<f32>,
    /// Throw's echo: the throw send played back a dotted 8th later, ping-ponged and darkening.
    echo: ThrowEcho,
    era: Era,
    /// The post stage of each part with its own output, and the frames of the last block
    /// (what [`Instrument::aux_out`] hands over).
    outs: [OutPost; parts::MAX_PARTS],
    last_n: usize,
    /// Tone's low-pass ([0]) and high-pass ([1]) per channel, always running (at their open
    /// cutoffs while Tone is centred) so a move off centre starts from a warm state.
    tone: [[Svf; 2]; 2],
    /// Their open-cutoff coefficients (20 kHz low-pass, 20 Hz high-pass), set in `prepare`.
    tone_open: [SvfCoefs; 2],
    guard: Guard,
    throw_guard: Guard,
    pedal: bool,
    bend: f32,
    hits: u32,
    free_beat: f64,
}

impl Default for Chop {
    fn default() -> Self {
        Self::new()
    }
}

impl Chop {
    pub fn new() -> Self {
        Chop {
            vals: kit::values_box::<COUNT>(pr::params()),
            data: Box::default(),
            sr: 48_000.0,
            max_block: 0,
            prepared: false,
            sm: [Smooth::default(); COUNT],
            pool: None,
            looper: None,
            classic: classic::Classic::new(),
            sinc: None,
            engine: E_VOICES,
            eg: [1.0, 0.0, 0.0],
            eg_step: [0.0; 3],
            cl_l: Vec::new(),
            cl_r: Vec::new(),
            throw_l: Vec::new(),
            throw_r: Vec::new(),
            echo: ThrowEcho::default(),
            era: Era::default(),
            outs: [OutPost::default(); parts::MAX_PARTS],
            last_n: 0,
            tone: [[Svf::default(); 2]; 2],
            tone_open: [SvfCoefs::default(); 2],
            guard: Guard::default(),
            throw_guard: Guard::default(),
            pedal: false,
            bend: 0.0,
            hits: 0,
            free_beat: 0.0,
        }
    }

    pub fn values(&self) -> &[f32; COUNT] {
        &self.vals
    }

    pub fn data(&self) -> &ChopData {
        &self.data
    }

    /// A whole value set (between blocks, or off the audio thread before `prepare`).
    pub fn set_values(&mut self, v: &[f32]) {
        for (i, d) in pr::params().iter().enumerate() {
            if let Some(&x) = v.get(i) {
                self.vals[i] = kit::sanitize_one(d, x);
            }
        }
        if !self.prepared {
            self.snap_smoothers();
        }
    }

    /// New data (between blocks or before `prepare`): returns the old one.
    pub fn set_data(&mut self, d: ChopData) -> ChopData {
        let old = std::mem::replace(&mut *self.data, d);
        self.stop_own();
        self.take_multi();
        old
    }

    /// Takes a values box (`[f32; COUNT]`) or a `ChopData` box; returns the previous one (or
    /// `data` itself when it is neither). Audio thread: move only.
    pub fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        let (changed, back) = kit::swap_values(&mut self.vals, data);
        if changed {
            for (d, x) in pr::params().iter().zip(self.vals.iter_mut()) {
                *x = kit::sanitize_one(d, *x);
            }
            return back;
        }
        let data = back?;
        match data.downcast::<ChopData>() {
            Ok(mut d) => {
                std::mem::swap(&mut d, &mut self.data);
                self.stop_own();
                self.take_multi();
                Some(d)
            }
            // Multi's part settings alone (level, pan, mute, solo, channel, range, transpose):
            // the maps keep playing, levels glide
            Err(d) => match d.downcast::<parts::Parts>() {
                Ok(p) => {
                    self.data.parts = *p;
                    self.classic.set_parts(*p, &self.data.part_info, false);
                    Some(p)
                }
                Err(d) => Some(d),
            },
        }
    }

    /// The Throw send of the last block (Vocal mode), `n` frames.
    pub fn throw_bus(&self, n: usize) -> (&[f32], &[f32]) {
        let n = n.min(self.throw_l.len());
        (&self.throw_l[..n], &self.throw_r[..n])
    }

    /// A new map's round-robin lengths (and a fresh order).
    fn take_multi(&mut self) {
        self.classic.rr.len = self.data.multi.map_or([1; 128], |m| m.rr_len);
        self.classic.rr.reset();
        let d = &*self.data;
        self.classic.set_parts(d.parts, &d.part_info, true);
    }

    fn stop_own(&mut self) {
        if let Some(p) = self.pool.as_mut() {
            p.kill_all();
        }
        if let Some(l) = self.looper.as_mut() {
            l.kill_all();
        }
    }

    fn snap_smoothers(&mut self) {
        for &i in &SMOOTHED {
            let v = self.smooth_target(i);
            self.sm[i].snap(v);
        }
    }

    fn smooth_target(&self, i: usize) -> f32 {
        let v = self.vals[i];
        if pr::params()[i].log {
            v.max(1e-6).log2()
        } else {
            v
        }
    }

    #[inline]
    fn sv(&self, i: usize) -> f32 {
        let v = self.sm[i].value();
        if pr::params()[i].log {
            v.exp2()
        } else {
            v
        }
    }

    fn mode(&self) -> usize {
        kit::choice(self.vals[pr::MODE], pr::MODES.len())
    }

    /// Which engine a mode plays through.
    fn engine_of(&self, mode: usize) -> usize {
        let compat = self.data.hosted.as_ref().is_some_and(|h| h.compat_slices);
        match mode {
            pr::MODE_CLASSIC | pr::MODE_MULTI => E_CLASSIC,
            pr::MODE_SLICE if compat => E_CLASSIC,
            pr::MODE_LOOP => E_LOOP,
            _ => E_VOICES,
        }
    }

    fn release_engine(&mut self, e: usize) {
        match e {
            E_VOICES => {
                if let Some(p) = self.pool.as_mut() {
                    p.release_all();
                }
            }
            E_CLASSIC => self.classic.release_all(),
            _ => {
                if let Some(l) = self.looper.as_mut() {
                    l.release_all();
                }
            }
        }
    }

    fn kill_engine(&mut self, e: usize) {
        match e {
            E_VOICES => {
                if let Some(p) = self.pool.as_mut() {
                    p.kill_all();
                }
            }
            E_CLASSIC => self.classic.silence(),
            _ => {
                if let Some(l) = self.looper.as_mut() {
                    l.kill_all();
                }
            }
        }
    }

    fn classic_offsets(&self) -> classic::Offsets {
        classic::Offsets {
            start: self.vals[pr::START] / 100.0,
            semis: self.vals[pr::PITCH] + self.vals[pr::TUNE] / 100.0,
            snap: self.vals[pr::SNAP] / 100.0,
            interp: Some(kit::choice(self.vals[pr::INTERP_ROW], pr::INTERP.len()) as u8),
        }
    }

    /// A seeded number −1..1 for hit `n` and stream `k`.
    fn hash(&self, n: u32, k: u32) -> f32 {
        let mut x = n.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B) ^ (self.vals[pr::SEED] as u32).wrapping_mul(0xC2B2_AE35);
        x ^= x >> 16;
        x = x.wrapping_mul(0x7feb_352d);
        x ^= x >> 15;
        x = x.wrapping_mul(0x846c_a68b);
        x ^= x >> 16;
        (x >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    }

    fn loop_live(&self, beat: f64, bpm: f64) -> looper::LoopLive {
        let v = &self.vals;
        let mut shift = self.sv(pr::PITCH) + self.sv(pr::TUNE) / 100.0 + self.bend;
        if v[pr::KEY_FOLLOW] >= 0.5 {
            let src = if v[pr::SRC_KEY_ROW] >= 1.0 { Some(v[pr::SRC_KEY_ROW] as i32 - 1) } else { self.data.key.map(|k| k as i32) };
            if let Some(src) = src {
                let d = (v[pr::SONG_KEY_ROW] as i32 - src).rem_euclid(12);
                shift += if d >= 6 { d - 12 } else { d } as f32;
            }
        }
        let roll = pr::ROLL_BEATS[kit::choice(v[pr::ROLL_ROW], pr::ROLL.len())];
        looper::LoopLive {
            beat,
            bpm,
            shift,
            formant: self.sv(pr::FORMANT),
            cutoff: self.sv(pr::CUTOFF),
            reso: self.sv(pr::RESO) / 100.0,
            filter: kit::choice(v[pr::FILTER_ROW], pr::FILTER.len()) as u8,
            algo: kit::choice(v[pr::STRETCH_ROW], pr::STRETCH.len()) as u8,
            from_note: v[pr::LOOP_START_ROW] >= 0.5,
            beats: self.data.beats(v[pr::LOOP_BEATS]),
            stutter: if roll > 0.0 { roll } else { 0.25 },
            interp: kit::choice(v[pr::INTERP_ROW], pr::INTERP.len()) as u8,
        }
    }

    /// A note for Chop's own voices (Slice, Vocal).
    fn voice_note_on(&mut self, key: u8, vel: f32, id: i32, tuning: f32) {
        let si = key as i32 - self.data.base_key as i32;
        if si < 0 || si as usize >= self.data.slices.len() {
            return;
        }
        let si = si as usize;
        let sl = self.data.slices[si];
        let v = &*self.vals;
        let sr = self.sr;
        let vocal = self.mode() == pr::MODE_VOCAL;
        self.hits = self.hits.wrapping_add(1);
        let n = self.hits;
        let vary = v[pr::VARY] / 100.0;
        let (env, punch) = voice::shaped_env(v, Some(&sl), v[pr::SNAP] / 100.0, sr);
        let va = v[pr::VEL_AMT] / 100.0;
        let mut gain = ((1.0 - va) + va * vel.clamp(0.0, 1.0)) * db_to_gain(sl.gain_db);
        let mut pitch = sl.pitch + if tuning.is_finite() { tuning.clamp(-1200.0, 1200.0) / 100.0 } else { 0.0 };
        let mut formant = sl.formant;
        let mut pan = sl.pan;
        let mut start = v[pr::START] / 100.0;
        let mut tone = 1.0;
        if vary > 0.0 {
            pitch += 0.15 * vary * self.hash(n, 1);
            tone = (0.3 * vary * self.hash(n, 2)).exp2();
            gain *= db_to_gain(1.5 * vary * self.hash(n, 3));
            let len = (sl.end - sl.start).max(1) as f32;
            start += (0.005 * self.data.audio.as_ref().map_or(48_000.0, |a| a.sr as f32) / len) * vary * (0.5 + 0.5 * self.hash(n, 4));
        }
        let mut throw = 0.0;
        if vocal {
            pan += v[pr::SPREAD] / 100.0 * self.hash(n, 5);
            formant += v[pr::FORMANT_RANGE] * self.hash(n, 6);
            let t = v[pr::THROW] / 100.0;
            let on = match kit::choice(v[pr::THROW_ON_ROW], pr::THROW_ON.len()) {
                0 => sl.word_end,
                1 => true,
                2 => n % 2 == 0,
                _ => n % 4 == 0,
            };
            if t > 0.0 && on {
                throw = 1.0;
            }
        }
        // Key fit (Slice and Vocal): the hit lands on the nearest note of the song's scale
        if v[pr::KEY_FIT] >= 0.5 && sl.note.is_finite() {
            let ch = if vocal { v[pr::CHARACTER] / 100.0 * 3.0 } else { 0.0 };
            let base = sl.note + v[pr::PITCH] + v[pr::TUNE] / 100.0 + pitch + ch;
            let scale = pr::SCALE_IDS[kit::choice(v[pr::SCALE_ROW], pr::SCALE.len())];
            let target = crate::pitch::snap(base, v[pr::SONG_KEY_ROW] as u32, crate::pitch::scale_mask(scale));
            pitch += target - base;
        }
        let hold = v[pr::PITCH_MODE_ROW] >= 0.5;
        let form_total = formant + v[pr::FORMANT] + if vocal { v[pr::CHARACTER] / 100.0 * 4.0 } else { 0.0 };
        let play = kit::choice(v[pr::PLAY_ROW], pr::PLAY.len());
        let ns = voice::NoteSet {
            env: Some(env),
            punch,
            hold_mode: hold,
            psola: form_total.abs() > 1e-4,
            thru: play == pr::PLAY_THRU,
            one_shot: v[pr::TRIGGER_ROW] >= 0.5,
            gain,
            pan,
            pitch,
            formant,
            glide_from: 0.0,
            glide_len: v[pr::GLIDE] * 0.001 * sr,
            start_frac: start,
            tone,
            throw,
        };
        if let Some(p) = self.pool.as_mut() {
            p.note_on(&self.data, si, key, id, play, ns, &self.vals[..]);
        }
    }

    fn own_event(&mut self, msg: &InstMsg, beat: f64, bpm: f64) {
        match *msg {
            InstMsg::NoteOn { key, vel, id, tuning } => {
                if self.engine == E_LOOP {
                    let live = self.loop_live(beat, bpm);
                    let Some(l) = self.looper.as_mut() else { return };
                    if key >= looper::PERFORM_KEY && self.vals[pr::PERFORM] >= 0.5 {
                        l.perform((key - looper::PERFORM_KEY) as usize, true, beat, &live);
                    } else {
                        let va = self.vals[pr::VEL_AMT] / 100.0;
                        l.note_on(key, (1.0 - va) + va * vel.clamp(0.0, 1.0), id, beat);
                    }
                } else {
                    self.voice_note_on(key, vel, id, tuning);
                }
            }
            InstMsg::NoteOff { key, id } => {
                if self.engine == E_LOOP {
                    let live = self.loop_live(beat, bpm);
                    let Some(l) = self.looper.as_mut() else { return };
                    if key >= looper::PERFORM_KEY && self.vals[pr::PERFORM] >= 0.5 {
                        l.perform((key - looper::PERFORM_KEY) as usize, false, beat, &live);
                    } else if self.vals[pr::TRIGGER_ROW] < 0.5 {
                        l.note_off(key, id);
                    }
                } else if let Some(p) = self.pool.as_mut() {
                    p.note_off(key, id, self.pedal);
                }
            }
            InstMsg::Control { cc, value } => match cc {
                64 => {
                    self.pedal = value >= 0.5;
                    if !self.pedal {
                        if let Some(p) = self.pool.as_mut() {
                            p.pedal_up();
                        }
                    }
                }
                120 | 123 => {
                    if let Some(p) = self.pool.as_mut() {
                        p.release_all();
                    }
                    if let Some(l) = self.looper.as_mut() {
                        l.release_all();
                    }
                }
                _ => {}
            },
            InstMsg::Bend(v) => {
                let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.5 };
                self.bend = (v - 0.5) * 2.0 * crate::midi::BEND_RANGE;
            }
        }
    }

    fn reset_all(&mut self) {
        self.stop_own();
        self.classic.silence();
        self.era = Era::default();
        self.echo.clear();
        self.tone = [[Svf::default(); 2]; 2];
        for o in self.outs.iter_mut() {
            o.tone = [[Svf::default(); 2]; 2];
            o.era = Era::default();
        }
        self.snap_smoothers();
    }
}

impl Instrument for Chop {
    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        let sr = if sample_rate.is_finite() && sample_rate > 0.0 { sample_rate } else { 48_000.0 };
        self.sr = sr;
        self.tone_open = [SvfCoefs::new(20_000f32.min(0.45 * sr), 0.707, sr), SvfCoefs::new(20.0, 0.707, sr)];
        self.max_block = max_block.max(1);
        self.pool = Some(Box::new(voice::Pool::new(sr)));
        self.looper = Some(Box::new(looper::Looper::new(sr)));
        self.classic.prepare(sr, self.max_block);
        self.sinc = Some(Box::new(read::Sinc::new()));
        // the hosted voices' Eco/Best reads share one table: made here, off the audio thread
        let _ = crate::keys_chop::sinc();
        self.cl_l = vec![0.0; self.max_block];
        self.cl_r = vec![0.0; self.max_block];
        self.throw_l = vec![0.0; self.max_block];
        self.throw_r = vec![0.0; self.max_block];
        self.echo.prepare(sr);
        for s in &mut self.sm {
            s.set_time(SMOOTH_MS, sr);
        }
        self.snap_smoothers();
        self.engine = self.engine_of(self.mode());
        self.eg = [0.0; 3];
        self.eg[self.engine] = 1.0;
        self.eg_step = [0.0; 3];
        self.era = Era::default();
        self.tone = [[Svf::default(); 2]; 2];
        self.outs = [OutPost::default(); parts::MAX_PARTS];
        self.prepared = true;
    }

    fn process(&mut self, events: &[InstEvent], l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        let _nd = NoDenormals::new();
        let n = l.len().min(r.len());
        l.fill(0.0);
        r.fill(0.0);
        // a part's own output holds only what this block puts there
        self.classic.aux_on = [false; parts::MAX_PARTS];
        self.last_n = 0;
        if !self.prepared || n == 0 || n > self.max_block {
            return;
        }
        self.last_n = n;
        let sr = self.sr;
        let bpm = if ctx.bpm.is_finite() && ctx.bpm > 1.0 { ctx.bpm } else { 120.0 };
        let beat0 = if ctx.playing && ctx.beat.is_finite() { ctx.beat } else { self.free_beat };
        let dbeat = bpm / 60.0 / sr as f64;
        self.free_beat = beat0 + n as f64 * dbeat;
        // mode switch: the old engine lets go and fades out
        let want = self.engine_of(self.mode());
        if want != self.engine {
            let old = self.engine;
            self.release_engine(old);
            self.eg_step[old] = -1.0 / (MODE_FADE_S * sr);
            self.engine = want;
            self.eg_step[want] = 0.0;
            self.eg[want] = 1.0;
        }
        for &i in &SMOOTHED {
            let t = self.smooth_target(i);
            self.sm[i].set(t);
        }
        // Multi (a hosted zone map): the face's pitch, Snap ↔ Swell, Velocity and round-robin
        // order reach the multisample voice; a sampler channel never takes this path
        if let Some(mi) = self.data.multi {
            let k = self.vals[pr::SNAP] / 100.0;
            let knobs = classic::MultiKnobs {
                semis: self.sm[pr::PITCH].value() + self.sm[pr::TUNE].value() / 100.0,
                attack: if k > 0.0 { 0.4 * k } else { 0.0 },
                release: if k == 0.0 {
                    -1.0
                } else if k < 0.0 {
                    (mi.release * (1.0 + 0.8 * k)).max(0.005)
                } else {
                    mi.release + 1.5 * k
                },
                interp: kit::choice(self.vals[pr::INTERP_ROW], pr::INTERP.len()) as u8,
            };
            let d = &mut *self.data;
            if let Some(h) = d.hosted.as_mut() {
                classic::Classic::multi_knobs(h, &knobs);
                // later parts: the same face, each with its own map's typical release
                for (i, pi) in d.part_info.iter().enumerate().skip(1) {
                    let release = if knobs.release < 0.0 {
                        -1.0
                    } else if k < 0.0 {
                        (pi.release * (1.0 + 0.8 * k)).max(0.005)
                    } else {
                        pi.release + 1.5 * k
                    };
                    classic::Classic::multi_knobs_at(h, i, &classic::MultiKnobs { release, ..knobs });
                }
            }
            // the Layer knob drives the Layer-select axis of every map that follows it
            let mut layer = 0u128;
            for m in std::iter::once(&mi).chain(self.data.part_info.iter().skip(1)) {
                if let Some(a) = m.layer.filter(|a| a.knob) {
                    layer |= 1u128 << (a.cc & 127);
                }
            }
            self.classic.set_layer(layer, self.vals[pr::LAYER] / 127.0);
            self.classic.vel_amt = self.vals[pr::VEL_AMT] / 100.0;
            self.classic.morph = self.vals[pr::MORPH] / 100.0;
            self.classic.rr.mode = kit::choice(self.vals[pr::RR_ROW], pr::RR_ORDER.len());
            self.classic.rr.seed = self.vals[pr::SEED] as u32;
            for (i, r) in self.classic.part_rr.iter_mut().enumerate().skip(1) {
                r.mode = self.classic.rr.mode;
                r.seed = (self.vals[pr::SEED] as u32).wrapping_add(i as u32 * 0x9E37);
            }
        }
        // the hosted sampler renders its block in event pieces
        let compat = self.data.hosted.as_ref().is_some_and(|h| h.compat_slices) && self.mode() == pr::MODE_SLICE;
        let classic_on = self.engine == E_CLASSIC || self.eg[E_CLASSIC] > 0.0;
        if classic_on {
            self.cl_l[..n].fill(0.0);
            self.cl_r[..n].fill(0.0);
            self.classic.one_shot = self.vals[pr::TRIGGER_ROW] >= 0.5;
            let off = self.classic_offsets();
            let evs: &[InstEvent] = if self.engine == E_CLASSIC { events } else { &[] };
            if let Some(h) = self.data.hosted.as_mut() {
                self.classic.process(h, evs, &mut self.cl_l[..n], &mut self.cl_r[..n], bpm, compat, &off);
            }
        }
        self.throw_l[..n].fill(0.0);
        self.throw_r[..n].fill(0.0);
        let v = *self.vals;
        let set = voice::Set {
            filter: kit::choice(v[pr::FILTER_ROW], pr::FILTER.len()) as u8,
            mod_type: kit::choice(v[pr::MOD_TYPE_ROW], pr::MOD_TYPE.len()) as u8,
            lfo_shape: kit::choice(v[pr::LFO_SHAPE], 8) as u8,
            lfo_hz: v[pr::LFO_RATE],
            lfo_beats: pr::LFO_SYNC_BEATS[kit::choice(v[pr::LFO_SYNC_ROW], pr::LFO_SYNC.len())],
            fenv_decay: v[pr::FENV_DECAY],
            penv_decay: v[pr::PENV_DECAY],
            interp: kit::choice(v[pr::INTERP_ROW], pr::INTERP.len()) as u8,
            roll_step: pr::ROLL_BEATS[kit::choice(v[pr::ROLL_ROW], pr::ROLL.len())],
            ramp: v[pr::RAMP] / 100.0,
        };
        let era_t = kit::choice(v[pr::ERA_ROW], pr::ERA.len());
        if let Some(lp) = self.looper.as_mut() {
            lp.envp = voice::shaped_env(&v[..], None, v[pr::SNAP] / 100.0, sr).0;
        }
        let vocal = self.mode() == pr::MODE_VOCAL;
        let any_out = self.classic.aux_on.iter().any(|&x| x);
        let mut k = 0;
        for i in 0..n {
            let beat = beat0 + i as f64 * dbeat;
            if self.engine != E_CLASSIC {
                while k < events.len() && (events[k].offset as usize) <= i {
                    let m = events[k].msg;
                    self.own_event(&m, beat, bpm);
                    k += 1;
                }
            }
            for &j in &SMOOTHED {
                self.sm[j].next();
            }
            let mut y = [0f32; 2];
            let mut th = [0f32; 2];
            let sinc = self.sinc.as_deref();
            if self.eg[E_VOICES] > 0.0 {
                if let (Some(p), Some(sinc)) = (self.pool.as_mut(), sinc) {
                    if p.active() {
                        let live = voice::Live {
                            pitch: self.sm[pr::PITCH].value() + self.sm[pr::TUNE].value() / 100.0 + self.bend,
                            formant: self.sm[pr::FORMANT].value(),
                            character: if vocal { self.sm[pr::CHARACTER].value() / 100.0 } else { 0.0 },
                            cutoff: self.sm[pr::CUTOFF].value().exp2(),
                            reso: self.sm[pr::RESO].value() / 100.0,
                            fenv: self.sm[pr::FENV_AMT].value(),
                            penv: self.sm[pr::PENV_AMT].value(),
                            lfo_pitch: self.sm[pr::LFO_PITCH].value(),
                            lfo_cut: self.sm[pr::LFO_CUT].value(),
                            lfo_amp: self.sm[pr::LFO_AMP].value() / 100.0,
                            lfo_pan: self.sm[pr::LFO_PAN].value() / 100.0,
                            mod_amt: self.sm[pr::MOD_AMT].value() / 100.0,
                            mod_ratio: self.sm[pr::MOD_RATIO].value().exp2(),
                            bpm,
                        };
                        let mut vy = [0f32; 2];
                        p.tick(&self.data, &live, &set, sinc, &mut vy, &mut th);
                        let g = self.eg[E_VOICES];
                        y[0] += vy[0] * g;
                        y[1] += vy[1] * g;
                        let t = self.sm[pr::THROW].value() / 100.0 * g;
                        th[0] *= t;
                        th[1] *= t;
                    }
                }
            }
            if self.eg[E_LOOP] > 0.0 {
                let live = self.loop_live(beat, bpm);
                if let (Some(lp), Some(sinc)) = (self.looper.as_mut(), self.sinc.as_deref()) {
                    if lp.active() {
                        let mut ly = [0f32; 2];
                        lp.tick(&self.data, &live, sinc, &mut ly);
                        let g = self.eg[E_LOOP];
                        y[0] += ly[0] * g;
                        y[1] += ly[1] * g;
                    }
                }
            }
            let g_classic = self.eg[E_CLASSIC];
            if classic_on {
                let g = g_classic;
                if g == 1.0 {
                    y[0] += self.cl_l[i];
                    y[1] += self.cl_r[i];
                } else {
                    y[0] += self.cl_l[i] * g;
                    y[1] += self.cl_r[i] * g;
                }
            }
            // engine fades
            for e in 0..3 {
                if self.eg_step[e] != 0.0 {
                    self.eg[e] += self.eg_step[e];
                    if self.eg[e] <= 0.0 {
                        self.eg[e] = 0.0;
                        self.eg_step[e] = 0.0;
                        self.kill_engine(e);
                    }
                }
            }
            // post: tone, era, level and pan
            let tone = self.sm[pr::TONE].value();
            // the side not in use idles at its open cutoff, so either can take over click-free
            let moving = tone.abs() > 1e-3;
            let low = tone < 0.0;
            let (c_lp, c_hp) = if !moving {
                (self.tone_open[0], self.tone_open[1])
            } else {
                let fc = if low { 20_000.0 * (tone / 100.0 * 8.0).exp2() } else { 20.0 * (tone / 100.0 * 9.0).exp2() };
                let c = SvfCoefs::new(fc.clamp(20.0, 0.45 * sr), 0.707, sr);
                if low {
                    (c, self.tone_open[1])
                } else {
                    (self.tone_open[0], c)
                }
            };
            let tat = ToneAt { lp: c_lp, hp: c_hp, moving, low, w: (tone.abs() * 0.2).min(1.0) };
            tat.tick(&mut self.tone, &mut y);
            y = self.era.tick(y, era_t, sr);
            let gs = &self.sm[pr::GAIN];
            let ps = &self.sm[pr::PAN];
            let face = !(gs.value() == 0.0 && ps.value() == 0.0);
            let (fl, fr) = if face {
                let g = db_to_gain(gs.value());
                let (pl, pr_) = crate::synth::pan_gains(ps.value() / 100.0);
                (g * pl, g * pr_)
            } else {
                (1.0, 1.0)
            };
            if face {
                y[0] *= fl;
                y[1] *= fr;
                let g = db_to_gain(gs.value());
                th[0] *= g;
                th[1] *= g;
            }
            // Multi's parts with their own outputs: the same engine fade and face, each with
            // its own Tone and Era state
            if any_out {
                for (p, o) in self.outs.iter_mut().enumerate() {
                    if !self.classic.aux_on[p] {
                        continue;
                    }
                    let (al, ar) = &mut self.classic.aux[p];
                    let mut x = [al[i] * g_classic, ar[i] * g_classic];
                    tat.tick(&mut o.tone, &mut x);
                    x = o.era.tick(x, era_t, sr);
                    if face {
                        x[0] *= fl;
                        x[1] *= fr;
                    }
                    al[i] = x[0];
                    ar[i] = x[1];
                }
            }
            l[i] = y[0];
            r[i] = y[1];
            self.throw_l[i] = th[0];
            self.throw_r[i] = th[1];
        }
        // events for the voices that came after the last sample (offsets past the block)
        if self.engine != E_CLASSIC {
            while k < events.len() {
                let m = events[k].msg;
                self.own_event(&m, beat0 + n as f64 * dbeat, bpm);
                k += 1;
            }
        }
        // Throw: the send's echo joins the output (the dry hit stays where it is)
        self.echo.process(&self.throw_l[..n], &self.throw_r[..n], &mut l[..n], &mut r[..n], bpm);
        let mut fault = self.guard.process(l, r) == GuardResult::Fault;
        for (p, o) in self.outs.iter_mut().enumerate() {
            if self.classic.aux_on[p] {
                let (al, ar) = &mut self.classic.aux[p];
                fault |= o.guard.process(&mut al[..n], &mut ar[..n]) == GuardResult::Fault;
            }
        }
        if fault {
            self.reset_all();
        }
        let (tl, tr) = (&mut self.throw_l[..n], &mut self.throw_r[..n]);
        let _ = self.throw_guard.process(tl, tr);
    }

    fn set_plugin_param(&mut self, param_id: u32, normalized: f32) {
        let i = param_id as usize;
        if let Some(d) = pr::params().get(i) {
            self.vals[i] = kit::from_normalized(d, normalized);
        }
    }
    /// The host's data hand-over (a values box or a [`ChopData`]), as [`Chop::swap_data`].
    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        Chop::swap_data(self, data)
    }

    /// A live key's MIDI channel: Multi's parts pick by it.
    fn note_channel(&mut self, id: i32, ch: u8) {
        self.classic.note_channel(id, ch);
    }

    /// Part `k`'s own output (Multi's parts with their own outputs), when it played this block.
    fn aux_out(&self, k: usize) -> Option<(&[f32], &[f32])> {
        let n = self.last_n;
        if n == 0 || !self.classic.aux_on.get(k).copied().unwrap_or(false) {
            return None;
        }
        let (l, r) = self.classic.aux.get(k)?;
        Some((l.get(..n)?, r.get(..n)?))
    }
}

/// Throw's echo (Vocal mode): what the throw send carries comes back a dotted 8th later, crossing
/// sides on each repeat (ping-pong) and darkening as it fades, the way a vocal throw to a delay
/// sounds. Its buffers are made in `prepare`.
#[derive(Default)]
struct ThrowEcho {
    l: Vec<f32>,
    r: Vec<f32>,
    pos: usize,
    sr: f32,
    lp: [f32; 2],
}

impl ThrowEcho {
    const FEEDBACK: f32 = 0.42;
    const SECONDS: f32 = 2.5;

    fn prepare(&mut self, sr: f32) {
        let n = ((Self::SECONDS * sr) as usize).max(16);
        self.l = vec![0.0; n];
        self.r = vec![0.0; n];
        self.pos = 0;
        self.sr = sr;
        self.lp = [0.0; 2];
    }

    fn clear(&mut self) {
        self.l.fill(0.0);
        self.r.fill(0.0);
        self.lp = [0.0; 2];
    }

    fn process(&mut self, tl: &[f32], tr: &[f32], l: &mut [f32], r: &mut [f32], bpm: f64) {
        let len = self.l.len();
        if len == 0 {
            return;
        }
        let delay = ((0.75 * 60.0 / bpm.max(1.0)) as f32 * self.sr).round().clamp(1.0, (len - 1) as f32) as usize;
        let k = 1.0 - (-std::f32::consts::TAU * 3500.0 / self.sr.max(1.0)).exp();
        for i in 0..l.len().min(tl.len()) {
            let at = (self.pos + len - delay) % len;
            let (dl, dr) = (self.l[at], self.r[at]);
            self.lp[0] += k * (dr - self.lp[0]);
            self.lp[1] += k * (dl - self.lp[1]);
            // ping-pong: each side's repeat feeds the other
            self.l[self.pos] = crate::dsp::flush(tl[i] + self.lp[0] * Self::FEEDBACK);
            self.r[self.pos] = crate::dsp::flush(tr[i] + self.lp[1] * Self::FEEDBACK);
            l[i] += dl;
            r[i] += dr;
            self.pos = (self.pos + 1) % len;
        }
    }
}
