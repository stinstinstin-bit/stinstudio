//! Section kinds and how they ride on ordinary Playlist markers.
//!
//! Compass needs no new field on markers: a marker whose name starts with a section word
//! ("Drop", "Drop 2", "Break · Am F", "Build 8") is that kind of section, from its bar to the
//! next marker. Old projects keep their markers byte for byte, Build keeps finding its "Drop"
//! markers, and a project opened without Compass reads exactly as before.

use serde::{Deserialize, Serialize};

/// What a stretch of the song is for. Template words that are not one of these (Verse, Hook,
/// Switch, Drive…) map onto the kind whose energy and DJ rules they share.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SectionKind {
    Intro,
    Groove,
    Break,
    Build,
    Drop,
    Bridge,
    Outro,
}

pub const KINDS: [SectionKind; 7] = [
    SectionKind::Intro,
    SectionKind::Groove,
    SectionKind::Break,
    SectionKind::Build,
    SectionKind::Drop,
    SectionKind::Bridge,
    SectionKind::Outro,
];

impl SectionKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Intro => "Intro",
            Self::Groove => "Groove",
            Self::Break => "Break",
            Self::Build => "Build",
            Self::Drop => "Drop",
            Self::Bridge => "Bridge",
            Self::Outro => "Outro",
        }
    }

    /// The kind a section word names, for the words the templates use too: a verse grooves, a
    /// hook or a log drop is the peak, a switch or a shift is a bridge.
    pub fn from_word(word: &str) -> Option<Self> {
        let w = word.trim().to_ascii_lowercase();
        Some(match w.as_str() {
            "intro" => Self::Intro,
            "groove" | "verse" | "line in" | "drive" | "main" => Self::Groove,
            "break" | "breakdown" | "vocal break" => Self::Break,
            "build" | "buildup" | "build-up" | "riser" => Self::Build,
            "drop" | "hook" | "chorus" | "log drop" | "acid peak" | "peak" => Self::Drop,
            "bridge" | "switch" | "shift" => Self::Bridge,
            "outro" => Self::Outro,
            _ => return None,
        })
    }

    /// The kind a marker name starts with ("Drop 2", "Vocal break", "Build · 8 bars"), if any.
    pub fn of_marker(name: &str) -> Option<Self> {
        let head: String = name.trim().chars().take_while(|c| c.is_alphabetic() || *c == ' ' || *c == '-').collect();
        let head = head.trim();
        // longest prefix of whole words that names a kind ("vocal break" before "vocal")
        let words: Vec<&str> = head.split_whitespace().collect();
        (1..=words.len().min(2)).rev().find_map(|n| Self::from_word(&words[..n].join(" ")))
    }
}

/// A section of a song, on whole bars (bar 0 is the song's first bar).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub start_bar: u32,
    pub bars: u32,
    pub kind: SectionKind,
    /// The name shown and written on the marker ("Drop", "Vocal break").
    pub name: String,
}

impl Section {
    pub fn end_bar(&self) -> u32 {
        self.start_bar + self.bars
    }
}

/// Sections read back from markers: each marker with a section name runs to the next one (or
/// `song_bars`). `markers` are `(bar, name)` in any order; other markers are ignored.
pub fn from_markers(markers: &[(f64, &str)], song_bars: u32) -> Vec<Section> {
    let mut m: Vec<(u32, SectionKind, String)> = markers
        .iter()
        .filter_map(|&(bar, name)| {
            let k = SectionKind::of_marker(name)?;
            (bar.is_finite() && bar >= -1e-6).then(|| ((bar + 1e-6).floor() as u32, k, name.trim().to_string()))
        })
        .collect();
    m.sort_by_key(|x| x.0);
    m.dedup_by_key(|x| x.0);
    let mut out = Vec::with_capacity(m.len());
    for (i, (bar, kind, name)) in m.iter().enumerate() {
        let end = m.get(i + 1).map_or(song_bars.max(bar + 1), |n| n.0);
        if end > *bar {
            out.push(Section { start_bar: *bar, bars: end - bar, kind: *kind, name: name.clone() });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_names_carry_the_kind() {
        assert_eq!(SectionKind::of_marker("Drop"), Some(SectionKind::Drop));
        assert_eq!(SectionKind::of_marker("drop 2"), Some(SectionKind::Drop));
        assert_eq!(SectionKind::of_marker("Vocal break · Am F"), Some(SectionKind::Break));
        assert_eq!(SectionKind::of_marker("Log drop"), Some(SectionKind::Drop));
        assert_eq!(SectionKind::of_marker("Build-up"), Some(SectionKind::Build));
        assert_eq!(SectionKind::of_marker("Hook"), Some(SectionKind::Drop));
        assert_eq!(SectionKind::of_marker("Bass in"), None);
        assert_eq!(SectionKind::of_marker(""), None);
    }

    #[test]
    fn sections_run_from_marker_to_marker() {
        let s = from_markers(&[(16.0, "Break"), (0.0, "Intro"), (8.0, "Vox chop"), (24.0, "Drop")], 40);
        assert_eq!(
            s.iter().map(|x| (x.start_bar, x.bars, x.kind)).collect::<Vec<_>>(),
            vec![(0, 16, SectionKind::Intro), (16, 8, SectionKind::Break), (24, 16, SectionKind::Drop)]
        );
    }
}
