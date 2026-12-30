//! The projects the program ships with: the empty project it starts on (eight tracks, the
//! starter kit in the Channel Rack), the Night Tram and OBSIDIAN 2093 demos, and
//! the small fixed song tests and benchmarks build on (`sketch_project`).
//!
//! The demo is a project made in the program itself and kept as `night_tram.json`. To change
//! it, edit it in StinStudio, save it, and run `python scripts/update-demo.py <file.synkopa>`.

use crate::catalog::{load_preset, new_fx};
use crate::model::*;

const TC: [&str; 10] = ["#e0a3da", "#f3a8d0", "#ffd3e6", "#ffc2de", "#d7b8f0", "#c4a9ee", "#eba9cf", "#b9a0ea", "#ff8fc4", "#cfc4cc"];
const COLORS: [usize; 8] = [0, 6, 5, 3, 4, 8, 9, 9];

fn base(names: &[&str], ins_names: &[&str]) -> Project {
    let mut p = Project {
        version: PROJECT_VERSION,
        bpm: 128.0,
        tempo_points: vec![],
        sig_points: vec![],
        cc_maps: vec![],
        tracks: vec![],
        inserts: vec![Insert {
            id: 0,
            name: "Master".into(),
            color: "#eee8ec".into(),
            vol: VOL_UNITY,
            pan: 0.0,
            width: 1.0,
            muted: false,
            solo: false,
            fx: vec![],
            sends: vec![],
            master: true,
            eq: Default::default(),
        }],
        patterns: vec![],
        sources: vec![],
        clips: vec![],
        loop_range: None,
        automations: vec![],
        comps: vec![],
        channels: vec![],
        notebook: Notebook::default(),
        markers: vec![],
        key: None,
        scale: 1,
        mask_ignore: vec![],
        meta: ProjectMeta::default(),
        stin: StinProject::default(),
        next_id: 1000,
    };
    for (i, name) in ins_names.iter().enumerate() {
        p.inserts.push(Insert {
            id: i as Id + 1,
            name: (*name).into(),
            color: TC[COLORS[i]].into(),
            vol: VOL_UNITY,
            pan: 0.0,
            width: 1.0,
            muted: false,
            solo: false,
            fx: vec![],
            sends: vec![],
            master: true,
            eq: Default::default(),
        });
    }
    for (i, name) in names.iter().enumerate() {
        p.tracks.push(Track {
            id: i as Id + 1,
            name: (*name).into(),
            color: TC[COLORS[i]].into(),
            muted: false,
            solo: false,
            arm: false,
            vol: VOL_UNITY,
            h: 56.0,
            insert: i as Id + 1,
            icon: None,
            grouped: false,
            collapsed: false,
            consolidated: None,
            instrument: None,
            input: None,
        });
    }
    let limiter = new_fx(900, FxKind::Limit, p.bpm);
    p.inserts[0].fx.push(limiter);
    p
}

/// The empty project with track n sent to insert n (a multitrack session): what tests and
/// benchmarks that put effects on single tracks build on.
pub fn routed_project() -> Project {
    let mut p = base(
        &["Track 1", "Track 2", "Track 3", "Track 4", "Track 5", "Track 6", "Track 7", "Track 8"],
        &["Insert 1", "Insert 2", "Insert 3", "Insert 4", "Insert 5", "Insert 6", "Insert 7", "Insert 8"],
    );
    p.add_starter_kit();
    // one empty pattern, as in FL Studio: the Channel Rack and the Piano roll have something to edit
    p.patterns.push(Pattern {
        id: 1,
        name: "Pattern 1".into(),
        color: TC[0].into(),
        len: 4.0,
        min_len: 4.0,
        bar: 4.0,
        notes: vec![],
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    });
    p
}

/// Playlist tracks a new project has.
pub const EMPTY_TRACKS: usize = 30;

/// What the program starts with. Playlist tracks are plain lanes, as in FL Studio: none is tied
/// to a mixer insert (they play into the master); routing belongs to the channels, and a track
/// is sent to an insert by hand. As in FL Studio's default template, the starter kit's Kick,
/// Clap, Hat and Snare play into inserts 1-4, named after them, so a fader or an effect there
/// acts on the drum at once.
pub fn empty_project() -> Project {
    let mut p = routed_project();
    // A fresh song must not change the producer's dynamics without asking.
    // The routed/sketch fixtures and bundled demos keep their intentional mastering,
    // but the new-song template starts dry. Post-fader clip metering still warns.
    p.inserts[0].fx.clear();
    for t in &mut p.tracks {
        t.insert = 0;
    }
    // room to arrange from the start (FL Studio opens with many empty tracks): the first eight
    // keep their colours, the rest are plain lanes like a track added later
    for i in p.tracks.len()..EMPTY_TRACKS {
        p.tracks.push(Track {
            id: i as Id + 1,
            name: format!("Track {}", i + 1),
            color: "#cfc4cc".into(),
            muted: false,
            solo: false,
            arm: false,
            vol: VOL_UNITY,
            h: 56.0,
            insert: 0,
            icon: None,
            grouped: false,
            collapsed: false,
            consolidated: None,
            instrument: None,
            input: None,
        });
    }
    let kit: Vec<(Id, String)> = p.channels.iter().take(STARTER_KIT.len()).map(|c| (c.id, c.name.clone())).collect();
    for (i, (ch, name)) in kit.into_iter().enumerate() {
        let ins = i as Id + 1;
        if let Some(c) = p.channels.iter_mut().find(|c| c.id == ch) {
            c.insert = Some(ins);
        }
        if let Some(m) = p.inserts.iter_mut().find(|m| m.id == ins) {
            m.name = name;
        }
    }
    p
}

/// What a new song opens with: the empty project, its first tracks playing the starter kit, so a
/// click on the timeline places a hit at once.
pub fn starter_project() -> Project {
    let mut p = empty_project();
    let kit: Vec<(Id, String, String, Option<Id>)> =
        p.channels.iter().take(STARTER_KIT.len()).map(|c| (c.id, c.name.clone(), c.color.clone(), c.insert)).collect();
    for (t, (id, name, color, insert)) in p.tracks.iter_mut().zip(kit) {
        (t.instrument, t.name, t.color, t.insert) = (Some(id), name, color, insert.unwrap_or(0));
    }
    p
}

/// A sketch of a song: three short patterns (beat, hats, bass line) on the starter kit plus
/// a gated 808 bass, with a vocal chain and a drum-bus compressor. Small and fixed: tests,
/// benchmarks and examples build on it.
pub fn sketch_project() -> Project {
    let mut p = base(
        &["Drums", "Hats", "Bass", "Pad", "Perc", "Vocal", "Track 7", "Track 8"],
        &["Drums", "Hats", "Bass", "Pad", "Perc", "Vocal", "Insert 7", "Insert 8"],
    );
    p.tracks[5].arm = true;
    let [kick, clap, hat, _snare] = p.add_starter_kit();
    let bass = p.factory_channel("bass-808.flac").expect("a standard-library file");
    for c in p.channels.iter_mut().filter(|c| c.id == bass) {
        c.name = "Bass".into();
        if let ChannelSrc::Sample { sampler, .. } = &mut c.src {
            sampler.env = true;
        }
    }
    let n = |c: Id, step: f32, len: f32, key: Option<u8>| Note::new(c, step, len, key);
    p.patterns = vec![
        Pattern {
            id: 1,
            name: "Beat".into(),
            color: "#e0a3da".into(),
            len: 4.0,
            min_len: 4.0,
            bar: 4.0,
            notes: [(0., kick), (4., kick), (8., kick), (12., kick), (10., kick), (4., clap), (12., clap)]
                .iter()
                .map(|&(s, i)| Note::trigger(i, s, None))
                .collect(),
            swing: 0.0,
            channel_loops: std::collections::BTreeMap::new(),
            channel_rates: std::collections::BTreeMap::new(),
            channel_loop_modes: std::collections::BTreeMap::new(),
            cc: Vec::new(),
            feel: Default::default(),
        },
        Pattern {
            id: 2,
            name: "Hats".into(),
            color: "#eba9cf".into(),
            len: 4.0,
            min_len: 4.0,
            bar: 4.0,
            notes: [2., 6., 10., 14., 15., 7.].iter().map(|&s| Note::trigger(hat, s, None)).collect(),
            swing: 0.0,
            channel_loops: std::collections::BTreeMap::new(),
            channel_rates: std::collections::BTreeMap::new(),
            channel_loop_modes: std::collections::BTreeMap::new(),
            cc: Vec::new(),
            feel: Default::default(),
        },
        Pattern {
            id: 3,
            name: "Bass".into(),
            color: "#c4a9ee".into(),
            len: 8.0,
            min_len: 4.0,
            bar: 4.0,
            notes: [
                (0., 3., 33),
                (4., 2., 33),
                (6., 2., 40),
                (8., 4., 36),
                (14., 2., 38),
                (16., 3., 29),
                (20., 2., 29),
                (22., 2., 36),
                (24., 6., 31),
                (30., 2., 34),
            ]
            .iter()
            .map(|&(s, l, k)| n(bass, s, l, Some(k)))
            .collect(),
            swing: 0.0,
            channel_loops: std::collections::BTreeMap::new(),
            channel_rates: std::collections::BTreeMap::new(),
            channel_loop_modes: std::collections::BTreeMap::new(),
            cc: Vec::new(),
            feel: Default::default(),
        },
    ];
    let clip = |id, track, start, len, pat| Clip {
        id,
        track,
        start,
        len,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: pat,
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
        stretch_amount: crate::model::STRETCH_AMOUNT,
        follow_tempo: false,
        pitch: 0.0,
        insert: None,
        root: crate::model::CLIP_ROOT,
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        group: None,
    };
    p.clips = vec![clip(1, 0, 0.0, 16.0, 1), clip(2, 0, 16.0, 16.0, 1), clip(3, 1, 8.0, 24.0, 2), clip(4, 2, 0.0, 32.0, 3)];
    // Vocal chain: EQ (custom) → comp → reverb, drum bus comp.
    let mut eq = new_fx(902, FxKind::Eq, p.bpm);
    load_preset(&mut eq, 1, p.bpm);
    p.inserts[6].fx = vec![eq, new_fx(903, FxKind::Comp, p.bpm), new_fx(904, FxKind::Reverb, p.bpm)];
    let mut comp = new_fx(905, FxKind::Comp, p.bpm);
    load_preset(&mut comp, 2, p.bpm);
    p.inserts[1].fx = vec![comp];
    p
}

pub const DEMO_BPM: f64 = 91.0;

/// Night Tram, the default demo: 24 bars of guitar and rock drums in E minor.
pub fn demo_project() -> Project {
    load_demo(include_str!("night_tram.json"))
}

/// OBSIDIAN 2093, the original 40-bar trap arrangement in D# minor.
pub fn obsidian_project() -> Project {
    load_demo(include_str!("obsidian.json"))
}

fn load_demo(data: &str) -> Project {
    let file = serde_json::from_str(data).expect("bundled demo is JSON");
    let mut p = Project::from_json(file).expect("bundled demo is a valid project");
    p.migrate();
    p
}
