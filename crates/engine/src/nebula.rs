//! Nebula: what the factory instruments sound like, measured, so a sound can be found by how it
//! sounds rather than by which instrument it lives in.
//!
//! Every playable factory sound (Synth and Hybrid presets, each StinStudio Instruments voice, the
//! Resonator presets, Music Box) is rendered offline through the real engine — the same path an
//! audition plays — as a probe: three notes at matched velocity, each held [`PROBE_HOLD`] seconds
//! and let go. [`analyse`] turns one probe note into [`NoteFeatures`] (log-mel timbre, envelope,
//! spectral shape, harmonicity, motion and width); [`Features::of`] averages the notes. The
//! `nebula_gen` example writes the catalog's features, neighbours and map positions to
//! `ui/src/data/nebula.json`; [`fingerprint`] ties that file to the sounds it describes, and a
//! test fails when a sound changes without the file being regenerated.

use crate::model::ChannelSrc;
use realfft::RealFftPlanner;
use serde::{Deserialize, Serialize};

/// Probe and analysis rate.
pub const SR: u32 = 48_000;
/// Tempo of the probe pattern: 2 beats a second.
pub const PROBE_BPM: f64 = 120.0;
/// Seconds each probe note is held.
pub const PROBE_HOLD: f64 = 1.0;
/// Seconds after the release that are still analysed.
pub const PROBE_AFTER: f64 = 2.0;
/// Beats from one probe note to the next: room for the release to die away.
pub const PROBE_GAP_BEATS: f64 = 7.0;
/// Velocity of every probe note.
pub const PROBE_VEL: f32 = 0.8;
/// Mel bands of the timbre vector.
pub const MEL_BANDS: usize = 24;
const FFT: usize = 2048;
const HOP: usize = 512;
const FLOOR_DB: f32 = -90.0;

/// The keys a sound is probed at: a low, a middle and a high note of its role, kept in `range`.
/// When the preferred keys collapse onto one (a narrow instrument such as the Glockenspiel), the
/// range's low end, middle and high end are probed instead.
pub fn probe_keys(bass: bool, range: (u8, u8)) -> [u8; 3] {
    let want = if bass { [31, 38, 45] } else { [48, 60, 72] };
    let (lo, hi) = (range.0.min(range.1), range.0.max(range.1));
    let span = hi - lo;
    let keys = want.map(|k| {
        if k < lo {
            // an instrument above the probe keys plays its own octaves of them
            lo + (k + 12 * ((lo - k) / 12 + 1) - lo).min(span)
        } else if k > hi {
            hi - (k - hi).min(span)
        } else {
            k
        }
    });
    if keys[0] < keys[1] && keys[1] < keys[2] || span < 2 {
        return keys;
    }
    // a fifth inside each end, so the extremes of a sampled range are not what is measured
    let inset = (span / 4).min(7);
    [lo + inset, lo + span / 2, hi - inset]
}

/// What one probe note sounds like.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NoteFeatures {
    /// Log-mel energy while held, dB below the loudest band (0 .. −60).
    pub mel: Vec<f32>,
    /// Spectral centroid while held, Hz.
    pub centroid: f32,
    /// Spectral flatness while held, 0 (tonal) .. 1 (noise).
    pub flatness: f32,
    /// How much more of the energy sits on the harmonics of the played pitch than chance puts
    /// there, 0..1. Low with little flatness means an inharmonic, metallic or bell-like tone.
    pub harmonicity: f32,
    /// Share of the energy below 150 Hz, 0..1.
    pub low: f32,
    /// Seconds from the onset to 3 dB under the peak.
    pub attack: f32,
    /// Level at the end of the hold, dB under the peak (0 = sustains fully).
    pub sustain: f32,
    /// Seconds from the peak until the level is 40 dB down (capped at the analysed length).
    pub ring: f32,
    /// Seconds from the release until the level is 40 dB under the peak.
    pub release: f32,
    /// How much the tone changes while held: centroid wander, spectral flux and level wobble.
    pub motion: f32,
    /// 1 − the left/right correlation: 0 mono, 1 unrelated channels.
    pub width: f32,
    /// Peak level, dBFS.
    pub peak_db: f32,
}

/// A sound's features: its probe notes averaged.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Features {
    pub mel: Vec<f32>,
    pub centroid: f32,
    pub flatness: f32,
    pub harmonicity: f32,
    pub low: f32,
    pub attack: f32,
    pub sustain: f32,
    pub ring: f32,
    pub release: f32,
    pub motion: f32,
    pub width: f32,
    pub peak_db: f32,
}

impl Features {
    /// The mean of the notes (the peak is the loudest note's).
    pub fn of(notes: &[NoteFeatures]) -> Features {
        let n = notes.len().max(1) as f32;
        let avg = |f: fn(&NoteFeatures) -> f32| notes.iter().map(f).sum::<f32>() / n;
        let mut mel = vec![0.0; MEL_BANDS];
        for x in notes {
            for (m, v) in mel.iter_mut().zip(&x.mel) {
                *m += v / n;
            }
        }
        Features {
            mel,
            // the centroid is averaged in octaves: one bright note must not outweigh two dark ones
            centroid: 2f32.powf(avg(|x| x.centroid.max(1.0).log2())),
            flatness: avg(|x| x.flatness),
            harmonicity: avg(|x| x.harmonicity),
            low: avg(|x| x.low),
            attack: avg(|x| x.attack),
            sustain: avg(|x| x.sustain),
            ring: avg(|x| x.ring),
            release: avg(|x| x.release),
            motion: avg(|x| x.motion),
            width: avg(|x| x.width),
            peak_db: notes.iter().map(|x| x.peak_db).fold(FLOOR_DB, f32::max),
        }
    }

    /// The vector distances are measured in: the timbre (mel shape) and the scalars, each on
    /// a scale where one unit is roughly one noticeable step. [`DIMS`] names them.
    pub fn vector(&self) -> Vec<f32> {
        let mut v: Vec<f32> = self.mel.iter().map(|d| d / 6.0).collect();
        v.extend([
            self.centroid.max(20.0).log2(),
            self.flatness * 8.0,
            self.harmonicity * 6.0,
            self.low * 6.0,
            (self.attack.max(0.001) * 1000.0).log2() * 0.7,
            self.sustain / 6.0,
            (self.ring.max(0.02)).log2(),
            (self.release.max(0.02)).log2(),
            self.motion * 4.0,
            self.width * 4.0,
        ]);
        v
    }

    /// Silent or broken renders are flagged, not mapped.
    pub fn valid(&self) -> bool {
        self.peak_db > -70.0 && self.vector().iter().all(|x| x.is_finite())
    }
}

/// Names of [`Features::vector`]'s dimensions after the mel bands.
pub const SCALARS: [&str; 10] = ["centroid", "flatness", "harmonicity", "low", "attack", "sustain", "ring", "release", "motion", "width"];

fn mel(hz: f32) -> f32 {
    2595.0 * (1.0 + hz / 700.0).log10()
}

/// Triangular mel filters from 40 Hz to 16 kHz over the FFT's bins.
fn mel_bank(sr: u32) -> Vec<Vec<(usize, f32)>> {
    let (lo, hi) = (mel(40.0), mel(16_000.0));
    let edges: Vec<f32> = (0..MEL_BANDS + 2)
        .map(|i| {
            let m = lo + (hi - lo) * i as f32 / (MEL_BANDS + 1) as f32;
            700.0 * (10f32.powf(m / 2595.0) - 1.0)
        })
        .collect();
    let bin_hz = sr as f32 / FFT as f32;
    (0..MEL_BANDS)
        .map(|b| {
            let (a, c, z) = (edges[b], edges[b + 1], edges[b + 2]);
            (1..FFT / 2)
                .filter_map(|k| {
                    let f = k as f32 * bin_hz;
                    let w = if f > a && f <= c {
                        (f - a) / (c - a)
                    } else if f > c && f < z {
                        (z - f) / (z - c)
                    } else {
                        0.0
                    };
                    (w > 0.0).then_some((k, w))
                })
                .collect()
        })
        .collect()
}

fn db(x: f32) -> f32 {
    if x > 0.0 {
        (10.0 * x.log10()).max(FLOOR_DB)
    } else {
        FLOOR_DB
    }
}

/// Measures one probe note: `l`/`r` start at its onset (`sr` Hz), the key was `key`, held
/// `hold` seconds.
pub fn analyse(l: &[f32], r: &[f32], sr: u32, key: u8, hold: f64) -> NoteFeatures {
    let n = l.len().min(r.len());
    let mono: Vec<f32> = (0..n).map(|i| 0.5 * (l[i] + r[i])).collect();
    let peak = mono.iter().fold(0f32, |p, x| p.max(x.abs())).max(l.iter().chain(r).fold(0f32, |p, x| p.max(x.abs())));
    let mut out = NoteFeatures { mel: vec![FLOOR_DB.max(-60.0); MEL_BANDS], peak_db: 20.0 * peak.max(1e-9).log10(), ..Default::default() };
    if n < FFT || peak < 1e-7 {
        return out;
    }
    let f0 = 440.0 * 2f32.powf((key as f32 - 69.0) / 12.0);
    let bin_hz = sr as f32 / FFT as f32;
    let bank = mel_bank(sr);
    let window: Vec<f32> = (0..FFT).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT as f32).cos()).collect();
    // bins on a harmonic of the played pitch (± 3 %, at most a sixth of the pitch, at least a bin
    // and a half), and the share of the band they cover: noise lands on them by chance that often
    let on_harmonic: Vec<bool> = (0..FFT / 2 + 1)
        .map(|k| {
            let hz = k as f32 * bin_hz;
            let h = (hz / f0).round();
            (50.0..12_000.0).contains(&hz) && h >= 1.0 && (hz - h * f0).abs() <= (0.03 * h * f0).min(f0 / 6.0).max(1.5 * bin_hz)
        })
        .collect();
    let band_bins = (0..FFT / 2 + 1).filter(|&k| (50.0..12_000.0).contains(&(k as f32 * bin_hz))).count().max(1);
    let chance = on_harmonic.iter().filter(|&&b| b).count() as f32 / band_bins as f32;
    let mut planner = RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(FFT);
    let (mut buf, mut spec) = (fft.make_input_vec(), fft.make_output_vec());
    let frames = (n - FFT) / HOP + 1;
    let held_frames = ((hold * sr as f64) as usize).saturating_sub(FFT / 2) / HOP + 1;
    // per frame: level (dB), power spectrum
    let mut env = Vec::with_capacity(frames);
    let (mut mel_acc, mut w_acc) = (vec![0f64; MEL_BANDS], 0f64);
    let (mut cen_acc, mut flat_acc, mut harm_acc, mut low_acc) = (0f64, 0f64, 0f64, 0f64);
    let mut cents = vec![];
    let mut prev: Option<Vec<f32>> = None;
    let mut flux = vec![];
    for f in 0..frames {
        let at = f * HOP;
        for i in 0..FFT {
            buf[i] = mono[at + i] * window[i];
        }
        fft.process(&mut buf, &mut spec).ok();
        let pow: Vec<f32> = spec.iter().map(|c| c.norm_sqr()).collect();
        let total: f32 = pow.iter().sum();
        let rms = (mono[at..at + FFT].iter().map(|x| x * x).sum::<f32>() / FFT as f32).sqrt();
        env.push(20.0 * rms.max(1e-9).log10());
        if f >= held_frames || total <= 0.0 {
            continue;
        }
        // held part: weighted by its energy, so the loud body counts more than the onset's edge
        let w = total as f64;
        w_acc += w;
        for (b, filt) in bank.iter().enumerate() {
            let e: f32 = filt.iter().map(|&(k, g)| pow[k] * g).sum();
            mel_acc[b] += w * db(e) as f64;
        }
        let (mut num, mut den) = (0f32, 0f32);
        let (mut geo, mut ari, mut cnt) = (0f64, 0f64, 0usize);
        let (mut harm, mut band, mut low) = (0f32, 0f32, 0f32);
        for (k, &p) in pow.iter().enumerate().skip(1) {
            let hz = k as f32 * bin_hz;
            num += hz * p;
            den += p;
            if hz < 150.0 {
                low += p;
            }
            if (100.0..12_000.0).contains(&hz) {
                geo += (p as f64 + 1e-20).ln();
                ari += p as f64;
                cnt += 1;
            }
            if (50.0..12_000.0).contains(&hz) {
                band += p;
                if on_harmonic[k] {
                    harm += p;
                }
            }
        }
        let c = num / den.max(1e-20);
        cen_acc += w * c as f64;
        cents.push(c.max(20.0).log2());
        if cnt > 0 && ari > 0.0 {
            flat_acc += w * ((geo / cnt as f64).exp() / (ari / cnt as f64)).min(1.0);
        }
        let share = harm / band.max(1e-20);
        harm_acc += w * ((share - chance) / (1.0 - chance).max(1e-3)).clamp(0.0, 1.0) as f64;
        low_acc += w * (low / den.max(1e-20)) as f64;
        let norm: Vec<f32> = pow.iter().map(|p| p.sqrt() / total.sqrt().max(1e-20)).collect();
        if let Some(p) = &prev {
            flux.push(norm.iter().zip(p).map(|(a, b)| (a - b).max(0.0)).sum::<f32>());
        }
        prev = Some(norm);
    }
    if w_acc <= 0.0 {
        return out;
    }
    let mels: Vec<f32> = mel_acc.iter().map(|x| (x / w_acc) as f32).collect();
    let top = mels.iter().cloned().fold(FLOOR_DB, f32::max);
    out.mel = mels.iter().map(|m| (m - top).max(-60.0)).collect();
    out.centroid = (cen_acc / w_acc) as f32;
    out.flatness = (flat_acc / w_acc) as f32;
    out.harmonicity = (harm_acc / w_acc) as f32;
    out.low = (low_acc / w_acc) as f32;
    // envelope (frame times are the frames' centres)
    let t = |f: usize| (f * HOP + FFT / 2) as f32 / sr as f32;
    let (pk_i, pk) = env.iter().enumerate().fold((0, FLOOR_DB), |a, (i, &v)| if v > a.1 { (i, v) } else { a });
    let onset = env.iter().position(|&v| v > pk - 40.0).unwrap_or(0);
    let top3 = env.iter().position(|&v| v >= pk - 3.0).unwrap_or(pk_i);
    out.attack = (t(top3) - t(onset)).max(0.0) + 0.002;
    let held_end = held_frames.min(env.len()).saturating_sub(1);
    out.sustain =
        (env[held_end.saturating_sub(2)..=held_end].iter().sum::<f32>() / (held_end - held_end.saturating_sub(2) + 1) as f32 - pk).min(0.0);
    let end = t(env.len() - 1);
    out.ring = env.iter().enumerate().skip(pk_i).find(|&(_, &v)| v < pk - 40.0).map_or(end - t(pk_i), |(i, _)| t(i) - t(pk_i));
    out.release = env
        .iter()
        .enumerate()
        .skip(held_end)
        .find(|&(_, &v)| v < pk - 40.0)
        .map_or(end - hold as f32, |(i, _)| (t(i) - hold as f32).max(0.0));
    // motion while held, after the attack: centroid wander, flux, and the level's wobble around
    // its trend (a tremolo; a plain decay is a straight line in dB)
    let from = (top3 + 2).min(cents.len());
    let wander = std_dev(&cents[from..]);
    let fl = if flux.len() > from { flux[from..].iter().sum::<f32>() / (flux.len() - from) as f32 } else { 0.0 };
    let lv = &env[top3.min(held_end)..=held_end];
    let wobble = detrended_std(lv) / 6.0;
    out.motion = (wander + fl + wobble).min(4.0);
    // width over the held part
    let m = ((hold * sr as f64) as usize).min(n);
    let (mut lr, mut ll, mut rr) = (0f64, 0f64, 0f64);
    for i in 0..m {
        lr += (l[i] * r[i]) as f64;
        ll += (l[i] * l[i]) as f64;
        rr += (r[i] * r[i]) as f64;
    }
    out.width = if ll > 0.0 && rr > 0.0 { (1.0 - lr / (ll * rr).sqrt()).clamp(0.0, 1.0) as f32 } else { 0.0 };
    out
}

fn std_dev(x: &[f32]) -> f32 {
    if x.len() < 2 {
        return 0.0;
    }
    let m = x.iter().sum::<f32>() / x.len() as f32;
    (x.iter().map(|v| (v - m).powi(2)).sum::<f32>() / x.len() as f32).sqrt()
}

fn detrended_std(y: &[f32]) -> f32 {
    let n = y.len();
    if n < 3 {
        return 0.0;
    }
    let mx = (n - 1) as f32 / 2.0;
    let my = y.iter().sum::<f32>() / n as f32;
    let (mut sxy, mut sxx) = (0f32, 0f32);
    for (i, v) in y.iter().enumerate() {
        sxy += (i as f32 - mx) * (v - my);
        sxx += (i as f32 - mx).powi(2);
    }
    let b = sxy / sxx.max(1e-9);
    let res: Vec<f32> = y.iter().enumerate().map(|(i, v)| v - (my + b * (i as f32 - mx))).collect();
    std_dev(&res)
}

/// FNV-1a over `s`: small, stable across platforms and languages (the UI computes the same).
pub fn fnv(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in s.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// What a sound is made of, as a stable string: its source and every parameter that shapes it.
/// Its hash is the sound's entry in the fingerprint; changing a patch changes it.
pub fn definition(src: &ChannelSrc) -> String {
    match src {
        // the instrument's mapping (its SFZ) and the knobs a new channel starts with
        ChannelSrc::Keys { keys } => {
            format!("keys:{}:{:08x}:{}", keys.instrument, sfz_hash(&keys.instrument), serde_json::to_string(keys).unwrap_or_default())
        }
        ChannelSrc::Hybrid { hybrid } => {
            format!(
                "hybrid:{}:{:08x}:{}",
                hybrid.instrument,
                sfz_hash(&hybrid.instrument),
                serde_json::to_string(&hybrid.synth.params).unwrap_or_default()
            )
        }
        _ => serde_json::to_string(src).unwrap_or_default(),
    }
}

/// Hash of an instrument's SFZ mapping, line endings normalized: a Windows checkout converts the
/// embedded file to CRLF, and the same mapping must hash the same on every platform.
fn sfz_hash(instrument: &str) -> u32 {
    text_hash(crate::keys::instrument(instrument).map_or("", |i| i.sfz))
}

fn text_hash(text: &str) -> u32 {
    fnv(&text.replace("\r\n", "\n"))
}

/// The catalog's fingerprint: every sound's id and definition hash, in id order.
pub fn fingerprint<'a>(sounds: impl IntoIterator<Item = (&'a str, u32)>) -> String {
    let mut v: Vec<(&str, u32)> = sounds.into_iter().collect();
    v.sort();
    let s: String = v.iter().map(|(id, h)| format!("{id}={h:08x};")).collect();
    format!("{:08x}", fnv(&s))
}

/// The musical roles a sound is coloured and filtered by.
/// `bell` covers bells and mallets (marimba, vibraphone, kalimba).
pub const ROLES: [&str; 9] = ["bass", "keys", "pad", "pluck", "lead", "bell", "orchestral", "texture", "fx"];

/// Perceptual traits, each scored 0..1 against the whole catalog.
pub const TRAITS: [&str; 15] = [
    "bright",
    "dark",
    "warm",
    "airy",
    "metallic",
    "soft",
    "punchy",
    "short",
    "long",
    "evolving",
    "wide",
    "deep",
    "noisy",
    "sustained",
    "plucked",
];

/// One playable factory sound.
#[derive(Clone, Debug)]
pub struct Sound {
    /// Stable id: `<source>/<patch>`.
    pub id: String,
    /// `synth`, `hybrid`, `keys`, `resonator` or `musicbox`.
    pub source: &'static str,
    /// The patch's own (English) name; the UI localizes it as its menus do.
    pub name: String,
    /// The category its own browser files it under.
    pub category: String,
    /// The primary role its category gives it (`None`: decided from how it sounds).
    pub role: Option<&'static str>,
    pub src: ChannelSrc,
    /// Keys it can play.
    pub range: (u8, u8),
    pub bass: bool,
    /// Hash of [`definition`] (Resonator: of its preset's state as the UI stores it).
    pub def: u32,
    /// The StinStudio Instruments instrument whose recordings it plays, if any.
    pub instrument: Option<&'static str>,
}

fn synth_role(category: &str) -> Option<&'static str> {
    Some(match category {
        "808" | "Bas" | "Bass" => "bass",
        "Pluck" | "Arp" | "Plucks & Bells" => "pluck",
        "Lead" | "Leads & Winds" => "lead",
        "Pad" | "Pads" => "pad",
        "Klawisze" | "Lo-fi" | "Keys" => "keys",
        "Dzwonki" => "bell",
        "Dęte/Smyczki" => "orchestral",
        "Textures" => "texture",
        "FX" => "fx",
        _ => return None,
    })
}

fn keys_role(info: &crate::keys::InstrumentInfo) -> &'static str {
    use crate::keys::Category::*;
    match info.category {
        Piano | Electric => "keys",
        Strings if info.id == "harp" => "pluck",
        Strings | Winds => "orchestral",
        Guitar => "pluck",
        Mallets => "bell",
    }
}

/// Every factory sound the engine defines: Synth and Hybrid presets, each StinStudio Instruments
/// voice and the Music Box. The Resonator's presets live in the UI ([`resonator_sound`]).
pub fn factory_sounds() -> Vec<Sound> {
    let mut out = vec![];
    for p in crate::poly::presets::all() {
        let Some(state) = crate::poly::preset_state(p.name) else { continue };
        let src = ChannelSrc::Synth { synth: state };
        out.push(Sound {
            id: format!("synth/{}", p.name),
            source: "synth",
            name: p.name.into(),
            category: p.category.into(),
            role: synth_role(p.category),
            def: fnv(&definition(&src)),
            src,
            range: (0, 127),
            bass: matches!(p.category, "808" | "Bas"),
            instrument: None,
        });
    }
    for p in crate::poly::hybrid::all() {
        let Some(hybrid) = crate::poly::hybrid::preset_state(p.name) else { continue };
        let inst = crate::keys::instrument(p.instrument);
        let src = ChannelSrc::Hybrid { hybrid };
        out.push(Sound {
            id: format!("hybrid/{}", p.name),
            source: "hybrid",
            name: p.name.into(),
            category: p.category.into(),
            // "Plucks & Bells" holds both: a mallet's recordings make a bell, a built-in
            // texture is decided by how it sounds
            role: match (p.category, inst) {
                ("Plucks & Bells", Some(i)) => Some(if matches!(i.category, crate::keys::Category::Mallets) { "bell" } else { "pluck" }),
                ("Plucks & Bells", None) => None,
                (c, _) => synth_role(c),
            },
            def: fnv(&definition(&src)),
            src,
            range: inst.map_or((0, 127), |i| i.range),
            bass: p.category == "Bass",
            instrument: inst.map(|i| i.id),
        });
    }
    for info in crate::keys::CATALOG {
        let src = ChannelSrc::Keys { keys: crate::model::KeysState { instrument: info.id.into(), ..Default::default() } };
        out.push(Sound {
            id: format!("keys/{}", info.id),
            source: "keys",
            name: info.name.into(),
            category: format!("{:?}", info.category),
            role: Some(keys_role(info)),
            def: fnv(&definition(&src)),
            src,
            range: info.range,
            bass: false,
            instrument: Some(info.id),
        });
    }
    let src = ChannelSrc::MusicBox { music_box: Default::default() };
    out.push(Sound {
        id: "musicbox".into(),
        source: "musicbox",
        name: "Music Box".into(),
        category: "Music Box".into(),
        role: Some("bell"),
        def: fnv(&definition(&src)),
        src,
        range: (48, 108),
        bass: false,
        instrument: None,
    });
    out
}

/// A Resonator preset as the UI defines it: `state` is the preset's state exactly as
/// `JSON.stringify` writes it (the UI hashes the same text to see that the map is current).
pub fn resonator_sound(name: &str, genre: &str, state: &str) -> Result<Sound, String> {
    let mut v: serde_json::Value = serde_json::from_str(state).map_err(|e| format!("{name}: {e}"))?;
    v["preset"] = name.into();
    let resonator: crate::model::ResonatorState = serde_json::from_value(v).map_err(|e| format!("{name}: {e}"))?;
    let role = resonator_role(&resonator);
    Ok(Sound {
        // a bass patch is probed (and heard) in the bass register
        bass: role == "bass",
        id: format!("resonator/{name}"),
        source: "resonator",
        name: name.into(),
        category: genre.into(),
        role: Some(role),
        src: ChannelSrc::Resonator { resonator },
        range: (24, 108),
        def: fnv(state),
        instrument: None,
    })
}

/// A Resonator patch's role from what it models: how it is played and what vibrates
/// (0 String, 25 Wood, 50 Glass, 75 Metal, 100 Membrane).
fn resonator_role(r: &crate::model::ResonatorState) -> &'static str {
    match (r.exciter, r.material) {
        (2, m) if m < 15.0 => "orchestral",
        (2, _) => "pad",
        (3, _) => "texture",
        (_, m) if m < 15.0 => "pluck",
        (_, m) if m > 85.0 => "bass",
        _ => "bell",
    }
}

/// Weight of each dimension of [`Features::vector`] once standardized: the 24 timbre bands
/// together count about as much as five scalars (they move together).
pub fn weights() -> Vec<f32> {
    let mut w = vec![0.45; MEL_BANDS];
    w.extend([1.2, 0.8, 1.0, 0.8, 1.2, 1.2, 1.0, 0.8, 0.9, 0.5]);
    w
}

/// Z-scores every dimension over the catalog and applies [`weights`].
pub fn standardize(vecs: &[Vec<f32>]) -> Vec<Vec<f32>> {
    let dims = vecs.first().map_or(0, Vec::len);
    let n = vecs.len().max(1) as f32;
    let w = weights();
    let mut out = vecs.to_vec();
    for d in 0..dims {
        let m = vecs.iter().map(|v| v[d]).sum::<f32>() / n;
        let sd = (vecs.iter().map(|v| (v[d] - m).powi(2)).sum::<f32>() / n).sqrt().max(1e-6);
        for v in &mut out {
            v[d] = (v[d] - m) / sd * w.get(d).copied().unwrap_or(1.0);
        }
    }
    out
}

/// Euclidean distances between standardized vectors.
pub fn distances(z: &[Vec<f32>]) -> Vec<Vec<f32>> {
    z.iter().map(|a| z.iter().map(|b| a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f32>().sqrt()).collect()).collect()
}

/// The `k` nearest other sounds of each, nearest first (ties by index).
pub fn neighbours(d: &[Vec<f32>], k: usize) -> Vec<Vec<usize>> {
    (0..d.len())
        .map(|i| {
            let mut o: Vec<usize> = (0..d.len()).filter(|&j| j != i).collect();
            o.sort_by(|&a, &b| d[i][a].total_cmp(&d[i][b]).then(a.cmp(&b)));
            o.truncate(k);
            o
        })
        .collect()
}

/// A small deterministic generator (xorshift), so a seed gives the same map everywhere.
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.max(1))
    }
    pub fn uniform(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// A seeded 2D map of the distances: classical MDS for the start, stress majorization
/// (SMACOF, weighted towards near pairs so neighbourhoods survive) to refine it, then
/// a crowded middle spread out (order kept), overlapping points pushed apart. Positions are in
/// 0..1 per axis.
pub fn layout(d: &[Vec<f32>], seed: u64) -> Vec<[f32; 2]> {
    let n = d.len();
    if n < 3 {
        return (0..n).map(|i| [0.3 + 0.4 * i as f32, 0.5]).collect();
    }
    // classical MDS: top two eigenvectors of the double-centred squared distances
    let sq: Vec<Vec<f64>> = d.iter().map(|r| r.iter().map(|&x| (x as f64).powi(2)).collect()).collect();
    let row: Vec<f64> = sq.iter().map(|r| r.iter().sum::<f64>() / n as f64).collect();
    let all = row.iter().sum::<f64>() / n as f64;
    let b: Vec<Vec<f64>> = (0..n).map(|i| (0..n).map(|j| -0.5 * (sq[i][j] - row[i] - row[j] + all)).collect()).collect();
    let mut rng = Rng::new(seed);
    let mut axes: Vec<(Vec<f64>, f64)> = vec![];
    for _ in 0..2 {
        let mut v: Vec<f64> = (0..n).map(|_| rng.uniform() as f64 - 0.5).collect();
        let mut lambda = 0.0;
        for _ in 0..300 {
            let mut w: Vec<f64> = (0..n).map(|i| (0..n).map(|j| b[i][j] * v[j]).sum()).collect();
            for (u, l) in &axes {
                let dot: f64 = w.iter().zip(u).map(|(a, b)| a * b).sum();
                for (x, y) in w.iter_mut().zip(u) {
                    *x -= dot * y;
                }
                let _ = l;
            }
            let norm = w.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12);
            lambda = norm;
            v = w.into_iter().map(|x| x / norm).collect();
        }
        axes.push((v, lambda));
    }
    let mut x: Vec<[f64; 2]> = (0..n).map(|i| [axes[0].0[i] * axes[0].1.sqrt(), axes[1].0[i] * axes[1].1.sqrt()]).collect();
    // SMACOF with weights 1/d²: the Guttman transform with a weighted Laplacian, solved by
    // Jacobi-style updates (exact enough at this size, and stable)
    let dd = |i: usize, j: usize| (d[i][j] as f64).max(1e-3);
    for _ in 0..400 {
        let mut next = vec![[0.0; 2]; n];
        for i in 0..n {
            let (mut wsum, mut acc) = (0.0, [0.0; 2]);
            for j in 0..n {
                if i == j {
                    continue;
                }
                let w = 1.0 / dd(i, j).powi(2);
                let cur = ((x[i][0] - x[j][0]).powi(2) + (x[i][1] - x[j][1]).powi(2)).sqrt().max(1e-9);
                let ratio = dd(i, j) / cur;
                for k in 0..2 {
                    acc[k] += w * (x[j][k] + ratio * (x[i][k] - x[j][k]));
                }
                wsum += w;
            }
            next[i] = [acc[0] / wsum, acc[1] / wsum];
        }
        x = next;
    }
    // spread the crowded middle: each axis moves halfway towards its rank, which keeps every
    // left/right and up/down order but gives a dense cluster room to show its members
    for k in 0..2 {
        let col: Vec<f32> = x.iter().map(|q| q[k] as f32).collect();
        let r = ranks(&col);
        let (lo, hi) = col.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
        let span = (hi - lo).max(1e-9) as f64;
        for (q, rk) in x.iter_mut().zip(&r) {
            q[k] = 0.5 * (q[k] - lo as f64) / span + 0.5 * *rk as f64;
        }
    }
    let mut p = normalize(&x);
    separate(&mut p, 0.02);
    normalize(&p).into_iter().map(|q| [q[0] as f32, q[1] as f32]).collect()
}

/// Pushes apart points closer than `min` (a dot's width), symmetric and bounded.
fn separate(p: &mut [[f64; 2]], min: f64) {
    let n = p.len();
    for _ in 0..120 {
        let mut moved = false;
        for i in 0..n {
            for j in i + 1..n {
                let (dx, dy) = (p[j][0] - p[i][0], p[j][1] - p[i][1]);
                let dist = (dx * dx + dy * dy).sqrt();
                if dist < min {
                    let (ux, uy) = if dist > 1e-9 {
                        (dx / dist, dy / dist)
                    } else {
                        let a = (i * 7 + j) as f64;
                        (a.cos(), a.sin())
                    };
                    let push = (min - dist) / 2.0;
                    p[i][0] -= ux * push;
                    p[i][1] -= uy * push;
                    p[j][0] += ux * push;
                    p[j][1] += uy * push;
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
}

fn normalize(x: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for q in x {
        for k in 0..2 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    // each axis fills 0.04..0.96: the map is drawn into a rectangle, not a square
    x.iter()
        .map(|q| {
            let f = |k: usize| 0.04 + (q[k] - lo[k]) / (hi[k] - lo[k]).max(1e-9) * 0.92;
            [f(0), f(1)]
        })
        .collect()
}

/// How much of each sound's `k` nearest (in the full feature space) are also its `k` nearest
/// on the map, 0..1. Chance is k / (n − 1).
pub fn knn_preserved(d: &[Vec<f32>], pos: &[[f32; 2]], k: usize) -> f32 {
    let md: Vec<Vec<f32>> =
        pos.iter().map(|a| pos.iter().map(|b| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()).collect()).collect();
    let (full, map) = (neighbours(d, k), neighbours(&md, k));
    let hit: usize = full.iter().zip(&map).map(|(a, b)| a.iter().filter(|x| b.contains(x)).count()).sum();
    hit as f32 / (k * d.len()).max(1) as f32
}

/// Seeded k-means (k-means++ start) of map positions: the regions the map is labelled by.
pub fn kmeans(pos: &[[f32; 2]], k: usize, seed: u64) -> Vec<usize> {
    let n = pos.len();
    if n == 0 || k == 0 {
        return vec![0; n];
    }
    let mut rng = Rng::new(seed);
    let d2 = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2);
    let mut cs = vec![pos[(rng.uniform() * n as f32) as usize % n]];
    while cs.len() < k.min(n) {
        let w: Vec<f32> = pos.iter().map(|&p| cs.iter().map(|&c| d2(p, c)).fold(f32::MAX, f32::min)).collect();
        let total: f32 = w.iter().sum();
        let mut r = rng.uniform() * total;
        let mut pick = n - 1;
        for (i, x) in w.iter().enumerate() {
            if r <= *x {
                pick = i;
                break;
            }
            r -= x;
        }
        cs.push(pos[pick]);
    }
    let mut lab = vec![0; n];
    for _ in 0..100 {
        let next: Vec<usize> =
            pos.iter().map(|&p| (0..cs.len()).min_by(|&a, &b| d2(p, cs[a]).total_cmp(&d2(p, cs[b]))).unwrap_or(0)).collect();
        for (c, centre) in cs.iter_mut().enumerate() {
            let m: Vec<_> = pos.iter().zip(&next).filter(|(_, &l)| l == c).map(|(p, _)| *p).collect();
            if !m.is_empty() {
                *centre = [m.iter().map(|p| p[0]).sum::<f32>() / m.len() as f32, m.iter().map(|p| p[1]).sum::<f32>() / m.len() as f32];
            }
        }
        if next == lab {
            break;
        }
        lab = next;
    }
    lab
}

/// Each value's rank in `xs`, 0 (lowest) .. 1 (highest); ties share their mean rank.
fn ranks(xs: &[f32]) -> Vec<f32> {
    let n = xs.len();
    let mut o: Vec<usize> = (0..n).collect();
    o.sort_by(|&a, &b| xs[a].total_cmp(&xs[b]));
    let mut r = vec![0.0; n];
    let mut i = 0;
    while i < n {
        let mut j = i;
        while j + 1 < n && xs[o[j + 1]] == xs[o[i]] {
            j += 1;
        }
        let v = (i + j) as f32 / 2.0 / (n - 1).max(1) as f32;
        for &k in &o[i..=j] {
            r[k] = v;
        }
        i = j + 1;
    }
    r
}

/// Every sound's [`TRAITS`] scores, 0..1, relative to the catalog: "bright" is brighter than
/// most factory sounds, not brighter than some absolute line.
pub fn traits(f: &[Features]) -> Vec<Vec<f32>> {
    let col = |g: &dyn Fn(&Features) -> f32| ranks(&f.iter().map(g).collect::<Vec<_>>());
    let band = |x: &Features, a: usize, b: usize| x.mel[a..b].iter().sum::<f32>() / (b - a) as f32;
    let bright = col(&|x| x.centroid.max(1.0).log2());
    let warm = col(&|x| band(x, 3, 11) - band(x, 15, MEL_BANDS) - 30.0 * x.flatness + 4.0 * x.harmonicity);
    let airy = col(&|x| band(x, 18, MEL_BANDS) + 25.0 * x.flatness);
    let metallic = col(&|x| (1.0 - x.harmonicity) * (1.0 - 2.0 * x.flatness).max(0.0));
    let attack = col(&|x| x.attack.max(0.001).ln());
    let ring = col(&|x| x.ring.max(0.02).ln() + x.release.max(0.02).ln());
    let sustain = col(&|x| x.sustain);
    let motion = col(&|x| x.motion);
    let width = col(&|x| x.width);
    let low = col(&|x| x.low);
    // flatness spans decades between tonal sounds: its logarithm ranks them
    let noisy = col(&|x| (x.flatness + 1e-7).ln());
    (0..f.len())
        .map(|i| {
            let short = 0.5 * (1.0 - ring[i]) + 0.5 * (1.0 - sustain[i]);
            vec![
                bright[i],
                1.0 - bright[i],
                warm[i],
                airy[i],
                metallic[i],
                0.6 * attack[i] + 0.4 * (1.0 - bright[i]),
                0.6 * (1.0 - attack[i]) + 0.4 * (1.0 - ring[i]),
                short,
                1.0 - short,
                motion[i],
                width[i],
                low[i],
                noisy[i],
                sustain[i],
                0.5 * (1.0 - sustain[i]) + 0.5 * (1.0 - attack[i]),
            ]
        })
        .collect()
}

/// The score of trait `name` in a [`traits`] row.
pub fn trait_score(row: &[f32], name: &str) -> f32 {
    TRAITS.iter().position(|t| *t == name).map_or(0.0, |i| row[i])
}

/// A role for a sound its category leaves open (Resonator presets, Hybrid "Plucks & Bells"),
/// from how it sounds.
pub fn role_from_traits(row: &[f32]) -> &'static str {
    let t = |n| trait_score(row, n);
    if t("metallic") > 0.72 && t("plucked") > 0.4 {
        "bell"
    } else if t("deep") > 0.85 && t("bright") < 0.35 {
        "bass"
    } else if t("sustained") > 0.6 && t("soft") > 0.6 {
        "pad"
    } else if t("noisy") > 0.85 && t("evolving") > 0.6 {
        "texture"
    } else if t("plucked") > 0.5 {
        "pluck"
    } else {
        "keys"
    }
}

/// Further roles a sound also fits, from how it sounds (never its primary one).
pub fn secondary_roles(primary: &str, row: &[f32]) -> Vec<&'static str> {
    let t = |n| trait_score(row, n);
    let mut out = vec![];
    let mut add = |r: &'static str, yes: bool| {
        if yes && r != primary {
            out.push(r);
        }
    };
    add("pad", t("sustained") > 0.7 && t("soft") > 0.6);
    add("pluck", t("plucked") > 0.75);
    add("bell", t("metallic") > 0.8 && t("plucked") > 0.5);
    add("bass", t("deep") > 0.85);
    add("texture", t("evolving") > 0.85 && t("noisy") > 0.6);
    add("lead", t("sustained") > 0.6 && t("bright") > 0.65 && t("soft") < 0.4);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(mut f: impl FnMut(f32) -> f32, secs: f32) -> Vec<f32> {
        (0..(secs * SR as f32) as usize).map(|i| f(i as f32 / SR as f32)).collect()
    }
    fn sine(hz: f32, t: f32) -> f32 {
        (std::f32::consts::TAU * hz * t).sin()
    }
    fn noise() -> impl FnMut() -> f32 {
        let mut s = 0x1234_5678u32;
        move || {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s as f32 / u32::MAX as f32) * 2.0 - 1.0
        }
    }

    #[test]
    fn a_harmonic_tone_is_harmonic_and_tonal_and_noise_is_flat() {
        let x = tone(|t| 0.3 * (sine(261.6, t) + 0.5 * sine(523.3, t) + 0.25 * sine(784.9, t)) * if t < 1.0 { 1.0 } else { 0.0 }, 3.0);
        let a = analyse(&x, &x, SR, 60, 1.0);
        assert!(a.harmonicity > 0.9, "{a:?}");
        assert!(a.flatness < 0.05, "{a:?}");
        assert!(a.width < 0.01);
        let mut n = noise();
        let y = tone(|t| 0.3 * n() * if t < 1.0 { 1.0 } else { 0.0 }, 3.0);
        let b = analyse(&y, &y, SR, 60, 1.0);
        assert!(b.flatness > 0.4 && b.harmonicity < 0.3, "{b:?}");
        assert!(b.centroid > 4.0 * a.centroid);
    }

    #[test]
    fn inharmonic_partials_read_as_metallic_not_noisy() {
        // a bell: partials at non-integer ratios of the key
        let x = tone(|t| 0.2 * [1.0, 2.76, 5.40, 8.93].iter().map(|r| sine(261.6 * r, t)).sum::<f32>() * (-t * 1.5).exp(), 3.0);
        let a = analyse(&x, &x, SR, 60, 1.0);
        assert!(a.harmonicity < 0.5 && a.flatness < 0.1, "{a:?}");
    }

    #[test]
    fn envelope_separates_plucks_from_pads() {
        let pluck = tone(|t| 0.5 * sine(220.0, t) * (-t * 9.0).exp(), 3.0);
        let pad = tone(|t| 0.5 * sine(220.0, t) * (t / 0.4).min(1.0) * if t < 1.0 { 1.0 } else { (-(t - 1.0) * 3.0).exp() }, 3.0);
        let (p, q) = (analyse(&pluck, &pluck, SR, 57, 1.0), analyse(&pad, &pad, SR, 57, 1.0));
        assert!(p.attack < 0.03 && q.attack > 0.2, "{p:?} {q:?}");
        assert!(p.sustain < -30.0 && q.sustain > -3.0, "{p:?} {q:?}");
        assert!(p.ring < q.ring);
        assert!(q.release > 0.5 && q.release < 1.8, "{q:?}");
    }

    #[test]
    fn tremolo_and_sweeps_move_a_static_tone_does_not() {
        let still = tone(|t| 0.4 * sine(330.0, t) * if t < 1.0 { 1.0 } else { 0.0 }, 3.0);
        let wobble = tone(|t| 0.4 * sine(330.0, t) * (0.6 + 0.4 * sine(5.0, t)) * if t < 1.0 { 1.0 } else { 0.0 }, 3.0);
        let (a, b) = (analyse(&still, &still, SR, 64, 1.0), analyse(&wobble, &wobble, SR, 64, 1.0));
        assert!(b.motion > a.motion + 0.2, "{a:?} {b:?}");
    }

    #[test]
    fn unrelated_channels_are_wide_silence_is_invalid() {
        let (mut n1, mut n2) = (noise(), noise());
        n2();
        let l = tone(|_| 0.2 * n1(), 3.0);
        let r = tone(|_| 0.2 * n2(), 3.0);
        assert!(analyse(&l, &r, SR, 60, 1.0).width > 0.8);
        let z = vec![0.0; SR as usize * 3];
        let f = Features::of(&[analyse(&z, &z, SR, 60, 1.0)]);
        assert!(!f.valid());
    }

    #[test]
    fn probe_keys_stay_in_the_instruments_range() {
        assert_eq!(probe_keys(false, (21, 108)), [48, 60, 72]);
        assert_eq!(probe_keys(true, (0, 127)), [31, 38, 45]);
        for k in probe_keys(false, (60, 96)) {
            assert!((60..=96).contains(&k), "{k}");
        }
        for k in probe_keys(false, (36, 64)) {
            assert!((36..=64).contains(&k), "{k}");
        }
        // the Glockenspiel's range folds C3, C4 and C5 onto one key: three distinct keys instead
        let g = probe_keys(false, (77, 108));
        assert!(g[0] < g[1] && g[1] < g[2] && g[0] >= 77 && g[2] <= 108, "{g:?}");
    }

    #[test]
    fn a_keys_definition_follows_its_patch_and_ignores_line_endings() {
        let piano = |attack| {
            let mut keys = crate::model::KeysState { instrument: crate::keys::CATALOG[0].id.into(), ..Default::default() };
            keys.attack = attack;
            definition(&ChannelSrc::Keys { keys })
        };
        let base = crate::model::KeysState::default().attack;
        assert_ne!(piano(base), piano(base + 0.1), "the same instrument and SFZ with another attack is another sound");
        let lf = crate::keys::CATALOG[0].sfz.replace("\r\n", "\n");
        assert_eq!(text_hash(&lf), text_hash(&lf.replace('\n', "\r\n")), "a CRLF checkout hashes like an LF one");
        assert_eq!(sfz_hash(crate::keys::CATALOG[0].id), text_hash(&lf));
    }

    #[test]
    fn a_resonator_bass_is_probed_low() {
        let bass = resonator_sound("Log", "Afro", r#"{"exciter":0,"material":95}"#).unwrap();
        assert!(bass.bass && probe_keys(bass.bass, bass.range) == [31, 38, 45]);
        let bell = resonator_sound("Glass", "Ambient", r#"{"exciter":0,"material":60}"#).unwrap();
        assert!(!bell.bass);
    }

    #[test]
    fn the_fingerprint_follows_every_definition_and_ignores_order() {
        let a = fingerprint([("synth/A", 1), ("keys/b", 2)]);
        assert_eq!(a, fingerprint([("keys/b", 2), ("synth/A", 1)]));
        assert_ne!(a, fingerprint([("synth/A", 1), ("keys/b", 3)]));
        // the UI hashes the same way: these are FNV-1a 32's reference values
        assert_eq!(fnv(""), 0x811c_9dc5);
        assert_eq!(fnv("a"), 0xe40c_292c);
    }

    #[test]
    fn the_factory_catalog_is_complete_with_unique_stable_ids() {
        let all = factory_sounds();
        let count = |src| all.iter().filter(|s| s.source == src).count();
        assert_eq!(count("synth"), crate::poly::presets::all().len());
        assert_eq!(count("hybrid"), crate::poly::hybrid::all().len());
        assert_eq!(count("keys"), crate::keys::CATALOG.len());
        assert_eq!(count("musicbox"), 1);
        let mut ids: Vec<_> = all.iter().map(|s| s.id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all.len(), "ids are unique even where names repeat across engines");
        assert!(all.iter().all(|s| s.range.0 <= s.range.1));
        let r = resonator_sound("Glass", "Ambient", r#"{"exciter":0,"material":60}"#).unwrap();
        assert_eq!((r.id.as_str(), r.def), ("resonator/Glass", fnv(r#"{"exciter":0,"material":60}"#)));
        assert!(matches!(r.src, ChannelSrc::Resonator { ref resonator } if resonator.preset.as_deref() == Some("Glass")));
    }

    #[test]
    fn neighbours_layout_and_regions_are_seeded_and_keep_clusters_apart() {
        // three tight clusters in 6-D
        let mut rng = Rng::new(7);
        let vecs: Vec<Vec<f32>> = (0..30).map(|i| (0..6).map(|d| if d == i % 3 { 10.0 } else { 0.0 } + rng.uniform()).collect()).collect();
        let d = distances(&vecs);
        let nn = neighbours(&d, 5);
        assert!(nn.iter().enumerate().all(|(i, n)| n.iter().all(|j| j % 3 == i % 3)));
        let a = layout(&d, 42);
        assert_eq!(a, layout(&d, 42), "the same seed gives the same map");
        assert!(a.iter().all(|p| (0.0..=1.0).contains(&p[0]) && (0.0..=1.0).contains(&p[1])));
        // inside a cluster the order is noise; across clusters it must hold (chance: 5/29)
        assert!(knn_preserved(&d, &a, 5) > 0.5, "{}", knn_preserved(&d, &a, 5));
        for i in 0..a.len() {
            for j in i + 1..a.len() {
                let dist = ((a[i][0] - a[j][0]).powi(2) + (a[i][1] - a[j][1]).powi(2)).sqrt();
                assert!(dist > 0.015, "no two dots overlap");
            }
        }
        let lab = kmeans(&a, 3, 1);
        for i in 0..30 {
            assert_eq!(lab[i], lab[i % 3], "regions follow the clusters");
        }
    }

    #[test]
    fn traits_rank_against_the_catalog() {
        let f = |centroid, attack, sustain| Features {
            mel: vec![-20.0; MEL_BANDS],
            centroid,
            attack,
            sustain,
            ring: 1.0,
            release: 0.5,
            harmonicity: 0.9,
            ..Default::default()
        };
        let t = traits(&[f(400.0, 0.2, 0.0), f(3000.0, 0.003, -40.0), f(1200.0, 0.05, -10.0)]);
        assert!(trait_score(&t[1], "bright") > trait_score(&t[0], "bright"));
        assert!(trait_score(&t[0], "soft") > trait_score(&t[1], "soft"));
        assert!(trait_score(&t[1], "plucked") > trait_score(&t[0], "plucked"));
        assert!(trait_score(&t[0], "sustained") > trait_score(&t[1], "sustained"));
        assert_eq!(ranks(&[3.0, 1.0, 1.0]), vec![1.0, 0.25, 0.25]);
    }

    /// The shipped map describes today's factory sounds. When a preset or an instrument
    /// changes, run `node scripts/nebula-data.mjs` (the UI then also stops trusting the map).
    #[test]
    fn the_shipped_map_matches_the_factory_catalog() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/data/nebula.json");
        let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let shipped: std::collections::BTreeMap<String, String> = doc["sounds"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["src"] != "resonator")
            .map(|s| (s["id"].as_str().unwrap().to_string(), s["def"].as_str().unwrap().to_string()))
            .collect();
        let now: std::collections::BTreeMap<String, String> =
            factory_sounds().into_iter().map(|s| (s.id, format!("{:08x}", s.def))).collect();
        let stale: Vec<_> = now.iter().filter(|(id, def)| shipped.get(*id) != Some(def)).map(|(id, _)| id).collect();
        let gone: Vec<_> = shipped.keys().filter(|id| !now.contains_key(*id)).collect();
        assert!(
            stale.is_empty() && gone.is_empty(),
            "nebula.json is stale (run node scripts/nebula-data.mjs): changed or new {stale:?}, removed {gone:?}"
        );
        let defs: Vec<(String, u32)> = doc["sounds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| (s["id"].as_str().unwrap().to_string(), u32::from_str_radix(s["def"].as_str().unwrap(), 16).unwrap()))
            .collect();
        assert_eq!(doc["fingerprint"], fingerprint(defs.iter().map(|(i, d)| (i.as_str(), *d))));
    }
}
