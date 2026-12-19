//! What a library file is, for the browser's loop filters and for fitting a loop to the song:
//! loop or one-shot, a loop's tempo and length in beats, its key, and a small timbre
//! fingerprint that "Find similar" compares.
//!
//! Offline only. The file's own name is read first, because sample packs name their files
//! (`SO_Drums_124_Am.wav`, `loop-keys-148-cmin.ogg`) far more reliably than any detector
//! hears them: a number written with "bpm" is trusted as is, a bare number only when the
//! file's length is a whole number of beats at it. Otherwise a loop is a file whose length is
//! a whole number of beats (1, 2, 4, 8 … bars) at a tempo the audio itself pulses at, with
//! half and double time allowed; the tempo is then the one the length gives, exact to the
//! sample, not the detector's rounded guess. A key from the audio is kept only when it
//! clearly beats the other keys, so drum loops carry none.

use std::path::Path;

use realfft::RealFftPlanner;
use serde::{Deserialize, Serialize};

use crate::music;
use crate::sources::Audio;

/// Bumped whenever the analysis changes what it answers, so cached answers are redone.
pub const VERSION: u32 = 3;

/// Shorter than this is always a one-shot.
const MIN_LOOP_SECONDS: f64 = 1.2;
/// Tempos a loop's length is tried at.
const LOOP_BPM: (f64, f64) = (60.0, 200.0);
/// Beat counts a loop is cut to, most likely first (whole bars of 4/4, then the rest).
const LOOP_BEATS: [f64; 11] = [16.0, 8.0, 32.0, 4.0, 64.0, 2.0, 12.0, 24.0, 48.0, 6.0, 3.0];
/// How far the length's tempo may be from the heard one (or its half / double).
const TEMPO_TOLERANCE: f64 = 0.04;
/// A key from the audio needs this much margin over the next key that is not the same one…
const KEY_CONFIDENCE: f32 = 0.45;
/// …and the audio tuned within this many cents of A = 440. Pitched instruments are; the
/// "pitch" of drums and noise lands anywhere, which is what keeps a key off drum loops
/// (measured on the standard library's loops: tonal ones within ±14 cents, drums mostly
/// ±18–44 and the rest below the confidence).
const KEY_TUNING_CENTS: f32 = 15.0;
/// Shorter than this, a file named for a drum hit (`Kick 03`, `808 Long`) is a one-shot even
/// when its length happens to be a bar (an 808 of exactly 2 s is a bar at 120).
const HIT_SECONDS: f64 = 4.0;
/// Seconds of audio the onsets and the tempo are found in.
const ANALYSE_SECONDS: f64 = 60.0;
/// Seconds of audio the fingerprint and the key look at.
const LISTEN_SECONDS: f64 = 30.0;
/// The fingerprint's length (see [`fingerprint`]).
pub const FEATURES: usize = 17;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SampleKind {
    Loop,
    OneShot,
}

/// Where a tempo or key came from: the file's name, or listening to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Origin {
    Name,
    Audio,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SampleTempo {
    pub bpm: f64,
    /// The file's length in beats at `bpm` (a whole number for a cleanly cut loop).
    pub beats: f64,
    pub from: Origin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SampleKey {
    /// Pitch class of the tonic, 0 = C.
    pub root: u8,
    pub minor: bool,
    pub from: Origin,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SampleInfo {
    /// Seconds.
    pub dur: f64,
    pub kind: SampleKind,
    /// Loops only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tempo: Option<SampleTempo>,
    /// Loops only: tonal loops whose key the name gives or the audio makes clear.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<SampleKey>,
    /// Timbre fingerprint ([`FEATURES`] values, raw: the browser normalises them over the
    /// files it compares).
    pub feat: Vec<f32>,
    /// Dig's sound facts (role, pitch, brightness, attack, loudness, timbre; see
    /// [`crate::dig::facts`]). Left out by the quick analysis a drop uses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<crate::dig::Facts>,
}

// ---------------------------------------------------------------- names

/// What a file's name (and its folder's) says.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NameTags {
    /// A tempo, and whether "bpm" was written with it (a bare number must be confirmed).
    pub bpm: Option<(f64, bool)>,
    pub key: Option<(u8, bool)>,
    pub kind: Option<SampleKind>,
    /// Named for a drum hit or an 808.
    pub hit: bool,
}

/// Splits a name into lower-case words: at anything but letters, digits and `#`, and where
/// letters meet digits (`128bpm`, `bpm128`). The original case is kept alongside.
fn words(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut last: Option<bool> = None; // digit?
    for ch in s.chars() {
        if ch.is_alphanumeric() || ch == '#' {
            let d = ch.is_ascii_digit();
            if last.is_some_and(|l| l != d) && !cur.is_empty() && ch != '#' {
                out.push(std::mem::take(&mut cur));
            }
            cur.push(ch);
            last = Some(d);
        } else {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            last = None;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn kind_word(w: &str) -> Option<SampleKind> {
    match w {
        "loop" | "loops" | "groove" | "grooves" => Some(SampleKind::Loop),
        "oneshot" | "oneshots" | "shot" | "shots" | "hit" | "hits" | "stab" | "stabs" => Some(SampleKind::OneShot),
        _ => None,
    }
}

fn hit_word(w: &str) -> bool {
    matches!(
        w,
        "kick"
            | "kicks"
            | "snare"
            | "snares"
            | "clap"
            | "claps"
            | "hat"
            | "hats"
            | "hihat"
            | "hihats"
            | "cymbal"
            | "crash"
            | "ride"
            | "tom"
            | "toms"
            | "rim"
            | "rimshot"
            | "808"
            | "impact"
            | "cowbell"
            | "clave"
    )
}

/// A key written as one word: `Am`, `C#m`, `Ebmin`, `F#maj`, `csharpmin`, `dsharp`, `Bb`.
/// A bare letter (`A`, `e`) is not a key on its own (`Kick A` is a variation, not A major):
/// `quality` is then the next word (`A minor`), or the caller decides.
///
/// Short words are only keys when written the way keys are written, since names are full of
/// two-letter words that only look like one: the terse forms (`m` for minor, `b` for flat)
/// need a capital note and a small marker (`Am`, `Ebm`, `Bb`), so `dB` (decibels), `FM`, `AM`
/// and `AB` are not keys; a small note letter needs a spelt-out marker (`cmin`, `dsharp`,
/// `ebmin`), so `ebm` (a genre) and `db` are not either.
fn key_word(w: &str, next: Option<&str>) -> Option<(u8, bool)> {
    let first = *w.as_bytes().first()?;
    let upper = first.is_ascii_uppercase();
    let base: i32 = match first.to_ascii_lowercase() {
        b'c' => 0,
        b'd' => 2,
        b'e' => 4,
        b'f' => 5,
        b'g' => 7,
        b'a' => 9,
        b'b' => 11,
        _ => return None,
    };
    let mut it = &w[1..];
    let mut acc = 0;
    // whether a terse marker (`b`, `m`) was used: allowed only after a capital note
    let mut terse = false;
    let lower = it.to_ascii_lowercase();
    if lower.starts_with("sharp") {
        acc = 1;
        it = &it[5..];
    } else if lower.starts_with("flat") {
        acc = -1;
        it = &it[4..];
    } else if let Some(rest) = it.strip_prefix('#') {
        acc = 1;
        it = rest;
    } else if let Some(rest) = lower.strip_prefix('b').filter(|r| matches!(*r, "min" | "minor" | "maj" | "major")) {
        // a flat before a spelt-out quality (`ebmin`, `EbMaj`)…
        acc = -1;
        it = &it[it.len() - rest.len()..];
    } else if let Some(rest) = it.strip_prefix('b').filter(|r| matches!(*r, "" | "m")) {
        // …or a small `b` at the end or before `m` (`Bb`, `Ebm`), never `bpm`
        acc = -1;
        terse = true;
        it = rest;
    }
    let minor = match it {
        "m" => {
            terse = true;
            true
        }
        _ if matches!(it.to_ascii_lowercase().as_str(), "min" | "minor") => true,
        _ if matches!(it.to_ascii_lowercase().as_str(), "maj" | "major") => false,
        "" => match next.map(|n| n.to_ascii_lowercase()) {
            Some(n) if upper && matches!(n.as_str(), "minor" | "min" | "m") => true,
            Some(n) if upper && matches!(n.as_str(), "major" | "maj") => false,
            // an accidental alone (`dsharp`, `Bb`, `F#`) names a major key
            _ if acc != 0 => false,
            _ => return None,
        },
        _ => return None,
    };
    if terse && !upper {
        return None;
    }
    Some((((base + acc).rem_euclid(12)) as u8, minor))
}

/// Reads tempo, key and loop/one-shot from a file name (without extension) and its folder's.
pub fn name_tags(stem: &str, folder: &str) -> NameTags {
    let w = words(stem);
    let mut tags = NameTags::default();
    for (i, word) in w.iter().enumerate() {
        let l = word.to_ascii_lowercase();
        let next = w.get(i + 1).map(String::as_str);
        let prev = i.checked_sub(1).map(|j| w[j].to_ascii_lowercase());
        if let Some(k) = kind_word(&l) {
            tags.kind.get_or_insert(k);
        }
        tags.hit |= hit_word(&l);
        // "one shot" as two words
        if l == "one" && next.is_some_and(|n| n.eq_ignore_ascii_case("shot") || n.eq_ignore_ascii_case("shots")) {
            tags.kind = Some(SampleKind::OneShot);
        }
        if word.len() <= 3 && word.chars().all(|c| c.is_ascii_digit()) {
            let Ok(v) = l.parse::<f64>() else { continue };
            let explicit = next.is_some_and(|n| n.eq_ignore_ascii_case("bpm")) || prev.as_deref() == Some("bpm");
            if explicit && (40.0..=300.0).contains(&v) {
                tags.bpm = Some((v, true));
            } else if (LOOP_BPM.0..=LOOP_BPM.1).contains(&v) && tags.bpm.is_none() {
                tags.bpm = Some((v, false));
            }
            continue;
        }
        if tags.key.is_none() {
            if let Some(k) = key_word(word, next) {
                tags.key = Some(k);
            } else if word.len() == 1 && word.chars().all(|c| c.is_ascii_uppercase()) && prev.as_deref() == Some("key") {
                tags.key = key_word(word, Some("major"));
            }
        }
    }
    if tags.key.is_none() {
        // a lone capital note in brackets beside the tempo is a major key: `Late Night (94, G)`
        for group in stem.split(['(', '[']).skip(1).filter_map(|g| g.split([')', ']']).next()) {
            if !group.contains(',') {
                continue;
            }
            for part in group.split(',').map(str::trim) {
                let mut ch = part.chars();
                let lone_note = ch.next().is_some_and(|c| matches!(c, 'A'..='G')) && matches!(ch.as_str(), "" | "#" | "b");
                if lone_note {
                    tags.key = key_word(part, Some("major"));
                }
            }
        }
    }
    if tags.kind.is_none() {
        // the innermost folder: `Loops/`, `One Shots/`, `Drum Hits/`
        let fw: Vec<String> = words(folder).iter().map(|s| s.to_ascii_lowercase()).collect();
        for (i, l) in fw.iter().enumerate() {
            if l == "one" && fw.get(i + 1).is_some_and(|n| n.starts_with("shot")) {
                tags.kind = Some(SampleKind::OneShot);
                break;
            }
            if let Some(k) = kind_word(l) {
                tags.kind = Some(k);
                break;
            }
        }
    }
    tags
}

// ---------------------------------------------------------------- audio

/// Tempos the length allows (whole beat counts at 60–200 BPM), most likely count first.
fn length_tempos(dur: f64) -> Vec<(f64, f64)> {
    LOOP_BEATS.iter().map(|&b| (b * 60.0 / dur, b)).filter(|(bpm, _)| (LOOP_BPM.0..=LOOP_BPM.1).contains(bpm)).collect()
}

/// `a` within `tol` of `b`, `b/2` or `2b`.
fn near_octave(a: f64, b: f64, tol: f64) -> bool {
    [b, b * 0.5, b * 2.0].iter().any(|&x| (a / x - 1.0).abs() <= tol)
}

/// A tempo that is within a hair of a whole number is that number (packs cut at 124, not 124.03).
fn tidy_bpm(bpm: f64) -> f64 {
    let r = bpm.round();
    if (bpm - r).abs() < 0.06 {
        r
    } else {
        (bpm * 100.0).round() / 100.0
    }
}

/// The audio repeated until it is at least `seconds` long (a loop is made to repeat; the
/// tempo detector wants a few bars).
fn tiled(mono: &[f32], seconds: f64, sr: u32) -> Vec<f32> {
    let want = (seconds * sr as f64) as usize;
    if mono.is_empty() || mono.len() >= want {
        return mono.to_vec();
    }
    let mut out = Vec::with_capacity(want + mono.len());
    while out.len() < want {
        out.extend_from_slice(mono);
    }
    out
}

/// Onsets: peaks of the onset envelope above a third of its largest, at least 70 ms apart, in
/// seconds.
fn onsets(env: &[f32], fps: f64) -> Vec<f64> {
    let top = env.iter().copied().fold(0.0f32, f32::max);
    if top <= 0.0 {
        return vec![];
    }
    let gap = (fps * 0.07) as usize;
    let mut out = vec![];
    let mut last: Option<usize> = None;
    for i in 1..env.len().saturating_sub(1) {
        if env[i] >= top / 3.0 && env[i] >= env[i - 1] && env[i] > env[i + 1] && last.is_none_or(|l| i - l >= gap) {
            out.push(i as f64 / fps);
            last = Some(i);
        }
    }
    out
}

/// RMS of the second half over the first: a one-shot dies away (measured on the standard
/// library: 0.06–0.38 for hits and held notes that fade, 0.73 and up for every loop), a loop
/// does not.
fn decay_ratio(mono: &[f32]) -> f32 {
    let rms = |s: &[f32]| (s.iter().map(|x| x * x).sum::<f32>() / s.len().max(1) as f32).sqrt();
    let n = mono.len();
    rms(&mono[n / 2..]) / rms(&mono[..n / 2]).max(1e-9)
}

/// The timbre fingerprint: 12 log-spaced band levels 40 Hz – 16 kHz relative to their mean
/// (the shape of the spectrum, not its loudness), spectral centroid (octaves above 20 Hz),
/// flatness (0 tonal … 1 noise), attack (log10 seconds to the loudest 10 ms), length (log2
/// seconds) and onsets per second.
fn fingerprint(mono: &[f32], sr: u32, dur: f64, onset_rate: f32, planner: &mut RealFftPlanner<f32>) -> Vec<f32> {
    const N: usize = 2048;
    let sr_f = sr.max(1) as f32;
    let take = &mono[..mono.len().min((LISTEN_SECONDS * sr as f64) as usize)];
    let fft = planner.plan_fft_forward(N);
    let mut buf = fft.make_input_vec();
    let mut spec = fft.make_output_vec();
    let mut power = vec![0f64; N / 2 + 1];
    let win: Vec<f32> = (0..N).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos()).collect();
    let mut frames = 0;
    let mut start = 0;
    while start < take.len() {
        let end = (start + N).min(take.len());
        buf.iter_mut().for_each(|b| *b = 0.0);
        for (i, s) in take[start..end].iter().enumerate() {
            buf[i] = s * win[i];
        }
        if fft.process(&mut buf, &mut spec).is_ok() {
            for (p, c) in power.iter_mut().zip(&spec) {
                *p += c.norm_sqr() as f64;
            }
            frames += 1;
        }
        start += N;
    }
    let bin_hz = sr_f / N as f32;
    let mut feat = Vec::with_capacity(FEATURES);
    let (lo, hi) = (40.0f32, 16_000.0f32.min(sr_f * 0.48));
    let mut bands = [0f32; 12];
    for (b, out) in bands.iter_mut().enumerate() {
        let f0 = lo * (hi / lo).powf(b as f32 / 12.0);
        let f1 = lo * (hi / lo).powf((b + 1) as f32 / 12.0);
        let (a, z) = ((f0 / bin_hz) as usize, ((f1 / bin_hz).ceil() as usize).min(power.len()));
        let e: f64 = power[a.min(z.saturating_sub(1))..z].iter().sum::<f64>() / (z - a).max(1) as f64;
        *out = 10.0 * ((e / frames.max(1) as f64) + 1e-12).log10() as f32;
    }
    let mean = bands.iter().sum::<f32>() / 12.0;
    feat.extend(bands.iter().map(|b| (b - mean) / 10.0));
    // centroid and flatness over the whole audible spectrum
    let (mut num, mut den, mut logsum, mut n) = (0f64, 0f64, 0f64, 0usize);
    for (i, p) in power.iter().enumerate().skip(1) {
        let f = i as f32 * bin_hz;
        if !(20.0..=hi).contains(&f) {
            continue;
        }
        num += f as f64 * p;
        den += p;
        logsum += (p + 1e-12).ln();
        n += 1;
    }
    let centroid = if den > 0.0 { (num / den) as f32 } else { 20.0 };
    feat.push((centroid.max(20.0) / 20.0).log2());
    let flat = if den > 0.0 && n > 0 { ((logsum / n as f64).exp() / (den / n as f64)) as f32 } else { 0.0 };
    feat.push(flat.clamp(0.0, 1.0));
    let w = (sr as usize / 100).max(1);
    let loudest = take.chunks(w).enumerate().map(|(i, c)| (i, c.iter().map(|x| x * x).sum::<f32>())).max_by(|a, b| a.1.total_cmp(&b.1));
    let attack = loudest.map(|(i, _)| (i as f32 * 0.01 + 0.005).log10()).unwrap_or(-2.3);
    feat.push(attack);
    feat.push((dur as f32).max(0.01).log2());
    feat.push(onset_rate);
    feat
}

/// Pitch-class profile of the audio's first [`LISTEN_SECONDS`], and its tuning.
fn key_of(mono: &[f32], sr: u32, planner: &mut RealFftPlanner<f32>) -> Option<music::KeyEstimate> {
    let take = &mono[..mono.len().min((LISTEN_SECONDS * sr as f64) as usize)];
    let (frames, _, tuning) = music::chroma_frames(take, sr, planner);
    let mut sum = [0f32; 12];
    let mut n = 0;
    for f in &frames {
        if f.iter().any(|v| *v > 0.0) {
            n += 1;
        }
        for k in 0..12 {
            sum[k] += f[k];
        }
    }
    if n < 4 {
        return None;
    }
    music::estimate_key(&sum, tuning)
}

/// What a decoded file is. `path` gives the name and folder words; it is not read.
pub fn analyze(audio: &Audio, path: &Path) -> SampleInfo {
    let mono = crate::sources::mono_of(audio);
    analyze_mono(&mono, audio.sr, path)
}

pub fn analyze_mono(mono: &[f32], sr: u32, path: &Path) -> SampleInfo {
    classify(mono, sr, path, true, None)
}

/// [`analyze`] of the head of a longer file (see [`HEAD_SECONDS`]) whose whole length is
/// `seconds`: the length decides loop or one-shot, the beats and the fingerprint's length
/// value; the audio looked at is the head.
pub fn analyze_head(audio: &Audio, seconds: f64, path: &Path) -> SampleInfo {
    let mono = crate::sources::mono_of(audio);
    classify(&mono, audio.sr, path, true, Some(seconds))
}

/// Seconds of a file the analysis needs: everything it listens to ([`ANALYSE_SECONDS`]) and a
/// little over, so a file of exactly 64 beats at 60 BPM is still whole.
pub const HEAD_SECONDS: f64 = ANALYSE_SECONDS + 5.0;

/// A decoded file's loop tempo, when it is a loop of known tempo: the same decision as
/// [`analyze`] without the fingerprint and the key, and with the onset work bounded to the
/// first [`ANALYSE_SECONDS`] — what a drop on the Playlist needs, quickly.
pub fn loop_tempo(audio: &Audio, path: &Path) -> Option<f64> {
    fit_tempo(&classify(&crate::sources::mono_of(audio), audio.sr, path, false, None))
}

/// Longest file, in beats, a drop stretches to the song: a loop is cut to at most 16 bars; a
/// longer file with a tempo in its name (`Song_Vox_128BPM`) is a stem or a take, placed as it is.
pub const FIT_MAX_BEATS: f64 = 64.5;

/// The tempo a drop on the Playlist stretches the file from: a loop's, unless it is too long to
/// be one (see [`FIT_MAX_BEATS`]).
pub fn fit_tempo(info: &SampleInfo) -> Option<f64> {
    let t = info.tempo.filter(|t| info.kind == SampleKind::Loop && t.beats <= FIT_MAX_BEATS)?;
    Some(t.bpm)
}

/// [`analyze_mono`]; `detail` false leaves out the fingerprint (empty) and the key.
fn classify(mono: &[f32], sr: u32, path: &Path, detail: bool, whole: Option<f64>) -> SampleInfo {
    let dur = whole.unwrap_or(mono.len() as f64 / sr.max(1) as f64);
    // the pulse is heard in the first minute (no whole-beat loop is longer than 64 s anyway)
    let head = &mono[..mono.len().min((ANALYSE_SECONDS * sr as f64) as usize)];
    let head_dur = head.len() as f64 / sr.max(1) as f64;
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let folder = path.parent().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let tags = name_tags(&stem, &folder);
    let mut planner = RealFftPlanner::<f32>::new();

    // the onsets inside the file itself, and the pulse of it played on repeat
    let (env, fps) = music::onset_envelope(head, sr, &mut planner);
    let hits = onsets(&env, fps);
    let onset_rate = if head_dur > 0.0 { hits.len() as f32 / head_dur as f32 } else { 0.0 };
    let feat = if detail { fingerprint(mono, sr, dur, onset_rate, &mut planner) } else { vec![] };
    let facts = |kind: SampleKind, tempo: Option<&SampleTempo>, feat: &[f32]| {
        detail.then(|| crate::dig::facts::measure(mono, sr, &stem, &folder, kind, tempo, feat))
    };
    let one_shot = |feat: Vec<f32>| SampleInfo {
        dur,
        kind: SampleKind::OneShot,
        tempo: None,
        key: None,
        facts: facts(SampleKind::OneShot, None, &feat),
        feat,
    };

    if dur < MIN_LOOP_SECONDS || tags.kind == Some(SampleKind::OneShot) {
        return one_shot(feat);
    }
    let lengths = length_tempos(dur);
    let fits = |bpm: f64, tol: f64| lengths.iter().copied().find(|(b, _)| near_octave(*b, bpm, tol));

    // what makes a file whose length is a whole number of beats still a one-shot: it dies
    // away, or it is named for a drum hit and short — unless its name says it is a loop
    let named_loop = tags.kind == Some(SampleKind::Loop);
    let sounds_like_a_shot = !named_loop && (tags.hit && dur < HIT_SECONDS || decay_ratio(mono) < 0.5);

    let mut tempo = None;
    if let Some((bpm, explicit)) = tags.bpm {
        if explicit {
            let beats = dur * bpm / 60.0;
            let whole = beats.round();
            tempo = Some(SampleTempo { bpm, beats: if (beats - whole).abs() < 0.05 { whole } else { beats }, from: Origin::Name });
        } else if let Some((_, beats)) =
            lengths.iter().copied().find(|(b, _)| (b / bpm - 1.0).abs() <= 0.02).filter(|_| !sounds_like_a_shot)
        {
            // a bare number the length agrees with (to 2 %): the name's tempo, exact — unless
            // the file is a hit that happens to be a bar long (`Crash 64`, `808 Long 150`)
            tempo = Some(SampleTempo { bpm: tidy_bpm(beats * 60.0 / dur), beats, from: Origin::Name });
        }
    }
    if tempo.is_none() && hits.len() >= 3 {
        let heard = {
            let t = tiled(head, 8.0, sr);
            let (env, fps) = music::onset_envelope(&t, sr, &mut planner);
            music::estimate_tempo(&env, fps, &mut planner)
        };
        if let Some(h) = heard {
            if let Some((bpm, beats)) = fits(h.bpm, TEMPO_TOLERANCE) {
                if !sounds_like_a_shot {
                    tempo = Some(SampleTempo { bpm: tidy_bpm(bpm), beats, from: Origin::Audio });
                }
            } else if named_loop && h.confidence > 0.0 {
                // named a loop but not cut to whole bars: the heard tempo, the length as it is
                tempo = Some(SampleTempo { bpm: tidy_bpm(h.bpm), beats: dur * h.bpm / 60.0, from: Origin::Audio });
            }
        }
    }
    let Some(tempo) = tempo else { return one_shot(feat) };
    let key = match tags.key {
        Some((root, minor)) => Some(SampleKey { root, minor, from: Origin::Name }),
        None if !detail => None,
        None => key_of(mono, sr, &mut planner)
            .filter(|k| k.confidence >= KEY_CONFIDENCE && k.tuning_cents.abs() <= KEY_TUNING_CENTS)
            .map(|k| SampleKey { root: k.root, minor: k.minor, from: Origin::Audio }),
    };
    let facts = facts(SampleKind::Loop, Some(&tempo), &feat);
    SampleInfo { dur, kind: SampleKind::Loop, tempo: Some(tempo), key, feat, facts }
}

/// The tempo a loop of `bpm` plays at in a song of `song` BPM: the loop's own tempo, halved
/// or doubled to the nearest of the song's (a 70 BPM loop in a 140 BPM song plays as 140).
pub fn fold_tempo(bpm: f64, song: f64) -> f64 {
    let mut b = bpm;
    while b * 1.5 < song {
        b *= 2.0;
    }
    while b > song * 1.5 {
        b /= 2.0;
    }
    // between the two octaves: whichever is closer in ratio
    if (b * 2.0 / song).ln().abs() < (b / song).ln().abs() {
        b *= 2.0;
    } else if (b * 0.5 / song).ln().abs() < (b / song).ln().abs() {
        b *= 0.5;
    }
    b
}

/// How much each fingerprint value counts when files are compared: the spectrum's shape most
/// (12 bands), then brightness, noisiness, attack, length and how busy it is.
const WEIGHTS: [f32; FEATURES] = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 1.0, 1.0];

/// The files of `pool` most like `query`, closest first, at most `n`: only files of the same
/// kind (a loop is never offered for a kick), never `query` itself. Each value is scaled by its
/// spread over the pool, so no unit dominates; ties keep the pool's order.
pub fn similar(query: usize, pool: &[&SampleInfo], n: usize) -> Vec<(usize, f32)> {
    let Some(q) = pool.get(query) else { return vec![] };
    let ok = |i: &SampleInfo| i.feat.len() == FEATURES;
    if !ok(q) {
        return vec![];
    }
    let mut sd = [0f32; FEATURES];
    let mut mean = [0f32; FEATURES];
    let same: Vec<usize> = (0..pool.len()).filter(|&i| ok(pool[i]) && pool[i].kind == q.kind).collect();
    for &i in &same {
        for (m, f) in mean.iter_mut().zip(&pool[i].feat) {
            *m += f / same.len() as f32;
        }
    }
    for &i in &same {
        for ((v, f), m) in sd.iter_mut().zip(&pool[i].feat).zip(&mean) {
            *v += (f - m).powi(2) / same.len() as f32;
        }
    }
    let scale: Vec<f32> = sd.iter().zip(WEIGHTS).map(|(v, w)| w / v.sqrt().max(1e-3)).collect();
    let mut out: Vec<(usize, f32)> = same
        .into_iter()
        .filter(|&i| i != query)
        .map(|i| {
            let d2: f32 = (0..FEATURES).map(|d| ((pool[i].feat[d] - q.feat[d]) * scale[d]).powi(2)).sum();
            (i, d2.sqrt())
        })
        .collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1));
    out.truncate(n);
    out
}

#[cfg(test)]
#[path = "sample_info_tests.rs"]
mod tests;
