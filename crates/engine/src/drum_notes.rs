//! Drum hits to notes: what a drum stem played, as kicks, snares (claps included) and hats.
//!
//! Three listeners, one per drum, each on the band where its drum lives: the thump (under 110 Hz),
//! the body and crack (700 Hz to 4 kHz) and the air (over 7 kHz). Each looks for sudden rises in its
//! band and measures them against that band's own loudest hits in the same recording, so a dark kit
//! and a bright one are heard alike. One hit reaches several bands: a snare's air is not a hat, a
//! kick's click is not a snare. No learned model: the free ones are not for use in an app.

use crate::dsp::{Biquad, FilterType};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Drum {
    Kick,
    Snare,
    Hat,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// Seconds.
    pub at: f64,
    pub drum: Drum,
    /// Loudness against the loudest hit of the same drum, 0..1.
    pub level: f32,
    /// How clearly it was that drum, 0..1.
    pub sure: f32,
}

/// Frames per second of the band levels.
const RATE: f64 = 400.0;
/// Two hits of one drum are at least this far apart.
const APART: f64 = 0.045;
/// Frames a snare's ring is measured over, and the share of a clear one that makes a snare or a hat.
const SNARE_RING: usize = 24;
const SNARE: f32 = 0.5;
const THUMP: f32 = 0.35;
const HAT: f32 = 0.12;
/// Under this share of the loudest air there are no hats.
const NO_HATS: f32 = 0.08;
/// A kick has a little air of its own: a hat on top of one is about as loud as the others.
const HAT_ON_KICK: f32 = 0.45;

/// Level of `x` in a band, `RATE` times a second (RMS).
fn band(x: &[f32], sr: f32, low: Option<f32>, high: Option<f32>) -> Vec<f32> {
    let mut f = vec![];
    for (kind, hz) in [(FilterType::Highpass, low), (FilterType::Lowpass, high)] {
        if let Some(hz) = hz.filter(|h| *h < sr * 0.45) {
            for _ in 0..2 {
                let mut b = Biquad::default();
                b.set(kind, sr, hz, 0.707, 0.0);
                f.push(b);
            }
        }
    }
    let hop = (f64::from(sr) / RATE).max(1.0);
    let n = (x.len() as f64 / hop) as usize;
    let mut out = vec![0f32; n];
    let mut acc = (0f32, 0usize);
    let mut k = 0;
    for (i, &v) in x.iter().enumerate() {
        let y = f.iter_mut().fold(v, |y, b| b.tick(y));
        acc = (acc.0 + y * y, acc.1 + 1);
        if (i + 1) as f64 >= (k + 1) as f64 * hop && k < n {
            out[k] = (acc.0 / acc.1 as f32).sqrt();
            acc = (0.0, 0);
            k += 1;
        }
    }
    out
}

/// A sudden rise: frame, and how loud the band got just after it above what rang before.
fn rises(e: &[f32], reach: usize) -> Vec<(usize, f32)> {
    let mut jump = vec![0f32; e.len()];
    for i in 1..e.len() {
        let before = e[i.saturating_sub(6)..i].iter().copied().fold(0.0, f32::max);
        let after = e[i..(i + reach).min(e.len())].iter().copied().fold(0.0, f32::max);
        jump[i] = (after - before * 1.12).max(0.0);
    }
    let apart = (APART * RATE) as usize;
    let mut order: Vec<usize> =
        (1..e.len()).filter(|&i| jump[i] > 0.0 && jump[i] >= jump[i - 1] && (i + 1 == e.len() || jump[i] >= jump[i + 1])).collect();
    order.sort_by(|a, b| jump[*b].total_cmp(&jump[*a]).then(a.cmp(b)));
    let mut kept: Vec<(usize, f32)> = vec![];
    let mut free = vec![true; e.len()];
    for i in order {
        if free[i] {
            kept.push((i, jump[i]));
            free[i.saturating_sub(apart)..(i + apart).min(e.len())].fill(false);
        }
    }
    kept.sort_unstable_by_key(|k| k.0);
    // the hit itself: the last quiet moment before the band shoots up
    for k in kept.iter_mut() {
        let top = e[k.0..(k.0 + reach).min(e.len())].iter().copied().fold(0.0, f32::max);
        while k.0 + 1 < e.len() && e[k.0] < top * 0.2 {
            k.0 += 1;
        }
    }
    kept
}

/// The level a clear hit has: the third loudest (one crash is not the measure of all).
fn clear(mut v: Vec<f32>) -> f32 {
    v.sort_by(|a, b| b.total_cmp(a));
    v.get(2.min(v.len().saturating_sub(1))).copied().unwrap_or(0.0).max(1e-6)
}

/// How much a band rings on over `len` frames from `i`, above what rang before.
fn ring(e: &[f32], i: usize, len: usize) -> f32 {
    let before = e[i.saturating_sub(5)..i.saturating_sub(1).max(i.saturating_sub(5))].iter().copied().fold(0.0, f32::max);
    let to = (i + len).min(e.len());
    (e[i..to].iter().sum::<f32>() / (to - i).max(1) as f32 - before * 0.8).max(0.0)
}

/// The hits in `x` (mono), by time.
pub fn hits(x: &[f32], sr: f32) -> Vec<Hit> {
    // a hit on the very first sample needs a quiet moment before it to stand out from
    let lead = (sr * 0.05) as usize;
    let mut y = vec![0f32; lead];
    y.extend_from_slice(x);
    let mut v = hits_after_quiet(&y, sr);
    v.iter_mut().for_each(|h| h.at = (h.at - lead as f64 / f64::from(sr)).max(0.0));
    v
}

fn hits_after_quiet(x: &[f32], sr: f32) -> Vec<Hit> {
    let (low, mid, air) = (band(x, sr, None, Some(110.0)), band(x, sr, Some(700.0), Some(4000.0)), band(x, sr, Some(7000.0), None));
    if low.len() < 20 || x.iter().all(|v| v.abs() < 1e-4) {
        return vec![];
    }
    let near = |v: &[(usize, f32)], at: usize, w: usize| {
        let a = v.partition_point(|r| r.0 + w < at);
        v[a..].iter().take_while(|r| r.0 <= at + w).map(|r| r.1).fold(0.0, f32::max)
    };
    let (rm, ra) = (rises(&mid, 6), rises(&air, 4));
    // a deep note swings slower than the frames: its level is the loudest of the next half swing
    let swell: Vec<f32> = (0..low.len()).map(|i| low[i..(i + 8).min(low.len())].iter().copied().fold(0.0, f32::max)).collect();
    let mut rl = rises(&swell, 16);
    let clicks = clear(rm.iter().map(|r| r.1).collect()) * 0.2;
    for k in rl.iter_mut() {
        // where the thump begins, or the click that starts it
        let top = low[k.0..(k.0 + 24).min(low.len())].iter().copied().fold(0.0, f32::max);
        while k.0 + 1 < low.len() && low[k.0] < top * 0.1 {
            k.0 += 1;
        }
        if let Some(c) = rm.iter().filter(|r| r.1 > clicks && r.0 <= k.0 + 2 && r.0 + 40 > k.0).max_by(|a, b| a.1.total_cmp(&b.1)) {
            k.0 = c.0;
        }
    }
    rl.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
    rl.dedup_by(|b, a| b.0 - a.0 < 28 && b.1 < a.1 * 1.5);
    let tl = clear(rl.iter().map(|r| r.1).collect());
    let mut out = vec![];
    let mut push = |i: usize, drum, level: f32, sure: f32| {
        out.push(Hit { at: i as f64 / RATE, drum, level: level.clamp(0.0, 1.0), sure: sure.clamp(0.0, 1.0) })
    };
    // a snare rings on in the middle. This song's kick does so too, a little: that is learned from its
    // plainer kicks and taken off where one sounds
    let mut kicks: Vec<f32> = rl.iter().filter(|r| r.1 > tl * THUMP).map(|r| ring(&mid, r.0, SNARE_RING)).collect();
    kicks.sort_by(f32::total_cmp);
    let kick_ring = kicks.get(kicks.len() / 3).copied().unwrap_or(0.0);
    let thump = |i: usize| near(&rl, i, 6) / tl;
    let rings: Vec<(usize, f32)> = rm
        .iter()
        .map(|r| (r.0, ring(&mid, r.0, SNARE_RING), ring(&air, r.0, SNARE_RING)))
        .filter(|r| r.1 > r.2 * 0.3)
        .map(|r| (r.0, if thump(r.0) > THUMP { (r.1 - kick_ring * 1.25).max(0.0) } else { r.1 }))
        .collect();
    let tm = clear(rings.iter().map(|r| r.1).collect()).max(kick_ring * 0.3);
    let snares: Vec<(usize, f32)> = rings.iter().map(|r| (r.0, r.1 / tm)).filter(|r| r.1 > SNARE).collect();
    for &(i, m) in &snares {
        push(i, Drum::Snare, m, (m - SNARE) / 0.3 + 0.3);
    }
    let with_snare = |i: usize| snares.iter().any(|s| s.0.abs_diff(i) < 10);
    for &(i, l) in &rl {
        let l = l / tl;
        if l > if with_snare(i) { 0.55 } else { THUMP } {
            push(i, Drum::Kick, l, (l - THUMP) / 0.4 + 0.3);
        }
    }
    // hats are measured against each other, not against the snare's own air
    let ta = clear(ra.iter().filter(|r| !with_snare(r.0) && thump(r.0) <= THUMP).map(|r| r.1).collect());
    // a song has hats when some are heard on their own; else the air is the tails and clicks of the others
    let all_air = clear(ra.iter().map(|r| r.1).collect());
    let ta = if ta < all_air * NO_HATS { f32::INFINITY } else { ta };
    let mut hats: Vec<(usize, f32, f32)> = ra
        .iter()
        .map(|r| (r.0, r.1 / ta))
        .filter(|r| r.1 > if thump(r.0) > THUMP { HAT_ON_KICK } else { HAT } && !with_snare(r.0))
        .map(|(i, a)| (i, a, (a - HAT) / 0.3 + 0.3))
        .collect();
    // under a snare a hat cannot be heard: it is there, unsure, when a run of even hats has
    // a gap there
    let mut gaps: Vec<usize> = hats.windows(2).map(|w| w[1].0 - w[0].0).collect();
    gaps.sort_unstable();
    let usual = gaps.get(gaps.len() / 2).copied().unwrap_or(usize::MAX / 4);
    for &(i, _) in &snares {
        let k = hats.partition_point(|h| h.0 < i);
        if k > 0 && k < hats.len() {
            let (a, b) = (i - hats[k - 1].0, hats[k].0 - i);
            if a.abs_diff(b) * 8 < a + b && (a + b) * 5 > usual * 8 && a + b < (0.9 * RATE) as usize {
                hats.insert(k, (i, (hats[k - 1].1 + hats[k].1) / 2.0, 0.3));
            }
        }
    }
    for (i, a, sure) in hats {
        push(i, Drum::Hat, a, sure);
    }
    out.sort_by(|a, b| a.at.total_cmp(&b.at).then(a.drum.cmp(&b.drum)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::Audio;
    use std::path::Path;

    const SR: usize = 44100;

    fn sample(file: &str) -> Vec<f32> {
        let a = Audio::load_path(&crate::factory::lib_path(file), Path::new(".")).unwrap();
        let m = crate::sources::mono_of(&a);
        let step = f64::from(a.sr) / SR as f64;
        let v: Vec<f32> = (0..(m.len() as f64 / step) as usize).map(|i| m[(i as f64 * step) as usize]).collect();
        // from where it is first heard: some files start with a breath of silence
        let top = v.iter().fold(0f32, |t, x| t.max(x.abs()));
        v[v.iter().position(|x| x.abs() > top * 0.08).unwrap_or(0)..].to_vec()
    }

    /// Four bars at 140: kicks off the grid's beaten path, the snare on 3, running hats with a roll.
    fn pattern() -> Vec<(f64, Drum, f32)> {
        let step = 60.0 / 140.0 / 4.0;
        let mut v = vec![];
        for bar in 0..4 {
            let at = |s: f64| (f64::from(bar) * 16.0 + s) * step + 0.1;
            for s in [0.0, 6.0, 10.0].into_iter().chain((bar % 2 == 1).then_some(14.0)) {
                v.push((at(s), Drum::Kick, 0.9));
            }
            v.push((at(8.0), Drum::Snare, 0.8));
            for s in 0..8 {
                v.push((at(f64::from(s) * 2.0), Drum::Hat, if s % 2 == 0 { 0.4 } else { 0.28 }));
            }
            if bar == 3 {
                v.extend([13.0, 14.5, 15.0, 15.5].map(|s| (at(s), Drum::Hat, 0.3)));
            }
        }
        v
    }

    /// Four bars at 124: a kick on every beat, claps on top of every other one, hats between.
    fn house() -> Vec<(f64, Drum, f32)> {
        let step = 60.0 / 124.0 / 4.0;
        (0..64)
            .flat_map(|s| {
                let at = f64::from(s) * step + 0.1;
                [(s % 4 == 0, Drum::Kick, 0.9), (s % 8 == 4, Drum::Snare, 0.7), (s % 4 == 2 || s % 16 == 15, Drum::Hat, 0.35)]
                    .into_iter()
                    .filter(|h| h.0)
                    .map(move |h| (at, h.1, h.2))
            })
            .collect()
    }

    /// The beat on a kit, with the faint hiss a separated drum track has.
    fn play(kit: [&str; 3], beat: &[(f64, Drum, f32)]) -> Vec<f32> {
        let s = kit.map(sample);
        let mut y = vec![0f32; SR * 9];
        for &(at, d, g) in beat {
            for (o, v) in y[(at * SR as f64) as usize..].iter_mut().zip(&s[d as usize]) {
                *o += v * g;
            }
        }
        let mut r = 1u32;
        for o in y.iter_mut() {
            r = r.wrapping_mul(1664525).wrapping_add(1013904223);
            *o += (r >> 16) as f32 / 65536.0 * 0.004 - 0.002;
        }
        y
    }

    /// Hits found, hits right, per drum.
    fn score(got: &[Hit], beat: &[(f64, Drum, f32)], d: Drum) -> (f64, f64) {
        let want: Vec<f64> = beat.iter().filter(|p| p.1 == d).map(|p| p.0).collect();
        let got: Vec<f64> = got.iter().filter(|h| h.drum == d).map(|h| h.at).collect();
        let near = |a: f64, v: &[f64]| v.iter().any(|b| (a - b).abs() < 0.03);
        (
            want.iter().filter(|w| near(**w, &got)).count() as f64 / want.len() as f64,
            got.iter().filter(|g| near(**g, &want)).count() as f64 / got.len().max(1) as f64,
        )
    }

    #[test]
    fn beats_on_many_kits_come_back_as_kicks_snares_and_hats() {
        let of = |starts: &[&str], not: &str| -> Vec<&'static str> {
            crate::factory::files().iter().map(|f| f.file).filter(|f| starts.iter().any(|s| f.starts_with(s)) && !f.contains(not)).collect()
        };
        let (kicks, snares, hats) = (of(&["kick-"], "cajon"), of(&["snare-", "clap-"], "roll"), of(&["hat-"], "open"));
        // the first set is the one the settings were found on; the others were not looked at for that
        for (name, beat, from) in [("trap", pattern(), 0), ("trap, other kits", pattern(), 1000), ("house, other kits", house(), 2000)] {
            let mut sum = [(0.0, 0.0); 3];
            let kits = 40;
            for k in from..from + kits {
                let kit = [kicks[k * 7 % kicks.len()], snares[k * 5 % snares.len()], hats[(k * 3 + from / 1000) % hats.len()]];
                let got = hits(&play(kit, &beat), SR as f32);
                let s = [Drum::Kick, Drum::Snare, Drum::Hat].map(|d| score(&got, &beat, d));
                if s.iter().any(|x| x.0 < 0.6 || x.1 < 0.6) {
                    println!("{kit:?} {:?}", s.map(|x| ((x.0 * 100.0) as i32, (x.1 * 100.0) as i32)));
                }
                sum.iter_mut().zip(s).for_each(|(a, b)| *a = (a.0 + b.0, a.1 + b.1));
            }
            let m = sum.map(|s| (s.0 / kits as f64, s.1 / kits as f64));
            println!(
                "{name}: found / right: kick {:.2} {:.2}, snare {:.2} {:.2}, hat {:.2} {:.2}",
                m[0].0, m[0].1, m[1].0, m[1].1, m[2].0, m[2].1
            );
            assert!(m.iter().all(|m| m.0 > 0.85 && m.1 > 0.8), "{name}: {m:?}");
        }
    }

    #[test]
    fn a_beat_without_hats_gets_none() {
        let beat: Vec<_> = house().into_iter().filter(|h| h.1 != Drum::Hat).collect();
        let mut worst = (0, 0);
        for (k, s) in [
            ("kick-808-punch.flac", "clap-trap-clean.flac"),
            ("kick-rock-tight.flac", "snare-rock-full.flac"),
            ("kick-trap-hard.flac", "snare-trap-crisp.flac"),
            ("kick-studio.flac", "snare-studio.flac"),
        ] {
            let got = hits(&play([k, s, "hat-808-closed.flac"], &beat), SR as f32);
            let n = |d: Drum| got.iter().filter(|h| h.drum == d).count();
            println!("{k} {s}: kicks {} of 16, snares {} of 8, hats {} of 0", n(Drum::Kick), n(Drum::Snare), n(Drum::Hat));
            println!(
                "{:?}",
                got.iter().filter(|h| h.drum == Drum::Hat || h.at < 1.2).take(12).map(|h| (h.at, h.drum, h.level)).collect::<Vec<_>>()
            );
            worst = (worst.0.max(n(Drum::Hat)), worst.1.max(n(Drum::Kick).abs_diff(16)));
        }
        // the first hit may sit on the file's first sample
        let cut = &play(["kick-808-punch.flac", "clap-trap-clean.flac", "hat-808-closed.flac"], &beat)[SR / 10..];
        assert!(hits(cut, SR as f32).iter().any(|h| h.drum == Drum::Kick && h.at < 0.02));
        assert!(worst.0 <= 1 && worst.1 <= 1, "{worst:?}");
    }

    #[test]
    fn silence_has_no_hits() {
        assert!(hits(&vec![0.0; SR * 4], SR as f32).is_empty());
        assert!(hits(&[], SR as f32).is_empty());
    }
}
