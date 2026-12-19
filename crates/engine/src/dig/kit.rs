//! Kit: a whole drum kit from the library in one roll, by Pulse's genre styles (its 75 style
//! names: "Rolling tech house", "UK garage", …), with lock and re-roll, and Swap, which steps a
//! slot through the sounds nearest to it while the loop plays.
//!
//! The slots are Pulse's lanes (Kick, Clap, Snare, Closed hat, Open hat, Ride, Tom, Shaker,
//! Rim, Bell, Hand, Jingle, Crash, Perc, Bass, FX), so a kit lands on the lanes of the same
//! name. A style sets the kit's character the way Pulse's own kits read it: its Tone (darker or
//! brighter) and Drive (harder attacks), and its flavour (lo-fi kits lean dusty and soft, hard
//! and big-room kits punchy). Each slot is scored by how close a sound sits to that character
//! *within its own role* (a dark kit gets the darker kicks and the darker hats, not a dark hat
//! scored against kicks), and the roll draws from the best few, so the kit hangs together.

use serde::{Deserialize, Serialize};

use super::map::{near, Among};
use super::search::{Aspect, Library};
use super::Role;
use crate::dsp::suite::pulse::genres::{self, role as lane, ROLE_NAMES, STYLES};
use crate::sample_info::SampleKind;

/// A kit's size: 8, 12 or 16 slots.
pub fn lanes(size: usize) -> &'static [usize] {
    const EIGHT: [usize; 8] = [lane::KICK, lane::CLAP, lane::SNARE, lane::CH, lane::OH, lane::PERC, lane::RIDE, lane::CRASH];
    const TWELVE: [usize; 12] = [
        lane::KICK,
        lane::CLAP,
        lane::SNARE,
        lane::CH,
        lane::OH,
        lane::RIDE,
        lane::TOM,
        lane::SHAKER,
        lane::RIM,
        lane::HAND,
        lane::CRASH,
        lane::PERC,
    ];
    const ALL: [usize; 16] = [
        lane::KICK,
        lane::CLAP,
        lane::SNARE,
        lane::CH,
        lane::OH,
        lane::RIDE,
        lane::TOM,
        lane::SHAKER,
        lane::RIM,
        lane::BELL,
        lane::HAND,
        lane::JINGLE,
        lane::CRASH,
        lane::PERC,
        lane::BASS,
        lane::FX,
    ];
    match size {
        0..=8 => &EIGHT,
        9..=12 => &TWELVE,
        _ => &ALL,
    }
}

/// The library role a Pulse lane takes, and the name words that make a sound a better pick for
/// it (a tom for the Tom lane, a shaker for Shaker).
pub fn lane_role(l: usize) -> (Role, &'static [&'static str]) {
    match l {
        lane::KICK => (Role::Kick, &[]),
        lane::CLAP => (Role::Clap, &[]),
        lane::SNARE => (Role::Snare, &[]),
        lane::CH => (Role::Hat, &[]),
        lane::OH => (Role::OpenHat, &[]),
        lane::RIDE => (Role::Ride, &[]),
        lane::TOM => (Role::Perc, &["tom", "toms"]),
        lane::SHAKER => (Role::Perc, &["shaker", "shake", "shakers"]),
        lane::RIM => (Role::Perc, &["rim", "rimshot", "rims", "stick"]),
        lane::BELL => (Role::Perc, &["bell", "cowbell", "agogo"]),
        lane::HAND => (Role::Perc, &["conga", "bongo", "congas", "bongos", "djembe", "hand", "tabla"]),
        lane::JINGLE => (Role::Perc, &["tamb", "tambourine", "jingle"]),
        lane::CRASH => (Role::Crash, &[]),
        lane::PERC => (Role::Perc, &[]),
        lane::BASS => (Role::Bass, &[]),
        _ => (Role::Fx, &[]),
    }
}

/// The character a style asks for: where in each role's spread of brightness and of attack
/// hardness the picks should sit (0 … 1).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Character {
    pub bright: f32,
    pub punch: f32,
    /// Shorter (0) … longer (1) decays.
    pub length: f32,
}

impl Default for Character {
    fn default() -> Character {
        Character { bright: 0.5, punch: 0.5, length: 0.5 }
    }
}

/// The character of Pulse style `style` (an index into Pulse's styles).
pub fn character(style: usize) -> Character {
    let Some(s) = STYLES.get(style) else { return Character::default() };
    let flavour = genres::FLAVOURS.get(s.flavour).map_or("", |f| f.name).to_ascii_lowercase();
    let mut c = Character { bright: 0.5 + s.tone / 80.0, punch: 0.45 + s.drive / 80.0, length: 0.45 + s.room / 120.0 };
    if flavour.contains("lo-fi") || flavour.contains("lofi") || flavour.contains("deep") {
        c.punch -= 0.1;
        c.bright -= 0.05;
    }
    if flavour.contains("hard") || flavour.contains("big") || flavour.contains("bass") {
        c.punch += 0.15;
    }
    if flavour.contains("ukg") || flavour.contains("garage") || flavour.contains("minimal") {
        c.length -= 0.1;
        c.bright += 0.05;
    }
    Character { bright: c.bright.clamp(0.08, 0.92), punch: c.punch.clamp(0.08, 0.92), length: c.length.clamp(0.08, 0.92) }
}

/// One slot of a kit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Slot {
    /// Pulse lane index.
    pub lane: usize,
    pub name: String,
    pub role: Role,
    /// The library index picked, `None` when the library has nothing for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pick: Option<usize>,
    pub locked: bool,
}

/// A rolled kit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Kit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    pub seed: u64,
    pub slots: Vec<Slot>,
}

/// Percentile (0…1) of each value among `xs`.
fn percentiles(xs: &[f32]) -> Vec<f32> {
    let mut order: Vec<usize> = (0..xs.len()).collect();
    order.sort_by(|&a, &b| xs[a].total_cmp(&xs[b]).then(a.cmp(&b)));
    let mut out = vec![0.5; xs.len()];
    let n = xs.len().max(2) - 1;
    for (rank, &i) in order.iter().enumerate() {
        out[i] = rank as f32 / n as f32;
    }
    out
}

/// A seeded 0…1 for (seed, slot, try).
fn rnd(seed: u64, a: u64, b: u64) -> f32 {
    let mut x = seed ^ a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    x ^= x >> 33;
    x = x.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    x ^= x >> 33;
    x = x.wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    x ^= x >> 33;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// The candidates of each role (one-shots only) with their character scores, computed once per
/// roll.
struct Pool {
    /// Per role: (library index, bright percentile, punch percentile, length percentile).
    by_role: Vec<Vec<(usize, f32, f32, f32)>>,
}

impl Pool {
    fn new(lib: &Library) -> Pool {
        let mut by_role: Vec<Vec<usize>> = vec![vec![]; Role::ALL.len()];
        for (i, s) in lib.sounds.iter().enumerate() {
            if s.info.kind == SampleKind::OneShot && s.facts().is_some() {
                by_role[s.role().index()].push(i);
            }
        }
        let by_role = by_role
            .into_iter()
            .map(|idx| {
                let f: Vec<&super::Facts> = idx.iter().filter_map(|&i| lib.sounds[i].facts()).collect();
                let b = percentiles(&f.iter().map(|f| f.bright).collect::<Vec<_>>());
                let p = percentiles(&f.iter().map(|f| -f.attack).collect::<Vec<_>>());
                let l = percentiles(&f.iter().map(|f| f.decay).collect::<Vec<_>>());
                idx.iter().enumerate().map(|(k, &i)| (i, b[k], p[k], l[k])).collect()
            })
            .collect();
        Pool { by_role }
    }
}

/// How many of the best-fitting sounds a roll draws from.
const DRAW_FROM: usize = 6;

/// Rolls a kit of `size` slots for Pulse style `style` (by name; `None`: a neutral kit) with
/// `seed`. `locks` are (lane, library index) pairs that stay as they are. Same library, style,
/// seed and locks give the same kit.
pub fn roll(lib: &Library, style: Option<&str>, size: usize, seed: u64, locks: &[(usize, usize)]) -> Kit {
    let si = style.and_then(genres::style_index);
    let ch = si.map_or_else(Character::default, character);
    let pool = Pool::new(lib);
    let mut used: Vec<usize> = locks.iter().map(|l| l.1).collect();
    let mut slots = vec![];
    for (k, &l) in lanes(size).iter().enumerate() {
        let (role, words) = lane_role(l);
        if let Some(&(_, i)) = locks.iter().find(|x| x.0 == l).filter(|x| x.1 < lib.len()) {
            slots.push(Slot { lane: l, name: ROLE_NAMES[l].to_string(), role, pick: Some(i), locked: true });
            continue;
        }
        let cands = &pool.by_role[role.index()];
        let mut scored: Vec<(f32, usize)> = cands
            .iter()
            .filter(|c| !used.contains(&c.0))
            .map(|&(i, b, p, len)| {
                let mut s = -((b - ch.bright).abs() * 1.0 + (p - ch.punch).abs() * 0.8 + (len - ch.length).abs() * 0.5);
                if !words.is_empty() {
                    let stem = lib.sounds[i].stem().to_lowercase();
                    if stem.split(|c: char| !c.is_alphanumeric()).any(|w| words.contains(&w)) {
                        s += 1.0;
                    }
                }
                (s, i)
            })
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        // the best few: a sixth of the role's sounds, two to six of them
        let top = scored.len().min(scored.len().div_ceil(6).clamp(2, DRAW_FROM));
        let pick = (top > 0).then(|| scored[((rnd(seed, k as u64, 0) * top as f32) as usize).min(top - 1)].1);
        if let Some(i) = pick {
            used.push(i);
        }
        slots.push(Slot { lane: l, name: ROLE_NAMES[l].to_string(), role, pick, locked: false });
    }
    Kit { style: si.map(|i| STYLES[i].name.to_string()), seed, slots }
}

/// Swap: the sound `step` places along from `current` among the ten nearest of its role
/// (step 1 is the nearest, wrapping after ten; step 0 is `current`). What the arrow keys step
/// through while the loop plays.
pub fn swap(lib: &Library, current: usize, step: i32) -> Option<usize> {
    if step == 0 {
        return Some(current);
    }
    let near = near(lib, current, 10, &Aspect::default(), Among::SameRole);
    if near.is_empty() {
        return None;
    }
    let k = ((step - step.signum()).rem_euclid(near.len() as i32) as usize).min(near.len() - 1);
    let k = if step > 0 { k } else { near.len() - 1 - k };
    Some(near[k].0)
}

/// Pulse's style names, for the Kit page's style list.
pub fn styles() -> Vec<&'static str> {
    STYLES.iter().map(|s| s.name).collect()
}
