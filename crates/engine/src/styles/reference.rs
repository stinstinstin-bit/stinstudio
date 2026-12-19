//! Style from reference: the last step of Recreate (`signatures.md`). From Compass's analysis of a
//! dropped track it drafts a Style: tempo range and feel, key and scale, the energy curve's
//! contrast and the nearest Blueprint, the mix targets the reference measures (loudness, peak,
//! tonal balance), and for each role the nearest starting presets (the factory Style closest in
//! tempo, mode and weight; Dig, Vertex Sound match and Pulse Kick match refine these once they
//! plug in). It is marked Draft until saved and names itself by traits, never by artist. No
//! reference audio is stored: only numbers.

use crate::dsp::suite::compass::blueprint::TEMPLATES;
use crate::dsp::suite::compass::sections::SectionKind;
use crate::dsp::suite::compass::song::SongAnalysis;

use super::{factory, MixTargets, SongSettings, Style, Theory};

/// The genre word of a factory Style ("Two-Step Garage" of "Two-Step Garage 132").
fn genre_word(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let keep = if words.last().is_some_and(|w| w.parse::<f64>().is_ok()) { &words[..words.len() - 1] } else { &words[..] };
    // a leading trait word of the factory name gives way to the reference's own
    let keep = if keep.len() > 1 && ["Rolling", "Swung"].contains(&keep[0]) { &keep[1..] } else { keep };
    keep.join(" ")
}

/// How far a factory Style is from what the reference measures (smaller is nearer).
fn distance(s: &Style, bpm: f64, minor: Option<bool>, sub_heavy: bool) -> f64 {
    let Some(song) = &s.song else { return f64::MAX };
    let mut d = (song.bpm - bpm).abs();
    if bpm < song.bpm_lo || bpm > song.bpm_hi {
        d += 6.0;
    }
    if let (Some(m), Some(t)) = (minor, &s.theory) {
        let style_minor = t.scale != 1;
        if m != style_minor {
            d += 2.0;
        }
    }
    let weighty = s.tags.iter().any(|t| ["bass house", "bassline", "riddim", "dubstep", "hard techno", "jungle"].contains(&t.as_str()));
    if weighty != sub_heavy {
        d += 1.5;
    }
    d
}

/// The Blueprint nearest the reference: one for its tempo whose layout has as many drops.
fn nearest_blueprint(bpm: f64, drops: usize, fallback: Option<String>) -> Option<String> {
    let mut best: Option<(f64, &str)> = None;
    for t in TEMPLATES {
        let (lo, hi) = (f64::from(t.bpm.0), f64::from(t.bpm.1));
        let off = if bpm < lo {
            lo - bpm
        } else if bpm > hi {
            bpm - hi
        } else {
            0.0
        };
        let td = t.parts.iter().filter(|p| p.kind == SectionKind::Drop).count();
        let d = off + (td as f64 - drops as f64).abs() * 0.5;
        if best.is_none_or(|(b, _)| d < b) {
            best = Some((d, t.id));
        }
    }
    match best {
        Some((d, id)) if d < 4.0 => Some(id.into()),
        _ => fallback,
    }
}

/// A draft Style from a reference's analysis. The same analysis drafts the same Style.
pub fn draft(r: &SongAnalysis) -> Style {
    let bpm = (r.grid.bpm * 2.0).round() / 2.0;
    let key = r.song_key();
    let minor = key.map(|k| k.1);
    let t = &r.tonal;
    let sub_heavy = t[0] > t[2] + 2.0;
    let near = factory::all()
        .into_iter()
        .min_by(|a, b| distance(a, bpm, minor, sub_heavy).total_cmp(&distance(b, bpm, minor, sub_heavy)))
        .unwrap_or_else(|| Style::new("Draft"));
    let mut s = near.clone();
    // traits: weight and brightness from the tonal balance, drive from the song's energy
    let bright = t[7] > t[4] - 12.0;
    let feel_word = match (r.song_energy, sub_heavy) {
        (e, _) if e >= 7 => "Driving",
        (_, true) => "Deep",
        (e, _) if e <= 4 => "Laid-back",
        _ if near.song.as_ref().is_some_and(|x| x.feel == super::Feel::Shuffle) => "Swung",
        _ => "Rolling",
    };
    let tone_word = if bright { "Bright" } else { "Dark" };
    let name = format!("{tone_word} {feel_word} {} {}", genre_word(&near.name), bpm.round() as i64);
    s.name = name.chars().take(super::MAX_NAME).collect::<String>().trim().to_string();
    s.draft = true;
    s.tags = vec!["Draft".into(), "From reference".into()];
    let lo = r.energy.iter().copied().fold(10.0f32, f32::min);
    let hi = r.energy.iter().copied().fold(1.0f32, f32::max);
    let contrast = ((hi - lo) / 9.0).clamp(0.2, 0.9);
    let drops = r.sections.iter().filter(|x| x.section.kind == SectionKind::Drop).count();
    let feel = near.song.as_ref().map_or(super::Feel::Straight, |x| x.feel);
    s.song = Some(SongSettings {
        bpm,
        bpm_lo: (bpm - 3.0).round(),
        bpm_hi: (bpm + 3.0).round(),
        feel,
        blueprint: nearest_blueprint(bpm, drops, near.song.as_ref().and_then(|x| x.blueprint.clone())),
        contrast,
        moves: Default::default(),
    });
    if let Some((root, minor)) = key {
        s.theory = Some(Theory { key: Some(root), scale: if minor { 2 } else { 1 } });
    }
    let mut mix = near.mix.clone().unwrap_or_else(MixTargets::lens_default);
    if r.loudness.integrated.is_finite() && r.loudness.integrated > -60.0 {
        mix.target = 3.0; // Custom: the reference's own loudness
        mix.lufs = f64::from(r.loudness.integrated).clamp(-36.0, -4.0);
    }
    if r.loudness.true_peak.is_finite() {
        mix.peak = f64::from(r.loudness.true_peak).clamp(-6.0, 0.0);
    }
    mix.tonal = t.to_vec();
    s.mix = Some(mix);
    let chords = r.chords_in(0, r.bars.len() as u32);
    s.notes = format!(
        "Drafted from a reference: {:.1} BPM{}, {} section{}, energy contrast {:.0} %{}. Starting presets from {}. \
         The tools, groove, key, tone, loudness and layout come close; the samples, exact patches and exact mix do not.",
        r.grid.bpm,
        key.map(|(k, m)| format!(" in {}", crate::music::key_name(k, m))).unwrap_or_default(),
        r.sections.len(),
        if r.sections.len() == 1 { "" } else { "s" },
        contrast * 100.0,
        if chords.is_empty() { String::new() } else { format!(", chords {}", chords.join(" ")) },
        near.name,
    );
    // the starting parts carry no sounds of the reference: only presets
    s.sounds.clear();
    s
}
