//! Stack and Layer: sounds that work together.
//!
//! - **Layer**: a partner for the selected sound that adds what it lacks (body, snap or air):
//!   the pair's octave bands come out flatter than the sound's alone, with a matching attack
//!   so the two hit as one. [`check`] then lines the pair up for real: the partner's start
//!   moved onto the sound's transient, its polarity flipped when the two fight in the low end,
//!   and its level set under the main sound.
//! - **Fill my mix**: sounds strongest where the current section is weakest (its band levels
//!   from Compass and the masking detector, through [`Song::bands`]).
//! - **Stack**: 2 to 6 loops that go together by genre: the genre's roles, keys that are
//!   friendly with the song's (or with the first tonal loop), tempos that fit, and spectra that
//!   do not pile up in the same bands.

use serde::{Deserialize, Serialize};

use super::keys::{self, Fit};
use super::search::Library;
use super::{Role, Song, BAND_HZ};
use crate::sample_info::SampleKind;

/// The spread (dB, standard deviation) of band levels: 0 is perfectly flat.
pub fn spread(bands: &[f32]) -> f32 {
    if bands.is_empty() {
        return 0.0;
    }
    let n = bands.len() as f32;
    let m = bands.iter().sum::<f32>() / n;
    (bands.iter().map(|b| (b - m).powi(2)).sum::<f32>() / n).sqrt()
}

fn power_db(bands: &[f32]) -> f32 {
    10.0 * bands.iter().map(|b| 10f32.powf(b / 10.0)).sum::<f32>().max(1e-12).log10()
}

/// `a` and `b` played together, `b` set `under` dB below `a` in total power.
pub fn combined(a: &[f32], b: &[f32], under: f32) -> Vec<f32> {
    let g = power_db(a) - under - power_db(b);
    a.iter().zip(b).map(|(x, y)| 10.0 * (10f32.powf(x / 10.0) + 10f32.powf((y + g) / 10.0)).max(1e-12).log10()).collect()
}

/// How much `b` fills what `a` lacks, 0 … 1: the share of `a`'s band spread that playing `b`
/// under it (3 dB down) takes away.
pub fn complement(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let s = spread(a);
    if s <= 1e-3 {
        return 0.0;
    }
    ((s - spread(&combined(a, b, 3.0))) / s).clamp(0.0, 1.0)
}

/// The roles that layer with a role (a kick with a kick, a clap with a snare or a clap …).
pub fn layer_roles(r: Role) -> &'static [Role] {
    match r {
        Role::Kick => &[Role::Kick, Role::Bass],
        Role::Snare | Role::Clap => &[Role::Clap, Role::Snare, Role::Perc],
        Role::Hat | Role::OpenHat => &[Role::Hat, Role::OpenHat, Role::Perc],
        Role::Ride | Role::Crash => &[Role::Ride, Role::Crash, Role::Fx],
        Role::Perc => &[Role::Perc, Role::Clap, Role::Hat],
        Role::Bass => &[Role::Bass, Role::Kick],
        Role::Chord | Role::Pad | Role::Lead => &[Role::Chord, Role::Pad, Role::Lead],
        Role::Vocal => &[Role::Vocal, Role::Fx],
        Role::Fx | Role::Drums | Role::Other => &[Role::Fx, Role::Drums, Role::Other],
    }
}

/// A suggested partner.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Partner {
    pub index: usize,
    pub score: f32,
    /// What it adds: "body", "snap" or "air".
    pub adds: &'static str,
}

/// What a partner adds most: low bands (body), the 1–4 kHz bands (snap) or the top (air).
fn adds(a: &[f32], b: &[f32]) -> &'static str {
    let g = combined(a, b, 3.0);
    let gain = |r: std::ops::Range<usize>| r.map(|k| g[k] - a[k]).sum::<f32>();
    let (body, snap, air) = (gain(0..4), gain(5..8), gain(8..10));
    if body >= snap && body >= air {
        "body"
    } else if snap >= air {
        "snap"
    } else {
        "air"
    }
}

/// Layer: the `n` best partners for sound `i`, best first. A partner must come from a role
/// that layers with `i`'s, be a one-shot when `i` is (a loop when `i` is a loop), and is
/// scored by how much flatter it makes the pair and how close its attack is.
pub fn layer(lib: &Library, i: usize, n: usize) -> Vec<Partner> {
    let Some(q) = lib.sounds.get(i) else { return vec![] };
    let Some(qf) = q.facts().filter(|f| f.bands.len() == BAND_HZ.len()) else { return vec![] };
    let roles = layer_roles(qf.role);
    let mut out: Vec<Partner> = lib
        .sounds
        .iter()
        .enumerate()
        .filter(|(j, s)| *j != i && s.info.kind == q.info.kind)
        .filter_map(|(j, s)| {
            let f = s.facts().filter(|f| f.bands.len() == BAND_HZ.len() && roles.contains(&f.role))?;
            let c = complement(&qf.bands, &f.bands);
            let attack = (f.attack.max(0.0005).log10() - qf.attack.max(0.0005).log10()).abs();
            // a partner in a clashing key spoils a tonal layer
            let key_ok = match (lib.sounds[i].note(), s.note()) {
                (Some(a), Some(b)) => matches!((i32::from(a) - i32::from(b)).rem_euclid(12), 0 | 5 | 7),
                _ => true,
            };
            let score = c * 3.0 - attack * 1.5 - if key_ok { 0.0 } else { 1.0 };
            (c > 0.02).then_some(Partner { index: j, score, adds: adds(&qf.bands, &f.bands) })
        })
        .collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.index.cmp(&b.index)));
    out.truncate(n);
    out
}

/// Fill my mix: the `n` sounds (of `roles`, all when empty) that fill most of what the song's
/// current section leaves empty, best first, with their score.
pub fn fill(lib: &Library, song: &Song, roles: &[Role], n: usize) -> Vec<(usize, f32)> {
    if song.bands.len() != BAND_HZ.len() {
        return vec![];
    }
    let mut out: Vec<(usize, f32)> = lib
        .sounds
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let f = s.facts().filter(|f| f.bands.len() == BAND_HZ.len())?;
            if !roles.is_empty() && !roles.contains(&f.role) {
                return None;
            }
            if !keys::passes(keys::KeyMode::Friendly, s.key(), song.key) {
                return None;
            }
            Some((i, complement(&song.bands, &f.bands)))
        })
        .collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    out.truncate(n);
    out
}

/// How a layered pair is lined up: the partner's start moved by `offset` samples (positive:
/// later), its polarity flipped or not, and its gain.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairCheck {
    pub offset: i32,
    pub flip: bool,
    /// Linear gain for the partner (it sits [`UNDER_DB`] under the main sound).
    pub gain: f32,
    /// Low-end correlation of the pair after the fix, −1 … 1 (negative: they cancel).
    pub low_corr: f32,
}

/// How far under the main sound a layer partner sits, dB.
pub const UNDER_DB: f32 = 6.0;

fn lowpass(x: &[f32], sr: u32, hz: f32) -> Vec<f32> {
    let a = 1.0 - (-std::f32::consts::TAU * hz / sr.max(1) as f32).exp();
    let (mut y1, mut y2) = (0f32, 0f32);
    x.iter()
        .map(|v| {
            y1 += a * (v - y1);
            y2 += a * (y1 - y2);
            y2
        })
        .collect()
}

fn onset(x: &[f32], sr: u32) -> usize {
    let w = (sr as usize / 1000).max(1);
    let env: Vec<f32> = x.chunks(w).map(|c| c.iter().map(|v| v.abs()).fold(0.0, f32::max)).collect();
    let top = env.iter().copied().fold(0.0, f32::max);
    env.iter().position(|v| *v >= top * 0.1).unwrap_or(0) * w
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// Lines up partner `b` under main sound `a` (mono, same rate): transients aligned (within
/// 10 ms), then the offset within ±2 ms and the polarity that make their lows (below 150 Hz,
/// the first 120 ms) add up rather than cancel, then the partner's level [`UNDER_DB`] under.
pub fn check(a: &[f32], b: &[f32], sr: u32) -> PairCheck {
    let (oa, ob) = (onset(a, sr), onset(b, sr));
    let base = (oa as i64 - ob as i64).clamp(-(sr as i64) / 100, sr as i64 / 100) as i32;
    let la = lowpass(a, sr, 150.0);
    let lb = lowpass(b, sr, 150.0);
    let span = (sr as usize * 12 / 100).max(1);
    let corr = |off: i32| -> f32 {
        let (mut num, mut ea, mut eb) = (0f32, 0f32, 0f32);
        for (t, &x) in la.iter().enumerate().take(oa + span).skip(oa) {
            let tb = t as i64 - off as i64;
            let y = if tb >= 0 && (tb as usize) < lb.len() { lb[tb as usize] } else { 0.0 };
            num += x * y;
            ea += x * x;
            eb += y * y;
        }
        num / (ea * eb).sqrt().max(1e-12)
    };
    let fine = (sr as i32 / 500).max(1);
    let mut best = (base, corr(base));
    let mut off = base - fine;
    let step = (fine / 20).max(1);
    while off <= base + fine {
        let c = corr(off);
        if c.abs() > best.1.abs() + 1e-4 {
            best = (off, c);
        }
        off += step;
    }
    let flip = best.1 < 0.0;
    let level = |x: &[f32], o: usize| rms(&x[o.min(x.len())..(o + span).min(x.len())]);
    let (ra, rb) = (level(a, oa), level(b, ob));
    let gain = if rb > 1e-9 { ra / rb * 10f32.powf(-UNDER_DB / 20.0) } else { 0.0 };
    PairCheck { offset: best.0, flip, gain: gain.min(16.0), low_corr: best.1.abs() }
}

/// A Stack genre: its tempo and the roles of its loops, most important first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Genre {
    pub name: &'static str,
    pub bpm: f64,
    pub roles: &'static [Role],
}

pub const GENRES: [Genre; 7] = [
    Genre { name: "Rolling tech house", bpm: 126.0, roles: &[Role::Drums, Role::Bass, Role::Drums, Role::Chord, Role::Vocal, Role::Fx] },
    Genre { name: "Bass house", bpm: 126.0, roles: &[Role::Drums, Role::Bass, Role::Lead, Role::Drums, Role::Vocal, Role::Fx] },
    Genre { name: "UKG two-step", bpm: 132.0, roles: &[Role::Drums, Role::Bass, Role::Chord, Role::Vocal, Role::Drums, Role::Pad] },
    Genre { name: "Speed garage", bpm: 135.0, roles: &[Role::Drums, Role::Bass, Role::Vocal, Role::Chord, Role::Drums, Role::Fx] },
    Genre { name: "Bassline", bpm: 138.0, roles: &[Role::Drums, Role::Bass, Role::Lead, Role::Vocal, Role::Drums, Role::Chord] },
    Genre { name: "Melodic house", bpm: 122.0, roles: &[Role::Drums, Role::Bass, Role::Pad, Role::Lead, Role::Chord, Role::Drums] },
    Genre { name: "Deep house", bpm: 121.0, roles: &[Role::Drums, Role::Chord, Role::Bass, Role::Pad, Role::Vocal, Role::Drums] },
];

/// A rolled stack: library indexes in layer order (`None` where the library has nothing for a
/// role), and the tempo and key it was built for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stack {
    pub genre: String,
    pub bpm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<keys::Key>,
    pub layers: Vec<Option<usize>>,
    pub roles: Vec<Role>,
}

fn rnd(seed: u64, a: u64) -> f32 {
    let mut x = seed ^ a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD16;
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// Stack: `layers` loops (2…6) for `genre` (by name; the first genre when unknown), at the
/// song's tempo when it has one (else the genre's) and in the song's key when it has one (else
/// the first tonal loop's), with `seed`. `locks` are (layer, library index) pairs kept as they
/// are. Every tonal loop is in a friendly key; every loop's tempo is within 6 % (half and double
/// time allowed).
pub fn stack(lib: &Library, genre: &str, layers: usize, seed: u64, locks: &[(usize, usize)], song: &Song) -> Stack {
    let g = GENRES.iter().find(|g| g.name.eq_ignore_ascii_case(genre)).unwrap_or(&GENRES[0]);
    let bpm = song.bpm.unwrap_or(g.bpm);
    let n = layers.clamp(2, 6);
    let roles: Vec<Role> = g.roles.iter().take(n).copied().collect();
    let mut key = song.key;
    // locked tonal loops set the key when the song has none
    if key.is_none() {
        key = locks.iter().filter_map(|l| lib.sounds.get(l.1)).find_map(|s| s.key());
    }
    let mut picks: Vec<Option<usize>> = vec![None; n];
    let mut sum_bands: Option<Vec<f32>> = None;
    let add = |sum: &mut Option<Vec<f32>>, b: &[f32]| match sum {
        Some(s) if s.len() == b.len() => *s = combined(s, b, 0.0),
        _ => *sum = Some(b.to_vec()),
    };
    for &(layer, i) in locks {
        if layer < n && i < lib.len() {
            picks[layer] = Some(i);
            if let Some(f) = lib.sounds[i].facts().filter(|f| f.bands.len() == BAND_HZ.len()) {
                add(&mut sum_bands, &f.bands);
            }
        }
    }
    for (layer, role) in roles.iter().enumerate() {
        if picks[layer].is_some() {
            continue;
        }
        let mut cands: Vec<(f32, usize)> = lib
            .sounds
            .iter()
            .enumerate()
            .filter(|(i, s)| {
                s.info.kind == SampleKind::Loop
                    && s.role() == *role
                    && !picks.contains(&Some(*i))
                    && s.info.tempo.is_some_and(|t| keys::tempo_fits(t.bpm, bpm, 0.06))
            })
            .filter(|(_, s)| match (s.key(), key) {
                (Some(k), Some(sk)) => matches!(keys::fit(k, sk), Fit::Same | Fit::Friendly),
                _ => true,
            })
            .map(|(i, s)| {
                let mut score = 0.0;
                if let (Some(f), Some(sum)) = (s.facts().filter(|f| f.bands.len() == BAND_HZ.len()), &sum_bands) {
                    score += complement(sum, &f.bands) * 2.0;
                }
                if let (Some(k), Some(sk)) = (s.key(), key) {
                    score += if keys::fit(k, sk) == Fit::Same { 0.5 } else { 0.0 };
                }
                let off = s.info.tempo.map_or(0.0, |t| (keys::tempo_ratio(t.bpm, bpm) - 1.0).abs() as f32);
                (score - off * 4.0, i)
            })
            .collect();
        cands.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let top = cands.len().min(5);
        if top == 0 {
            continue;
        }
        let i = cands[((rnd(seed, layer as u64) * top as f32) as usize).min(top - 1)].1;
        picks[layer] = Some(i);
        if key.is_none() {
            key = lib.sounds[i].key();
        }
        if let Some(f) = lib.sounds[i].facts().filter(|f| f.bands.len() == BAND_HZ.len()) {
            add(&mut sum_bands, &f.bands);
        }
    }
    Stack { genre: g.name.to_string(), bpm, key, layers: picks, roles }
}
