//! **Lyric**: the suite's vocal flagship (lyric.md). Everything a voice needs except EQ (Carve),
//! dynamics and de-essing (Grip) and space (Expanse): one insert, one mode switch.
//!
//! Modes (row `mode`):
//! - **Tune** ([`tune`]): live pitch correction on the engine corrector's algorithm, plus song
//!   key/scale/chord follow, scale strip, reference pitch, Classic, Live, MIDI targets, Keep in
//!   key, Vibrato −100..+100 %, Make vibrato, formant (throat length) and formant hold.
//! - **Edit** ([`edit`]): the note editor's engine (analysis, per-note edits, macros, render) off
//!   the audio thread; the insert plays the latest render (swapped in through `swap_data`), A/B.
//! - **Voice** ([`voice`]): pitch, formant, Transpose / Quantize / Robot, drive, up to four
//!   harmony voices (scale, semitones, chord, MIDI) with per-voice formant, pan, level, solo,
//!   loose timing and pitch, and an envelope, gate, low/high cut and width on the stack.
//! - **Level** ([`level`]): the engine Vocal Leveler, plus Music (the target follows the beat on
//!   the sidechain, ±6 dB, never riding silence) and Sensitivity.
//! - **Clean** ([`clean`]): de-hum, mouth clicks, hiss and tones with a floor curve, breaths,
//!   Speech or Singing, Listen to what is removed.
//! - **Talk** ([`talk`]): the engine Vocoder's Bank and Tube, plus Bits, Choir and Flesh, MIDI and
//!   Key carriers.
//! - **Legacy** ([`legacy`]): Engine Tune, Engine Voice, Engine Leveler, Engine Denoise and Engine
//!   Vocoder, each running the old code exactly (bit-identical, tested).
//!
//! Every mode but Legacy then has Mix (against the input, delayed by the mode's latency), the
//! vocal **throw** ([`throw`], an embedded Expanse) and Output. Mode and Legacy-flavour switches
//! crossfade over 20 ms. Rows are read every 32 samples (the control tick) with continuous rows
//! smoothed over ~20 ms, so the output does not depend on the block size. Output through
//! `kit::Guard`; a non-finite block resets the state (the suite's fault fuse).
//!
//! Song data rides in rows (`song_key`, `song_scale`, `song_chord`); MIDI notes (Tune's MIDI
//! targets, harmony MIDI voices, Talk's MIDI carrier) arrive through [`Lyric::note_on`] /
//! [`Lyric::note_off`].
//!
//! # Plugging in
//! - Catalog / `FxKind::Lyric` / device registry, the ink-on-a-staff face, tooltips, Instances
//!   drawer and the deep pages.
//! - Project migration: `tune`, `voice`, `rider`, `denoise`, `vocoder` inserts → Lyric Legacy with
//!   their values in the `ltune.*` … `lvocoder.*` rows ([`params::legacy_rows`]).
//! - The engine filling `song_key`, `song_scale` (as `catalog::param_block_in`) and `song_chord`
//!   (from `song_harmony` at the playhead), and calling `note_on` / `note_off` from the track's
//!   MIDI (`note_events`, Wave 0).
//! - Edit: reading the track's clips from the insert's UI, the note-blob screen, running
//!   [`edit::EditTake`] on a worker and sending its render as `Box<EditRender>` through
//!   `swap_data`; `editTune` op and CLI stay as they are; note length stretch via the engine's
//!   warp; Tune to Reference (`reference.rs`) and chord snap from `song_harmony` in the editor.
//! - Auto Vocal rebuilt as Lyric Level → Grip → Lyric Tune; Level's automation write and Bake
//!   (`rider_bake.rs`) for Lyric rows; Explain text on the face ([`Lyric::plain_words`]).
//! - `sets_latency` for the catalog ([`params::sets_latency`]); bypass/latency fixture tests.
//! - Polyphonic Chords analysis (M3, `poly.rs`), auto key detection from the vocal.

pub mod clean;
pub mod edit;
pub mod legacy;
pub mod level;
pub mod params;
pub mod presets;
pub mod talk;
pub mod throw;
pub mod tune;
pub mod voice;

#[cfg(test)]
mod tests;

use clean::{CleanMode, CleanSet};
use edit::{EditPlay, EditRender};
use legacy::Legacy;
use level::{LevelMode, LevelSet};
use params::*;
use talk::{TalkMode, TalkSet};
use throw::{Throw, ThrowSet};
use tune::{Corrector, TuneSet};
use voice::{HarmVoice, VoiceMode, VoiceSet, HARM};

use crate::dsp::db_to_gain;
use crate::dsp::suite::kit::{self, choice, from_normalized, Guard, GuardResult};
use crate::processor::{FxData, NoDenormals, ProcessCtx, Processor, Sidechain, METERS};

/// Control tick, samples.
pub const CTRL: usize = 32;
const SMOOTH_MS: f32 = 20.0;
const XFADE_MS: f32 = 20.0;
/// Units: modes 0..=5, then Legacy flavours as 6 + flavour.
const UNIT_LEGACY: usize = MODE_LEGACY;

/// Rows that are masks or song data: never smoothed.
fn snapped(i: usize) -> bool {
    matches!(i, idx::SONG_CHORD | idx::REMOVED | idx::THROUGH)
}

pub fn unit_of(v: &[f32; N]) -> usize {
    let m = choice(v[idx::MODE], MODES.len());
    if m == MODE_LEGACY {
        UNIT_LEGACY + choice(v[idx::LEGACY], LEGACY_NAMES.len())
    } else {
        m
    }
}

/// The song key (0..11) Key and Scale resolve to, and the scale id.
pub fn key_scale(v: &[f32]) -> (u32, u32) {
    let kr = choice(v[idx::KEY], KEYS.len());
    let key = if kr == 0 { choice(v[idx::SONG_KEY], SONG_KEYS.len()).saturating_sub(1) as u32 } else { (kr - 1) as u32 };
    let sr = choice(v[idx::SCALE], SCALES.len());
    let scale = if sr == 0 { choice(v[idx::SONG_SCALE], SONG_SCALES.len()).saturating_sub(1) as u32 } else { (sr - 1) as u32 };
    (key, scale)
}

pub fn tune_set(v: &[f32]) -> TuneSet {
    let (key, scale) = key_scale(v);
    let amount = v[TUNE_AMOUNT].clamp(0.0, 100.0) / 100.0;
    let character = choice(v[TUNE_CHARACTER], TUNE_CHARACTERS.len());
    let style_shift = match character {
        2 => 7.0,
        3 => -7.0,
        _ => 0.0,
    } * amount;
    let style_formant = match character {
        2 => 3.0,
        3 => -3.0,
        _ => 0.0,
    } * amount;
    TuneSet {
        key,
        mask: tune::strip_mask(key, scale, mask_of(v[idx::REMOVED])),
        through: mask_of(v[idx::THROUGH]),
        chord: mask_of(v[idx::SONG_CHORD]),
        chord_amt: v[idx::CHORD] / 100.0,
        retune_ms: v[idx::SPEED].max(0.0),
        amount,
        humanize: v[idx::HUMANIZE] / 100.0,
        flex: v[idx::FLEX] / 100.0,
        vibrato: v[idx::VIBRATO] / 100.0,
        formant: (v[idx::FORMANT] + style_formant).clamp(-12.0, 12.0),
        fhold: choice(v[idx::FHOLD], 2) == 1,
        transpose: (v[idx::TRANSPOSE] + style_shift).clamp(-12.0, 12.0),
        keep: choice(v[idx::KEEP], 2) == 1,
        classic: choice(v[idx::FLAVOUR], 2) == 1,
        live: choice(v[idx::DETECT], 2) == 1,
        midi: choice(v[idx::NOTES], 2) == 1,
        ref_hz: v[idx::REF],
        range: tune::input_range(choice(v[idx::INPUT], INPUTS.len())),
        mv_depth: v[idx::MV_DEPTH],
        mv_rate: v[idx::MV_RATE],
        mv_delay: v[idx::MV_DELAY] / 1000.0,
        mv_onset: v[idx::MV_ONSET] / 1000.0,
        mv_shape: choice(v[idx::MV_SHAPE], VIB_SHAPES.len()),
    }
}

pub fn voice_set(v: &[f32]) -> VoiceSet {
    let (key, scale) = key_scale(v);
    let mut voices = [HarmVoice::default(); HARM];
    for (k, hv) in voices.iter_mut().enumerate() {
        *hv = HarmVoice {
            on: choice(v[hrow(k, idx::H_ON)], 2) == 1,
            kind: choice(v[hrow(k, idx::H_TYPE)], HARM_TYPES.len()),
            interval: v[hrow(k, idx::H_INTERVAL)],
            formant: v[hrow(k, idx::H_FORMANT)],
            pan: v[hrow(k, idx::H_PAN)],
            level_db: v[hrow(k, idx::H_LEVEL)],
            solo: choice(v[hrow(k, idx::H_SOLO)], 2) == 1,
        };
    }
    VoiceSet {
        pitch: v[idx::V_PITCH],
        formant: v[idx::V_FORMANT],
        style: choice(v[idx::V_STYLE], STYLES.len()),
        link: choice(v[idx::V_LINK], 2) == 1,
        drive_db: v[idx::V_DRIVE].max(0.0),
        harmony: v[idx::V_HARMONY] / 100.0,
        spread: v[idx::V_SPREAD] / 100.0,
        loose: v[idx::V_LOOSE] / 100.0,
        key,
        mask: tune::strip_mask(key, scale, mask_of(v[idx::REMOVED])),
        chord: mask_of(v[idx::SONG_CHORD]),
        voices,
        attack_ms: v[idx::HARM_ATTACK],
        release_ms: v[idx::HARM_RELEASE],
        lowcut: v[idx::HARM_LOWCUT],
        highcut: v[idx::HARM_HIGHCUT],
        gate_db: v[idx::HARM_GATE],
        width: v[idx::HARM_WIDTH] / 100.0,
        latch: choice(v[idx::HARM_LATCH], 2) == 1,
        eco: choice(v[idx::QUALITY], 2) == 1,
    }
}

pub fn level_set(v: &[f32]) -> LevelSet {
    LevelSet {
        amount: v[idx::L_AMOUNT],
        phrase: v[idx::L_PHRASE],
        up: v[idx::L_UP],
        down: v[idx::L_DOWN],
        speed: choice(v[idx::L_SPEED], 2) as f32,
        auto: choice(v[idx::L_AUTO], 2) == 1,
        target: v[idx::L_TARGET],
        floor: v[idx::L_FLOOR],
        look: look_value(choice(v[idx::L_LOOK], LOOKS.len())),
        gate: v[idx::L_GATE],
        sens: v[idx::L_SENS],
        music: v[idx::L_MUSIC] / 100.0,
    }
}

pub fn clean_set(v: &[f32]) -> CleanSet {
    let mut nodes = [0.0; 6];
    nodes.copy_from_slice(&v[idx::C_N1..idx::C_N1 + 6]);
    CleanSet {
        amount: v[idx::C_AMOUNT],
        hiss: v[idx::C_HISS] / 100.0,
        hum: v[idx::C_HUM] / 100.0,
        breaths: v[idx::C_BREATHS],
        clicks: v[idx::C_CLICKS] / 100.0,
        speech: choice(v[idx::C_STYLE], 2) == 1,
        listen: choice(v[idx::C_LISTEN], 2) == 1,
        hold: choice(v[idx::C_LEARN], 2) == 1,
        humbase: choice(v[idx::C_HUMBASE], HUM_BASES.len()),
        sens: v[idx::C_SENS] / 100.0,
        nodes,
        eco: choice(v[idx::QUALITY], 2) == 1,
    }
}

pub fn talk_set(v: &[f32]) -> TalkSet {
    let (key, scale) = key_scale(v);
    TalkSet {
        engine: choice(v[idx::T_ENGINE], ENGINES.len()),
        carrier: choice(v[idx::T_CARRIER], CARRIERS.len()),
        bands: choice(v[idx::T_BANDS], BAND_CHOICES.len()),
        formant: v[idx::T_FORMANT],
        cons: v[idx::T_CONS] / 100.0,
        width: v[idx::T_WIDTH],
        release: v[idx::T_RELEASE],
        note: choice(v[idx::T_NOTE], KEYS.len()),
        oct: v[idx::T_OCT],
        depth: v[idx::T_DEPTH],
        drive: v[idx::T_DRIVE],
        step: choice(v[idx::T_STEP], STEPS.len()),
        nasal: v[idx::T_NASAL] / 100.0,
        song_key: choice(v[idx::SONG_KEY], SONG_KEYS.len()) as f32,
        song_scale: choice(v[idx::SONG_SCALE], SONG_SCALES.len()) as f32,
        key,
        mask: tune::strip_mask(key, scale, mask_of(v[idx::REMOVED])),
        eco: choice(v[idx::QUALITY], 2) == 1,
    }
}

pub fn throw_set(v: &[f32]) -> ThrowSet {
    ThrowSet {
        send: v[idx::TH_SEND] / 100.0,
        style: choice(v[idx::TH_STYLE], THROW_STYLES.len()),
        duck: v[idx::TH_DUCK],
        fb: v[idx::TH_FB],
    }
}

/// The PSOLA correctors' delays at a rate (they take building a shifter to know, so they are
/// worked out off the audio thread, in `prepare`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Lat {
    pub studio: usize,
    pub live: usize,
}

impl Lat {
    pub fn at(sr: f32) -> Self {
        Lat { studio: tune::studio_latency(sr), live: tune::live_latency(sr) }
    }
}

/// Lyric's delay (samples) with values `v` at `sr`: the current unit's. Off the audio thread.
pub fn latency_of(v: &[f32; N], sr: f32) -> usize {
    unit_latency(unit_of(v), v, sr, &Lat::at(sr))
}

fn unit_latency(unit: usize, v: &[f32; N], sr: f32, lat: &Lat) -> usize {
    match unit {
        MODE_TUNE => {
            if choice(v[idx::DETECT], 2) == 1 {
                lat.live
            } else {
                lat.studio
            }
        }
        MODE_EDIT => 0,
        MODE_VOICE => lat.studio,
        MODE_LEVEL => level::latency(&level_set(v), sr),
        MODE_CLEAN => clean::latency(sr),
        MODE_TALK => talk::latency(choice(v[idx::T_ENGINE], ENGINES.len()), sr),
        u => {
            let f = u - UNIT_LEGACY;
            let (at, _) = legacy_rows(f);
            match f {
                0 | 1 => lat.studio,
                2 => crate::rider::latency_samples(v[at + crate::rider::idx::SPEED], v[at + crate::rider::idx::LOOK], sr),
                3 => crate::denoise::latency(sr),
                _ => crate::dsp::vocoder::latency_samples(v[at + crate::dsp::vocoder::idx::ENGINE] as f64, sr),
            }
        }
    }
}

/// The plain-words line for a mode's meters ("Explain").
pub fn plain_words(mode: usize, m: &[f32; METERS]) -> String {
    match mode {
        MODE_TUNE => {
            let (p, l) = (m[6] as u32, m[7] as u32);
            if m[0] <= 0.0 && p + l == 0 {
                "waiting for a sung note".to_string()
            } else {
                format!("pulling {p} notes into the scale; {l} left as sung")
            }
        }
        MODE_VOICE => format!("shifting the voice {:+.1} semitones", m[3]),
        MODE_LEVEL => format!("riding the vocal {:+.1} dB (music {:+.1} dB)", m[0], m[4]),
        MODE_CLEAN => {
            if m[3] > 0.0 {
                format!("taking {:.0} dB of noise out; hum at {:.1} Hz removed", -m[0], m[3])
            } else {
                format!("taking {:.0} dB of noise out", -m[0])
            }
        }
        MODE_TALK => "turning the voice into the carrier's notes".to_string(),
        MODE_EDIT => "playing the edited take".to_string(),
        _ => "running the old effect exactly as before".to_string(),
    }
}

pub struct Lyric {
    sr: f32,
    max_block: usize,
    vals: Box<[f32; N]>,
    /// The keys held on the key insert (`note_events`), bit = MIDI key: the song chord when
    /// the `song_chord` row is 0.
    held: u128,
    /// smoothed values (continuous rows glide, the rest jump)
    sm: Box<[f32; N]>,
    sm_k: f32,
    unit: usize,
    prev: usize,
    xf: f32,
    xf_step: f32,
    legacy: Legacy,
    tune: Box<Corrector>,
    voice: Box<VoiceMode>,
    level: Box<LevelMode>,
    clean: Box<CleanMode>,
    talk: Box<TalkMode>,
    robot: Box<TalkMode>,
    robot_dry: [Vec<f32>; 2],
    robot_mix: kit::Smooth,
    robot_gain: kit::Smooth,
    robot_power: [f32; 2],
    robot_power_k: f32,
    edit: EditPlay,
    throw: Box<Throw>,
    /// input copy, the previous unit's output during a crossfade, a carrier/key copy
    inb: [Vec<f32>; 2],
    pb: [Vec<f32>; 2],
    /// the input delayed by the unit's latency (Mix)
    dry: [Vec<f32>; 2],
    dw: usize,
    mix: kit::Smooth,
    out: kit::Smooth,
    guard: Guard,
    fresh: bool,
    /// samples into the current control tick
    phase: usize,
    lat: Lat,
}

impl Default for Lyric {
    fn default() -> Self {
        Self::new()
    }
}

impl Lyric {
    pub fn new() -> Self {
        let t = table();
        let mut vals = Box::new([0.0f32; N]);
        kit::defaults_into(t, &mut vals[..]);
        let sm = vals.clone();
        let unit = unit_of(&vals);
        Lyric {
            sr: 48_000.0,
            max_block: 0,
            held: 0,
            vals,
            sm,
            sm_k: 1.0,
            unit,
            prev: unit,
            xf: 1.0,
            xf_step: 1.0,
            legacy: Legacy::default(),
            tune: Box::default(),
            voice: Box::default(),
            level: Box::default(),
            clean: Box::default(),
            talk: Box::default(),
            robot: Box::default(),
            robot_dry: [Vec::new(), Vec::new()],
            robot_mix: kit::Smooth::default(),
            robot_gain: kit::Smooth::default(),
            robot_power: [0.0; 2],
            robot_power_k: 1.0,
            edit: EditPlay::default(),
            throw: Box::default(),
            inb: [Vec::new(), Vec::new()],
            pb: [Vec::new(), Vec::new()],
            dry: [Vec::new(), Vec::new()],
            dw: 0,
            mix: kit::Smooth::default(),
            out: kit::Smooth::default(),
            guard: Guard::default(),
            fresh: true,
            phase: 0,
            lat: Lat::at(48_000.0),
        }
    }

    /// Every value at once (sanitized), off the audio thread or in tests. Before `prepare` the
    /// values apply from the start; after it, like automation.
    pub fn set_values(&mut self, v: &[f32]) {
        let n = v.len().min(N);
        self.vals[..n].copy_from_slice(&v[..n]);
        kit::sanitize(table(), &mut self.vals[..]);
        self.legacy.push_all(&self.vals);
        if self.max_block == 0 {
            *self.sm = *self.vals;
            self.unit = unit_of(&self.vals);
            self.prev = self.unit;
        }
    }

    pub fn values(&self) -> &[f32; N] {
        &self.vals
    }

    /// A held MIDI note on the track (Tune's MIDI targets, harmony MIDI voices, Talk's MIDI
    /// carrier). Audio-thread safe.
    pub fn note_on(&mut self, key: u8) {
        self.tune.note_on(key);
        self.voice.note_on(key);
        self.talk.note_on(key);
    }

    pub fn note_off(&mut self, key: u8) {
        self.tune.note_off(key);
        self.voice.note_off(key);
        self.talk.note_off(key);
    }

    /// The Explain line for the current mode (off the audio thread).
    pub fn plain_words(&self) -> String {
        let mut m = [0.0; METERS];
        self.meters(&mut m);
        plain_words(choice(self.vals[idx::MODE], MODES.len()), &m)
    }

    /// Level's Music offset now (dB).
    pub fn music_db(&self) -> f32 {
        self.level.music_db()
    }

    /// Level's Music gain applied now (dB).
    pub fn music_gain_db(&self) -> f32 {
        self.level.music_gain_db()
    }

    /// Clean's hum base in use (Hz, 0 = none).
    pub fn hum_base(&self) -> f32 {
        self.clean.hum_base()
    }

    /// The current unit (mode, or 6 + Legacy flavour).
    pub fn unit(&self) -> usize {
        self.unit
    }

    fn reset_unit(&mut self, u: usize) {
        match u {
            MODE_TUNE => {
                self.tune.reset();
                self.robot.reset();
                self.robot_mix.snap(0.0);
                self.robot_gain.snap(1.0);
                self.robot_power = [0.0; 2];
            }
            MODE_EDIT => self.edit.reset(),
            MODE_VOICE => self.voice.reset(),
            MODE_LEVEL => self.level.reset(),
            MODE_CLEAN => self.clean.reset(),
            MODE_TALK => self.talk.reset(),
            _ => self.legacy.reset(u - UNIT_LEGACY),
        }
    }

    /// Pushes the smoothed values into unit `u`'s engine.
    fn configure(&mut self, u: usize) {
        let v = &self.sm[..];
        match u {
            MODE_TUNE => {
                let s = tune_set(v);
                self.tune.set(&s);
                let is_robot = choice(v[TUNE_CHARACTER], TUNE_CHARACTERS.len()) == 1;
                if is_robot && s.amount > 1e-6 && self.robot_mix.target() <= 1e-6 && self.robot_mix.value() <= 1e-6 {
                    self.robot.reset();
                    self.robot_gain.snap(1.0);
                    self.robot_power = [0.0; 2];
                }
                self.robot_mix.set(if is_robot { s.amount } else { 0.0 });
                if is_robot || self.robot_mix.value() > 1e-6 {
                    let (key, scale) = key_scale(v);
                    let robot = TalkSet {
                        engine: ENG_BITS,
                        cons: 0.65,
                        width: 25.0,
                        release: 35.0,
                        drive: 6.0,
                        step: 2,
                        key,
                        mask: tune::strip_mask(key, scale, mask_of(v[idx::REMOVED])),
                        song_key: v[idx::SONG_KEY],
                        song_scale: v[idx::SONG_SCALE],
                        ..TalkSet::default()
                    };
                    self.robot.set(&robot);
                }
            }
            MODE_VOICE => {
                let s = voice_set(v);
                self.voice.set(&s);
            }
            MODE_LEVEL => {
                let s = level_set(v);
                self.level.set(&s);
            }
            MODE_CLEAN => {
                let s = clean_set(v);
                self.clean.set(&s);
            }
            MODE_TALK => {
                let s = talk_set(v);
                self.talk.set(&s);
            }
            _ => {}
        }
    }

    /// Runs unit `u` in place on one chunk.
    fn run_unit(&mut self, u: usize, l: &mut [f32], r: &mut [f32], key: Option<Sidechain<'_>>, ctx: &ProcessCtx) {
        match u {
            MODE_TUNE => {
                self.tune.process(l, r);
                if self.robot_mix.target() > 1e-6 || self.robot_mix.value() > 1e-6 {
                    let n = l.len();
                    self.robot_dry[0][..n].copy_from_slice(l);
                    self.robot_dry[1][..n].copy_from_slice(r);
                    // Actual pitch-following vocoder. The filterbank/Bits path has zero fixed latency.
                    self.robot.process(l, r, None, ctx);
                    // Match the creative carrier to the corrected vocal rather than
                    // making a "stronger" setting merely louder. The bounded slow
                    // estimate freezes on silence and does not chase individual words.
                    let k = self.robot_power_k;
                    for i in 0..n {
                        let dl = self.robot_dry[0][i];
                        let dr = self.robot_dry[1][i];
                        let dry_pow = 0.5 * (dl * dl + dr * dr);
                        let wet_pow = 0.5 * (l[i] * l[i] + r[i] * r[i]);
                        self.robot_power[0] += k * (dry_pow - self.robot_power[0]);
                        self.robot_power[1] += k * (wet_pow - self.robot_power[1]);
                        if self.robot_power[0] > 1e-9 && self.robot_power[1] > 1e-9 {
                            self.robot_gain.set((self.robot_power[0] / self.robot_power[1]).sqrt().clamp(0.5, 2.0));
                        }
                        let gain = self.robot_gain.next();
                        let mix = self.robot_mix.next();
                        l[i] = dl * (1.0 - mix) + l[i] * gain * mix;
                        r[i] = dr * (1.0 - mix) + r[i] * gain * mix;
                    }
                }
            }
            MODE_EDIT => {
                let original = choice(self.sm[idx::E_AB], 2) == 1;
                self.edit.process(l, r, ctx.beat, ctx.bpm, ctx.playing, original);
            }
            MODE_VOICE => self.voice.process(l, r),
            MODE_LEVEL => self.level.process(l, r, key.map(|k| k.mono), ctx),
            MODE_CLEAN => self.clean.process(l, r),
            MODE_TALK => self.talk.process(l, r, key.map(|k| k.mono), ctx),
            _ => self.legacy.run(u - UNIT_LEGACY, l, r, key, ctx),
        }
    }

    fn tick_values(&mut self) {
        let k = self.sm_k;
        let t = table();
        for i in 0..N {
            let target = self.vals[i];
            if t[i].options.is_none() && !snapped(i) && !sets_latency(i) {
                let d = target - self.sm[i];
                self.sm[i] = if d.abs() < 1e-6 { target } else { self.sm[i] + d * k };
            } else {
                self.sm[i] = target;
            }
        }
        // the chord sounding now: the notes held on the key insert, unless a mask is set
        if self.sm[idx::SONG_CHORD] < 0.5 && self.held != 0 {
            let mut m = 0u16;
            for k in 0..128u32 {
                if self.held >> k & 1 == 1 {
                    m |= 1 << (k % 12);
                }
            }
            self.sm[idx::SONG_CHORD] = f32::from(m);
        }
    }

    fn run(&mut self, l: &mut [f32], r: &mut [f32], key: Option<Sidechain<'_>>, ctx: &ProcessCtx) {
        let _nd = NoDenormals::new();
        if self.max_block == 0 || l.is_empty() {
            return;
        }
        // a new unit: crossfade from the old one
        let want = unit_of(&self.vals);
        if want != self.unit {
            self.prev = self.unit;
            self.unit = want;
            // the old unit plays on until the new one has filled its delay, then fades out
            self.xf = -(unit_latency(want, &self.vals, self.sr, &self.lat) as f32) * self.xf_step;
            self.reset_unit(want);
            *self.sm = *self.vals;
            self.configure(want);
            if want >= UNIT_LEGACY {
                self.legacy.push(want - UNIT_LEGACY, &self.vals);
            }
        }
        // Legacy, settled: the old effect on the host's block, untouched
        if self.unit >= UNIT_LEGACY && self.xf >= 1.0 {
            self.legacy.run(self.unit - UNIT_LEGACY, l, r, key, ctx);
            self.phase = (self.phase + l.len()) % CTRL;
            self.finish(l, r);
            return;
        }
        // chunks on the absolute control grid, so the output does not depend on the block size
        let n = l.len();
        let mut at = 0;
        while at < n {
            let end = (at + CTRL - self.phase).min(n);
            let beat = ctx.beat + at as f64 / self.sr as f64 * ctx.bpm / 60.0;
            let c = ProcessCtx { sample_rate: ctx.sample_rate, bpm: ctx.bpm, beat, playing: ctx.playing };
            let k = key.as_ref().map(|k| k.slice(at, end));
            let tick = self.phase == 0;
            self.chunk(&mut l[at..end], &mut r[at..end], k, &c, tick);
            self.phase = (self.phase + end - at) % CTRL;
            at = end;
        }
        self.finish(l, r);
    }

    fn chunk(&mut self, l: &mut [f32], r: &mut [f32], key: Option<Sidechain<'_>>, ctx: &ProcessCtx, tick: bool) {
        let n = l.len();
        let u = self.unit;
        if tick {
            self.tick_values();
            self.configure(u);
        }
        let mut inb = std::mem::take(&mut self.inb);
        let mut pb = std::mem::take(&mut self.pb);
        inb[0][..n].copy_from_slice(l);
        inb[1][..n].copy_from_slice(r);
        let fading = self.xf < 1.0;
        if fading {
            let p = self.prev;
            if tick {
                self.configure(p);
            }
            pb[0][..n].copy_from_slice(l);
            pb[1][..n].copy_from_slice(r);
            let (a, b) = pb.split_at_mut(1);
            self.run_unit(p, &mut a[0][..n], &mut b[0][..n], key.as_ref().map(|k| Sidechain { mono: k.mono, l: k.l, r: k.r }), ctx);
        }
        self.run_unit(u, l, r, key.as_ref().map(|k| Sidechain { mono: k.mono, l: k.l, r: k.r }), ctx);
        let legacy_now = u >= UNIT_LEGACY;
        // Mix against the input delayed by this unit's latency (Legacy: its own rows mix)
        let lat = unit_latency(u, &self.sm, self.sr, &self.lat).min(self.dry[0].len() - 1);
        let dl = self.dry[0].len();
        self.mix.set(self.sm[idx::MIX] / 100.0);
        self.out.set(db_to_gain(self.sm[idx::OUT]));
        for i in 0..n {
            self.dry[0][self.dw] = inb[0][i];
            self.dry[1][self.dw] = inb[1][i];
            let rd = (self.dw + dl - lat) % dl;
            self.dw = (self.dw + 1) % dl;
            let mx = self.mix.next();
            if !legacy_now {
                l[i] = self.dry[0][rd] + (l[i] - self.dry[0][rd]) * mx;
                r[i] = self.dry[1][rd] + (r[i] - self.dry[1][rd]) * mx;
            }
        }
        if !legacy_now {
            let ts = throw_set(&self.sm[..]);
            self.throw.set(&ts);
            self.throw.process(l, r, ctx);
            for i in 0..n {
                let g = self.out.next();
                l[i] *= g;
                r[i] *= g;
            }
        } else {
            for _ in 0..n {
                self.out.next();
            }
        }
        if fading {
            for i in 0..n {
                self.xf = (self.xf + self.xf_step).min(1.0);
                // equal-gain: the two units are the same voice, mostly in phase
                let a = self.xf.max(0.0);
                l[i] = pb[0][i] + (l[i] - pb[0][i]) * a;
                r[i] = pb[1][i] + (r[i] - pb[1][i]) * a;
            }
        }
        self.inb = inb;
        self.pb = pb;
    }

    fn finish(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.guard.process(l, r) == GuardResult::Fault {
            self.reset();
        }
        self.fresh = false;
    }
}

impl Processor for Lyric {
    fn note_events(&mut self, ev: &[(u32, u8, f32)]) {
        // held MIDI notes for Tune's MIDI targets, the MIDI harmony voices and Talk's carrier
        for &(_, key, vel) in ev {
            let bit = 1u128 << (key & 127);
            if vel > 0.0 {
                self.held |= bit;
                self.note_on(key);
            } else {
                self.held &= !bit;
                self.note_off(key);
            }
        }
    }

    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        let _ = table();
        self.sr = sample_rate.max(8000.0);
        self.max_block = max_block.max(1);
        let sr = self.sr;
        self.sm_k = 1.0 - (-(CTRL as f32) / (SMOOTH_MS * 0.001 * sr)).exp();
        self.xf_step = 1.0 / (XFADE_MS * 0.001 * sr);
        self.lat = Lat::at(sr);
        self.legacy.prepare(sr, self.max_block);
        self.legacy.push_all(&self.vals);
        self.tune.prepare(sr);
        self.voice.prepare(sr, CTRL.max(self.max_block));
        self.level.prepare(sr, self.max_block);
        self.clean.prepare(sr);
        self.talk.prepare(sr, CTRL.max(self.max_block));
        self.robot.prepare(sr, CTRL.max(self.max_block));
        self.robot_dry = [vec![0.0; CTRL.max(self.max_block)], vec![0.0; CTRL.max(self.max_block)]];
        self.robot_mix = kit::Smooth::new(SMOOTH_MS, sr);
        self.robot_gain = kit::Smooth::new(90.0, sr);
        self.robot_gain.snap(1.0);
        self.robot_power_k = 1.0 - (-1.0 / (0.12 * sr)).exp();
        self.robot_power = [0.0; 2];
        self.edit.prepare(sr);
        self.throw.prepare(sr, CTRL.max(self.max_block));
        let cap = CTRL.max(self.max_block);
        self.inb = [vec![0.0; cap], vec![0.0; cap]];
        self.pb = [vec![0.0; cap], vec![0.0; cap]];
        // the longest delay any unit has (Level's long look-ahead)
        let max_lat = [
            self.lat.studio,
            clean::latency(sr),
            crate::rider::latency_samples(0.0, 1.0, sr),
            crate::rider::latency_samples(1.0, 1.0, sr),
            talk::latency(ENG_TUBE, sr),
        ]
        .into_iter()
        .max()
        .unwrap_or(0);
        self.dry = [vec![0.0; max_lat + 2], vec![0.0; max_lat + 2]];
        self.mix = kit::Smooth::new(SMOOTH_MS, sr);
        self.out = kit::Smooth::new(SMOOTH_MS, sr);
        *self.sm = *self.vals;
        self.unit = unit_of(&self.vals);
        self.prev = self.unit;
        self.xf = 1.0;
        let u = self.unit;
        self.configure(u);
        self.robot_mix.snap(self.robot_mix.target());
        self.mix.snap(self.sm[idx::MIX] / 100.0);
        self.out.snap(db_to_gain(self.sm[idx::OUT]));
        self.dry[0].fill(0.0);
        self.dry[1].fill(0.0);
        self.dw = 0;
        self.phase = 0;
        self.fresh = true;
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32], ctx: &ProcessCtx) {
        self.run(l, r, None, ctx);
    }

    fn process_keyed(&mut self, l: &mut [f32], r: &mut [f32], key: &[f32], ctx: &ProcessCtx) {
        if self.unit >= UNIT_LEGACY && self.xf >= 1.0 {
            // the old effect sees the call the engine made
            let _nd = NoDenormals::new();
            self.legacy.proc(self.unit - UNIT_LEGACY).process_keyed(l, r, key, ctx);
            self.finish(l, r);
            return;
        }
        self.run(l, r, Some(Sidechain { mono: key, l: key, r: key }), ctx);
    }

    fn process_sidechain(&mut self, l: &mut [f32], r: &mut [f32], key: Sidechain<'_>, ctx: &ProcessCtx) {
        self.run(l, r, Some(key), ctx);
    }

    fn set_plugin_param(&mut self, id: u32, normalized: f32) {
        let i = id as usize;
        if i < N && normalized.is_finite() {
            self.vals[i] = from_normalized(&table()[i], normalized.clamp(0.0, 1.0));
            if let Some(f) = legacy_flavour_of(i) {
                self.legacy.push(f, &self.vals);
            } else if i == idx::SONG_KEY || i == idx::SONG_SCALE {
                self.legacy.push(4, &self.vals);
            }
        }
    }

    fn swap_data(&mut self, data: FxData) -> Option<FxData> {
        // an Edit render?
        let data = match data.downcast::<EditRender>() {
            Ok(r) => return self.edit.swap(r).map(|b| b as FxData),
            Err(d) => d,
        };
        let (changed, back) = kit::swap_values::<N>(&mut self.vals, data);
        if changed {
            kit::sanitize(table(), &mut self.vals[..]);
            self.legacy.push_all(&self.vals);
        }
        back
    }

    fn reset(&mut self) {
        self.tune.reset();
        self.voice.reset();
        self.level.reset();
        self.clean.reset();
        self.talk.reset();
        self.robot.reset();
        self.robot_gain.snap(1.0);
        self.robot_power = [0.0; 2];
        self.robot_mix.snap(if choice(self.vals[TUNE_CHARACTER], TUNE_CHARACTERS.len()) == 1 {
            self.vals[TUNE_AMOUNT] / 100.0
        } else {
            0.0
        });
        self.edit.reset();
        self.throw.reset();
        self.legacy.reset_all();
        for d in &mut self.dry {
            d.fill(0.0);
        }
        self.dw = 0;
        self.phase = 0;
        self.xf = 1.0;
        self.prev = self.unit;
        *self.sm = *self.vals;
        self.mix.snap(self.sm[idx::MIX] / 100.0);
        self.out.snap(db_to_gain(self.sm[idx::OUT]));
    }

    fn latency_samples(&self) -> usize {
        unit_latency(unit_of(&self.vals), &self.vals, self.sr, &self.lat)
    }

    fn tail_samples(&self) -> Option<usize> {
        let u = self.unit;
        let lat = unit_latency(u, &self.vals, self.sr, &self.lat);
        let own = match u {
            MODE_EDIT => Some(0),
            MODE_LEVEL => self.level.rider.tail_samples(),
            MODE_TALK => self.talk.voc.tail_samples().map(|t| t + lat),
            MODE_TUNE | MODE_VOICE | MODE_CLEAN => Some(lat + (self.sr * 1.5) as usize),
            _ => self.legacy.proc_ref(u - UNIT_LEGACY).tail_samples(),
        };
        if u < UNIT_LEGACY && self.throw.active() {
            own.map(|t| t.max(lat + (self.sr * 8.0) as usize))
        } else {
            own
        }
    }

    /// Tune with the Live detector: the tuned voice is what a rapper performs to.
    fn monitors_live(&self) -> bool {
        unit_of(&self.vals) == MODE_TUNE && choice(self.vals[idx::DETECT], 2) == 1
    }

    fn runs_in_silence(&self, keyed: bool) -> bool {
        match self.unit {
            MODE_EDIT => self.edit.render.is_some(),
            MODE_LEVEL | MODE_TALK => keyed,
            u if u >= UNIT_LEGACY => self.legacy.proc_ref(u - UNIT_LEGACY).runs_in_silence(keyed),
            _ => false,
        }
    }

    fn park(&mut self) {
        if self.unit >= UNIT_LEGACY {
            self.legacy.proc(self.unit - UNIT_LEGACY).park();
        } else {
            self.reset();
        }
    }

    fn gain_reduction_db(&self) -> f32 {
        match self.unit {
            MODE_LEVEL => self.level.meters[0].min(0.0),
            MODE_CLEAN => self.clean.meters[0],
            u if u >= UNIT_LEGACY => self.legacy.proc_ref(u - UNIT_LEGACY).gain_reduction_db(),
            _ => 0.0,
        }
    }

    fn meters(&self, out: &mut [f32; METERS]) {
        match self.unit {
            MODE_TUNE => {
                let m = &self.tune.m;
                out[..8].copy_from_slice(&[
                    m.in_hz,
                    m.target_hz,
                    m.out_hz,
                    m.confidence,
                    m.cents_off,
                    m.corr_cents,
                    m.pulled as f32,
                    m.left as f32,
                ]);
            }
            MODE_VOICE => out[..4].copy_from_slice(&self.voice.meters),
            MODE_LEVEL => {
                out[..4].copy_from_slice(&self.level.meters);
                out[4] = self.level.music_db();
            }
            MODE_CLEAN => out[..4].copy_from_slice(&self.clean.meters),
            MODE_TALK => self.talk.voc.meters(out),
            MODE_EDIT => {}
            u => self.legacy.proc_ref(u - UNIT_LEGACY).meters(out),
        }
    }
}
