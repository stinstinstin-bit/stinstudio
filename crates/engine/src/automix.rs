//! Auto mix (the mix assistant's one button, `auto_mix` in the app): from one offline listen
//! (`Engine::mix_scan`: what collides and how loud each insert is while it sounds), the ops
//! that fix every collision as the assistant's own fix does (the bass ducks under the kick),
//! clear the low end off everything but the kick and the bass (the track's strip EQ high-pass,
//! raised, never lowered) and set the faders to a house balance against the kick. A vocal is
//! never the one to give way (`masking` sees to it, live too), and has a level of its own. No new
//! effect kind: the assistant's keyed EQ, the strip EQ and the fader.

use serde_json::{json, Value};

use crate::masking::{fix_fx, keyed_from, Collision};
use crate::{Op, Project};

/// What a mixer track plays, read from its name (the Channel Rack and Styles name them so).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Kick,
    Bass,
    Snare,
    Top,
    Chords,
    Lead,
    Vocal,
    Fx,
    Other,
}

pub fn role_of(name: &str) -> Role {
    let n = name.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| n.contains(x));
    // first: a "Lead Vocal" or "Vox Chop" is a voice (a vocoder is usually played by a synth)
    if has(&["vocal", "vox", "voc", "wokal", "вокал", "ad-lib", "adlib"]) && !has(&["vocod"]) {
        Role::Vocal
    } else if has(&["kick", "bd"]) && !has(&["bus"]) {
        Role::Kick
    } else if has(&["bass", "808", "sub", "reese", "wob"]) {
        Role::Bass
    } else if has(&["snare", "clap", "rim"]) {
        Role::Snare
    } else if has(&["hat", "hh", "shaker", "perc", "top", "ride", "cymbal", "crash", "conga", "bongo", "tamb"]) {
        Role::Top
    } else if has(&["pad", "chord", "key", "piano", "organ", "stab", "rhodes"]) {
        Role::Chords
    } else if has(&["lead", "pluck", "arp", "synth", "melody"]) {
        Role::Lead
    } else if has(&["fx", "riser", "sweep", "impact", "noise", "uplifter", "downlifter"]) {
        Role::Fx
    } else {
        Role::Other
    }
}

/// [`role_of`] insert `m`, and where its name says nothing, a vocal when a voice was recorded on a
/// track that plays into it (a take from the microphone names its track, `take_kind`).
pub fn role_in(p: &Project, m: &crate::model::Insert) -> Role {
    match role_of(&m.name) {
        Role::Other if p.tracks.iter().any(|t| t.insert == m.id && role_of(&t.name) == Role::Vocal) => Role::Vocal,
        r => r,
    }
}

impl Role {
    /// Loudness while it sounds, dB against the kick: a house balance (kick and bass on top,
    /// the snare just under, the tops well back).
    fn target_db(self) -> f32 {
        match self {
            Role::Kick => 0.0,
            // on top of everything but the kick: the words have to come through
            Role::Vocal => -2.0,
            Role::Bass => -3.0,
            Role::Snare => -4.0,
            Role::Lead => -6.0,
            Role::Other => -8.0,
            Role::Chords => -9.0,
            Role::Top => -11.0,
            Role::Fx => -13.0,
        }
    }
    /// The high-pass that clears its low end, Hz (`None`: the kick and the bass keep theirs).
    fn low_cut(self) -> Option<f32> {
        match self {
            Role::Kick | Role::Bass => None,
            Role::Top => Some(250.0),
            Role::Fx => Some(150.0),
            _ => Some(100.0),
        }
    }
}

/// The largest fader move auto mix makes, dB either way.
const MAX_MOVE_DB: f32 = 9.0;

/// The ops auto mix makes from one listen: `collisions` fixed, low ends cut, faders levelled
/// (`levels`: each insert's loudness while it sounds). Pure, so the musical choices are tested.
pub fn auto_mix_ops(p: &Project, collisions: &[Collision], levels: &[(u64, f32)]) -> (Vec<Op>, Value) {
    use crate::model::fader_gain;
    let mut ops = Vec::new();
    let mut fixed = Vec::new();
    let mut next = p.next_id;
    let mut done: Vec<(u64, u64)> = Vec::new();
    for c in collisions {
        let (Some(m), Some(k)) = (p.insert(c.masker), p.insert(c.protect)) else { continue };
        if keyed_from(m, c.protect) || keyed_from(k, c.masker) || done.contains(&(c.masker, c.protect)) {
            continue;
        }
        done.push((c.masker, c.protect));
        let fx = fix_fx(next, c);
        next += 1;
        ops.push(Op::PutFx { insert_id: c.masker, fx, index: None });
        fixed.push(json!({ "masker": m.name, "protect": k.name }));
    }
    // a bus (an insert others send into) is levelled through what feeds it, not itself
    let bus = |id: u64| p.inserts.iter().any(|m| m.id != id && m.sends.iter().any(|s| s.to == id));
    let level = |id: u64| levels.iter().find(|(i, _)| *i == id).map(|(_, l)| *l);
    let reference = p
        .inserts
        .iter()
        .filter(|m| m.id != 0 && !bus(m.id))
        .filter_map(|m| level(m.id).map(|l| (role_in(p, m), l)))
        .find(|(r, _)| *r == Role::Kick)
        .or_else(|| {
            p.inserts
                .iter()
                .filter(|m| m.id != 0 && !bus(m.id))
                .filter_map(|m| level(m.id).map(|l| (role_in(p, m), l)))
                .max_by(|a, b| a.1.total_cmp(&b.1))
        });
    let mut moved = Vec::new();
    let mut cut = Vec::new();
    for m in p.inserts.iter().filter(|m| m.id != 0 && !bus(m.id)) {
        let role = role_in(p, m);
        let mut n = m.clone();
        if let (Some((rr, rl)), Some(l)) = (reference, level(m.id)) {
            let want = (role.target_db() - rr.target_db()) - (l - rl);
            let want = want.clamp(-MAX_MOVE_DB, MAX_MOVE_DB);
            if want.abs() >= 0.5 {
                // the fader law is 2·t³: a gain of g dB moves t by 10^(g/60)
                let t = (m.vol * 10f32.powf(want / 60.0)).clamp(0.0, 1.0);
                let got = 20.0 * (fader_gain(t) / fader_gain(m.vol).max(1e-9)).log10();
                n.vol = t;
                moved.push(json!({ "name": m.name, "db": (got * 10.0).round() / 10.0 }));
            }
        }
        if let Some(hz) = role.low_cut() {
            // a strip EQ switched off was switched off on purpose: left alone
            if n.eq.on && n.eq.hp < hz {
                n.eq.hp = hz;
                cut.push(json!({ "name": m.name, "hz": hz }));
            }
        }
        if n != *m {
            ops.push(Op::PutInsert { insert: n });
        }
    }
    (ops, json!({ "fixed": fixed, "levelled": moved, "lowCut": cut }))
}

/// Conservative, style-independent cleanup. Only persistent measured overlap gets a shallow
/// dynamic bell, with no static EQ, balance, master or arrangement changes. One move per masker
/// and no stacked sidechains or feedback paths. A quiet, unique or intentionally layered mix
/// is left alone; the user can still review and edit deeper corrections individually.
pub fn preserve_mix_ops(p: &Project, collisions: &[Collision], levels: &[(u64, f32)]) -> (Vec<Op>, Value) {
    let mut candidates: Vec<_> = collisions
        .iter()
        .filter(|c| {
            c.overlap.is_finite()
                && (0.65..=1.0).contains(&c.overlap)
                && (-48.0..=24.0).contains(&c.key_db)
                && c.lo.is_finite()
                && c.hi.is_finite()
                && c.lo >= 20.0
                && c.hi > c.lo
                && c.hi <= 24000.0
        })
        .collect();
    candidates.sort_by(|a, b| b.overlap.total_cmp(&a.overlap).then(a.masker.cmp(&b.masker)).then(a.protect.cmp(&b.protect)));
    let mut shadow = p.clone();
    let level = |id| levels.iter().any(|(i, l)| *i == id && l.is_finite() && *l > -55.0);
    let mut fixed = Vec::new();
    let mut ops = Vec::new();
    let mut touched = std::collections::HashSet::new();
    for c in candidates {
        let (Some(m), Some(k)) = (shadow.insert(c.masker), shadow.insert(c.protect)) else { continue };
        if c.masker == 0
            || c.protect == 0
            || c.masker == c.protect
            || touched.contains(&c.masker)
            || m.muted
            || k.muted
            || !level(m.id)
            || !level(k.id)
            || role_in(p, m) == Role::Vocal
            || p.inserts.iter().any(|o| o.id != m.id && o.sends.iter().any(|s| s.to == m.id))
            || m.all_fx().any(|f| f.key.is_some())
            || keyed_from(k, m.id)
            || p.mask_ignore.iter().any(|q| *q == [m.id, k.id] || *q == [k.id, m.id])
            || crate::routing::depends(&shadow, m.id, k.id)
            || crate::routing::reaches(&shadow, k.id, m.id)
        {
            continue;
        }
        let depth = 2.0 + f64::from((c.overlap - 0.65) / 0.35).clamp(0.0, 1.0);
        let mut fx = fix_fx(shadow.next_id, c);
        if let Some(d) = fx.bands.as_mut().and_then(|b| b.first_mut()).and_then(|b| b.dynamic.as_mut()) {
            d.range = -depth;
            // Duck on meaningful key activity, not low-level sustain or room noise.
            d.thr = (f64::from(c.key_db) - 9.0).clamp(-80.0, -3.0);
        }
        let report = json!({"masker":m.name, "protect":k.name, "lo":c.lo,"hi":c.hi,"overlap":c.overlap,"maxDb":depth});
        let op = Op::PutFx { insert_id: c.masker, fx, index: None };
        // Validate each proposed edge on the already-planned graph, not merely the original.
        if crate::ops::apply(&mut shadow, &op).is_ok() {
            touched.insert(c.masker);
            fixed.push(report);
            ops.push(op);
        }
    }
    (ops, json!({"fixed":fixed,"levelled":[],"lowCut":[],"mode":"preserve"}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Engine;

    #[test]
    fn preserve_mix_only_proposes_strong_measured_conflicts_and_keeps_musical_intent() {
        let mut p = Project::empty();
        p.inserts[1].name = "Pad".into();
        p.inserts[2].name = "Lead Vocal".into();
        p.inserts[3].name = "Piano".into();
        let c = Collision { masker: 1, protect: 2, lo: 280.0, hi: 440.0, center: 350.0, overlap: 0.9, key_db: -18.0 };
        let stronger = Collision { protect: 3, overlap: 0.95, ..c.clone() };
        let weak = Collision { masker: 3, protect: 2, overlap: 0.3, ..c.clone() };
        let vocal = Collision { masker: 2, protect: 1, ..c.clone() };
        let quiet = Collision { masker: 3, protect: 2, key_db: -58.0, ..c.clone() };
        let levels = [(1, -22.0), (2, -23.0), (3, -24.0)];
        let (ops, report) = preserve_mix_ops(&p, &[weak, vocal, quiet, c.clone(), stronger.clone()], &levels);
        assert_eq!(ops.len(), 1);
        assert_eq!(report["fixed"].as_array().unwrap().len(), 1);
        let Op::PutFx { insert_id, fx, .. } = &ops[0] else { panic!("only a dynamic EQ is allowed") };
        assert_eq!((*insert_id, fx.key), (1, Some(3)));
        let b = &fx.bands.as_ref().unwrap()[0];
        assert_eq!(b.g, 0.0);
        assert!((-3.0..=-2.0).contains(&b.dynamic.as_ref().unwrap().range));
        let original = p.clone();
        let e = Engine::new(p.clone(), std::sync::Arc::new(crate::NoPlugins));
        e.apply_labeled(&ops, false, None, Some("Preserve mix")).unwrap();
        let mut after = e.project();
        // Remove just the added effect and ID allocation; everything audible/arranged stays identical.
        after.inserts[1].fx.pop();
        after.next_id = original.next_id;
        assert_eq!(after, original);
        assert!(preserve_mix_ops(&e.project(), &[stronger], &levels).0.is_empty());
        assert!(e.undo());
        assert_eq!(e.project(), original);
        p.mask_ignore.push([1, 2]);
        assert!(preserve_mix_ops(&p, std::slice::from_ref(&c), &levels).0.is_empty());
        p.mask_ignore.clear();
        assert!(preserve_mix_ops(&p, &[c], &[(1, -22.0)]).0.is_empty());
    }

    #[test]
    fn auto_mix_ducks_the_bass_clears_low_ends_and_balances_against_the_kick() {
        let e = Engine::new(crate::demo::obsidian_project(), std::sync::Arc::new(crate::NoPlugins));
        let p = e.project();
        let id = |n: &str| p.inserts.iter().find(|m| m.name == n).unwrap().id;
        let (kick, b808) = (id("Kick"), id("808"));
        let c = Collision { masker: b808, protect: kick, lo: 44.5, hi: 56.1, center: 50.0, overlap: 0.6, key_db: -12.7 };
        // the 808 as loud as the kick: it comes down 3 dB; the kick stays where it is
        let (ops, rep) = auto_mix_ops(&p, &[c.clone(), c.clone()], &[(kick, -10.0), (b808, -10.0)]);
        assert_eq!(rep["fixed"].as_array().unwrap().len(), 1, "one fix per pair");
        let put = |want: u64| {
            ops.iter().find_map(|o| match o {
                Op::PutInsert { insert } if insert.id == want => Some(insert.clone()),
                _ => None,
            })
        };
        let m = put(b808).expect("the 808 moves");
        let db = 20.0 * (crate::model::fader_gain(m.vol) / crate::model::fader_gain(p.insert(b808).unwrap().vol)).log10();
        assert!((db + 3.0).abs() < 0.05, "{db}");
        assert_eq!(m.eq.hp, p.insert(b808).unwrap().eq.hp, "the 808 keeps its low end");
        assert!(put(kick).is_none_or(|k| k.vol == p.insert(kick).unwrap().vol && k.eq.hp == p.insert(kick).unwrap().eq.hp));
        // everything else that is not a bus has its low end cleared
        for m in p.inserts.iter().filter(|m| m.id != 0 && ![kick, b808].contains(&m.id) && m.eq.on) {
            let bus = p.inserts.iter().any(|o| o.sends.iter().any(|s| s.to == m.id));
            if !bus && role_of(&m.name).low_cut().is_some_and(|hz| m.eq.hp < hz) {
                assert!(put(m.id).is_some_and(|n| n.eq.hp >= 100.0), "{} is cut", m.name);
            }
        }
        // one undo step; a second run fixes nothing twice
        let n = e.project().insert(b808).unwrap().fx.len();
        e.apply_labeled(&ops, false, None, Some("Auto mix")).unwrap();
        assert_eq!(e.project().insert(b808).unwrap().fx.len(), n + 1);
        let (again, rep) = auto_mix_ops(&e.project(), &[c], &[]);
        assert!(rep["fixed"].as_array().unwrap().is_empty());
        assert!(again.iter().all(|o| !matches!(o, Op::PutFx { .. })));
        assert!(e.undo());
        assert_eq!(e.project().insert(b808).unwrap().fx.len(), n);
    }

    #[test]
    fn one_listen_hears_how_loud_each_track_plays() {
        let e = Engine::new(crate::demo::obsidian_project(), std::sync::Arc::new(crate::NoPlugins));
        let p = e.project();
        let kick = p.inserts.iter().find(|m| m.name == "Kick").unwrap().id;
        let (from, to) = Engine::export_range(&p, false);
        let (_, levels) = e.mix_scan(from, to, &std::sync::atomic::AtomicBool::new(false)).unwrap();
        let l = levels.iter().find(|(id, _)| *id == kick).map(|(_, l)| *l).unwrap_or_else(|| {
            panic!("the kick sounds: {levels:?} {:?}", p.inserts.iter().map(|m| (m.id, m.name.clone())).collect::<Vec<_>>())
        });
        assert!(l > crate::masking::SOUNDING_DB && l < 6.0, "{l}");
        assert!(levels.iter().all(|(id, _)| *id != 0), "the master is not a track");
    }

    #[test]
    fn roles_come_from_the_track_names() {
        assert_eq!(role_of("Kick 909"), Role::Kick);
        assert_eq!(role_of("808"), Role::Bass);
        assert_eq!(role_of("Open Hat"), Role::Top);
        assert_eq!(role_of("Chords"), Role::Chords);
        assert_eq!(role_of("Lead Pluck"), Role::Lead);
        assert_eq!(role_of("Drum Bus"), Role::Other);
        for n in ["Lead Vocal", "Vox", "Voc Double", "Wokal 2", "Rage Ad-lib"] {
            assert_eq!(role_of(n), Role::Vocal, "{n}");
        }
        assert_ne!(role_of("Vocoder Synth"), Role::Vocal);
    }

    #[test]
    fn a_track_a_voice_was_recorded_on_makes_its_mixer_track_a_vocal() {
        let mut p = Project::routed();
        let ins = p.tracks[1].insert;
        p.inserts.iter_mut().find(|m| m.id == ins).unwrap().name = "Insert 2".into();
        let role = |p: &Project| role_in(p, p.insert(ins).unwrap());
        assert_eq!(role(&p), Role::Other);
        p.tracks[1].name = crate::take_kind::TakeRole::Vocal.track_base_name().into();
        assert_eq!(role(&p), Role::Vocal);
    }

    /// A held voice against a stuttering lead: the lead is the more transient of the two, so the
    /// steadier voice would give way. It is the lead that ducks, listening to the voice.
    #[test]
    fn a_vocal_never_ducks_for_a_lead() {
        const SR: f32 = 48000.0;
        let heard = |names: [&str; 2]| {
            let mut p = Project::routed();
            p.inserts.iter_mut().for_each(|m| m.fx.clear()); // no ducking set up yet
            p.inserts[1].name = names[0].into();
            p.inserts[2].name = names[1].into();
            let mut d = crate::masking::Detector::new(SR);
            d.configure(&p);
            let tone = |i: usize, f: f32| (std::f32::consts::TAU * f * i as f32 / SR).sin();
            let n = (8.0 * SR) as usize;
            let voice: Vec<f32> = (0..n).map(|i| 0.3 * tone(i, 2500.0)).collect();
            let lead: Vec<f32> = (0..n).map(|i| 0.7 * tone(i, 2540.0) * (-((i % 24_000) as f32) / 4_000.0).exp()).collect();
            for at in (0..n).step_by(512) {
                let to = (at + 512).min(n);
                for lane in 1..p.inserts.len() {
                    match lane {
                        1 => d.push(1, &voice[at..to]),
                        2 => d.push(2, &lead[at..to]),
                        _ => d.push(lane, &vec![0.0; to - at]),
                    }
                }
            }
            (p, d.collisions())
        };
        let (p, found) = heard(["Pad", "Pluck"]);
        assert_eq!((found[0].masker, found[0].protect), (p.inserts[1].id, p.inserts[2].id), "without a voice the steadier one ducks");
        let (p, found) = heard(["Vox", "Lead"]);
        let (vox, lead) = (p.inserts[1].id, p.inserts[2].id);
        let (ops, _) = auto_mix_ops(&p, &found, &[]);
        let eqs: Vec<_> =
            ops.iter().filter_map(|o| if let Op::PutFx { insert_id, fx, .. } = o { Some((*insert_id, fx.key)) } else { None }).collect();
        assert_eq!(eqs, [(lead, Some(vox))]);
        // the threshold is set by how loud the voice is there (0.3 = -10.5 dBFS), not the lead
        assert!((found[0].key_db + 10.5).abs() < 1.0, "{}", found[0].key_db);
    }
}
