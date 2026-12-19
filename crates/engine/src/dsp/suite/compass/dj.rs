//! DJ checks: is the track ready for a DJ to mix? The rules DJs mix by: the track starts and
//! ends on drums alone for 16 or 32 bars (so two basslines never clash), every section change
//! lands on an 8-bar phrase line (DJs count phrases to line tracks up), the first downbeat is a
//! clear hit (to cue on), and the key code and energy are known.

use serde::Serialize;

use super::sections::{Section, SectionKind};
use super::song::SongAnalysis;

/// Beat-only bars a DJ intro or outro needs (32 is better).
pub const DJ_BARS: u32 = 16;
/// The first downbeat should hit at least this hard against the beats after it.
pub const FIRST_HIT_MIN: f32 = 0.5;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DjCheck {
    /// "intro", "outro", "phrase", "downbeat", "key", "energy"
    pub id: &'static str,
    pub ok: bool,
    /// Short, plain and about what was measured.
    pub text: String,
    /// The bar it is about (0-based), if one.
    pub bar: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DjReport {
    pub ready: bool,
    pub checks: Vec<DjCheck>,
    /// Beat-only bars at the start and at the end of the music.
    pub intro_bars: u32,
    pub outro_bars: u32,
    /// Where a DJ mixes out (the first bar of the beat-only outro), 0-based.
    pub mix_out_bar: u32,
    /// The DJ key code ("8A"), when the key is clear.
    pub key_code: Option<String>,
    pub energy: u8,
}

/// "8A": the DJ key code (Camelot wheel) of a key.
pub fn camelot(root: u8, minor: bool) -> String {
    let n = if minor { (root as u32 * 7 + 4) % 12 + 1 } else { (root as u32 * 7 + 7) % 12 + 1 };
    format!("{n}{}", if minor { 'A' } else { 'B' })
}

/// Runs every check on the analysed song; `sections` are the song's sections (its markers, or
/// the detected ones).
pub fn check(a: &SongAnalysis, sections: &[Section]) -> DjReport {
    let floor = super::song::live_floor(&a.bars);
    let live = |i: usize| a.bars[i].lufs > floor;
    let first = (0..a.bars.len()).find(|&i| live(i)).unwrap_or(0) as u32;
    let last = (0..a.bars.len()).rev().find(|&i| live(i)).map_or(0, |i| i as u32 + 1);
    let intro_bars = (first..last).take_while(|&i| a.bars[i as usize].beat_only()).count() as u32;
    let outro_bars = (first..last).rev().take_while(|&i| a.bars[i as usize].beat_only()).count() as u32;
    let mut checks = vec![];

    // intro: drums alone for 16 or 32 bars; what comes in too early
    let early = (first..last.min(first + DJ_BARS)).find(|&i| !a.bars[i as usize].beat_only());
    let intro_ok = intro_bars >= DJ_BARS;
    let intro_text = if intro_ok {
        format!("Intro: {intro_bars} bars of drums alone, enough to mix in on the phrase.")
    } else if let Some(b) = early {
        let what = if a.bars[b as usize].has_bass() { "Bass" } else { "Music" };
        format!(
            "{what} comes in at bar {} of the intro. Keep the first {DJ_BARS} bars to drums so the DJ's outgoing track has room.",
            b - first + 1
        )
    } else {
        format!("Intro has only {intro_bars} bars of drums alone; DJs need {DJ_BARS} or 32.")
    };
    checks.push(DjCheck { id: "intro", ok: intro_ok, text: intro_text, bar: if intro_ok { None } else { early.or(Some(first)) } });

    // outro
    let outro_ok = outro_bars >= DJ_BARS && outro_bars < last - first;
    let mix_out_bar = last.saturating_sub(outro_bars);
    let outro_text = if outro_ok {
        format!("Outro: {outro_bars} bars of drums alone from bar {}, the mix-out point.", mix_out_bar + 1)
    } else {
        format!("Outro ends with {outro_bars} bars of drums alone; give the DJ {DJ_BARS} or 32 to mix the next track in.")
    };
    checks.push(DjCheck { id: "outro", ok: outro_ok, text: outro_text, bar: Some(mix_out_bar) });

    // phrase grid: every section start on an 8-bar line from the first downbeat
    let off: Vec<&Section> = sections.iter().filter(|s| s.start_bar > first && (s.start_bar - first) % 8 != 0).collect();
    let phrase_ok = off.is_empty();
    let phrase_text = match off.first() {
        None => "Every section starts on an 8-bar phrase line.".to_string(),
        Some(s) => {
            let rel = s.start_bar - first;
            let (lo, hi) = (first + rel / 8 * 8, first + (rel / 8 + 1) * 8);
            let more = if off.len() > 1 { format!(" ({} sections are off the grid.)", off.len()) } else { String::new() };
            format!(
                "{} starts at bar {}, off the 8-bar phrase: DJs will hear it land early or late. Move it to bar {} or {}.{more}",
                s.name,
                s.start_bar + 1,
                lo + 1,
                hi + 1
            )
        }
    };
    checks.push(DjCheck { id: "phrase", ok: phrase_ok, text: phrase_text, bar: off.first().map(|s| s.start_bar) });

    // a drop that is a whole number of phrases long reads cleanly too
    for s in sections.iter().filter(|s| s.kind == SectionKind::Drop && s.end_bar() < last && s.bars % 8 != 0) {
        checks.push(DjCheck {
            id: "phrase",
            ok: false,
            text: format!("{} is {} bars long; 8, 16 or 32 keeps the next section on the phrase.", s.name, s.bars),
            bar: Some(s.start_bar),
        });
    }

    // the first downbeat
    let hit_ok = a.first_hit >= FIRST_HIT_MIN;
    let hit_text = if hit_ok {
        "The first downbeat is a clear hit to cue on.".to_string()
    } else {
        format!(
            "The first downbeat is soft ({:.0}% of the beats after it): start bar {} with a kick so a DJ can find the one.",
            a.first_hit * 100.0,
            first + 1
        )
    };
    checks.push(DjCheck { id: "downbeat", ok: hit_ok, text: hit_text, bar: Some(first) });

    let key_code = a.key.as_ref().map(|k| camelot(k.root, k.minor));
    let key_text = match &a.key {
        Some(k) => {
            format!("Key {} ({}), {:.0}% sure.", crate::music::key_name(k.root, k.minor), camelot(k.root, k.minor), k.confidence * 100.0)
        }
        None => "No clear key: a drum tool, or the harmony is too thin to read.".to_string(),
    };
    checks.push(DjCheck { id: "key", ok: true, text: key_text, bar: None });
    checks.push(DjCheck { id: "energy", ok: true, text: format!("Energy {} of 10.", a.song_energy), bar: None });

    let ready = checks.iter().all(|c| c.ok);
    DjReport { ready, checks, intro_bars, outro_bars, mix_out_bar, key_code, energy: a.song_energy }
}
