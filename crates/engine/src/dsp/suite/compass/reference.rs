//! Reference and Recreate: a song you like, against yours. Its sections and energy sit on your
//! bar numbers; its loudness (the engine meter that Lens runs) and tonal balance (the same 9
//! bands as the song analysis) are compared with your mix's; Recreate lays its sections, tempo,
//! key and chords out as markers and suggests a starting chain per part. The reference's audio
//! never goes into the song.

use serde::Serialize;

use super::sections::{Section, SectionKind};
use super::song::{SongAnalysis, BANDS, BAND_EDGES, BAND_NAMES};
use crate::model::Project;
use crate::ops::Op;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BandDiff {
    pub band: &'static str,
    pub lo: f32,
    pub hi: f32,
    /// Yours minus the reference's (dB, each against its own loudness).
    pub db: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    /// The reference's sections on bar numbers (its bar 1 on your bar 1).
    pub sections: Vec<Section>,
    pub energy: Vec<f32>,
    pub bpm: f64,
    pub key_name: Option<String>,
    /// Yours minus the reference's.
    pub loudness_db: f32,
    pub range_db: f32,
    pub true_peak_db: f32,
    pub tonal: Vec<BandDiff>,
    /// Plain lines about the biggest differences, biggest first.
    pub notes: Vec<String>,
}

/// Common attenuation-only target, with 3 dB true-peak headroom. Silent or too short
/// material cannot produce a trustworthy reading; the caller refuses comparison.
pub fn monitor_gains(a: &super::song::SongLoudness, b: &super::song::SongLoudness) -> Option<(f32, f32, f32)> {
    let valid =
        |x: &super::song::SongLoudness| x.integrated.is_finite() && x.integrated > -65.0 && x.true_peak.is_finite() && x.true_peak > -100.0;
    if !valid(a) || !valid(b) {
        return None;
    }
    let target =
        a.integrated.min(b.integrated).min(a.integrated - (a.true_peak + 3.0).max(0.0)).min(b.integrated - (b.true_peak + 3.0).max(0.0));
    Some((10f32.powf((target - a.integrated) / 20.0), 10f32.powf((target - b.integrated) / 20.0), target))
}

/// Your song against a reference.
pub fn compare(mine: &SongAnalysis, r: &SongAnalysis) -> Comparison {
    let tonal: Vec<BandDiff> = (0..BANDS)
        .map(|i| BandDiff { band: BAND_NAMES[i], lo: BAND_EDGES[i], hi: BAND_EDGES[i + 1], db: mine.tonal[i] - r.tonal[i] })
        .collect();
    let loud = mine.loudness.integrated - r.loudness.integrated;
    let range = mine.loudness.range - r.loudness.range;
    let tp = mine.loudness.true_peak - r.loudness.true_peak;
    let mut notes: Vec<(f32, String)> = vec![];
    if loud.abs() >= 1.0 {
        notes.push((
            loud.abs(),
            format!(
                "Your mix is {:.1} LU {} than the reference ({:.1} against {:.1} LUFS). Match levels before judging tone.",
                loud.abs(),
                if loud < 0.0 { "quieter" } else { "louder" },
                mine.loudness.integrated,
                r.loudness.integrated
            ),
        ));
    }
    if range.abs() >= 2.0 {
        notes.push((
            range.abs() * 0.6,
            if range > 0.0 {
                format!("Your loudness moves {range:.1} LU more across the song: the breaks may sit too low against the drops.")
            } else {
                format!("Your loudness moves {:.1} LU less across the song: the drops may not lift above the breaks.", -range)
            },
        ));
    }
    for d in &tonal {
        if d.db.abs() >= 3.0 {
            let side = if d.db > 0.0 { "above" } else { "below" };
            let hint = match (d.band, d.db > 0.0) {
                ("Sub", true) => "the sub may swamp a club system",
                ("Sub", false) => "the sub will feel light on a club system",
                ("Bass", true) => "kick and bass may be fighting",
                ("Bass", false) => "the bassline may lack weight",
                ("Low mids", true) => "this is where mud builds up",
                ("Low mids", false) => "the mix may sound thin",
                ("Mids", _) | ("Upper mids", _) => "check the chords and vocal levels",
                ("Presence", true) | ("High", true) => "this can sound harsh at volume",
                ("Presence", false) | ("High", false) => "leads and hats may hide",
                (_, true) => "the top may be fizzy",
                (_, false) => "the top may sound dull",
            };
            notes.push((
                d.db.abs() * 0.8,
                format!("{} ({:.0}–{:.0} Hz) sits {:.1} dB {side} the reference: {hint}.", d.band, d.lo, d.hi, d.db.abs()),
            ));
        }
    }
    // the first drop against the reference's
    let first_drop = |a: &SongAnalysis| a.sections.iter().find(|s| s.section.kind == SectionKind::Drop).map(|s| s.section.start_bar);
    if let (Some(m), Some(x)) = (first_drop(mine), first_drop(r)) {
        if m.abs_diff(x) >= 8 {
            notes.push((
                2.0,
                format!(
                    "Your first drop lands at bar {}, the reference's at bar {}: {}.",
                    m + 1,
                    x + 1,
                    if m > x { "you take longer to get there" } else { "you get there sooner" }
                ),
            ));
        }
    }
    notes.sort_by(|a, b| b.0.total_cmp(&a.0));
    Comparison {
        sections: r.sections.iter().map(|s| s.section.clone()).collect(),
        energy: r.energy.clone(),
        bpm: r.grid.bpm,
        key_name: r.key.as_ref().map(|k| crate::music::key_name(k.root, k.minor)),
        loudness_db: loud,
        range_db: range,
        true_peak_db: tp,
        tonal,
        notes: notes.into_iter().map(|n| n.1).collect(),
    }
}

/// The reference's sections as markers on your bars, each named with the chords it cycles
/// ("Drop · Am F C G"). Idempotent: markers that already name a section are replaced.
pub fn layout_ops(p: &Project, r: &SongAnalysis, chords: bool) -> Vec<Op> {
    let laid: Vec<Section> = r
        .sections
        .iter()
        .map(|s| {
            let mut sec = s.section.clone();
            if chords {
                let c = r.chords_in(sec.start_bar, sec.end_bar());
                if !c.is_empty() {
                    sec.name = format!("{} · {}", sec.name, c.join(" "));
                }
            }
            sec
        })
        .collect();
    super::marker_ops(p, &laid, true)
}

/// Recreate: the layout, and with `tempo_key` the reference's tempo (rounded to a hundredth)
/// and key. One batch.
pub fn recreate_ops(p: &Project, r: &SongAnalysis, tempo_key: bool) -> Vec<Op> {
    let mut ops = vec![];
    if tempo_key {
        ops.push(Op::SetBpm { bpm: (r.grid.bpm * 100.0).round() / 100.0 });
        if let Some(k) = &r.key {
            ops.push(Op::SetKey { key: Some(k.root), scale: if k.minor { 2 } else { 1 } });
        }
    }
    // markers sit on beats, so a new tempo leaves them on the same bars
    ops.extend(layout_ops(p, r, true));
    ops
}

/// A starting chain per part, from what the reference's mix measures.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartChain {
    pub part: &'static str,
    pub chain: Vec<&'static str>,
    pub why: String,
}

pub fn chains(r: &SongAnalysis) -> Vec<PartChain> {
    let t = &r.tonal;
    let key = r.key.as_ref().map(|k| crate::music::key_name(k.root, k.minor)).unwrap_or_else(|| "the song's key".into());
    let sub_heavy = t[0] > t[2] + 2.0;
    let bright = t[7] > t[4] - 12.0;
    let busy_top = r.bars.iter().map(|b| b.busy).sum::<f32>() / r.bars.len().max(1) as f32 > 0.5;
    let bass_bars = r.bars.iter().filter(|b| b.has_bass()).count();
    let drops = r.sections.iter().filter(|s| s.section.kind == SectionKind::Drop).count();
    vec![
        PartChain {
            part: "Drums",
            chain: vec!["Pulse", "Grip", "Contour"],
            why: if busy_top {
                "Busy hats and percussion: start from a full Pulse kit, glue it with Grip, pump the tops with Contour.".into()
            } else {
                "A sparse groove: kick, clap and one hat in Pulse, light Grip, Contour pump on the bus.".into()
            },
        },
        PartChain {
            part: "Bass",
            chain: if sub_heavy { vec!["Vertex", "Forge"] } else { vec!["Vertex", "Forge", "Carve"] },
            why: if sub_heavy {
                format!("The sub carries the weight ({:.0} dB over the low mids): a clean sine-led Vertex bass in {key}, Forge for warmth only.", t[0] - t[2])
            } else {
                format!("A mid-forward bass: Vertex with harmonics in {key}, Forge drive, Carve to keep the low mids clean.")
            },
        },
        PartChain {
            part: "Chords",
            chain: vec!["Keystone", "Vertex", "Expanse"],
            why: format!(
                "Keystone Read takes the chords ({}); voice them on a Vertex pad and give them an Expanse room.",
                r.chords_in(0, r.bars.len() as u32).join(" ")
            ),
        },
        PartChain {
            part: "Top",
            chain: if bright { vec!["Vertex", "Expanse", "Crest"] } else { vec!["Chop", "Expanse"] },
            why: if bright {
                "A bright top end: Vertex leads or plucks into Expanse, Crest to keep the air in check.".into()
            } else {
                "A darker top: vocal chops in Chop with a long Expanse tail.".into()
            },
        },
        PartChain {
            part: "Arrangement",
            chain: vec!["Compass"],
            why: format!(
                "{} sections, {drops} drop{}, bass in {bass_bars} of {} bars: lay the layout out and build each part on it.",
                r.sections.len(),
                if drops == 1 { "" } else { "s" },
                r.bars.len()
            ),
        },
    ]
}

#[cfg(test)]
mod monitor_tests {
    use super::*;
    #[test]
    fn equal_loudness_without_boost_from_measured_signals() {
        let sr = 48000;
        let sine = |gain: f32| {
            (0..sr * 5)
                .flat_map(|i| {
                    let x = gain * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / sr as f32).sin();
                    [x, x]
                })
                .collect::<Vec<_>>()
        };
        let a = super::super::song::song_loudness(&sine(0.1), sr);
        let b = super::super::song::song_loudness(&sine(0.4), sr);
        let (ga, gb, target) = monitor_gains(&a, &b).unwrap();
        assert!(ga <= 1.0 && gb <= 1.0);
        assert!((a.integrated + 20.0 * ga.log10() - target).abs() < 0.01);
        assert!((b.integrated + 20.0 * gb.log10() - target).abs() < 0.01);
        assert!((b.integrated - a.integrated - 12.04).abs() < 0.3);
        let silent = super::super::song::song_loudness(&vec![0.0; sr as usize * 10], sr);
        assert!(monitor_gains(&a, &silent).is_none());
    }
}
