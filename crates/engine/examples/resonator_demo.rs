//! Renders all 22 Resonator starter presets (each with a tailored genre-appropriate melody or
//! chord progression, 8-14 s with tail) plus 3 control-showcase renders (Material sweep, Position
//! sweep, Exciter switch Strike -> Pluck -> Bow -> Dust) as MP3s via `ffmpeg` into
//! `C:/Users/skibi/mydaw-resonator-out/mp3/`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use wave_engine::resonator::PRESETS;
use wave_engine::*;

const SR: u32 = 48_000;
const CH: Id = 5000;

fn slug(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>()
        .split('_')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

fn n(step: f32, len: f32, key: u8, vel: f32) -> Note {
    Note { v: vel, ..Note::new(CH, step, len, Some(key)) }
}

fn chord(notes: &mut Vec<Note>, step: f32, len: f32, keys: &[u8], vel: f32, strum: f32) {
    for (i, &k) in keys.iter().enumerate() {
        let s = step + i as f32 * strum;
        notes.push(n(s, (len - i as f32 * strum).max(0.5), k, vel));
    }
}

/// Returns `(bpm, total_beats, tail_seconds, notes)` tailored to each preset's genre.
fn phrase_for(name: &str) -> (f64, f64, f64, Vec<Note>) {
    let mut v = Vec::new();
    match name {
        "Midnight Kalimba" => {
            // Trap (136 BPM, D minor): dark hypnotic arp with velocity accents
            let pat: &[(f32, u8, f32)] = &[
                (0.0, 62, 0.85),
                (1.5, 65, 0.65),
                (3.0, 69, 0.80),
                (4.5, 70, 0.70),
                (6.0, 69, 0.78),
                (7.5, 65, 0.60),
                (8.0, 64, 0.85),
                (9.5, 69, 0.68),
                (11.0, 74, 0.90),
                (12.5, 72, 0.70),
                (14.0, 69, 0.75),
                (15.0, 67, 0.62),
            ];
            for bar in 0..4 {
                let off = bar as f32 * 16.0;
                let root = [50u8, 46, 48, 45][bar];
                v.push(n(off, 8.0, root, 0.78));
                let shift = if bar == 1 {
                    -2i8
                } else if bar == 3 {
                    -1
                } else {
                    0
                };
                for &(s, k, vel) in pat {
                    v.push(n(off + s, 2.0, (k as i8 + shift) as u8, vel));
                }
            }
            (136.0, 16.0, 3.0, v)
        }
        "Drill Nylon Pluck" => {
            // Drill (142 BPM, C# minor): syncopated dark Spanish-inflected pluck riff
            let bars: &[&[(f32, f32, u8, f32)]] = &[
                &[
                    (0.0, 2.0, 61, 0.9),
                    (3.0, 2.0, 64, 0.8),
                    (6.0, 2.0, 68, 0.88),
                    (8.0, 1.5, 69, 0.78),
                    (10.0, 2.0, 68, 0.82),
                    (13.0, 2.5, 64, 0.75),
                ],
                &[
                    (0.0, 2.0, 56, 0.88),
                    (3.0, 2.0, 61, 0.78),
                    (6.0, 2.0, 64, 0.85),
                    (8.0, 2.0, 63, 0.82),
                    (11.0, 2.0, 61, 0.76),
                    (14.0, 2.0, 59, 0.72),
                ],
                &[
                    (0.0, 2.0, 57, 0.9),
                    (3.0, 2.0, 61, 0.8),
                    (6.0, 2.0, 64, 0.88),
                    (8.0, 1.5, 68, 0.85),
                    (10.0, 2.0, 64, 0.80),
                    (13.0, 2.5, 63, 0.78),
                ],
                &[(0.0, 2.0, 56, 0.9), (3.0, 2.0, 60, 0.84), (6.0, 2.0, 63, 0.88), (9.0, 2.0, 68, 0.92), (12.0, 3.5, 63, 0.80)],
            ];
            for (bi, b) in bars.iter().enumerate() {
                for &(s, l, k, vel) in *b {
                    v.push(n(bi as f32 * 16.0 + s, l, k, vel));
                }
            }
            (142.0, 16.0, 2.5, v)
        }
        "Haunted Music Box Bell" => {
            // Dark waltz (114 BPM, E minor): eerie 3/4 feel over 16 beats
            let notes: &[(f32, f32, u8, f32)] = &[
                (0.0, 4.0, 64, 0.75),
                (3.0, 3.0, 71, 0.65),
                (6.0, 3.0, 72, 0.70),
                (9.0, 3.0, 71, 0.60),
                (12.0, 4.0, 67, 0.72),
                (15.0, 3.0, 76, 0.78),
                (18.0, 3.0, 75, 0.80),
                (21.0, 3.0, 71, 0.65),
                (24.0, 4.0, 60, 0.74),
                (27.0, 3.0, 72, 0.70),
                (30.0, 3.0, 71, 0.68),
                (33.0, 3.0, 67, 0.62),
                (36.0, 4.0, 59, 0.76),
                (39.0, 3.0, 66, 0.72),
                (42.0, 6.0, 71, 0.82),
            ];
            for &(s, l, k, vel) in notes {
                v.push(n(s, l, k, vel));
            }
            (114.0, 12.0, 4.0, v)
        }
        "Temple Bell" => {
            // Ambient (72 BPM, D Dorian): solemn spaced bell strikes
            let hits: &[(f32, u8, f32)] = &[
                (0.0, 50, 0.85),
                (0.0, 62, 0.75),
                (8.0, 69, 0.78),
                (14.0, 65, 0.72),
                (20.0, 57, 0.82),
                (20.0, 64, 0.70),
                (28.0, 62, 0.88),
                (28.0, 74, 0.68),
            ];
            for &(s, k, vel) in hits {
                v.push(n(s, 8.0, k, vel));
            }
            (72.0, 10.0, 5.5, v)
        }
        "Dusty Toy Piano" => {
            // Lo-Fi (86 BPM, F major / D minor): warm dusty chords + top melody
            chord(&mut v, 0.0, 7.0, &[65, 69, 72, 76], 0.74, 0.25);
            v.push(n(4.0, 2.0, 79, 0.66));
            v.push(n(6.0, 2.0, 76, 0.62));
            chord(&mut v, 8.0, 7.0, &[62, 65, 69, 72], 0.72, 0.25);
            v.push(n(12.0, 2.0, 74, 0.70));
            v.push(n(14.0, 2.0, 72, 0.64));
            chord(&mut v, 16.0, 7.0, &[67, 70, 74, 77], 0.75, 0.25);
            v.push(n(20.0, 2.0, 81, 0.72));
            v.push(n(22.0, 2.0, 79, 0.65));
            chord(&mut v, 24.0, 7.5, &[60, 64, 67, 70, 74], 0.78, 0.25);
            (86.0, 8.0, 3.0, v)
        }
        "Felt Tines" => {
            // Neo-Soul (88 BPM, Eb major 9 / C minor 9 / Ab maj7 / Bb13)
            chord(&mut v, 0.0, 7.5, &[51, 58, 62, 65, 67], 0.72, 0.3);
            v.push(n(5.5, 2.0, 70, 0.60));
            chord(&mut v, 8.0, 7.5, &[48, 55, 58, 62, 63], 0.74, 0.3);
            v.push(n(13.5, 2.0, 67, 0.62));
            chord(&mut v, 16.0, 7.5, &[44, 51, 55, 58, 60], 0.76, 0.3);
            v.push(n(21.0, 1.5, 63, 0.65));
            v.push(n(22.5, 1.5, 65, 0.68));
            chord(&mut v, 24.0, 7.5, &[46, 53, 56, 60, 62], 0.78, 0.3);
            (88.0, 8.0, 3.5, v)
        }
        "Bedroom Harp" => {
            // Lo-Fi (82 BPM, G major rolling arpeggio)
            let prog: &[&[u8]] = &[
                &[55, 62, 66, 67, 71, 74, 71, 67],
                &[52, 59, 64, 67, 71, 74, 71, 67],
                &[48, 55, 60, 64, 67, 71, 67, 64],
                &[50, 57, 62, 66, 69, 74, 69, 66],
            ];
            for (bi, arp) in prog.iter().enumerate() {
                for (i, &k) in arp.iter().enumerate() {
                    let vel = 0.58 + 0.22 * ((i % 4 == 0) as u8 as f32);
                    v.push(n(bi as f32 * 8.0 + i as f32 * 1.0, 3.5, k, vel));
                }
            }
            (82.0, 8.0, 3.5, v)
        }
        "Lagos Wood Marimba" => {
            // Afrobeats (108 BPM, F minor): syncopated upbeat wood marimba groove
            let riff: &[(f32, f32, u8, f32)] = &[
                (0.0, 1.5, 65, 0.90),
                (2.0, 1.0, 68, 0.72),
                (3.0, 1.5, 72, 0.85),
                (6.0, 1.5, 70, 0.80),
                (8.0, 1.0, 68, 0.76),
                (10.0, 1.5, 65, 0.86),
                (12.0, 1.0, 63, 0.74),
                (14.0, 1.5, 65, 0.84),
            ];
            for bar in 0..3 {
                let off = bar as f32 * 16.0;
                for &(s, l, k, vel) in riff {
                    let k2 = if bar == 2 && s >= 10.0 { k + 3 } else { k };
                    v.push(n(off + s, l, k2, vel));
                }
            }
            (108.0, 12.0, 2.0, v)
        }
        "Log Drum Bass" => {
            // Amapiano (112 BPM, A minor): bouncy punchy log drum bass pattern
            let pat: &[(f32, f32, u8, f32)] = &[
                (0.0, 1.5, 45, 0.95),
                (3.0, 1.0, 45, 0.78),
                (6.0, 1.5, 48, 0.88),
                (10.0, 1.0, 45, 0.82),
                (12.0, 1.0, 52, 0.90),
                (14.0, 1.5, 50, 0.85),
                (16.0, 1.5, 41, 0.95),
                (19.0, 1.0, 41, 0.76),
                (22.0, 1.5, 45, 0.88),
                (26.0, 1.0, 43, 0.84),
                (28.0, 1.0, 48, 0.92),
                (30.0, 1.5, 47, 0.86),
                (32.0, 1.5, 45, 0.95),
                (35.0, 1.0, 48, 0.82),
                (38.0, 1.5, 52, 0.90),
                (41.0, 1.0, 50, 0.80),
                (43.0, 1.0, 48, 0.85),
                (46.0, 1.5, 45, 0.92),
            ];
            for &(s, l, k, vel) in pat {
                v.push(n(s, l, k, vel));
            }
            (112.0, 12.0, 1.8, v)
        }
        "Muted Guitar" => {
            // Dancehall (100 BPM, G minor): rhythmic muted palm-pick groove
            for bar in 0..3 {
                let off = bar as f32 * 16.0;
                let (c1, c2): (&[u8], &[u8]) = match bar {
                    0 => (&[55, 58, 62], &[55, 58, 62]),
                    1 => (&[51, 55, 58], &[53, 57, 60]),
                    _ => (&[50, 53, 57], &[55, 58, 62]),
                };
                chord(&mut v, off + 0.0, 1.2, c1, 0.88, 0.12);
                chord(&mut v, off + 3.0, 1.0, c1, 0.76, 0.12);
                chord(&mut v, off + 6.0, 1.2, c1, 0.84, 0.12);
                chord(&mut v, off + 8.0, 1.0, c2, 0.86, 0.12);
                chord(&mut v, off + 11.0, 1.0, c2, 0.74, 0.12);
                chord(&mut v, off + 14.0, 1.2, c2, 0.82, 0.12);
            }
            (100.0, 12.0, 1.8, v)
        }
        "Bowed Glass Pad" => {
            // Ambient (68 BPM, C minor -> Ab maj7 -> Eb maj7): slow lush bowed glass swells
            chord(&mut v, 0.0, 12.0, &[48, 55, 63, 67], 0.76, 0.5);
            chord(&mut v, 12.0, 12.0, &[44, 56, 60, 67], 0.74, 0.5);
            chord(&mut v, 24.0, 12.0, &[51, 58, 62, 67], 0.78, 0.5);
            (68.0, 9.0, 5.0, v)
        }
        "Deep House Mallet" => {
            // House (122 BPM, F minor): bouncy syncopated deep-house mallet chords
            let prog: &[&[u8]] = &[&[53, 56, 60, 63], &[53, 56, 60, 63], &[51, 55, 58, 62], &[49, 53, 56, 60]];
            let hits: &[(f32, f32, f32)] = &[(0.0, 1.5, 0.86), (3.0, 1.5, 0.78), (6.0, 1.5, 0.82), (10.0, 1.5, 0.74), (14.0, 1.5, 0.80)];
            for (bi, ch) in prog.iter().enumerate() {
                for &(s, l, vel) in hits {
                    chord(&mut v, bi as f32 * 16.0 + s, l, ch, vel, 0.08);
                }
            }
            (122.0, 16.0, 2.2, v)
        }
        "Warehouse Pipe Stab" => {
            // Techno (134 BPM, D minor): industrial metallic warehouse stabs
            let hits: &[(f32, &[u8], f32)] = &[
                (0.0, &[50, 57, 62], 0.92),
                (6.0, &[50, 57, 65], 0.84),
                (12.0, &[50, 57, 62], 0.88),
                (16.0, &[50, 57, 64], 0.90),
                (22.0, &[50, 57, 62], 0.82),
                (28.0, &[51, 58, 63], 0.88),
                (32.0, &[50, 57, 62], 0.94),
                (38.0, &[50, 57, 65], 0.86),
                (44.0, &[53, 60, 67], 0.90),
            ];
            for &(s, ch, vel) in hits {
                chord(&mut v, s, 2.0, ch, vel, 0.0);
            }
            (134.0, 12.0, 2.5, v)
        }
        "Tom Bass" => {
            // Melodic Techno (126 BPM, A minor): rolling 16th-note melodic tom-bass sequence
            let seq: &[u8] = &[45, 45, 52, 45, 48, 45, 50, 45, 41, 41, 48, 41, 45, 43, 47, 43];
            for bar in 0..3 {
                for (i, &k) in seq.iter().enumerate() {
                    let vel = if i % 4 == 0 {
                        0.92
                    } else if i % 2 == 0 {
                        0.78
                    } else {
                        0.65
                    };
                    v.push(n(bar as f32 * 16.0 + i as f32, 0.9, k, vel));
                }
            }
            (126.0, 12.0, 1.8, v)
        }
        "Liquid Crystal Keys" => {
            // DnB (172 BPM, E minor 9 -> C maj9 -> A min9 -> B min7)
            chord(&mut v, 0.0, 14.0, &[52, 59, 62, 66, 67], 0.78, 0.25);
            v.push(n(6.0, 3.0, 74, 0.70));
            v.push(n(10.0, 3.0, 71, 0.65));
            chord(&mut v, 16.0, 14.0, &[48, 55, 59, 62, 64], 0.80, 0.25);
            v.push(n(22.0, 3.0, 71, 0.72));
            v.push(n(26.0, 3.0, 67, 0.66));
            chord(&mut v, 32.0, 14.0, &[45, 52, 55, 59, 60], 0.78, 0.25);
            v.push(n(38.0, 3.0, 67, 0.70));
            chord(&mut v, 48.0, 14.0, &[47, 54, 57, 62, 66], 0.82, 0.25);
            (172.0, 16.0, 3.2, v)
        }
        "Candy Chime" => {
            // Hyperpop (152 BPM, B major): bright sparkling high chime arp
            let arp: &[u8] = &[
                71, 75, 78, 83, 85, 83, 78, 75, 68, 75, 78, 80, 83, 80, 78, 75, 73, 76, 80, 83, 85, 83, 80, 76, 70, 75, 78, 82, 85, 82, 78,
                75,
            ];
            for (i, &k) in arp.iter().enumerate() {
                let vel = 0.72 + 0.18 * ((i % 4 == 0) as u8 as f32);
                v.push(n(i as f32 * 1.5, 2.0, k, vel));
            }
            (152.0, 12.0, 2.8, v)
        }
        "Cello Horizon" => {
            // Cinematic (76 BPM, D minor): soaring lyrical cello line + low fifth drone
            v.push(n(0.0, 16.0, 38, 0.76));
            v.push(n(16.0, 16.0, 34, 0.74));
            let mel: &[(f32, f32, u8, f32)] = &[
                (0.0, 6.0, 50, 0.82),
                (6.0, 2.0, 53, 0.76),
                (8.0, 6.0, 57, 0.88),
                (14.0, 2.0, 55, 0.78),
                (16.0, 6.0, 53, 0.84),
                (22.0, 2.0, 52, 0.76),
                (24.0, 8.0, 50, 0.86),
            ];
            for &(s, l, k, vel) in mel {
                v.push(n(s, l, k, vel));
            }
            (76.0, 8.0, 3.5, v)
        }
        "Singing Bowl" => {
            // Ambient (64 BPM, G pentatonic): long meditative overlapping bowls
            v.push(n(0.0, 14.0, 55, 0.76));
            v.push(n(4.0, 14.0, 62, 0.68));
            v.push(n(10.0, 14.0, 67, 0.72));
            v.push(n(16.0, 14.0, 59, 0.70));
            v.push(n(20.0, 12.0, 64, 0.66));
            (64.0, 8.0, 5.5, v)
        }
        "Rain on Glass" => {
            // Ambient (70 BPM, F Lydian): sustained chords letting Dust rain across glass
            chord(&mut v, 0.0, 14.0, &[60, 65, 69, 71], 0.78, 0.4);
            chord(&mut v, 14.0, 14.0, &[62, 67, 71, 76], 0.80, 0.4);
            (70.0, 7.5, 4.0, v)
        }
        "Subterranean Gong" => {
            // Cinematic (66 BPM, C minor): deep dramatic gong strikes
            v.push(n(0.0, 12.0, 36, 0.92));
            v.push(n(0.0, 12.0, 43, 0.76));
            v.push(n(12.0, 12.0, 39, 0.88));
            v.push(n(12.0, 12.0, 46, 0.72));
            v.push(n(20.0, 10.0, 36, 0.95));
            (66.0, 7.5, 6.0, v)
        }
        "Koto Strings" => {
            // World (104 BPM, D Hirajoshi: D E F A Bb): traditional rapid koto plucks
            let phrase: &[(f32, f32, u8, f32)] = &[
                (0.0, 2.0, 50, 0.88),
                (2.0, 1.0, 62, 0.82),
                (3.0, 1.0, 64, 0.76),
                (4.0, 2.0, 65, 0.85),
                (6.0, 1.0, 69, 0.84),
                (7.0, 1.0, 70, 0.90),
                (8.0, 3.0, 69, 0.82),
                (11.0, 1.0, 65, 0.75),
                (12.0, 1.0, 64, 0.78),
                (13.0, 1.0, 62, 0.80),
                (14.0, 2.0, 57, 0.84),
                (16.0, 2.0, 50, 0.90),
                (18.0, 1.0, 58, 0.78),
                (19.0, 1.0, 57, 0.82),
                (20.0, 2.0, 62, 0.86),
                (22.0, 1.0, 65, 0.84),
                (23.0, 1.0, 69, 0.88),
                (24.0, 1.0, 74, 0.92),
                (25.0, 1.0, 70, 0.82),
                (26.0, 2.0, 69, 0.86),
                (28.0, 4.0, 62, 0.90),
            ];
            for &(s, l, k, vel) in phrase {
                v.push(n(s, l, k, vel));
            }
            (104.0, 8.5, 3.0, v)
        }
        _ => {
            // Velvet Vibraphone (Neo-Soul, 92 BPM, Bb maj7 -> G min9 -> C min9 -> F13)
            chord(&mut v, 0.0, 7.5, &[58, 62, 65, 69], 0.76, 0.35);
            v.push(n(5.0, 2.5, 72, 0.68));
            chord(&mut v, 8.0, 7.5, &[55, 58, 62, 65, 69], 0.74, 0.35);
            v.push(n(13.0, 2.5, 70, 0.66));
            chord(&mut v, 16.0, 7.5, &[60, 63, 67, 70, 74], 0.78, 0.35);
            v.push(n(21.0, 2.5, 77, 0.72));
            chord(&mut v, 24.0, 7.5, &[53, 57, 60, 63, 69], 0.80, 0.35);
            (92.0, 8.0, 3.8, v)
        }
    }
}

fn build_project(bpm: f64, beats: f64, notes: Vec<Note>, resonator: ResonatorState, autos: Vec<(AutoTarget, Vec<AutoPoint>)>) -> Project {
    let mut p = Project::empty();
    p.bpm = bpm;
    p.inserts[0].fx.clear();
    p.channels.push(Channel {
        name: "Resonator".into(),
        src: ChannelSrc::Resonator { resonator },
        root: 60,
        ..Channel::new(CH, "", "#4ea8c9", ChannelSrc::Resonator { resonator: Default::default() })
    });
    p.patterns = vec![Pattern {
        id: 1,
        name: "Demo".into(),
        color: "#4ea8c9".into(),
        len: beats,
        min_len: beats,
        bar: 4.0,
        notes,
        swing: 0.0,
        channel_loops: BTreeMap::new(),
        channel_rates: BTreeMap::new(),
        channel_loop_modes: BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    }];
    p.clips = vec![Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: 1,
        track: 0,
        start: 0.0,
        len: beats,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: 1,
        muted: false,
        gain: 0.0,
        fade_in: 0.0,
        fade_out: 0.0,
        pan: 0.0,
        norm: false,
        rev: false,
        tune: None,
        stretch: 1.0,
        resample: false,
        stretch_mode: Default::default(),
        stretch_amount: wave_engine::model::STRETCH_AMOUNT,
        follow_tempo: false,
        pitch: 0.0,
        insert: None,
        root: 60,
        group: None,
    }];
    for (idx, (target, points)) in autos.into_iter().enumerate() {
        let aid = 800 + idx as u64;
        p.automations.push(Automation { id: aid, name: format!("Auto {idx}"), color: "#38bdf8".into(), target, points });
        p.clips.push(Clip {
            warp: Vec::new(),
            polarity: false,
            swap_stereo: false,
            id: 900 + idx as u64,
            track: 0,
            start: 0.0,
            len: beats,
            offset: 0.0,
            kind: ClipKind::Auto,
            source: aid,
            muted: false,
            gain: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            pan: 0.0,
            norm: false,
            rev: false,
            tune: None,
            stretch: 1.0,
            resample: false,
            stretch_mode: Default::default(),
            stretch_amount: wave_engine::model::STRETCH_AMOUNT,
            follow_tempo: false,
            pitch: 0.0,
            insert: None,
            root: 60,
            group: None,
        });
    }
    p
}

fn write_wav_and_mp3(out_dir: &Path, name: &str, pcm: &[f32]) {
    let wav_path = out_dir.join(format!("{name}.wav"));
    let mp3_path = out_dir.join(format!("{name}.mp3"));

    let spec = hound::WavSpec { channels: 2, sample_rate: SR, bits_per_sample: 24, sample_format: hound::SampleFormat::Int };
    let mut writer = hound::WavWriter::create(&wav_path, spec).expect("create wav");
    let scale = 8_388_607.0f32;
    let mut peak = 0.0f32;
    let mut sum_sq = 0.0f64;
    for &s in pcm {
        let a = s.abs();
        if a > peak {
            peak = a;
        }
        sum_sq += (s as f64) * (s as f64);
        let q = (s.clamp(-1.0, 1.0) * scale).round() as i32;
        writer.write_sample(q).expect("write wav sample");
    }
    writer.finalize().expect("finalize wav");

    let rms = (sum_sq / pcm.len().max(1) as f64).sqrt();
    let peak_db = 20.0 * (peak.max(1e-9) as f64).log10();
    let rms_db = 20.0 * rms.max(1e-9).log10();
    let dur_s = (pcm.len() / 2) as f64 / SR as f64;

    let status = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-i"])
        .arg(&wav_path)
        .args(["-codec:a", "libmp3lame", "-b:a", "192k"])
        .arg(&mp3_path)
        .status()
        .expect("run ffmpeg");
    assert!(status.success(), "ffmpeg failed on {name}");
    let _ = fs::remove_file(&wav_path);
    println!("{name:30}  {dur_s:5.1} s  peak {peak_db:+6.2} dBFS  rms {rms_db:+6.2} dBFS");
}

fn main() {
    let out_dir = PathBuf::from("C:/Users/skibi/mydaw-resonator-out/mp3");
    fs::create_dir_all(&out_dir).expect("create mp3 output dir");

    println!("Rendering {} Resonator presets + 3 control showcases to {}", PRESETS.len(), out_dir.display());
    for p in PRESETS {
        let (bpm, beats, tail, notes) = phrase_for(p.name);
        let proj = build_project(bpm, beats, notes, p.to_state(), vec![]);
        let eng = Engine::new(proj, Arc::new(NoPlugins));
        let pcm = eng.render(0.0, beats, tail, SR).expect("render preset");
        write_wav_and_mp3(&out_dir, &slug(p.name), &pcm);
    }

    // Showcase 1: Material sweep 0% -> 100% (String -> Wood -> Glass -> Metal -> Membrane)
    {
        let mut notes = Vec::new();
        let arp = [57u8, 60, 64, 67, 69, 67, 64, 60];
        for rep in 0..8 {
            for (i, &k) in arp.iter().enumerate() {
                notes.push(n((rep * 8 + i) as f32 * 1.5, 2.0, k, 0.85));
            }
        }
        let st = ResonatorState {
            exciter: 1, // Pluck
            hardness: 55.0,
            brightness: 64.0,
            decay: 1.8,
            position: 35.0,
            space: 26.0,
            ..Default::default()
        };
        let autos = vec![(
            AutoTarget::Resonator { chan_id: CH, param: "material".into() },
            vec![AutoPoint::at(0.0, 0.0), AutoPoint::at(24.0, 1.0)],
        )];
        let proj = build_project(128.0, 24.0, notes, st, autos);
        let eng = Engine::new(proj, Arc::new(NoPlugins));
        let pcm = eng.render(0.0, 24.0, 2.5, SR).expect("render material sweep");
        write_wav_and_mp3(&out_dir, "showcase_material_sweep", &pcm);
    }

    // Showcase 2: Position sweep 0% -> 100% (center hollow -> edge bright)
    {
        let mut notes = Vec::new();
        for i in 0..16 {
            let root = if i % 4 == 0 {
                52
            } else if i % 4 == 2 {
                55
            } else {
                57
            };
            chord(&mut notes, i as f32 * 4.0, 3.2, &[root, root + 7, root + 12], 0.84, 0.15);
        }
        let st = ResonatorState {
            exciter: 1,     // Pluck
            material: 10.0, // String/Wood
            hardness: 62.0,
            brightness: 72.0,
            decay: 1.6,
            position: 0.0,
            space: 20.0,
            ..Default::default()
        };
        let autos = vec![(
            AutoTarget::Resonator { chan_id: CH, param: "position".into() },
            vec![AutoPoint::at(0.0, 0.0), AutoPoint::at(16.0, 1.0)],
        )];
        let proj = build_project(116.0, 16.0, notes, st, autos);
        let eng = Engine::new(proj, Arc::new(NoPlugins));
        let pcm = eng.render(0.0, 16.0, 2.5, SR).expect("render position sweep");
        write_wav_and_mp3(&out_dir, "showcase_position_sweep", &pcm);
    }

    // Showcase 3: Exciter switch Strike -> Pluck -> Bow -> Dust on the same melody
    {
        let mut notes = Vec::new();
        let mel: &[(f32, f32, u8, f32)] =
            &[(0.0, 4.0, 60, 0.85), (4.0, 4.0, 64, 0.82), (8.0, 4.0, 67, 0.88), (12.0, 4.0, 71, 0.85), (16.0, 6.0, 69, 0.86)];
        for seg in 0..4 {
            let off = seg as f32 * 24.0;
            for &(s, l, k, vel) in mel {
                notes.push(n(off + s, l, k, vel));
            }
        }
        let st = ResonatorState {
            exciter: 0,
            material: 42.0, // Wood-Glass
            hardness: 55.0,
            sustain: 45.0,
            brightness: 64.0,
            decay: 2.2,
            space: 32.0,
            ..Default::default()
        };
        let mut p1 = AutoPoint::at(6.0, 1.0 / 3.0);
        p1.shape = CurveShape::Hold;
        let mut p2 = AutoPoint::at(12.0, 2.0 / 3.0);
        p2.shape = CurveShape::Hold;
        let mut p3 = AutoPoint::at(18.0, 1.0);
        p3.shape = CurveShape::Hold;
        let autos = vec![(AutoTarget::Resonator { chan_id: CH, param: "exciter".into() }, vec![AutoPoint::at(0.0, 0.0), p1, p2, p3])];
        let proj = build_project(120.0, 24.0, notes, st, autos);
        let eng = Engine::new(proj, Arc::new(NoPlugins));
        let pcm = eng.render(0.0, 24.0, 3.0, SR).expect("render exciter switch");
        write_wav_and_mp3(&out_dir, "showcase_exciter_switch", &pcm);
    }

    println!("All renders complete!");
}
