//! Transitions: at each section edge, a short list of moves, and the edit that places one.
//!
//! Compass makes no sound: a move that sounds is a Build preset (risers, gaps, tape stops,
//! fake-outs, downlifters) placed on an insert in Bars mode with its Length ending exactly on the
//! drop marker; Build owns the sound and keeps aiming at every "Drop" marker as it always has.
//! Moves that need another suite part (a Pulse fill, a Dig reverse crash) are offered as a plain
//! how-to until those parts take placement requests.

use serde::Serialize;

use super::sections::{Section, SectionKind};
use crate::dsp::build::params::{LENGTH_BARS, PARAMS};
use crate::model::{Id, Marker, Project};
use crate::ops::Op;

/// A section edge: where `to` starts, after `from`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    pub bar: u32,
    pub from: SectionKind,
    pub to: SectionKind,
    pub to_name: String,
    /// Bars of the section before (a build's length sets the riser's).
    pub from_bars: u32,
}

/// One move in the catalogue.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Move {
    pub id: &'static str,
    pub name: &'static str,
    /// The Build preset that makes it (`None`: a how-to only).
    pub build_preset: Option<&'static str>,
    /// Edges it fits: (from, to); `None` matches any.
    #[serde(skip)]
    pub fits: &'static [(Option<SectionKind>, SectionKind)],
    pub text: &'static str,
}

use SectionKind::{Break as Brk, Bridge as Brg, Build as Bld, Drop as Drp, Groove as Grv, Outro as Out};

pub const MOVES: &[Move] = &[
    Move {
        id: "riser",
        name: "Riser into the drop",
        build_preset: Some("Classic Lift"),
        fits: &[(Some(Bld), Drp), (Some(Brk), Drp)],
        text: "A filter sweep, noise riser and space that climb over the build and stop dead on the one.",
    },
    Move {
        id: "snare-climb",
        name: "Snare roll",
        build_preset: Some("Snare Climb"),
        fits: &[(Some(Bld), Drp), (Some(Grv), Drp)],
        text: "A snare roll that speeds up to the drop: the classic house build.",
    },
    Move {
        id: "gap",
        name: "Gap before the drop",
        build_preset: Some("Gap and Tail"),
        fits: &[(Some(Bld), Drp), (Some(Brk), Drp), (None, Drp)],
        text: "A beat of near-silence just before the drop while the reverb rings; the drop hits harder after it.",
    },
    Move {
        id: "tape-stop",
        name: "Tape stop",
        build_preset: Some("Tape Drop"),
        fits: &[(Some(Bld), Drp), (Some(Grv), Drp)],
        text: "The music slows to a stop just before the drop.",
    },
    Move {
        id: "fake-out",
        name: "Fake drop",
        build_preset: Some("Fake Out"),
        fits: &[(Some(Bld), Drp)],
        text: "One bar at half speed where the drop should be, then the real one.",
    },
    Move {
        id: "dark-dip",
        name: "Dark dip",
        build_preset: Some("Dark Dip"),
        fits: &[(Some(Brk), Drp), (Some(Grv), Drp), (Some(Bld), Drp)],
        text: "The low-pass closes, then opens again in the last bar: a short, dark lift.",
    },
    Move {
        id: "fill",
        name: "Drum fill on the last bar",
        build_preset: None,
        fits: &[(None, Grv), (None, Brk), (None, Brg), (None, Out), (Some(Grv), Drp)],
        text: "Open Pulse on the drums and use Fill on the last bar before the change: a short roll or a dropped kick says something new is coming.",
    },
    Move {
        id: "kick-drop",
        name: "Take the kick out",
        build_preset: None,
        fits: &[(Some(Drp), Brk), (Some(Grv), Brk), (None, Bld)],
        text: "Mute the kick for the last bar (or the last 2 beats) before the section: the floor feels the change before it hears it.",
    },
    Move {
        id: "crash",
        name: "Crash on the one",
        build_preset: None,
        fits: &[(None, Drp), (None, Grv), (None, Brk), (None, Out)],
        text: "A crash or impact on the first beat of the new section marks the phrase for dancers and DJs.",
    },
    Move {
        id: "reverse",
        name: "Reverse crash into the one",
        build_preset: None,
        fits: &[(Some(Brk), Drp), (Some(Bld), Drp), (None, Grv)],
        text: "A reversed cymbal that swells into the downbeat; drop it in from Dig so its peak lands on the one.",
    },
];

pub fn find(id: &str) -> Option<&'static Move> {
    MOVES.iter().find(|m| m.id == id)
}

/// The edges between neighbouring sections.
pub fn edges(sections: &[Section]) -> Vec<Edge> {
    sections
        .windows(2)
        .map(|w| Edge { bar: w[1].start_bar, from: w[0].kind, to: w[1].kind, to_name: w[1].name.clone(), from_bars: w[0].bars })
        .collect()
}

/// The moves that fit an edge, best first (the catalogue's order).
pub fn suggest(e: &Edge) -> Vec<&'static Move> {
    MOVES.iter().filter(|m| m.fits.iter().any(|&(f, t)| t == e.to && f.is_none_or(|f| f == e.from))).collect()
}

/// Build's Length entry for a lead of `bars`: the longest that fits (1, 2, 4, 8, 16 or 32).
pub fn length_index(bars: u32) -> usize {
    LENGTH_BARS.iter().rposition(|&b| b <= bars.max(1) as f64).unwrap_or(0)
}

/// The edit that places move `m` at edge bar `bar` with a lead of `bars` bars on insert
/// `insert`: the Build preset in Bars mode with its Length ending on the edge, and a Drop marker
/// at the edge (a section marker already there is renamed "Drop · <name>" so Build aims at it).
/// A Build already on that insert is reset to the move rather than doubled. One batch.
pub fn place_ops(p: &Project, m: &Move, bar: u32, bars: u32, insert: Id) -> Result<Vec<Op>, String> {
    let preset_name = m.build_preset.ok_or_else(|| format!("{} is done by hand: {}", m.name, m.text))?;
    let presets = crate::dsp::build::params::presets();
    let index = presets.iter().position(|pr| pr.name == preset_name).ok_or_else(|| format!("Build has no preset {preset_name}"))?;
    let ins = p.insert(insert).ok_or_else(|| format!("no insert {insert}"))?;
    let mut next = p.next_id;
    let mut fx = match ins.fx.iter().find(|f| f.kind == crate::model::FxKind::Build) {
        Some(f) => f.clone(),
        None => {
            let f = crate::catalog::new_fx(next, crate::model::FxKind::Build, p.bpm);
            next += 1;
            f
        }
    };
    crate::catalog::load_preset(&mut fx, index, p.bpm);
    let has = |id: &str| PARAMS.iter().any(|d| d.id == id);
    if has("mode") {
        fx.params.insert("mode".into(), 0.0);
    }
    if has("length") {
        fx.params.insert("length".into(), length_index(bars) as f64);
    }
    fx.bypass = false;
    let mut ops = vec![Op::PutFx { insert_id: insert, fx, index: None }];
    let at = p.sig_map().beat_at_bar(bar as f64);
    let here = p.markers.iter().find(|mk| (mk.at - at).abs() < 1e-6);
    match here {
        Some(mk) if crate::catalog::is_drop_marker(&mk.name) => {}
        Some(mk) => {
            let name: String = format!("Drop · {}", mk.name).chars().take(crate::model::MARKER_NAME_MAX).collect();
            ops.push(Op::PutMarker { marker: Marker { id: mk.id, at, name, color: mk.color.clone() } });
        }
        None => ops.push(Op::PutMarker { marker: Marker { id: next, at, name: "Drop".into(), color: None } }),
    }
    Ok(ops)
}
