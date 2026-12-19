//! Blueprint: arrangement templates by style on the 8-bar phrase grid, their target energy
//! curves, and the markers that lay a template onto the song.
//!
//! The layouts are our own, written from the 8-bar phrase rule (`compass.md` §8). Every section
//! length is a multiple of 4 bars and every template's sections start on 8-bar lines except
//! where a style uses a 4-bar intro (the radio edit), so DJs' phrase counting holds.

use serde::Serialize;

use super::sections::{Section, SectionKind};

/// One section of a template: its name on the marker, its kind and length, and how many of its
/// bars are beat-only (DJ intro and outro bars: drums, no bass, no music).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub name: &'static str,
    pub kind: SectionKind,
    pub bars: u32,
    pub beat_only: u32,
}

/// A template.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: &'static str,
    pub name: &'static str,
    /// The style it is for (house, tech house, UKG, Afro house, melodic, bass…).
    pub style: &'static str,
    /// Usual tempo range.
    pub bpm: (f32, f32),
    pub parts: &'static [Part],
    /// One line on why it is shaped this way.
    pub note: &'static str,
}

const fn p(name: &'static str, kind: SectionKind, bars: u32) -> Part {
    Part { name, kind, bars, beat_only: 0 }
}
const fn dj(name: &'static str, kind: SectionKind, bars: u32, beat_only: u32) -> Part {
    Part { name, kind, bars, beat_only }
}

use SectionKind::{Break as Brk, Bridge as Brg, Build as Bld, Drop as Drp, Groove as Grv, Intro as Int, Outro as Out};

pub const TEMPLATES: &[Template] = &[
    Template {
        id: "house-club",
        name: "House club mix",
        style: "House",
        bpm: (120.0, 128.0),
        parts: &[
            dj("Intro", Int, 32, 16),
            p("Groove", Grv, 16),
            p("Break", Brk, 16),
            p("Build", Bld, 8),
            p("Drop", Drp, 32),
            p("Break 2", Brk, 16),
            p("Build 2", Bld, 8),
            p("Drop 2", Drp, 32),
            dj("Outro", Out, 32, 16),
        ],
        note: "Two drops; 16 beat-only bars at each end so a DJ can mix in and out on the phrase.",
    },
    Template {
        id: "tech-house-roller",
        name: "Tech house roller",
        style: "Tech house",
        bpm: (124.0, 128.0),
        parts: &[
            dj("Intro", Int, 32, 16),
            p("Groove", Grv, 32),
            p("Break", Brk, 16),
            p("Build", Bld, 8),
            p("Drop", Drp, 32),
            p("Groove 2", Grv, 16),
            dj("Outro", Out, 32, 16),
        ],
        note: "One drop and long grooves: the energy rolls instead of peaking twice.",
    },
    Template {
        id: "ukg",
        name: "UKG / speed garage",
        style: "UKG",
        bpm: (130.0, 136.0),
        parts: &[
            dj("Intro", Int, 16, 8),
            p("Verse", Grv, 16),
            p("Hook", Drp, 16),
            p("Verse 2", Grv, 16),
            p("Break", Brk, 8),
            p("Build", Bld, 8),
            p("Hook 2", Drp, 16),
            dj("Outro", Out, 16, 8),
        ],
        note: "Verse and hook trade every 16 bars; the hooks are the peaks.",
    },
    Template {
        id: "bass-house",
        name: "Bass house",
        style: "Bass",
        bpm: (124.0, 128.0),
        parts: &[
            dj("Intro", Int, 16, 8),
            p("Build", Bld, 8),
            p("Drop", Drp, 16),
            p("Break", Brk, 16),
            p("Build 2", Bld, 8),
            p("Drop 2", Drp, 16),
            dj("Outro", Out, 16, 8),
        ],
        note: "Short and to the point: the drops carry the track.",
    },
    Template {
        id: "bassline",
        name: "Bassline",
        style: "Bass",
        bpm: (135.0, 140.0),
        parts: &[
            dj("Intro", Int, 16, 8),
            p("Drop", Drp, 32),
            p("Break", Brk, 16),
            p("Build", Bld, 8),
            p("Drop 2", Drp, 32),
            dj("Outro", Out, 16, 8),
        ],
        note: "Into the bassline early, one break to reset.",
    },
    Template {
        id: "dubstep",
        name: "Dubstep",
        style: "Bass",
        bpm: (140.0, 150.0),
        parts: &[
            p("Intro", Int, 16),
            p("Build", Bld, 8),
            p("Drop", Drp, 16),
            p("Switch", Brg, 16),
            p("Break", Brk, 16),
            p("Build 2", Bld, 8),
            p("Drop 2", Drp, 16),
            p("Outro", Out, 8),
        ],
        note: "The switch keeps the first drop's energy with a new bass.",
    },
    Template {
        id: "melodic-house",
        name: "Melodic house",
        style: "Melodic",
        bpm: (120.0, 124.0),
        parts: &[
            dj("Intro", Int, 32, 16),
            p("Groove", Grv, 16),
            p("Break", Brk, 32),
            p("Build", Bld, 16),
            p("Drop", Drp, 32),
            dj("Outro", Out, 32, 16),
        ],
        note: "A long break for the melody, a 16-bar build, one big drop.",
    },
    Template {
        id: "radio-edit",
        name: "Radio edit",
        style: "House",
        bpm: (118.0, 128.0),
        parts: &[
            p("Intro", Int, 4),
            p("Verse", Grv, 16),
            p("Hook", Drp, 16),
            p("Verse 2", Grv, 16),
            p("Hook 2", Drp, 16),
            p("Outro", Out, 8),
        ],
        note: "About three minutes; no DJ intro, straight to the vocal.",
    },
    Template {
        id: "minimal-extended",
        name: "Minimal extended",
        style: "Tech house",
        bpm: (124.0, 128.0),
        parts: &[
            dj("Intro", Int, 32, 16),
            p("Groove", Grv, 32),
            p("Shift", Brg, 32),
            p("Break", Brk, 16),
            p("Groove 2", Grv, 32),
            p("Shift 2", Brg, 32),
            dj("Outro", Out, 32, 16),
        ],
        note: "Long, slow changes; something new every 32 bars instead of a drop.",
    },
    Template {
        id: "acid",
        name: "Acid house",
        style: "House",
        bpm: (125.0, 132.0),
        parts: &[
            dj("Intro", Int, 32, 16),
            p("Line in", Grv, 16),
            p("Groove", Grv, 32),
            p("Break", Brk, 16),
            p("Build", Bld, 8),
            p("Acid peak", Drp, 32),
            dj("Outro", Out, 32, 16),
        ],
        note: "The acid line comes in early and its filter opens across the peak.",
    },
    Template {
        id: "hard-techno",
        name: "Hard techno",
        style: "Techno",
        bpm: (150.0, 160.0),
        parts: &[
            dj("Intro", Int, 16, 16),
            p("Drive", Grv, 32),
            p("Break", Brk, 8),
            p("Build", Bld, 8),
            p("Drive 2", Drp, 32),
            dj("Outro", Out, 16, 16),
        ],
        note: "Short break, long drives.",
    },
    Template {
        id: "afro-latin-tech",
        name: "Afro / Latin tech house",
        style: "Afro house",
        bpm: (122.0, 126.0),
        parts: &[
            dj("Intro", Int, 32, 16),
            p("Groove", Grv, 32),
            p("Vocal break", Brk, 16),
            p("Build", Bld, 8),
            p("Drop", Drp, 32),
            dj("Outro", Out, 32, 16),
        ],
        note: "Percussion-only intro bars; the vocal sits in the break.",
    },
    Template {
        id: "afro-house",
        name: "Afro house",
        style: "Afro house",
        bpm: (118.0, 124.0),
        parts: &[
            dj("Intro", Int, 32, 16),
            p("Groove", Grv, 32),
            p("Break", Brk, 32),
            p("Build", Bld, 8),
            p("Drop", Drp, 32),
            dj("Outro", Out, 32, 16),
        ],
        note: "Long grooves and a long break: patience pays off in the drop.",
    },
    Template {
        id: "amapiano",
        name: "Amapiano",
        style: "Afro house",
        bpm: (110.0, 115.0),
        parts: &[
            p("Intro", Int, 16),
            p("Verse", Grv, 16),
            p("Log drop", Drp, 32),
            p("Break", Brk, 16),
            p("Log drop 2", Drp, 32),
            p("Outro", Out, 16),
        ],
        note: "The log drum is the drop; no riser needed.",
    },
    Template {
        id: "trance",
        name: "Trance",
        style: "Melodic",
        bpm: (136.0, 140.0),
        parts: &[
            dj("Intro", Int, 32, 16),
            p("Groove", Grv, 32),
            p("Break", Brk, 32),
            p("Build", Bld, 16),
            p("Drop", Drp, 32),
            dj("Outro", Out, 32, 16),
        ],
        note: "The break carries the theme; a 16-bar build lifts it into the drop.",
    },
    Template {
        id: "dnb",
        name: "Drum and bass",
        style: "Bass",
        bpm: (172.0, 176.0),
        parts: &[
            dj("Intro", Int, 32, 32),
            p("Drop", Drp, 32),
            p("Break", Brk, 16),
            p("Build", Bld, 8),
            p("Drop 2", Drp, 32),
            dj("Outro", Out, 32, 16),
        ],
        note: "A drums-only intro for the mix, then straight into the first drop.",
    },
    Template {
        id: "jersey-club",
        name: "Jersey club",
        style: "Bass",
        bpm: (138.0, 142.0),
        parts: &[
            p("Intro", Int, 8),
            p("Hook", Drp, 16),
            p("Verse", Grv, 16),
            p("Hook 2", Drp, 16),
            p("Switch", Brg, 8),
            p("Hook 3", Drp, 16),
            p("Outro", Out, 8),
        ],
        note: "Short and hook-first.",
    },
];

pub fn template(id: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.id == id)
}

impl Template {
    pub fn bars(&self) -> u32 {
        self.parts.iter().map(|p| p.bars).sum()
    }

    /// The sections from bar `start`.
    pub fn layout(&self, start: u32) -> Vec<Section> {
        let mut at = start;
        self.parts
            .iter()
            .map(|p| {
                let s = Section { start_bar: at, bars: p.bars, kind: p.kind, name: p.name.to_string() };
                at += p.bars;
                s
            })
            .collect()
    }

    /// The template's target energy per bar (from bar 0 of the template).
    pub fn target(&self, contrast: f32) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.bars() as usize);
        let drops = self.parts.iter().filter(|p| p.kind == SectionKind::Drop).count();
        let mut drop_i = 0;
        for p in self.parts {
            if p.kind == SectionKind::Drop {
                drop_i += 1;
            }
            // a second drop lands as hard or a touch harder (a peak-time lift)
            let lift = if p.kind == SectionKind::Drop && drops > 1 && drop_i == drops { 0.3 } else { 0.0 };
            for b in 0..p.bars {
                let x = (b as f32 + 0.5) / p.bars as f32;
                let beat_only =
                    (b < p.beat_only && p.kind == SectionKind::Intro) || (p.kind == SectionKind::Outro && b >= p.bars - p.beat_only);
                out.push(shape(target_at(p.kind, x, beat_only) + lift, contrast));
            }
        }
        out
    }
}

/// Where a section of `kind` should sit `x` (0..1) of the way through, 1–10: a club track's
/// arc. Beat-only DJ bars sit lowest; a build climbs from the break's level to just under the drop.
pub fn target_at(kind: SectionKind, x: f32, beat_only: bool) -> f32 {
    let x = x.clamp(0.0, 1.0);
    match kind {
        SectionKind::Intro if beat_only => 4.0,
        SectionKind::Intro => 4.5 + 1.5 * x,
        SectionKind::Groove => 6.5,
        SectionKind::Break => 4.0 - 0.5 * (std::f32::consts::PI * x).sin(),
        SectionKind::Build => 4.5 + 3.8 * x * x.sqrt(),
        SectionKind::Drop => 9.0,
        SectionKind::Bridge => 7.0,
        SectionKind::Outro if beat_only => 4.0,
        SectionKind::Outro => 6.0 - 1.5 * x,
    }
}

/// ENERGY TARGET: 0 keeps the curve close to 6 (a flat roller), 0.5 is the curve as drawn, 1
/// widens it (drops harder against the breaks).
pub fn shape(v: f32, contrast: f32) -> f32 {
    let k = 0.4 + 1.2 * contrast.clamp(0.0, 1.0);
    (6.0 + (v - 6.0) * k).clamp(1.0, 10.0)
}

/// The markers that lay `sections` onto the song: `(project beat, name)` for each section start,
/// through `beat_at_bar` (the project's signature map).
pub fn markers(sections: &[Section], beat_at_bar: impl Fn(u32) -> f64) -> Vec<(f64, String)> {
    sections.iter().map(|s| (beat_at_bar(s.start_bar), s.name.clone())).collect()
}

/// A note about the song's energy against the target.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnergyNote {
    pub bar: u32,
    pub bars: u32,
    /// "flat", "dropBelowBuild", "breakTooLong", "underTarget", "overTarget"
    pub kind: &'static str,
    pub text: String,
}

/// Bars a stretch may stay flat before it is worth a note.
pub const FLAT_BARS: usize = 32;

/// Where the energy sags or fights the plan: 32 flat bars, a drop that does not rise above its
/// build, a break longer than 32 bars, and 8-bar stretches more than 2 points off the target.
pub fn energy_notes(energy: &[f32], sections: &[Section], target: Option<&[f32]>) -> Vec<EnergyNote> {
    let mut out = vec![];
    // flat: no 8-bar mean moves more than half a point for FLAT_BARS bars
    let means: Vec<f32> = energy.chunks(8).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect();
    let need = FLAT_BARS / 8;
    let mut i = 0;
    while i + need <= means.len() {
        let w = &means[i..i + need];
        let (lo, hi) = w.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
        if hi - lo < 0.5 && lo > 1.5 {
            let mut j = i + need;
            while j < means.len() && (means[j] - lo).abs() < 0.5 && (means[j] - hi).abs() < 0.5 {
                j += 1;
            }
            let bars = ((j - i) * 8) as u32;
            out.push(EnergyNote {
                bar: (i * 8) as u32,
                bars,
                kind: "flat",
                text: format!(
                    "Bars {}–{} stay at the same energy for {bars} bars: add or take away a part, a fill or a filter move.",
                    i * 8 + 1,
                    i * 8 + bars as usize
                ),
            });
            i = j;
        } else {
            i += 1;
        }
    }
    let mean = |s: &Section| {
        let r = &energy[(s.start_bar as usize).min(energy.len())..(s.end_bar() as usize).min(energy.len())];
        if r.is_empty() {
            None
        } else {
            Some((r.iter().sum::<f32>() / r.len() as f32, r.iter().copied().fold(f32::MIN, f32::max)))
        }
    };
    for w in sections.windows(2) {
        if w[0].kind == SectionKind::Build && w[1].kind == SectionKind::Drop {
            if let (Some((_, build_max)), Some((drop_mean, _))) = (mean(&w[0]), mean(&w[1])) {
                if drop_mean <= build_max + 0.2 {
                    out.push(EnergyNote {
                        bar: w[1].start_bar,
                        bars: w[1].bars,
                        kind: "dropBelowBuild",
                        text: format!(
                            "{} is not above its build ({drop_mean:.1} against {build_max:.1}): the riser or snare roll is louder than the drop. Pull the build's top down or bring the kick and bass in harder.",
                            w[1].name
                        ),
                    });
                }
            }
        }
    }
    for s in sections {
        if s.kind == SectionKind::Break && s.bars > 32 {
            out.push(EnergyNote {
                bar: s.start_bar,
                bars: s.bars,
                kind: "breakTooLong",
                text: format!("{} runs {} bars; past 32 a dance floor drifts. Cut it to 16 or 32.", s.name, s.bars),
            });
        }
    }
    if let Some(t) = target {
        for (k, c) in energy.chunks(8).enumerate() {
            let tt = &t[(k * 8).min(t.len())..(k * 8 + c.len()).min(t.len())];
            if tt.len() < c.len() {
                break;
            }
            let d = c.iter().sum::<f32>() / c.len() as f32 - tt.iter().sum::<f32>() / tt.len() as f32;
            if d.abs() > 2.0 {
                let (kind, verb) = if d < 0.0 { ("underTarget", "below") } else { ("overTarget", "above") };
                out.push(EnergyNote {
                    bar: (k * 8) as u32,
                    bars: c.len() as u32,
                    kind,
                    text: format!("Bars {}–{} sit {:.1} points {verb} the blueprint.", k * 8 + 1, k * 8 + c.len(), d.abs()),
                });
            }
        }
    }
    out
}
