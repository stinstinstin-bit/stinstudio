//! Map: every analysed sound placed by how it sounds, in role zones (drums on the left, tonal
//! sounds on the right, effects and the rest below), and "near this" for Kit's Swap and
//! Chop's Find similar.
//!
//! The layout is deterministic: the same library gives the same map on every computer and
//! every run (sounds in path order, a fixed seed). Inside a zone the sounds are placed with the
//! method that places Nebula ([`crate::nebula::layout`]: classical MDS refined by stress
//! majorisation); a zone of more than [`LANDMARKS`] sounds lays out that many landmarks (picked
//! farthest-first) and puts every other sound between its three nearest landmarks, so a role
//! of 20,000 hats still lays out in well under a second.

use serde::{Deserialize, Serialize};

use super::search::{Aspect, Library};
use super::{Facts, Role, TIMBRE};
use crate::sample_info::SampleKind;

/// Most sounds laid out exactly per zone; the rest are placed between their nearest of these.
pub const LANDMARKS: usize = 160;
const SEED: u64 = 0x5D16_2026;

/// A sound on the map: its index in the library, its position (0…1 each way) and role.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub index: usize,
    pub x: f32,
    pub y: f32,
    pub role: Role,
}

/// A role's zone: centre, half-size and how many sounds it holds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Zone {
    pub role: Role,
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub count: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundMap {
    pub points: Vec<Point>,
    pub zones: Vec<Zone>,
}

/// Where each role's zone sits: drums on the left (kick low, cymbals high), tonal sounds on the
/// right (bass low, pads high), loops and effects along the bottom.
fn home(role: Role) -> (f32, f32) {
    match role {
        Role::Kick => (0.14, 0.78),
        Role::Snare => (0.30, 0.62),
        Role::Clap => (0.14, 0.56),
        Role::Perc => (0.32, 0.82),
        Role::Hat => (0.14, 0.30),
        Role::OpenHat => (0.32, 0.38),
        Role::Ride => (0.16, 0.10),
        Role::Crash => (0.34, 0.16),
        Role::Bass => (0.68, 0.80),
        Role::Chord => (0.62, 0.52),
        Role::Lead => (0.84, 0.44),
        Role::Pad => (0.70, 0.18),
        Role::Vocal => (0.88, 0.70),
        Role::Fx => (0.52, 0.10),
        Role::Drums => (0.50, 0.92),
        Role::Other => (0.88, 0.12),
    }
}

/// The standardised timbre of a set of facts against the library's spread.
fn z_of(lib: &Library, f: &Facts) -> [f32; TIMBRE] {
    let mut z = [0f32; TIMBRE];
    if f.timbre.len() == TIMBRE {
        for (d, v) in z.iter_mut().enumerate() {
            *v = (f.timbre[d] - lib.mean[d]) * lib.scale[d];
        }
    }
    z
}

fn dist(a: &[f32; TIMBRE], b: &[f32; TIMBRE]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f32>().sqrt()
}

/// A 2-D layout (0…1 each way) of `zs`, deterministic.
pub fn layout_zone(zs: &[[f32; TIMBRE]]) -> Vec<[f32; 2]> {
    let n = zs.len();
    if n == 0 {
        return vec![];
    }
    if n <= LANDMARKS {
        let d: Vec<Vec<f32>> = zs.iter().map(|a| zs.iter().map(|b| dist(a, b)).collect()).collect();
        return crate::nebula::layout(&d, SEED);
    }
    // landmarks, farthest first from the first sound
    let mut marks = vec![0usize];
    let mut near: Vec<f32> = zs.iter().map(|z| dist(z, &zs[0])).collect();
    while marks.len() < LANDMARKS {
        let (far, best) = near.iter().enumerate().fold((0, -1.0f32), |acc, (i, d)| if *d > acc.1 { (i, *d) } else { acc });
        if best <= 1e-6 {
            break;
        }
        marks.push(far);
        for (i, z) in zs.iter().enumerate() {
            near[i] = near[i].min(dist(z, &zs[far]));
        }
    }
    let mz: Vec<[f32; TIMBRE]> = marks.iter().map(|&i| zs[i]).collect();
    let d: Vec<Vec<f32>> = mz.iter().map(|a| mz.iter().map(|b| dist(a, b)).collect()).collect();
    let mp = crate::nebula::layout(&d, SEED);
    let mut out = vec![[0f32; 2]; n];
    for (k, &i) in marks.iter().enumerate() {
        out[i] = mp[k];
    }
    let is_mark: std::collections::HashSet<usize> = marks.iter().copied().collect();
    for (i, z) in zs.iter().enumerate() {
        if is_mark.contains(&i) {
            continue;
        }
        let mut best = [(f32::MAX, 0usize); 3];
        for (k, m) in mz.iter().enumerate() {
            let dd = dist(z, m);
            if dd < best[2].0 {
                best[2] = (dd, k);
                best.sort_by(|a, b| a.0.total_cmp(&b.0));
            }
        }
        let (mut wx, mut wy, mut ws) = (0f32, 0f32, 0f32);
        for (dd, k) in best.iter().filter(|b| b.0 < f32::MAX) {
            let w = 1.0 / (dd * dd + 1e-3);
            wx += w * mp[*k][0];
            wy += w * mp[*k][1];
            ws += w;
        }
        // a small fixed nudge so sounds between the same landmarks do not sit on one dot
        let h = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40;
        let (jx, jy) = (((h & 0xFFF) as f32 / 4096.0 - 0.5) * 0.02, (((h >> 12) & 0xFFF) as f32 / 4096.0 - 0.5) * 0.02);
        out[i] = [(wx / ws + jx).clamp(0.0, 1.0), (wy / ws + jy).clamp(0.0, 1.0)];
    }
    out
}

/// The whole map of `lib` (only `roles` when given).
pub fn build(lib: &Library, roles: Option<&[Role]>) -> SoundMap {
    let mut by_role: std::collections::BTreeMap<Role, Vec<usize>> = Default::default();
    for (i, s) in lib.sounds.iter().enumerate() {
        let r = s.role();
        if roles.is_some_and(|rs| !rs.contains(&r)) || s.facts().is_none() {
            continue;
        }
        by_role.entry(r).or_default().push(i);
    }
    let total: usize = by_role.values().map(Vec::len).sum::<usize>().max(1);
    let mut map = SoundMap::default();
    for (role, idx) in by_role {
        let (cx, cy) = home(role);
        // a zone's size grows with the square root of its share, between a dot and a fifth
        let r = (0.035 + 0.16 * (idx.len() as f32 / total as f32).sqrt()).min(0.13);
        let zs: Vec<[f32; TIMBRE]> = idx.iter().map(|&i| lib.z(i)).collect();
        let pos = layout_zone(&zs);
        for (k, &i) in idx.iter().enumerate() {
            let p = pos[k];
            map.points.push(Point {
                index: i,
                x: (cx + (p[0] - 0.5) * 2.0 * r).clamp(0.0, 1.0),
                y: (cy + (p[1] - 0.5) * 2.0 * r).clamp(0.0, 1.0),
                role,
            });
        }
        map.zones.push(Zone { role, x: cx, y: cy, r, count: idx.len() });
    }
    map
}

/// Pulse's view of the map: the drum roles only, with the zones they fill.
pub fn drum_view(map: &SoundMap) -> SoundMap {
    SoundMap {
        points: map.points.iter().filter(|p| p.role.is_drum()).copied().collect(),
        zones: map.zones.iter().filter(|z| z.role.is_drum()).copied().collect(),
    }
}

/// Who "near this" looks among.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Among {
    /// Same kind (loop or one-shot) and same role: what Kit's Swap steps through.
    #[default]
    SameRole,
    /// Same kind, any role: the Map's "near this".
    SameKind,
    /// Everything.
    All,
}

/// The `n` sounds nearest to sound `i`, nearest first (never `i` itself).
pub fn near(lib: &Library, i: usize, n: usize, aspect: &Aspect, among: Among) -> Vec<(usize, f32)> {
    let Some(q) = lib.sounds.get(i) else { return vec![] };
    let mut out: Vec<(usize, f32)> = (0..lib.len())
        .filter(|&j| j != i && lib.sounds[j].facts().is_some() && admits(among, q.info.kind, q.role(), lib, j))
        .map(|j| (j, lib.distance(i, j, aspect)))
        .collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    out.truncate(n);
    out
}

fn admits(among: Among, kind: SampleKind, role: Role, lib: &Library, j: usize) -> bool {
    let s = &lib.sounds[j];
    match among {
        Among::SameRole => s.info.kind == kind && s.role() == role,
        Among::SameKind => s.info.kind == kind,
        Among::All => true,
    }
}

/// Chop's Find similar for a sound that is not in the library (a slice, a recording): the `n`
/// library sounds nearest to its facts, same kind, nearest first.
pub fn near_facts(lib: &Library, f: &Facts, kind: SampleKind, n: usize, aspect: &Aspect) -> Vec<(usize, f32)> {
    let zq = z_of(lib, f);
    let w = aspect_weights(aspect);
    let mut out: Vec<(usize, f32)> = (0..lib.len())
        .filter(|&j| lib.sounds[j].info.kind == kind && lib.sounds[j].facts().is_some())
        .map(|j| {
            let z = lib.z(j);
            (j, (0..TIMBRE).map(|d| ((z[d] - zq[d]) * w[d]).powi(2)).sum::<f32>().sqrt())
        })
        .collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    out.truncate(n);
    out
}

fn aspect_weights(a: &Aspect) -> [f32; TIMBRE] {
    let (t, e) = (a.tone.clamp(0.0, 4.0), a.envelope.clamp(0.0, 4.0));
    let mut w = [t; TIMBRE];
    w[12] = e;
    w[13] = e;
    w
}
