//! Measuring one sound: its role, pitch, brightness, attack, decay, loudness, timbre, and for
//! loops their rhythm and melody. Offline, on the library's analysis workers (called from
//! `sample_info::analyze`); about 10–30 ms for a one-shot.
//!
//! The name is read first: sample packs name what a sound is (`Kick 03`, `HH_Closed`,
//! `Vox Chop Am`) more reliably than any rule hears it. When the name says nothing, the audio
//! decides with a few plain rules a producer would use: lots of low end, a fast attack and a
//! short decay is a kick; bright noise is a hat (open when it rings), a crash when it rings for
//! a second; mid noise in a few quick bursts is a clap, in one a snare; a clear note low down
//! is a bass, higher up a lead (a pad when it swells in slowly or holds for long), several
//! notes at once a chord.

use realfft::RealFftPlanner;

use super::{Facts, Origin, Role, BAND_HZ, CONTOUR_NOTES, STEPS, TIMBRE};
use crate::music;
use crate::sample_info::{SampleKind, SampleTempo};

/// From this [`Facts::tonal`] on a sound has a usable pitch.
pub const TONAL: f32 = 0.45;
/// Seconds of a sound the spectrum and the envelope look at.
const LISTEN: f64 = 2.0;
/// Seconds of a loop the melody is read from.
const MELODY_SECONDS: f64 = 12.0;

/// Splits a name into lower-case words (at anything but letters and digits, and where letters
/// meet digits).
fn words(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut digit = None;
    for ch in s.chars() {
        if ch.is_alphanumeric() {
            let d = ch.is_ascii_digit();
            if digit.is_some_and(|l| l != d) && !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            cur.extend(ch.to_lowercase());
            digit = Some(d);
        } else {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            digit = None;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The role a name gives, most specific word first (`808 Kick` is a kick, `Bass Drum` too,
/// `Open Hat` an open hat, `Drum Loop` drums).
pub fn role_from_name(stem: &str, folder: &str) -> Option<Role> {
    let of = |w: &[String]| -> Option<Role> {
        let has = |x: &str| w.iter().any(|v| v == x);
        let pair = |a: &str, b: &str| w.windows(2).any(|p| p[0] == a && p[1] == b);
        if pair("bass", "drum") || ["kick", "kicks", "kik", "bd", "bassdrum"].iter().any(|x| has(x)) {
            return Some(Role::Kick);
        }
        if ["snare", "snares", "sd", "snr"].iter().any(|x| has(x)) {
            return Some(Role::Snare);
        }
        if ["clap", "claps", "clp", "snap", "snaps"].iter().any(|x| has(x)) {
            return Some(Role::Clap);
        }
        let hat = ["hat", "hats", "hihat", "hihats", "hh"].iter().any(|x| has(x));
        if ["oh", "ohh", "openhat"].iter().any(|x| has(x)) || (hat && has("open")) {
            return Some(Role::OpenHat);
        }
        if hat || ["ch", "chh", "closedhat"].iter().any(|x| has(x)) {
            return Some(Role::Hat);
        }
        if ["ride", "rides"].iter().any(|x| has(x)) {
            return Some(Role::Ride);
        }
        if ["crash", "crashes", "cymbal", "cymbals", "cym", "splash", "china"].iter().any(|x| has(x)) {
            return Some(Role::Crash);
        }
        if [
            "perc",
            "percs",
            "percussion",
            "tom",
            "toms",
            "rim",
            "rims",
            "rimshot",
            "conga",
            "congas",
            "bongo",
            "bongos",
            "shaker",
            "shakers",
            "shake",
            "tamb",
            "tambourine",
            "cowbell",
            "clave",
            "claves",
            "woodblock",
            "block",
            "tabla",
            "djembe",
            "timbale",
            "guiro",
            "triangle",
            "tok",
        ]
        .iter()
        .any(|x| has(x))
        {
            return Some(Role::Perc);
        }
        if ["vocal", "vocals", "vox", "voice", "voices", "acapella", "chant", "chants", "shout", "adlib", "adlibs", "sung"]
            .iter()
            .any(|x| has(x))
        {
            return Some(Role::Vocal);
        }
        if [
            "fx",
            "sfx",
            "riser",
            "risers",
            "uplifter",
            "downlifter",
            "sweep",
            "sweeps",
            "impact",
            "impacts",
            "whoosh",
            "transition",
            "boom",
            "zap",
            "noise",
            "reverse",
            "atmo",
        ]
        .iter()
        .any(|x| has(x))
        {
            return Some(Role::Fx);
        }
        if ["bass", "basses", "sub", "808", "808s", "reese", "bassline", "basslines"].iter().any(|x| has(x)) {
            return Some(Role::Bass);
        }
        if ["pad", "pads", "strings", "atmos", "atmosphere", "drone", "drones", "texture"].iter().any(|x| has(x)) {
            return Some(Role::Pad);
        }
        if ["chord", "chords", "stab", "stabs", "piano", "keys", "organ", "organs", "rhodes", "epiano", "ep", "guitar", "guitars"]
            .iter()
            .any(|x| has(x))
        {
            return Some(Role::Chord);
        }
        if ["lead", "leads", "pluck", "plucks", "arp", "arps", "synth", "synths", "bell", "bells", "melody", "melodies", "hook"]
            .iter()
            .any(|x| has(x))
        {
            return Some(Role::Lead);
        }
        if ["drum", "drums", "top", "tops", "beat", "beats", "break", "breaks", "breakbeat", "fill", "fills", "groove", "grooves"]
            .iter()
            .any(|x| has(x))
        {
            return Some(Role::Drums);
        }
        None
    };
    // a generic loop word in the name (`Groove 3`) gives way to a specific folder (`Shakers`)
    match (of(&words(stem)), of(&words(folder))) {
        (Some(Role::Drums), Some(f)) => Some(f),
        (Some(r), _) => Some(r),
        (None, f) => f,
    }
}

/// Hann-windowed average power spectrum of `x` in frames of `n` (hop n/2), zero-padded.
fn avg_power(x: &[f32], n: usize, planner: &mut RealFftPlanner<f32>) -> Vec<f64> {
    let fft = planner.plan_fft_forward(n);
    let mut buf = fft.make_input_vec();
    let mut spec = fft.make_output_vec();
    let mut power = vec![0f64; n / 2 + 1];
    let win: Vec<f32> = (0..n).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()).collect();
    let mut frames = 0usize;
    let mut start = 0;
    loop {
        let end = (start + n).min(x.len());
        buf.iter_mut().for_each(|b| *b = 0.0);
        for (i, s) in x[start.min(end)..end].iter().enumerate() {
            buf[i] = s * win[i];
        }
        if fft.process(&mut buf, &mut spec).is_ok() {
            for (p, c) in power.iter_mut().zip(&spec) {
                *p += c.norm_sqr() as f64;
            }
            frames += 1;
        }
        start += n / 2;
        if start + n / 2 >= x.len() {
            break;
        }
    }
    power.iter_mut().for_each(|p| *p /= frames.max(1) as f64);
    power
}

/// RMS envelope in windows of `w` samples.
fn envelope(x: &[f32], w: usize) -> Vec<f32> {
    x.chunks(w.max(1)).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).collect()
}

struct Pitch {
    midi: Option<f32>,
    tonal: f32,
    poly: bool,
}

/// The pitch of a (mostly) steady sound from its average spectrum: spectral peaks that stand
/// well above their surroundings, the lowest one with good harmonic support as the
/// fundamental; how much of the energy those peaks hold as the tonality; three or more
/// strong pitch classes as a chord.
fn spectral_pitch(power: &[f64], bin_hz: f64) -> Pitch {
    let none = Pitch { midi: None, tonal: 0.0, poly: false };
    let n = power.len();
    let lo = ((25.0 / bin_hz) as usize).max(1);
    let hi = ((8000.0 / bin_hz) as usize).min(n.saturating_sub(2));
    if hi <= lo + 8 {
        return none;
    }
    let total: f64 = power[lo..=hi].iter().sum();
    if total <= 1e-18 {
        return none;
    }
    // local median over ±(about 60 Hz or 16 bins): a peak must stand 8 dB above it
    let half = ((60.0 / bin_hz) as usize).max(16);
    let mut peaks: Vec<(usize, f64)> = vec![];
    let mut tonal_e = 0.0;
    let mut window: Vec<f64> = Vec::with_capacity(2 * half + 1);
    for i in lo..=hi {
        let p = power[i];
        if p < power[i - 1] || p < power[i + 1] {
            continue;
        }
        window.clear();
        window.extend_from_slice(&power[i.saturating_sub(half).max(lo)..(i + half + 1).min(hi + 1)]);
        let mid = window.len() / 2;
        let med = *window.select_nth_unstable_by(mid, |a, b| a.total_cmp(b)).1;
        if p > med * 6.3 {
            let e = power[i - 1] + p + power[i + 1];
            tonal_e += e;
            peaks.push((i, p));
        }
    }
    let tonal = (tonal_e / total).clamp(0.0, 1.0) as f32;
    if peaks.is_empty() {
        return Pitch { midi: None, tonal, poly: false };
    }
    let top = peaks.iter().map(|p| p.1).fold(0.0, f64::max);
    // interpolated frequency of a peak bin (parabola on log power)
    let freq = |i: usize| {
        let (a, b, c) = ((power[i - 1] + 1e-30).ln(), (power[i] + 1e-30).ln(), (power[i + 1] + 1e-30).ln());
        let d = a - 2.0 * b + c;
        let off = if d.abs() > 1e-12 { (0.5 * (a - c) / d).clamp(-0.5, 0.5) } else { 0.0 };
        (i as f64 + off) * bin_hz
    };
    let strong: Vec<(f64, f64)> = peaks.iter().filter(|p| p.1 >= top * 0.03).map(|&(i, p)| (freq(i), p)).collect();
    // harmonic support of a candidate: the strong peaks that sit on its harmonics (within 3 %)
    let support = |f0: f64| -> f64 {
        strong
            .iter()
            .filter(|(f, _)| {
                let h = (f / f0).round();
                (1.0..=12.0).contains(&h) && (f / (f0 * h) - 1.0).abs() < 0.03
            })
            .map(|(_, p)| p.sqrt())
            .sum()
    };
    let cands: Vec<f64> = strong.iter().filter(|(f, p)| *f <= 2000.0 && *p >= top * 0.08).map(|c| c.0).take(16).collect();
    let best = cands.iter().map(|&f| support(f)).fold(0.0, f64::max);
    let f0 = cands.iter().copied().find(|&f| support(f) >= 0.7 * best);
    // a note's own overtones put power on its fifth and third: only notes standing on their own
    // (with no strong peak an octave or a twelfth below) count towards a chord
    let fundamentals: Vec<f64> = strong
        .iter()
        .filter(|(f, p)| *f >= 50.0 && *f <= 2000.0 && *p >= top * 0.12)
        .filter(|(f, _)| {
            !strong.iter().any(|(g, q)| *q >= top * 0.12 && [2.0, 3.0, 4.0, 5.0].iter().any(|h| (f / (g * h) - 1.0).abs() < 0.02))
        })
        .map(|c| c.0)
        .collect();
    let mut classes = [false; 12];
    for f in &fundamentals {
        classes[(crate::pitch::hz_to_midi(*f as f32).round() as i32).rem_euclid(12) as usize] = true;
    }
    let poly = classes.iter().filter(|c| **c).count() >= 3;
    Pitch { midi: f0.map(|f| crate::pitch::hz_to_midi(f as f32)), tonal, poly }
}

/// K-weighted loudness: the loudest 400 ms (the loudest 100 ms for a shorter sound), LUFS.
fn loudness(x: &[f32], sr: u32) -> f32 {
    let (mut a, mut b) = crate::dsp::loudness::k_weighting(f64::from(sr));
    let k: Vec<f64> = x.iter().map(|v| b.run(a.run(f64::from(*v))).powi(2)).collect();
    let step = (sr as usize / 10).max(1);
    let win = if k.len() >= step * 4 { step * 4 } else { step.min(k.len()).max(1) };
    let mut pre = vec![0.0; k.len() + 1];
    for (i, v) in k.iter().enumerate() {
        pre[i + 1] = pre[i] + v;
    }
    let mut best = 0f64;
    let mut i = 0;
    while i + win <= k.len() {
        best = best.max((pre[i + win] - pre[i]) / win as f64);
        i += (step / 4).max(1);
    }
    if k.len() < win {
        best = pre[k.len()] / win as f64;
    }
    (-0.691 + 10.0 * best.max(1e-20).log10()).max(-90.0) as f32
}

/// Ten octave bands (31.5 Hz … 16 kHz) of an average power spectrum, dB.
fn octave_bands(power: &[f64], bin_hz: f64) -> Vec<f32> {
    BAND_HZ
        .iter()
        .map(|&c| {
            let (a, z) =
                ((f64::from(c) / 2f64.sqrt() / bin_hz) as usize, ((f64::from(c) * 2f64.sqrt() / bin_hz).ceil() as usize).min(power.len()));
            let e: f64 = if z > a { power[a.max(1)..z.max(a.max(1))].iter().sum() } else { 0.0 };
            (10.0 * (e + 1e-12).log10()) as f32
        })
        .collect()
}

/// Quick bursts at the start (a clap's hands): peaks of the 1 ms envelope in the first 60 ms
/// above half the largest, at least 6 ms apart.
fn bursts(x: &[f32], sr: u32) -> usize {
    let w = (sr as usize / 1000).max(1);
    let env = envelope(&x[..x.len().min(sr as usize * 6 / 100)], w);
    let top = env.iter().copied().fold(0.0, f32::max);
    if top <= 0.0 {
        return 0;
    }
    let mut n = 0;
    let mut last: Option<usize> = None;
    for i in 1..env.len().saturating_sub(1) {
        if env[i] >= top * 0.5 && env[i] >= env[i - 1] && env[i] > env[i + 1] && last.is_none_or(|l| i - l >= 6) {
            // a burst only after the level fell between the two (not ripple on one hit)
            if let Some(l) = last {
                let dip = env[l..i].iter().copied().fold(f32::MAX, f32::min);
                if dip > env[i].min(env[l]) * 0.7 {
                    continue;
                }
            }
            n += 1;
            last = Some(i);
        }
    }
    n
}

/// Rhythm of a loop: onset strength per sixteenth of a bar, folded over its bars, 0–9.
fn rhythm(x: &[f32], sr: u32, tempo: &SampleTempo, planner: &mut RealFftPlanner<f32>) -> Vec<u8> {
    let (env, fps) = music::onset_envelope(x, sr, planner);
    if env.is_empty() || tempo.bpm <= 0.0 {
        return vec![];
    }
    let n_fft = if sr <= 50_000 { 2048.0 } else { 4096.0 };
    let shift = n_fft / 2.0 / f64::from(sr);
    let step_s = 60.0 / tempo.bpm / 4.0;
    let mut acc = [0f32; STEPS];
    for (i, e) in env.iter().enumerate() {
        let t = i as f64 / fps + shift;
        let s = ((t / step_s).round() as i64).rem_euclid(STEPS as i64) as usize;
        acc[s] = acc[s].max(*e);
    }
    let top = acc.iter().copied().fold(0.0, f32::max);
    if top <= 0.0 {
        return vec![];
    }
    acc.iter().map(|v| (v / top * 9.0).round() as u8).collect()
}

/// A tonal loop's melody as semitone steps between its notes (the first [`CONTOUR_NOTES`]).
pub fn contour_of(x: &[f32], sr: u32) -> Vec<i8> {
    let take = &x[..x.len().min((MELODY_SECONDS * f64::from(sr)) as usize)];
    let a = crate::pitch::analyze(take, sr as f32);
    let notes: Vec<f32> = a.notes.iter().filter(|n| n.end - n.start >= 0.06).map(|n| n.pitch.round()).collect();
    notes.windows(2).take(CONTOUR_NOTES).map(|w| (w[1] - w[0]).clamp(-24.0, 24.0) as i8).collect()
}

/// Measures a decoded sound (mono, the analysed head of the file). `feat` is the fingerprint
/// `sample_info` already made (its 12 band shape is reused for the timbre vector).
pub fn measure(mono: &[f32], sr: u32, stem: &str, folder: &str, kind: SampleKind, tempo: Option<&SampleTempo>, feat: &[f32]) -> Facts {
    let sr = sr.max(1);
    let listen = &mono[..mono.len().min((LISTEN * f64::from(sr)) as usize)];
    let mut planner = RealFftPlanner::<f32>::new();
    // envelope: 1 ms RMS for the attack, 10 ms for the decay
    let ms = (sr as usize / 1000).max(1);
    let fine = envelope(listen, ms);
    let top = fine.iter().copied().fold(0.0f32, f32::max);
    let start_i = fine.iter().position(|v| *v >= top * 0.01).unwrap_or(0);
    // the attack ends where the sound first comes within 3 dB of its loudest (a held note's
    // loudest instant can be anywhere on its plateau)
    let att_i = fine.iter().position(|v| *v >= top * 0.7).unwrap_or(0).max(start_i);
    let attack = ((att_i - start_i) as f32 * 0.001).max(0.0005);
    let coarse = envelope(listen, ms * 10);
    let peak_c = coarse.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |p| p.0);
    let floor = top * 10f32.powf(-24.0 / 20.0);
    let decay = if kind == SampleKind::Loop {
        mono.len() as f32 / sr as f32
    } else {
        // from the end of the attack until it has fallen 24 dB after its loudest (to the end of
        // the file when it never falls that far: a held note, a cut sound)
        match coarse.iter().enumerate().skip(peak_c + 1).find(|(_, v)| **v < floor) {
            Some((i, _)) => (i as f32 * 0.01 - att_i as f32 * 0.001).max(0.001),
            None => (mono.len() as f32 / sr as f32 - att_i as f32 * 0.001).max(0.001),
        }
    };
    let peak = 20.0 * mono.iter().fold(0f32, |m, v| m.max(v.abs())).max(1e-9).log10();
    let loud = loudness(listen, sr);

    // spectrum of the whole (brightness, low end, bands) and of the body after the attack (pitch)
    let n = ((f64::from(sr) * 0.34) as usize).next_power_of_two().clamp(4096, 65536);
    let bin_hz = f64::from(sr) / n as f64;
    let whole = avg_power(listen, n, &mut planner);
    let body_from = (att_i * ms + sr as usize / 50).min(listen.len());
    let body = &listen[body_from..];
    let body = if body.len() >= n / 4 { body } else { listen };
    let steady = avg_power(body, n, &mut planner);
    let p = spectral_pitch(&steady, bin_hz);
    let (mut num, mut den, mut low_e) = (0f64, 0f64, 0f64);
    for (i, e) in whole.iter().enumerate().skip(1) {
        let f = i as f64 * bin_hz;
        if !(20.0..=20_000.0).contains(&f) {
            continue;
        }
        num += f * e;
        den += e;
        if f < 120.0 {
            low_e += e;
        }
    }
    let centroid = if den > 0.0 { num / den } else { 50.0 };
    let bright = (((centroid.max(50.0) / 50.0).log2()) / (12_000f64 / 50.0).log2()).clamp(0.0, 1.0) as f32;
    let low = if den > 0.0 { (low_e / den) as f32 } else { 0.0 };
    let noise = feat.get(13).copied().unwrap_or(0.0);
    let bands = octave_bands(&whole, bin_hz);

    let mut timbre = Vec::with_capacity(TIMBRE);
    timbre.extend((0..12).map(|i| feat.get(i).copied().unwrap_or(0.0)));
    timbre.push(attack.max(0.0005).log10());
    timbre.push(decay.max(0.005).log10());
    timbre.push(p.tonal);
    timbre.push(noise);

    let dur = mono.len() as f32 / sr as f32;
    let (role, role_from) = match role_from_name(stem, folder) {
        Some(r) => (r, Origin::Name),
        None => (
            audio_role(&AudioTraits {
                kind,
                dur,
                attack,
                decay,
                low,
                centroid: centroid as f32,
                noise,
                tonal: p.tonal,
                poly: p.poly,
                pitch: p.midi,
                bursts: bursts(listen, sr),
            }),
            Origin::Audio,
        ),
    };
    let rhythm = match (kind, tempo) {
        (SampleKind::Loop, Some(t)) => rhythm(mono, sr, t, &mut planner),
        _ => vec![],
    };
    let contour = if kind == SampleKind::Loop && role.is_tonal() && !p.poly && p.tonal >= TONAL { contour_of(mono, sr) } else { vec![] };
    let pitch = if p.tonal >= 0.2 || role == Role::Kick { p.midi } else { None };
    Facts {
        role,
        role_from,
        pitch,
        tonal: p.tonal,
        poly: p.poly,
        bright,
        attack,
        decay,
        noise,
        loud,
        peak,
        low,
        timbre,
        rhythm,
        contour,
        bands,
    }
}

/// What the audio rules look at.
pub struct AudioTraits {
    pub kind: SampleKind,
    pub dur: f32,
    pub attack: f32,
    pub decay: f32,
    pub low: f32,
    pub centroid: f32,
    pub noise: f32,
    pub tonal: f32,
    pub poly: bool,
    pub pitch: Option<f32>,
    pub bursts: usize,
}

/// The role the audio suggests when the name says nothing (see the module docs).
pub fn audio_role(t: &AudioTraits) -> Role {
    if t.kind == SampleKind::Loop {
        return if t.tonal >= TONAL {
            match t.pitch {
                _ if t.poly => Role::Chord,
                Some(m) if m < 52.0 => Role::Bass,
                _ => Role::Lead,
            }
        } else if t.centroid > 200.0 {
            Role::Drums
        } else {
            Role::Other
        };
    }
    // a thump: most of the energy low, a fast attack and a short ring
    if t.low > 0.45 && t.attack < 0.03 && t.decay < 0.5 && t.dur < 1.5 && !t.poly {
        return Role::Kick;
    }
    if t.tonal >= TONAL {
        let slow = t.attack > 0.08;
        return match t.pitch {
            _ if t.poly && (slow || t.decay > 1.5) => Role::Pad,
            _ if t.poly => Role::Chord,
            Some(m) if m < 52.0 => Role::Bass,
            _ if slow || (t.dur > 2.0 && t.decay > 1.5) => Role::Pad,
            _ => Role::Lead,
        };
    }
    if t.centroid > 4500.0 {
        return if t.decay > 1.0 {
            Role::Crash
        } else if t.decay > 0.22 {
            Role::OpenHat
        } else {
            Role::Hat
        };
    }
    if (500.0..=4500.0).contains(&t.centroid) && t.noise > 0.15 && t.decay < 0.6 {
        return if t.bursts >= 3 { Role::Clap } else { Role::Snare };
    }
    if t.dur > 1.5 || t.attack > 0.1 {
        return Role::Fx;
    }
    Role::Perc
}
