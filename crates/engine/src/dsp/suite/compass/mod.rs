//! Compass: the panel over the Playlist that takes a loop to a finished, DJ-ready track (the
//! design is `stinstudio-suite/compass.md`). It makes no sound and has no audio-thread code: it
//! analyses the song on a worker ([`song`]), reads and writes ordinary Playlist markers whose
//! names carry the section ([`sections`]), and proposes edits the app applies as one undo step.
//!
//! - [`song`]: the shared song analysis (key, chords, sections, energy, spectra over time),
//!   cached by content; Keystone, Dig, Lens and Styles read the same results.
//! - [`sections`]: section kinds and how they ride on marker names.
//! - [`blueprint`]: arrangement templates by style, their target energy, energy notes.
//! - [`dj`]: DJ checks (beat-only intro and outro, phrase grid, first downbeat, key code).
//! - [`transitions`]: moves at section edges, placed as Build presets ending on the drop marker.
//! - [`reference`]: a reference song against yours, its layout as markers (Recreate).
//! - [`coach`]: rule-based tips, lessons and the offline Ask guide.
//! - [`api`]: the verbs the app and the CLI call.

pub mod api;
pub mod blueprint;
pub mod coach;
pub mod dj;
pub mod reference;
pub mod sections;
pub mod song;
pub mod transitions;

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use crate::model::{Marker, Project};
use crate::ops::Op;
use sections::Section;
use song::{Grid, SongJob};

/// The rate Compass renders the mix at (the masking scan's rate).
pub const RENDER_RATE: u32 = 48_000;

/// The project's bars from beat 0 to the end of the song.
pub fn project_grid(p: &Project) -> Grid {
    Grid::of_project(p, p.song_end())
}

/// Playlist tracks with an unmuted clip sounding in each bar of `grid` (muted tracks skipped).
pub fn layers_per_bar(p: &Project, grid: &Grid) -> Vec<u32> {
    let n = grid.bars();
    (0..n)
        .map(|i| {
            let (a, b) = (grid.beats[i], grid.beats[i + 1]);
            let mut tracks: Vec<u32> = p
                .clips
                .iter()
                .filter(|c| !c.muted && c.start < b - 1e-9 && c.start + c.len > a + 1e-9)
                .filter(|c| p.tracks.get(c.track as usize).is_none_or(|t| !t.muted))
                .map(|c| c.track)
                .collect();
            tracks.sort_unstable();
            tracks.dedup();
            tracks.len() as u32
        })
        .collect()
}

/// The sections the project's markers name (bars from the signature map).
pub fn project_sections(p: &Project) -> Vec<Section> {
    let sm = p.sig_map();
    let bars = sm.bar_at(p.song_end() - 1e-9).max(0.0) as u32 + 1;
    let m: Vec<(f64, &str)> = p.markers.iter().map(|m| (sm.bar_at(m.at + 1e-6), m.name.as_str())).collect();
    sections::from_markers(&m, bars)
}

/// What identifies a project's analysis: everything that can change its mix.
pub fn project_key(p: &Project) -> u64 {
    let s = serde_json::to_string(p).unwrap_or_default();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// The song analysis job of the engine's current project: the mix rendered like Export
/// (0 to the song's end, no tail), the project's bars, and the Playlist layers per bar.
pub fn render_job(e: &crate::Engine, cancel: &AtomicBool) -> Result<SongJob, String> {
    let p = e.project();
    let end = p.song_end();
    let audio =
        e.render_export(None, 0.0, end, crate::engine::RenderTail::Seconds(0.0), RENDER_RATE, cancel).map_err(|er| er.to_string())?;
    let grid = project_grid(&p);
    let layers = layers_per_bar(&p, &grid);
    Ok(SongJob { audio: Arc::new(audio), sample_rate: RENDER_RATE, grid: Some(grid), layers: Some(layers) })
}

/// The edit that lays `sections` onto the Playlist as markers (one undo step when applied as one
/// batch): each section start gets a marker named after the section. With `replace`, markers
/// that already name a section are removed first; other markers stay. A marker already at a
/// section's bar is renamed rather than doubled.
pub fn marker_ops(p: &Project, laid: &[Section], replace: bool) -> Vec<Op> {
    let sm = p.sig_map();
    let mut ops = vec![];
    let mut kept: Vec<&Marker> = vec![];
    for m in &p.markers {
        if replace && sections::SectionKind::of_marker(&m.name).is_some() {
            ops.push(Op::RemoveMarker { id: m.id });
        } else {
            kept.push(m);
        }
    }
    let mut next = p.next_id;
    for s in laid {
        let at = sm.beat_at_bar(s.start_bar as f64);
        if at > crate::model::TOTAL_BEATS {
            break;
        }
        let name: String = s.name.chars().take(crate::model::MARKER_NAME_MAX).collect();
        if let Some(m) = kept.iter().find(|m| (m.at - at).abs() < 1e-6) {
            ops.push(Op::PutMarker { marker: Marker { id: m.id, at, name, color: m.color.clone() } });
        } else {
            ops.push(Op::PutMarker { marker: Marker { id: next, at, name, color: None } });
            next += 1;
        }
    }
    ops
}

#[cfg(test)]
mod tests;
