//! The suite audit: every control of every suite effect, in every mode, moved to its ends,
//! must change what comes out. A control that changes nothing in any mode is reported.

use super::studio;
use super::testkit::*;
use crate::model::{Fx, FxKind, Project};

const KINDS: [FxKind; 10] = [
    FxKind::Forge,
    FxKind::Expanse,
    FxKind::Lens,
    FxKind::Contour,
    FxKind::Grip,
    FxKind::Carve,
    FxKind::Crest,
    FxKind::Gyre,
    FxKind::Lyric,
    FxKind::Grove,
];

fn fx(kind: FxKind, params: &[(&'static str, f64)]) -> Fx {
    let mut v = serde_json::json!({ "id": 1, "type": kind, "bypass": false, "params": {} });
    for (k, x) in params {
        v["params"][*k] = serde_json::json!(x);
    }
    serde_json::from_value(v).unwrap()
}

fn render(kind: FxKind, params: &[(&'static str, f64)], p: &Project) -> (Vec<f32>, Vec<f32>) {
    let n = SR as usize;
    let l = beat_loop(SR, n);
    let mut r = l.clone();
    for (i, x) in r.iter_mut().enumerate() {
        *x = *x * 0.8 + 0.2 * (std::f32::consts::TAU * 330.0 * i as f32 / SR).sin() * 0.3;
    }
    let mut pr = studio::create_in(&fx(kind, params), p, SR, 512, true).expect("a suite effect");
    render_fx(pr.as_mut(), &l, &r, 512, SR)
}

#[test]
#[ignore = "the audit: run with --ignored --nocapture to list dead controls"]
fn every_suite_control_changes_the_sound() {
    let p = Project::empty();
    let mut report = String::new();
    for kind in KINDS {
        let t = studio::table(kind).unwrap();
        let mode_row = t.iter().position(|d| d.id == "mode");
        let modes: Vec<f64> = match mode_row {
            Some(m) => (t[m].min as i64..=t[m].max as i64).map(|x| x as f64).collect(),
            None => vec![0.0],
        };
        let mut alive = vec![false; t.len()];
        for &m in &modes {
            let base: Vec<(&'static str, f64)> = mode_row.map(|r| vec![(t[r].id, m)]).unwrap_or_default();
            let (bl, br) = render(kind, &base, &p);
            let scale = peak(&bl).max(peak(&br)).max(1e-6);
            for (i, d) in t.iter().enumerate() {
                if alive[i] || Some(i) == mode_row {
                    continue;
                }
                let ends: Vec<f64> = match d.options {
                    Some(o) => (0..o.len()).map(|x| x as f64).filter(|&x| x != d.def).collect(),
                    None => [d.min, d.max].into_iter().filter(|&x| x != d.def).collect(),
                };
                for x in ends {
                    let mut ps = base.clone();
                    ps.push((d.id, x));
                    let (l, r) = render(kind, &ps, &p);
                    if max_diff(&l, &bl).max(max_diff(&r, &br)) / scale > 1e-4 {
                        alive[i] = true;
                        break;
                    }
                }
            }
        }
        let dead: Vec<&str> = t.iter().enumerate().filter(|&(i, _)| !alive[i] && Some(i) != mode_row).map(|(_, d)| d.id).collect();
        let line = format!("{kind:?} ({} rows, {} modes): dead {:?}\n", t.len(), modes.len(), dead);
        print!("{line}");
        report += &line;
    }
    println!("{report}");
}

/// A row that switches a section on or adds bands/voices: set high in the second pass, so the
/// controls it gates can be heard.
fn enabler(id: &str) -> bool {
    id == "on" || id.ends_with(".on") || id.ends_with("_on") || id.ends_with("bands") || id.ends_with("count") || id.ends_with("voices")
}

#[test]
#[ignore = "the audit's second pass: AUDIT_DEAD names the first pass's output file"]
fn dead_controls_with_their_sections_on() {
    let Ok(path) = std::env::var("AUDIT_DEAD") else { return };
    let text = std::fs::read_to_string(path).unwrap();
    let p = Project::empty();
    for kind in KINDS {
        let name = format!("{kind:?} (");
        let Some(line) = text.lines().find(|l| l.starts_with(&name)) else { continue };
        let dead: Vec<String> = line
            .split("dead [")
            .nth(1)
            .unwrap_or("")
            .trim_end_matches(']')
            .split(", ")
            .map(|s| s.trim_matches('"').to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let t = studio::table(kind).unwrap();
        let mode_row = t.iter().position(|d| d.id == "mode");
        let modes: Vec<f64> = match mode_row {
            Some(m) => (t[m].min as i64..=t[m].max as i64).map(|x| x as f64).collect(),
            None => vec![0.0],
        };
        let mut alive: Vec<bool> = vec![false; dead.len()];
        for &m in &modes {
            let mut base: Vec<(&'static str, f64)> = mode_row.map(|r| vec![(t[r].id, m)]).unwrap_or_default();
            for d in t.iter().filter(|d| enabler(d.id)) {
                base.push((d.id, d.options.map_or(d.max, |o| (o.len() - 1) as f64)));
            }
            let (bl, br) = render(kind, &base, &p);
            let scale = peak(&bl).max(peak(&br)).max(1e-6);
            for (j, id) in dead.iter().enumerate() {
                if alive[j] {
                    continue;
                }
                let Some(d) = t.iter().find(|d| d.id == id) else { continue };
                let ends: Vec<f64> = match d.options {
                    Some(o) => (0..o.len()).map(|x| x as f64).collect(),
                    None => vec![d.min, d.max, d.def],
                };
                for x in ends {
                    let mut ps: Vec<_> = base.iter().copied().filter(|(k, _)| *k != d.id).collect();
                    ps.push((d.id, x));
                    let (l, r) = render(kind, &ps, &p);
                    if max_diff(&l, &bl).max(max_diff(&r, &br)) / scale > 1e-4 {
                        alive[j] = true;
                        break;
                    }
                }
            }
        }
        let still: Vec<&String> = dead.iter().zip(&alive).filter(|(_, a)| !**a).map(|(d, _)| d).collect();
        println!(
            "{kind:?}: {} of {} dead come alive with their sections on; still dead {:?}",
            alive.iter().filter(|a| **a).count(),
            dead.len(),
            still
        );
    }
}

/// The section a row belongs to: its id up to the last dot (`drive.b2` for `drive.b2.fb`).
fn section(id: &str) -> &str {
    id.rfind('.').map_or("", |i| &id[..i])
}

#[test]
#[ignore = "the audit's third pass: AUDIT_STILL names the second pass's output file"]
fn still_dead_controls_with_their_whole_section_up() {
    let Ok(path) = std::env::var("AUDIT_STILL") else { return };
    let text = std::fs::read_to_string(path).unwrap();
    let p = Project::empty();
    for kind in KINDS {
        let name = format!("{kind:?}: ");
        let Some(line) = text.lines().find(|l| l.starts_with(&name)) else { continue };
        let dead: Vec<String> = line
            .split("still dead [")
            .nth(1)
            .unwrap_or("")
            .trim_end_matches(']')
            .split(", ")
            .map(|s| s.trim_matches('"').to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let t = studio::table(kind).unwrap();
        let mode_row = t.iter().position(|d| d.id == "mode");
        let modes: Vec<f64> = match mode_row {
            Some(m) => (t[m].min as i64..=t[m].max as i64).map(|x| x as f64).collect(),
            None => vec![0.0],
        };
        let mut alive: Vec<bool> = vec![false; dead.len()];
        for &m in &modes {
            let mut sections: Vec<&str> = dead.iter().map(|d| section(d)).collect();
            sections.sort();
            sections.dedup();
            for sec in sections {
                // every enabler on, and every row of this section (and its parent) up high
                let parent = section(sec);
                let mut base: Vec<(&'static str, f64)> = mode_row.map(|r| vec![(t[r].id, m)]).unwrap_or_default();
                for d in t.iter().filter(|d| Some(d.id) != mode_row.map(|r| t[r].id)) {
                    let s = section(d.id);
                    if enabler(d.id) || s == sec || (!parent.is_empty() && s == parent) {
                        let hi = d.options.map_or(d.def + 0.75 * (d.max - d.def), |o| (o.len() - 1) as f64);
                        base.push((d.id, hi));
                    }
                }
                let (bl, br) = render(kind, &base, &p);
                let scale = peak(&bl).max(peak(&br)).max(1e-6);
                for (j, id) in dead.iter().enumerate() {
                    if alive[j] || section(id) != sec {
                        continue;
                    }
                    let Some(d) = t.iter().find(|d| d.id == id) else { continue };
                    let ends: Vec<f64> = match d.options {
                        Some(o) => (0..o.len()).map(|x| x as f64).collect(),
                        None => vec![d.min, d.max],
                    };
                    for x in ends {
                        let mut ps: Vec<_> = base.iter().copied().filter(|(k, _)| *k != d.id).collect();
                        ps.push((d.id, x));
                        let (l, r) = render(kind, &ps, &p);
                        if max_diff(&l, &bl).max(max_diff(&r, &br)) / scale > 1e-4 {
                            alive[j] = true;
                            break;
                        }
                    }
                }
            }
        }
        let still: Vec<&String> = dead.iter().zip(&alive).filter(|(_, a)| !**a).map(|(d, _)| d).collect();
        println!(
            "{kind:?}: {} of {} come alive with their section up; still quiet {:?}",
            alive.iter().filter(|a| **a).count(),
            dead.len(),
            still
        );
    }
}
