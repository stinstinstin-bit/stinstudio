//! The case table: `(base, name, ops)` triples the runner replays through `ops::apply_all`.
//! Happy rows pin the resulting project; reject rows pin the engine's error string, which
//! the UI port must match exactly (its messages are user-visible toasts).

use serde_json::json;

use super::common::*;
use wave_engine::model::*;
use wave_engine::ops::TransformSelect;
use wave_engine::transform::TransformVerb;
use wave_engine::{tune_edit::TuneEdit, Id, Op};

pub type Case = (&'static str, &'static str, Vec<Op>);

fn tune_edit(v: serde_json::Value) -> TuneEdit {
    serde_json::from_value(v).unwrap()
}

pub fn cases() -> Vec<Case> {
    let mut c: Vec<Case> = vec![];
    let edit = |v: serde_json::Value| tune_edit(v);

    // ---- clips
    let good_audio = |id: Id| clip(id, 1, 20.0, 4.0, ClipKind::Audio, 10);
    let typed =
        |stretch_mode, stretch_amount| Clip { stretch: 1.5, stretch_mode, stretch_amount, ..clip(44, 0, 0.0, 2.0, ClipKind::Audio, 30) };
    c.push(("main", "a clip keeps its warp type", vec![Op::PutClips { clips: vec![typed(StretchMode::Beats, 0.25)] }]));
    c.push(("main", "the usual warp type is not written", vec![Op::PutClips { clips: vec![typed(StretchMode::Smooth, 0.5)] }]));
    c.push(("main", "putClips refuses a stretch amount past 1", vec![Op::PutClips { clips: vec![typed(StretchMode::Tones, 1.5)] }]));
    c.push((
        "main",
        "putClips adds a clip and replaces one",
        vec![Op::PutClips {
            clips: vec![
                clip(46, 0, 8.0, 8.0, ClipKind::Pat, 21),
                Clip { len: 6.0, gain: -6.0, ..clip(41, 1, 2.0, 4.0, ClipKind::Audio, 10) },
            ],
        }],
    ));
    c.push((
        "main",
        "putClips keeps non-default audio fields and drops defaults",
        vec![Op::PutClips {
            clips: vec![Clip { stretch: 2.0, pitch: -3.5, fade_in: 0.2, insert: Some(2), ..good_audio(44) }, good_audio(45)],
        }],
    ));
    c.push(("main", "putClips refuses an invalid range", vec![Op::PutClips { clips: vec![Clip { len: 0.0, ..good_audio(44) }] }]));
    c.push(("main", "putClips refuses a missing track", vec![Op::PutClips { clips: vec![clip(44, 9, 0.0, 4.0, ClipKind::Audio, 10)] }]));
    c.push((
        "main",
        "putClips refuses a stretch out of range",
        vec![Op::PutClips { clips: vec![Clip { stretch: 5.0, ..good_audio(44) }] }],
    ));
    c.push((
        "main",
        "putClips refuses to stretch a pattern clip",
        vec![Op::PutClips { clips: vec![Clip { stretch: 2.0, ..clip(46, 0, 0.0, 8.0, ClipKind::Pat, 20) }] }],
    ));
    c.push((
        "main",
        "putClips refuses to resample a pattern clip",
        vec![Op::PutClips { clips: vec![Clip { resample: true, ..clip(46, 0, 0.0, 8.0, ClipKind::Pat, 20) }] }],
    ));
    c.push(("main", "putClips refuses a pitch out of range", vec![Op::PutClips { clips: vec![Clip { pitch: 13.0, ..good_audio(44) }] }]));
    c.push((
        "main",
        "putClips pins warp markers and stores them sorted",
        vec![Op::PutClips {
            clips: vec![Clip {
                stretch: 2.0,
                warp: vec![WarpPoint { at: 1.5, to: 4.0 }, WarpPoint { at: 0.5, to: 1.0 }],
                ..good_audio(43)
            }],
        }],
    ));
    c.push((
        "main",
        "putClips refuses warp markers on a pattern clip",
        vec![Op::PutClips { clips: vec![Clip { warp: vec![WarpPoint { at: 1.0, to: 1.0 }], ..clip(46, 0, 0.0, 8.0, ClipKind::Pat, 20) }] }],
    ));
    c.push((
        "main",
        "putClips refuses warp markers with resampling",
        vec![Op::PutClips { clips: vec![Clip { resample: true, warp: vec![WarpPoint { at: 1.0, to: 1.0 }], ..good_audio(44) }] }],
    ));
    c.push((
        "main",
        "putClips refuses a warp marker past the source",
        vec![Op::PutClips { clips: vec![Clip { warp: vec![WarpPoint { at: 3.0, to: 3.0 }], ..good_audio(44) }] }],
    ));
    c.push((
        "main",
        "putClips refuses a warp segment out of range",
        vec![Op::PutClips { clips: vec![Clip { warp: vec![WarpPoint { at: 0.5, to: 2.5 }], ..good_audio(44) }] }],
    ));
    c.push((
        "main",
        "putClips refuses warp markers too close together",
        vec![Op::PutClips {
            clips: vec![Clip {
                warp: vec![WarpPoint { at: 1.0, to: 1.0 }, WarpPoint { at: 1.00390625, to: 1.00390625 }],
                ..good_audio(44)
            }],
        }],
    ));
    c.push((
        "main",
        "putClips refuses to transpose a pattern clip",
        vec![Op::PutClips { clips: vec![Clip { pitch: 3.0, ..clip(46, 0, 0.0, 8.0, ClipKind::Pat, 20) }] }],
    ));
    c.push((
        "main",
        "putClips refuses an unknown mixer insert",
        vec![Op::PutClips { clips: vec![Clip { insert: Some(9), ..good_audio(44) }] }],
    ));
    c.push(("main", "putClips refuses an unknown pattern", vec![Op::PutClips { clips: vec![clip(46, 0, 0.0, 8.0, ClipKind::Pat, 99)] }]));
    c.push((
        "main",
        "putClips refuses an unknown automation",
        vec![Op::PutClips { clips: vec![clip(44, 0, 0.0, 4.0, ClipKind::Auto, 99)] }],
    ));
    let tune_ref = |melody: Option<Melody>| ClipTune {
        notes: vec![],
        pencil: vec![],
        reference: Some(RefTune {
            source: 10,
            correction: 0.5,
            vibrato: 0.5,
            influence: 0.5,
            octave: None,
            key: 0,
            scale: 1,
            speed: None,
            melody,
        }),
    };
    c.push((
        "main",
        "putClips refuses an unknown reference source",
        vec![Op::PutClips {
            clips: vec![Clip {
                tune: Some(ClipTune {
                    notes: vec![],
                    pencil: vec![],
                    reference: Some(RefTune {
                        source: 99,
                        correction: 0.5,
                        vibrato: 0.5,
                        influence: 0.5,
                        octave: None,
                        key: 0,
                        scale: 1,
                        speed: None,
                        melody: None,
                    }),
                }),
                ..good_audio(44)
            }],
        }],
    ));
    c.push((
        "main",
        "putClips refuses melody notes out of range",
        vec![Op::PutClips {
            clips: vec![Clip {
                tune: Some(tune_ref(Some(Melody { channel: 31, span: None, notes: vec![MelodyNote { start: 0.0, end: 1.0, key: 200 }] }))),
                ..good_audio(44)
            }],
        }],
    ));
    let tune_ref_field = |speed: Option<f32>, correction: f32, octave: Option<i32>| RefTune {
        source: 10,
        correction,
        vibrato: 0.5,
        influence: 0.5,
        octave,
        key: 0,
        scale: 1,
        speed,
        melody: Some(Melody { channel: 31, span: None, notes: vec![MelodyNote { start: 0.0, end: 1.0, key: 60 }] }),
    };
    let with_ref = |r: RefTune| ClipTune { notes: vec![], pencil: vec![], reference: Some(r) };
    c.push((
        "main",
        "putClips refuses a reference speed out of range",
        vec![Op::PutClips { clips: vec![Clip { tune: Some(with_ref(tune_ref_field(Some(2000.0), 0.5, None))), ..good_audio(44) }] }],
    ));
    c.push((
        "main",
        "putClips refuses a reference amount out of range",
        vec![Op::PutClips { clips: vec![Clip { tune: Some(with_ref(tune_ref_field(None, 1.5, None))), ..good_audio(44) }] }],
    ));
    c.push((
        "main",
        "putClips refuses a reference octave off the octave grid",
        vec![Op::PutClips { clips: vec![Clip { tune: Some(with_ref(tune_ref_field(None, 0.5, Some(7)))), ..good_audio(44) }] }],
    ));
    c.push(("main", "removeClips drops the ones asked for", vec![Op::RemoveClips { ids: vec![41, 40] }]));

    // ---- tracks and inserts
    c.push((
        "main",
        "putTrack appends and replaces",
        vec![
            Op::PutTrack { track: track(3, "Bass", 2) },
            Op::PutTrack { track: Track { name: "Voice".into(), insert: 1, ..track(2, "Vocal", 2) } },
        ],
    ));
    c.push(("main", "putTrack refuses an unknown insert", vec![Op::PutTrack { track: track(3, "Bass", 9) }]));
    c.push(("main", "removeTrack drops the lane and reindexes the clips", vec![Op::RemoveTrack { id: 1 }]));
    c.push(("one", "removeTrack refuses the last track", vec![Op::RemoveTrack { id: 1 }]));
    c.push(("one", "removeTrack refuses an unknown track", vec![Op::RemoveTrack { id: 99 }]));
    c.push((
        "main",
        "putInsert sets the strip EQ and keeps the effects",
        vec![Op::PutInsert {
            insert: Insert {
                eq: StripEq { lo: 4.5, hp: 90.0, lp: 12_000.0, slope: FilterSlope::Hard, ..StripEq::default() },
                ..base().inserts[1].clone()
            },
        }],
    ));
    c.push((
        "main",
        "putInsert replaces and keeps its effects; a new one drops plugin slots",
        vec![
            Op::PutInsert {
                insert: Insert {
                    name: "Bus".into(),
                    vol: 0.5,
                    ..Insert {
                        id: 2,
                        name: "Vocal".into(),
                        color: "#d9678f".into(),
                        vol: VOL_UNITY,
                        pan: 0.0,
                        width: 1.0,
                        muted: false,
                        solo: false,
                        fx: vec![],
                        sends: vec![],
                        master: true,
                        eq: Default::default(),
                    }
                },
            },
            Op::PutInsert {
                insert: Insert {
                    id: 3,
                    name: "Extra".into(),
                    color: "#5fbf8a".into(),
                    vol: VOL_UNITY,
                    pan: 0.0,
                    width: 1.0,
                    muted: false,
                    solo: false,
                    fx: vec![delay_fx(950, &[("fb", 0.4)]), plugin_fx(951, "C:\\VST\\Serum.vst3")],
                    sends: vec![],
                    master: true,
                    eq: Default::default(),
                },
            },
        ],
    ));
    c.push(("main", "removeInsert re-routes tracks and clips to where they came from", vec![Op::RemoveInsert { id: 2 }]));
    c.push(("main", "removeInsert refuses the master", vec![Op::RemoveInsert { id: 0 }]));
    c.push(("main", "removeInsert refuses an unknown insert", vec![Op::RemoveInsert { id: 9 }]));

    // ---- effects
    c.push((
        "main",
        "putFx adds at an index and replaces in place",
        vec![
            Op::PutFx { insert_id: 2, fx: delay_fx(904, &[("fb", 0.2)]), index: Some(0) },
            Op::PutFx { insert_id: 1, fx: eq_fx(901, vec![eq_band(150.0, 6.0)]), index: None },
        ],
    ));
    c.push((
        "main",
        "putFx refuses an EQ with too many bands",
        vec![Op::PutFx { insert_id: 1, fx: eq_fx(904, vec![eq_band(100.0, 0.0); 25]), index: None }],
    ));
    let two = || rack_fx(910, vec![(911, 0.5, vec![delay_fx(913, &[("fb", 0.2)]), delay_fx(914, &[])]), (912, 0.25, vec![])]);
    let with_macro = |value: f32| {
        let mut f = two();
        let r = f.rack.as_mut().unwrap();
        let to = |target| wave_engine::rack::MacroMap { target, min: 0.0, max: 1.0, curve: Default::default() };
        r.macros.0[0].value = value;
        r.macros.0[0].maps = vec![to(AutoTarget::Mix { fx_id: 914 }), to(AutoTarget::Fx { fx_id: 910, param: "chain:912:v".into() })];
        f
    };
    c.push((
        "main",
        "an effect inside a rack is edited, moved and removed where it is",
        vec![
            Op::PutFx { insert_id: 1, fx: two(), index: Some(0) },
            Op::PutFx { insert_id: 1, fx: delay_fx(913, &[("fb", 0.7)]), index: None },
            Op::MoveFx { fx_id: 914, to: 0 },
            Op::RemoveFx { fx_id: 913 },
        ],
    ));
    c.push((
        "main",
        "a rack's macro sets a chain's level and an effect's mix",
        vec![Op::PutFx { insert_id: 1, fx: with_macro(0.75), index: None }],
    ));
    c.push((
        "main",
        "removing an effect takes it off the rack's macro",
        vec![Op::PutFx { insert_id: 1, fx: with_macro(0.5), index: None }, Op::RemoveFx { fx_id: 914 }],
    ));
    c.push((
        "main",
        "putFx refuses a rack in a rack",
        vec![Op::PutFx { insert_id: 1, fx: rack_fx(920, vec![(921, 0.5, vec![two()])]), index: None }],
    ));
    c.push((
        "main",
        "putFx refuses a rack holding an effect that is on an insert",
        vec![
            Op::PutFx { insert_id: 1, fx: delay_fx(930, &[]), index: None },
            Op::PutFx { insert_id: 1, fx: rack_fx(931, vec![(932, 0.5, vec![delay_fx(930, &[])])]), index: None },
        ],
    ));
    c.push(("main", "putFx refuses a rack without chains data", vec![Op::PutFx { insert_id: 1, fx: fx(940, FxKind::Rack), index: None }]));
    c.push(("main", "putFx refuses an EQ without bands", vec![Op::PutFx { insert_id: 1, fx: fx(904, FxKind::Eq), index: None }]));
    c.push((
        "main",
        "putFx refuses a plugin slot without a plugin",
        vec![Op::PutFx { insert_id: 2, fx: fx(904, FxKind::Plugin), index: None }],
    ));
    c.push(("main", "putFx refuses a Warp without maps", vec![Op::PutFx { insert_id: 2, fx: fx(904, FxKind::Warp), index: None }]));
    c.push((
        "main",
        "putFx refuses maps outside a Warp",
        vec![Op::PutFx { insert_id: 2, fx: Fx { maps: Some(warp_maps()), ..delay_fx(904, &[]) }, index: None }],
    ));
    c.push((
        "main",
        "putFx refuses to move an effect to another insert",
        vec![Op::PutFx { insert_id: 2, fx: eq_fx(901, vec![eq_band(100.0, 3.0)]), index: None }],
    ));
    c.push(("main", "putFx refuses to change an effect's type", vec![Op::PutFx { insert_id: 1, fx: delay_fx(901, &[]), index: None }]));
    c.push((
        "main",
        "putFx refuses to swap a slot's plugin",
        vec![Op::PutFx { insert_id: 2, fx: plugin_fx(903, "C:\\Program Files\\Common Files\\VST3\\Vital.vst3"), index: None }],
    ));
    c.push((
        "main",
        "putFx refuses an unknown insert for a new effect",
        vec![Op::PutFx { insert_id: 9, fx: delay_fx(904, &[]), index: None }],
    ));
    c.push(("main", "removeFx drops the slot", vec![Op::RemoveFx { fx_id: 900 }]));
    c.push(("main", "removeFx refuses an unknown effect", vec![Op::RemoveFx { fx_id: 99 }]));
    // a Delay opened in Expanse: "Restore original" brings the Delay back, its automation on
    // the old ids (the Classic block's `c.dly.` prefix dropped)
    let mut upgraded = fx(910, FxKind::Expanse);
    upgraded.original = Some(Box::new(delay_fx(910, &[("fb", 0.3)])));
    let lane = Automation {
        id: 911,
        name: "Echo fb".into(),
        color: "#4f8ef7".into(),
        target: AutoTarget::Fx { fx_id: 910, param: "c.dly.fb".into() },
        points: vec![AutoPoint { t: 0.0, v: 0.5, tension: 0.0, shape: CurveShape::Curve }],
    };
    c.push((
        "main",
        "restoreFx brings an upgraded effect back with its automation",
        vec![Op::PutFx { insert_id: 1, fx: upgraded, index: None }, Op::PutAutomation { automation: lane }, Op::RestoreFx { fx_id: 910 }],
    ));
    c.push(("main", "restoreFx refuses an effect with nothing to restore", vec![Op::RestoreFx { fx_id: 902 }]));
    c.push(("main", "moveFx reorders and clamps", vec![Op::MoveFx { fx_id: 901, to: 0 }, Op::MoveFx { fx_id: 903, to: 9 }]));
    c.push(("main", "moveFx refuses an unknown effect", vec![Op::MoveFx { fx_id: 99, to: 0 }]));
    c.push(("main", "moveInsert moves an insert with its effects and routing", vec![Op::MoveInsert { id: 2, to: 1 }]));
    c.push(("main", "moveInsert keeps the master first", vec![Op::MoveInsert { id: 2, to: 0 }]));
    c.push(("main", "moveInsert clamps to the last place", vec![Op::MoveInsert { id: 1, to: 9 }]));
    c.push(("main", "moveInsert to its own place changes nothing", vec![Op::MoveInsert { id: 1, to: 1 }]));
    c.push(("main", "moveInsert refuses the master", vec![Op::MoveInsert { id: 0, to: 1 }]));
    c.push(("main", "moveInsert refuses an unknown insert", vec![Op::MoveInsert { id: 9, to: 1 }]));

    // ---- patterns and channels
    c.push((
        "main",
        "putPattern writes notes and whole-pass clips follow the length",
        vec![Op::PutPattern {
            pattern: pat(
                20,
                "Verse",
                8.0,
                4.0,
                vec![Note::new(30, 0.0, 1.0, None), Note::new(31, 32.0, 8.0, Some(64)), Note::new(30, 28.0, 4.0, None)],
            ),
        }],
    ));
    c.push((
        "main",
        "putPattern growth stops whole-pass clips at the next clip on their track",
        vec![
            Op::PutClips { clips: vec![clip(44, 0, 10.0, 4.0, ClipKind::Pat, 21)] },
            Op::PutPattern { pattern: pat(20, "Verse", 8.0, 4.0, vec![Note::new(30, 0.0, 1.0, None), Note::new(30, 40.0, 4.0, None)]) },
        ],
    ));
    c.push((
        "main",
        "putPattern shrink cuts back clips that would loop the pattern",
        vec![
            Op::PutClips {
                clips: vec![
                    clip(44, 1, 20.0, 6.0, ClipKind::Pat, 20),
                    Clip { offset: 2.0, ..clip(45, 1, 30.0, 6.0, ClipKind::Pat, 20) },
                    clip(46, 1, 40.0, 16.0, ClipKind::Pat, 20),
                ],
            },
            Op::PutPattern { pattern: pat(20, "Verse", 8.0, 4.0, vec![Note::new(30, 0.0, 1.0, None)]) },
        ],
    ));
    c.push((
        "main",
        "putPattern keeps the user's minimum length",
        vec![Op::PutPattern { pattern: pat(21, "Hook", 4.0, 8.0, vec![Note::new(30, 0.0, 4.0, None)]) }],
    ));
    c.push((
        "main",
        "putPattern refuses a negative step",
        vec![Op::PutPattern { pattern: pat(20, "Verse", 8.0, 4.0, vec![Note::new(30, -1.0, 1.0, None)]) }],
    ));
    c.push((
        "main",
        "putPattern refuses a zero length",
        vec![Op::PutPattern { pattern: pat(20, "Verse", 8.0, 4.0, vec![Note::new(30, 0.0, 0.0, None)]) }],
    ));
    c.push((
        "main",
        "putPattern refuses a velocity out of range",
        vec![Op::PutPattern { pattern: pat(20, "Verse", 8.0, 4.0, vec![Note { v: 1.5, ..Note::new(30, 0.0, 1.0, None) }]) }],
    ));
    c.push((
        "main",
        "putPattern keeps a note's fine pitch",
        vec![Op::PutPattern {
            pattern: pat(
                20,
                "Verse",
                8.0,
                4.0,
                vec![Note { fine: -35.0, ..Note::new(30, 0.0, 1.0, None) }, Note { fine: 1200.0, ..Note::new(31, 4.0, 2.0, Some(64)) }],
            ),
        }],
    ));
    c.push((
        "main",
        "putPattern refuses a fine pitch out of range",
        vec![Op::PutPattern { pattern: pat(20, "Verse", 8.0, 4.0, vec![Note { fine: 1200.5, ..Note::new(30, 0.0, 1.0, None) }]) }],
    ));
    c.push((
        "main",
        "putPattern refuses a key out of range",
        vec![Op::PutPattern { pattern: pat(20, "Verse", 8.0, 4.0, vec![Note::new(30, 0.0, 1.0, Some(200))]) }],
    ));
    c.push((
        "main",
        "putPattern refuses notes of a missing channel",
        vec![Op::PutPattern { pattern: pat(20, "Verse", 8.0, 4.0, vec![Note::new(99, 0.0, 1.0, None)]) }],
    ));
    c.push((
        "main",
        "putPattern refuses notes past the arrangement's end",
        vec![Op::PutPattern { pattern: pat(20, "Verse", 8.0, 4.0, vec![Note::new(30, 65532.0, 8.0, None)]) }],
    ));
    c.push((
        "main",
        "putPattern stores per-channel loops",
        vec![Op::PutPattern {
            pattern: Pattern {
                channel_loops: std::collections::BTreeMap::from([(30, 8)]),
                ..pat(20, "Verse", 8.0, 4.0, vec![Note::new(30, 0.0, 1.0, None), Note::new(30, 1.0, 1.0, None)])
            },
        }],
    ));
    c.push((
        "main",
        "putPattern refuses a channel loop longer than the pattern",
        vec![Op::PutPattern {
            pattern: Pattern { channel_loops: std::collections::BTreeMap::from([(30, 33)]), ..pat(20, "Verse", 8.0, 4.0, vec![]) },
        }],
    ));
    c.push((
        "main",
        "putPattern refuses a channel loop of an unknown channel",
        vec![Op::PutPattern {
            pattern: Pattern { channel_loops: std::collections::BTreeMap::from([(99, 3)]), ..pat(20, "Verse", 8.0, 4.0, vec![]) },
        }],
    ));
    c.push((
        "main",
        "putPattern stores lane step sizes, a loop counting lane steps",
        vec![Op::PutPattern {
            pattern: Pattern {
                channel_rates: std::collections::BTreeMap::from([(30, 6), (31, 2)]),
                channel_loops: std::collections::BTreeMap::from([(30, 20)]),
                ..pat(20, "Verse", 8.0, 4.0, vec![Note::new(30, 0.6667, 0.6667, None), Note::new(31, 2.0, 2.0, None)])
            },
        }],
    ));
    c.push((
        "main",
        "putPattern fits automatic loops to the notes",
        vec![Op::PutPattern {
            pattern: Pattern {
                channel_rates: std::collections::BTreeMap::from([(31, 3)]),
                channel_loop_modes: std::collections::BTreeMap::from([(30, LoopMode::Bar), (31, LoopMode::Step)]),
                cc: Vec::new(),
                ..pat(
                    20,
                    "Verse",
                    8.0,
                    8.0,
                    vec![Note::new(30, 0.0, 1.0, None), Note::new(30, 17.0, 1.0, None), Note::new(31, 5.3333, 1.3333, None)],
                )
            },
        }],
    ));
    c.push((
        "main",
        "putPattern refuses a loop past the lane's steps",
        vec![Op::PutPattern {
            pattern: Pattern {
                channel_rates: std::collections::BTreeMap::from([(30, 2)]),
                channel_loops: std::collections::BTreeMap::from([(30, 9)]),
                ..pat(20, "Verse", 8.0, 4.0, vec![])
            },
        }],
    ));
    c.push((
        "main",
        "putPattern refuses an unknown lane step size",
        vec![Op::PutPattern {
            pattern: Pattern { channel_rates: std::collections::BTreeMap::from([(30, 5)]), ..pat(20, "Verse", 8.0, 4.0, vec![]) },
        }],
    ));
    c.push((
        "main",
        "putPattern refuses the default lane step size written out",
        vec![Op::PutPattern {
            pattern: Pattern { channel_rates: std::collections::BTreeMap::from([(30, 4)]), ..pat(20, "Verse", 8.0, 4.0, vec![]) },
        }],
    ));
    c.push((
        "main",
        "removeChannel and removeSource drop the lane settings",
        vec![
            Op::PutPattern {
                pattern: Pattern {
                    channel_rates: std::collections::BTreeMap::from([(30, 6), (31, 3)]),
                    channel_loops: std::collections::BTreeMap::from([(30, 4), (31, 2)]),
                    ..pat(20, "Verse", 8.0, 4.0, vec![])
                },
            },
            Op::RemoveChannel { id: 31 },
            Op::RemoveSource { id: 10 },
        ],
    ));
    c.push((
        "main",
        "putChannel appends and moves",
        vec![
            Op::PutChannel {
                channel: Channel::new(33, "Keys 2", "#7c8cf8", ChannelSrc::Keys { keys: KeysState::default() }),
                index: Some(0),
            },
            Op::PutChannel { channel: Channel { vol: 0.5, ..Channel::sampler(30, "Kick", "#d9678f", 10) }, index: Some(2) },
        ],
    ));
    let chan = |mut ch: Channel| -> Channel {
        ch.vol = VOL_UNITY;
        ch
    };
    // Consolidate track: a frozen channel stays frozen while nothing plays it, and an unmuted
    // pattern clip that plays it unfreezes it in the same edit (ops::thaw_played)
    let frozen_kick = Channel { frozen: true, ..chan(Channel::sampler(30, "Kick", "#d9678f", 10)) };
    c.push((
        "main",
        "a frozen channel no clip plays stays frozen",
        vec![
            Op::PutClips { clips: vec![Clip { muted: true, ..clip(40, 0, 0.0, 8.0, ClipKind::Pat, 20) }] },
            Op::PutChannel { channel: frozen_kick.clone(), index: None },
        ],
    ));
    c.push(("main", "a frozen channel a playing clip plays is unfrozen", vec![Op::PutChannel { channel: frozen_kick, index: None }]));
    c.push((
        "main",
        "putChannel refuses a fader position out of range",
        vec![Op::PutChannel { channel: Channel { vol: 1.5, ..chan(Channel::sampler(33, "Kick", "#d9678f", 10)) }, index: None }],
    ));
    c.push((
        "main",
        "putChannel puts a channel in a filter group",
        vec![Op::PutChannel {
            channel: Channel { group: Some("Drums".into()), ..chan(Channel::sampler(33, "Kick", "#d9678f", 10)) },
            index: None,
        }],
    ));
    c.push((
        "main",
        "putChannel routes a channel out over MIDI",
        vec![Op::PutChannel {
            channel: Channel {
                midi_out: Some(MidiOut { device: "HW Synth".into(), chan: 2 }),
                ..chan(Channel::sampler(33, "Kick", "#d9678f", 10))
            },
            index: None,
        }],
    ));
    c.push((
        "main",
        "putChannel refuses a MIDI out channel number above 15",
        vec![Op::PutChannel {
            channel: Channel {
                midi_out: Some(MidiOut { device: "HW".into(), chan: 16 }),
                ..chan(Channel::sampler(33, "Kick", "#d9678f", 10))
            },
            index: None,
        }],
    ));
    c.push((
        "main",
        "putChannel marks a channel as a pattern's harmony (the mock keeps the field)",
        vec![Op::PutChannel {
            channel: Channel {
                harmony_of: Some(20),
                ..chan(Channel::new(33, "Harmony", "#e0a44a", ChannelSrc::Keys { keys: KeysState::default() }))
            },
            index: None,
        }],
    ));
    c.push((
        "main",
        "removePattern leaves its harmony channel an ordinary channel",
        vec![
            Op::PutChannel {
                channel: Channel {
                    harmony_of: Some(20),
                    ..chan(Channel::new(33, "Harmony", "#e0a44a", ChannelSrc::Keys { keys: KeysState::default() }))
                },
                index: None,
            },
            Op::RemovePattern { id: 20 },
            // a later edit of the channel, as the UI copies it, is accepted
            Op::PutChannel {
                channel: chan(Channel::new(33, "Harmony", "#e0a44a", ChannelSrc::Keys { keys: KeysState::default() })),
                index: None,
            },
        ],
    ));
    c.push((
        "main",
        "putChannel refuses a harmony mark naming no pattern",
        vec![Op::PutChannel {
            channel: Channel {
                harmony_of: Some(999),
                ..chan(Channel::new(33, "Harmony", "#e0a44a", ChannelSrc::Keys { keys: KeysState::default() }))
            },
            index: None,
        }],
    ));
    c.push((
        "main",
        "putChannel refuses a blank MIDI out device",
        vec![Op::PutChannel {
            channel: Channel {
                midi_out: Some(MidiOut { device: "  ".into(), chan: 0 }),
                ..chan(Channel::sampler(33, "Kick", "#d9678f", 10))
            },
            index: None,
        }],
    ));
    let stab = |semis: &[i8]| {
        let mut chord = ChordFx { on: true, notes: [ChordNote::default(); 6], n: semis.len() as u8 };
        for (n, &semi) in chord.notes.iter_mut().zip(semis) {
            *n = ChordNote { semi, vel: 0.5 };
        }
        ChanFunc { scale: ScaleFx { on: true, mode: SnapMode::Up, ..ScaleFx::default() }, chord, ..ChanFunc::default() }
    };
    let with_func = |func: ChanFunc| Op::PutChannel {
        channel: Channel { func, ..chan(Channel::new(33, "Stab", "#e0a44a", ChannelSrc::Keys { keys: KeysState::default() })) },
        index: None,
    };
    c.push(("main", "putChannel keeps a channel's Scale and Chord", vec![with_func(stab(&[3, 7, 10, 14]))]));
    c.push((
        "main",
        "putChannel drops a Scale and Chord back at their defaults",
        vec![with_func(stab(&[3, 7])), with_func(ChanFunc::default())],
    ));
    c.push(("main", "putChannel refuses a chord with the same note twice", vec![with_func(stab(&[3, 3]))]));
    c.push((
        "main",
        "putChannel refuses a scale key above B",
        vec![with_func(ChanFunc { scale: ScaleFx { key: 12, ..ScaleFx::default() }, ..ChanFunc::default() })],
    ));
    c.push((
        "main",
        "putChannel refuses a blank or too long group",
        vec![Op::PutChannel {
            channel: Channel { group: Some("  ".into()), ..chan(Channel::sampler(33, "Kick", "#d9678f", 10)) },
            index: None,
        }],
    ));
    c.push((
        "main",
        "putChannel refuses a pan out of range",
        vec![Op::PutChannel { channel: Channel { pan: 1.5, ..chan(Channel::sampler(33, "Kick", "#d9678f", 10)) }, index: None }],
    ));
    c.push((
        "main",
        "putChannel refuses a root out of range",
        vec![Op::PutChannel { channel: Channel { root: 200, ..chan(Channel::sampler(33, "Kick", "#d9678f", 10)) }, index: None }],
    ));
    c.push((
        "main",
        "putChannel refuses an unknown sample",
        vec![Op::PutChannel { channel: chan(Channel::sampler(33, "Kick", "#d9678f", 99)), index: None }],
    ));
    c.push((
        "main",
        "putChannel refuses an unknown insert",
        vec![Op::PutChannel { channel: Channel { insert: Some(9), ..chan(Channel::sampler(33, "Kick", "#d9678f", 10)) }, index: None }],
    ));
    // a Chop part with its own output: it names a mixer insert, and goes back to Main with it
    let chop_out = |out: Id| {
        chan(Channel::new(
            33,
            "Chop",
            "#d9678f",
            ChannelSrc::Sample {
                source: 10,
                sampler: SamplerState::default(),
                slices: vec![],
                chop: Some(ChopState {
                    multi: Some(Box::new(ChopMulti {
                        sfz: String::new(),
                        part: ChopPartSet { level: -3.0, ..Default::default() },
                        parts: vec![ChopPart { set: ChopPartSet { out: Some(out), ..Default::default() }, sfz: String::new() }],
                        ..Default::default()
                    })),
                    ..Default::default()
                }),
            },
        ))
    };
    c.push(("main", "putChannel routes a Chop part to its own insert", vec![Op::PutChannel { channel: chop_out(2), index: None }]));
    c.push(("main", "putChannel refuses a Chop part on an unknown insert", vec![Op::PutChannel { channel: chop_out(9), index: None }]));
    c.push((
        "main",
        "removeInsert sends a Chop part on it back to Main",
        vec![Op::PutChannel { channel: chop_out(2), index: None }, Op::RemoveInsert { id: 2 }],
    ));
    c.push((
        "main",
        "putChannel refuses a broken sampler range",
        vec![Op::PutChannel {
            channel: chan(Channel::new(
                33,
                "Kick",
                "#d9678f",
                ChannelSrc::Sample {
                    source: 10,
                    sampler: SamplerState { end: 0.0, ..SamplerState::default() },
                    slices: vec![],
                    chop: None,
                },
            )),
            index: None,
        }],
    ));
    c.push((
        "main",
        "putChannel keeps a sampler's Cut and Cut by apart",
        vec![Op::PutChannel {
            channel: chan(Channel::new(
                33,
                "Open hat",
                "#d9678f",
                ChannelSrc::Sample {
                    source: 10,
                    sampler: SamplerState { cut: 0, cut_by: Some(1), ..SamplerState::default() },
                    slices: vec![],
                    chop: None,
                },
            )),
            index: None,
        }],
    ));
    c.push((
        "main",
        "putChannel refuses a Cut by group past 8",
        vec![Op::PutChannel {
            channel: chan(Channel::new(
                33,
                "Open hat",
                "#d9678f",
                ChannelSrc::Sample {
                    source: 10,
                    sampler: SamplerState { cut_by: Some(9), ..SamplerState::default() },
                    slices: vec![],
                    chop: None,
                },
            )),
            index: None,
        }],
    ));
    c.push((
        "main",
        "putChannel refuses an unknown synth parameter",
        vec![Op::PutChannel {
            channel: chan(Channel::new(
                33,
                "Synth",
                "#7c8cf8",
                ChannelSrc::Synth {
                    synth: SynthState {
                        preset: None,
                        vertex: None,
                        pulse: None,
                        grove: None,
                        params: [("nope".into(), 0.5)].into_iter().collect(),
                    },
                },
            )),
            index: None,
        }],
    ));
    // Vertex on a synth channel (its Full engine, a preset's overrides), then "Restore original
    // sound": the same channel without it
    let vertex = |on: bool| {
        chan(Channel::new(
            34,
            "Lead",
            "#a78bfa",
            ChannelSrc::Synth {
                synth: SynthState {
                    preset: None,
                    params: [("o1_level".into(), 70.0)].into_iter().collect(),
                    pulse: None,
                    grove: None,
                    vertex: on.then(|| VertexState {
                        params: [("cutoff".into(), 40.0), ("trim".into(), -3.0)].into_iter().collect(),
                        preset: Some(1),
                        layer_b: None,
                        multi: None,
                        input: None,
                        ..Default::default()
                    }),
                },
            },
        ))
    };
    c.push((
        "main",
        "putChannel puts Vertex on a synth channel and restores the original",
        vec![Op::PutChannel { channel: vertex(true), index: None }, Op::PutChannel { channel: vertex(false), index: None }],
    ));
    c.push(("main", "putChannel keeps Vertex on a synth channel", vec![Op::PutChannel { channel: vertex(true), index: None }]));
    // Grove in Audio in listening to another mixer insert; never its own or the master; the
    // insert going away leaves it listening to nothing
    let grove_in = |input: Id, own: Option<Id>| {
        let mut ch = chan(Channel::new(
            35,
            "Texture",
            "#8fd16a",
            ChannelSrc::Synth {
                synth: SynthState {
                    preset: None,
                    params: Default::default(),
                    pulse: None,
                    vertex: None,
                    grove: Some(VertexState {
                        params: [("mode".into(), 2.0)].into_iter().collect(),
                        preset: None,
                        layer_b: None,
                        multi: None,
                        input: Some(input),
                        ..Default::default()
                    }),
                },
            },
        ));
        ch.insert = own;
        ch
    };
    c.push((
        "main",
        "putChannel has Grove's Audio in listen to another insert",
        vec![Op::PutChannel { channel: grove_in(2, Some(1)), index: None }],
    ));
    c.push((
        "main",
        "putChannel refuses Grove listening to its own insert",
        vec![Op::PutChannel { channel: grove_in(1, Some(1)), index: None }],
    ));
    c.push(("main", "putChannel refuses Grove listening to the master", vec![Op::PutChannel { channel: grove_in(0, None), index: None }]));
    c.push((
        "main",
        "removeInsert leaves a Grove that listened to it listening to nothing",
        vec![Op::PutChannel { channel: grove_in(2, Some(1)), index: None }, Op::RemoveInsert { id: 2 }],
    ));
    c.push((
        "main",
        "putChannel refuses a keys release out of range",
        vec![Op::PutChannel {
            channel: chan(Channel::new(
                33,
                "Keys",
                "#7c8cf8",
                ChannelSrc::Keys { keys: KeysState { release: Some(10.0), dynamics: 100.0, ..Default::default() } },
            )),
            index: None,
        }],
    ));
    c.push((
        "main",
        "putChannel adds a keys channel playing another instrument",
        vec![Op::PutChannel {
            channel: chan(Channel::new(
                34,
                "Keys",
                "#7c8cf8",
                ChannelSrc::Keys { keys: KeysState { instrument: "strings".into(), articulation: Some(26), ..Default::default() } },
            )),
            index: None,
        }],
    ));
    c.push((
        "main",
        "putChannel refuses an unknown keys instrument",
        vec![Op::PutChannel {
            channel: chan(Channel::new(
                34,
                "Keys",
                "#7c8cf8",
                ChannelSrc::Keys { keys: KeysState { instrument: "kazoo".into(), articulation: None, ..Default::default() } },
            )),
            index: None,
        }],
    ));
    c.push((
        "main",
        "putChannel refuses an articulation the instrument lacks",
        vec![Op::PutChannel {
            channel: chan(Channel::new(
                34,
                "Keys",
                "#7c8cf8",
                ChannelSrc::Keys { keys: KeysState { instrument: "grand-piano".into(), articulation: Some(26), ..Default::default() } },
            )),
            index: None,
        }],
    ));
    // controller lanes (a pattern's recorded or drawn CC moves): sorted, clamped and merged as stored
    let p = |t: f64, v: f32| AutoPoint::at(t, v);
    c.push((
        "main",
        "putPattern stores controller lanes sorted, merged, without empty ones",
        vec![Op::PutPattern {
            pattern: Pattern {
                cc: vec![
                    CcLane {
                        ch: 30,
                        cc: 74,
                        points: vec![p(3.0, 1.0), p(0.0, 0.25), AutoPoint { t: 2.0, v: 0.5, tension: 0.4, shape: CurveShape::Hold }],
                    },
                    CcLane { ch: 31, cc: 1, points: vec![] },
                    CcLane { ch: 30, cc: 74, points: vec![p(1.0, 0.75)] },
                    CcLane { ch: 31, cc: 11, points: vec![p(0.5, 0.0)] },
                ],
                ..pat(20, "Verse", 8.0, 4.0, vec![Note::new(30, 0.0, 4.0, None)])
            },
        }],
    ));
    c.push((
        "main",
        "putPattern refuses a controller lane of the pedal",
        vec![Op::PutPattern {
            pattern: Pattern { cc: vec![CcLane { ch: 30, cc: 64, points: vec![p(0.0, 1.0)] }], ..pat(20, "Verse", 8.0, 4.0, vec![]) },
        }],
    ));
    c.push((
        "main",
        "putPattern refuses a controller lane of an unknown channel",
        vec![Op::PutPattern {
            pattern: Pattern { cc: vec![CcLane { ch: 99, cc: 74, points: vec![p(0.0, 1.0)] }], ..pat(20, "Verse", 8.0, 4.0, vec![]) },
        }],
    ));
    c.push((
        "main",
        "putPattern refuses a controller lane value past 1",
        vec![Op::PutPattern {
            pattern: Pattern { cc: vec![CcLane { ch: 30, cc: 74, points: vec![p(0.0, 1.5)] }], ..pat(20, "Verse", 8.0, 4.0, vec![]) },
        }],
    ));
    c.push((
        "main",
        "removeChannel takes its controller lanes",
        vec![
            Op::PutPattern {
                pattern: Pattern {
                    cc: vec![CcLane { ch: 30, cc: 74, points: vec![p(0.0, 0.5)] }, CcLane { ch: 31, cc: 74, points: vec![p(0.0, 0.5)] }],
                    ..pat(20, "Verse", 8.0, 4.0, vec![])
                },
            },
            Op::RemoveChannel { id: 30 },
        ],
    ));
    c.push(("main", "removeChannel drops the channel and its notes", vec![Op::RemoveChannel { id: 30 }]));
    c.push(("main", "removeChannel refuses an unknown channel", vec![Op::RemoveChannel { id: 99 }]));
    // instrument tracks (Ableton style): a track that plays a channel, clips with notes of their own
    c.push((
        "main",
        "putTrack makes a track a channel's",
        vec![Op::PutTrack { track: Track { instrument: Some(30), ..track(2, "Vocal", 2) } }],
    ));
    c.push((
        "main",
        "putTrack refuses an unknown instrument",
        vec![Op::PutTrack { track: Track { instrument: Some(99), ..track(2, "Vocal", 2) } }],
    ));
    c.push((
        "main",
        "removeChannel clears the tracks it played",
        vec![Op::PutTrack { track: Track { instrument: Some(30), ..track(2, "Vocal", 2) } }, Op::RemoveChannel { id: 30 }],
    ));
    c.push(("main", "markClipPatterns keeps a pattern out of the lists", vec![Op::MarkClipPatterns { ids: vec![20] }]));
    c.push(("main", "markClipPatterns refuses an unknown pattern", vec![Op::MarkClipPatterns { ids: vec![99] }]));
    c.push(("main", "removePattern unmarks a clip's pattern", vec![Op::MarkClipPatterns { ids: vec![20] }, Op::RemovePattern { id: 20 }]));
    // base "serum": a plugin instrument with an automated parameter, a clip playing it and a
    // MIDI binding on another (the class ids are the mock's installed Serum and Vital)
    let serum = |cid: &str, state: Option<&str>| {
        let mut ch = serum_channel();
        if let ChannelSrc::Plugin { plugin } = &mut ch.src {
            plugin.cid = cid.into();
            plugin.state = state.map(Into::into);
        }
        ch
    };
    c.push((
        "serum",
        "putAutomation drives a plugin instrument's parameter",
        vec![Op::PutAutomation {
            automation: Automation {
                id: 61,
                name: "Serum · Tone".into(),
                color: "#e0a44a".into(),
                target: AutoTarget::PluginInst { chan_id: 60, param_id: 4 },
                points: vec![AutoPoint::at(0.0, 0.1), AutoPoint::at(4.0, 0.6)],
            },
        }],
    ));
    c.push((
        "serum",
        "putChannel with a new state of the same plugin keeps its parameter automation",
        vec![Op::PutChannel { channel: serum(SERUM_CID, Some("c3RhdGU=")), index: None }],
    ));
    c.push((
        "serum",
        "putChannel with another plugin drops the old plugin's automations and bindings",
        vec![Op::PutChannel { channel: serum("0000000000000000000000002eb861b1", None), index: None }],
    ));
    c.push(("serum", "removeChannel drops its plugin's automations and bindings", vec![Op::RemoveChannel { id: 60 }]));

    // ---- sources and their dependents
    c.push((
        "main",
        "putSource renames and recolours",
        vec![Op::PutSource { source: Source { name: "Kick 808".into(), color: "#e0a44a".into(), ..source(10, "kick") } }],
    ));
    c.push(("main", "putSource refuses an unknown source", vec![Op::PutSource { source: source(99, "gone") }]));
    c.push((
        "main",
        "removeSource drops clips, sampler channels with their notes, comp takes and references",
        vec![Op::RemoveSource { id: 10 }],
    ));
    c.push(("main", "removeSource ignores an unknown source", vec![Op::RemoveSource { id: 99 }])); // the engine is a silent no-op

    // ---- automation
    c.push((
        "main",
        "putAutomation sorts, clamps and normalises the points",
        vec![Op::PutAutomation {
            automation: Automation {
                id: 51,
                name: "EQ thr".into(),
                color: "#e0a44a".into(),
                target: AutoTarget::Fx { fx_id: 901, param: "thr".into() },
                points: vec![
                    AutoPoint { t: 4.0, v: 2.0, tension: 3.0, shape: CurveShape::Hold },
                    AutoPoint { t: 0.0, v: -1.0, tension: 0.0, shape: CurveShape::Curve },
                    AutoPoint { t: 8.0, v: 0.5, tension: -1.0, shape: CurveShape::Stairs },
                ],
            },
        }],
    ));
    c.push(("main", "removeAutomation drops the envelope and its clips", vec![Op::RemoveAutomation { id: 50 }]));
    c.push((
        "main",
        "putAutomation of an insert's stereo width",
        vec![Op::PutAutomation {
            automation: Automation {
                id: 52,
                name: "Width".into(),
                color: "#e0a44a".into(),
                target: AutoTarget::InsertWidth { id: 1 },
                points: vec![AutoPoint::at(0.0, 0.0), AutoPoint::at(4.0, 1.0)],
            },
        }],
    ));

    // ---- pattern and comp removal, tune edits
    c.push(("main", "removePattern drops its clips", vec![Op::RemovePattern { id: 20 }]));
    c.push(("main", "removePattern refuses an unknown pattern", vec![Op::RemovePattern { id: 99 }]));
    c.push((
        "main",
        "editTune writes the clip's tune",
        vec![Op::EditTune { clip: 41, edit: edit(json!({"init": [[0.5, 1.5], [1.5, 2.5]]})) }],
    ));
    c.push(("main", "editTune refuses an unknown clip", vec![Op::EditTune { clip: 99, edit: edit(json!({})) }]));
    c.push(("main", "editTune refuses a non-audio clip", vec![Op::EditTune { clip: 40, edit: edit(json!({})) }]));

    // ---- note transforms
    c.push((
        "main",
        "chop cuts the selected held notes into pieces",
        vec![Op::TransformNotes {
            pattern: 20,
            verb: TransformVerb::Chop { len: 1.5 },
            seed: None,
            select: Some(TransformSelect::Range { from: 0.0, to: 32.0, ch: Some(31) }),
        }],
    ));
    c.push((
        "main",
        "chop then glue gives the notes back",
        vec![
            Op::TransformNotes {
                pattern: 20,
                verb: TransformVerb::Chop { len: 1.5 },
                seed: None,
                select: Some(TransformSelect::Range { from: 0.0, to: 32.0, ch: Some(31) }),
            },
            Op::TransformNotes {
                pattern: 20,
                verb: TransformVerb::Glue {},
                seed: None,
                select: Some(TransformSelect::Range { from: 0.0, to: 32.0, ch: Some(31) }),
            },
        ],
    ));
    c.push((
        "main",
        "chop without a selection cuts every channel and leaves steps",
        vec![Op::TransformNotes { pattern: 20, verb: TransformVerb::Chop { len: 1.0 }, seed: None, select: None }],
    ));
    c.push((
        "main",
        "chop refuses a piece shorter than a 64th",
        vec![Op::TransformNotes {
            pattern: 20,
            verb: TransformVerb::Chop { len: 0.1 },
            seed: None,
            select: Some(TransformSelect::Range { from: 0.0, to: 32.0, ch: Some(31) }),
        }],
    ));
    c.push((
        "main",
        "arpeggiate runs chords up and down over two octaves",
        vec![
            Op::TransformNotes {
                pattern: 20,
                verb: TransformVerb::Chord { harmony: "maj".into() },
                seed: None,
                select: Some(TransformSelect::Range { from: 0.0, to: 32.0, ch: Some(31) }),
            },
            Op::TransformNotes {
                pattern: 20,
                verb: TransformVerb::Arpeggiate { mode: "upDown".into(), rate: 0.5, gate: 0.5, octaves: 2 },
                seed: None,
                select: Some(TransformSelect::Range { from: 0.0, to: 32.0, ch: Some(31) }),
            },
        ],
    ));
    // a note's MIDI channel: kept by a put, by the chord's added tones (the root's) and by the
    // arpeggio's slices (each its key's note's)
    let tagged = pat(
        40,
        "Tagged",
        4.0,
        4.0,
        vec![Note { mch: 2, ..Note::new(31, 0.0, 4.0, Some(60)) }, Note { mch: 5, ..Note::new(31, 8.0, 4.0, Some(62)) }],
    );
    c.push(("main", "putPattern keeps each note's MIDI channel", vec![Op::PutPattern { pattern: tagged.clone() }]));
    c.push((
        "main",
        "chord and arpeggiate keep the notes' MIDI channels",
        vec![
            Op::PutPattern { pattern: tagged },
            Op::TransformNotes { pattern: 40, verb: TransformVerb::Chord { harmony: "maj".into() }, seed: None, select: None },
            Op::TransformNotes {
                pattern: 40,
                verb: TransformVerb::Arpeggiate { mode: "up".into(), rate: 1.0, gate: 0.5, octaves: 1 },
                seed: None,
                select: None,
            },
        ],
    ));
    c.push((
        "main",
        "lfo bakes the oscillator into velocities (and into note pan)",
        vec![
            Op::TransformNotes {
                pattern: 20,
                verb: TransformVerb::Lfo {
                    shape: wave_engine::transform::LfoShape::Sine,
                    rate: 2.0,
                    depth: 1.0,
                    center: 0.5,
                    phase: 0.0,
                    fade: 0.0,
                    lane: wave_engine::transform::LfoLane::Velocity,
                },
                seed: Some(7),
                select: Some(TransformSelect::Range { from: 0.0, to: 32.0, ch: Some(31) }),
            },
            Op::TransformNotes {
                pattern: 20,
                verb: TransformVerb::Lfo {
                    shape: wave_engine::transform::LfoShape::Random,
                    rate: 1.0,
                    depth: 0.5,
                    center: 0.5,
                    phase: 0.25,
                    fade: 4.0,
                    lane: wave_engine::transform::LfoLane::Pan,
                },
                seed: Some(7),
                select: Some(TransformSelect::Range { from: 0.0, to: 32.0, ch: Some(31) }),
            },
        ],
    ));
    c.push((
        "main",
        "arpeggiate random is seeded",
        vec![
            Op::TransformNotes {
                pattern: 20,
                verb: TransformVerb::Chord { harmony: "maj".into() },
                seed: None,
                select: Some(TransformSelect::Range { from: 0.0, to: 32.0, ch: Some(31) }),
            },
            Op::TransformNotes {
                pattern: 20,
                verb: TransformVerb::Arpeggiate { mode: "random".into(), rate: 1.0, gate: 0.75, octaves: 1 },
                seed: Some(3),
                select: Some(TransformSelect::Range { from: 0.0, to: 32.0, ch: Some(31) }),
            },
        ],
    ));
    // muted notes (FL's Mute tool) stay silent through the transforms
    let muted_notes = || {
        let m = |n: Note| Note { muted: true, ..n };
        vec![
            // a muted chord and a sounding one
            m(Note::new(31, 0.0, 4.0, Some(60))),
            m(Note::new(31, 0.0, 4.0, Some(64))),
            Note::new(31, 8.0, 4.0, Some(62)),
            Note::new(31, 8.0, 4.0, Some(65)),
            // a muted note between two sounding ones of the same key, touching both
            Note::new(31, 16.0, 2.0, Some(67)),
            m(Note::new(31, 18.0, 2.0, Some(67))),
            Note::new(31, 20.0, 2.0, Some(67)),
            // two muted touching notes join
            m(Note::new(31, 24.0, 2.0, Some(69))),
            m(Note::new(31, 26.0, 2.0, Some(69))),
            // a lone muted root and a lone sounding one
            m(Note::new(31, 28.0, 2.0, Some(57))),
            Note::new(31, 30.0, 2.0, Some(59)),
        ]
    };
    let put_muted = || Op::PutPattern { pattern: pat(20, "Verse", 8.0, 4.0, muted_notes()) };
    let tf = |verb| Op::TransformNotes { pattern: 20, verb, seed: None, select: None };
    c.push((
        "main",
        "arpeggiate leaves muted notes as they are",
        vec![put_muted(), tf(TransformVerb::Arpeggiate { mode: "up".into(), rate: 1.0, gate: 0.5, octaves: 1 })],
    ));
    c.push(("main", "glue joins only notes of equal mute state", vec![put_muted(), tf(TransformVerb::Glue {})]));
    c.push(("main", "chord harmonizes no muted root", vec![put_muted(), tf(TransformVerb::Chord { harmony: "maj".into() })]));
    c.push((
        "main",
        "arpeggiate refuses an unknown mode",
        vec![Op::TransformNotes {
            pattern: 20,
            verb: TransformVerb::Arpeggiate { mode: "sideways".into(), rate: 1.0, gate: 0.9, octaves: 1 },
            seed: None,
            select: Some(TransformSelect::Range { from: 0.0, to: 32.0, ch: Some(31) }),
        }],
    ));
    let put_chord = || {
        let notes = [60, 64, 67].into_iter().map(|pitch| Note::new(31, 4.0, 4.0, Some(pitch))).collect();
        Op::PutPattern { pattern: pat(20, "Verse", 8.0, 4.0, notes) }
    };
    c.push((
        "main",
        "strum spreads the selected same-start notes",
        vec![
            put_chord(),
            Op::TransformNotes {
                pattern: 20,
                verb: TransformVerb::Strum { width: 1.0, ramp: 0.5, keep_ends: false },
                seed: None,
                select: Some(TransformSelect::Range { from: 0.0, to: 32.0, ch: Some(31) }),
            },
        ],
    ));
    c.push((
        "main",
        "strum keeps the ends: delayed notes get shorter",
        vec![
            put_chord(),
            Op::TransformNotes {
                pattern: 20,
                verb: TransformVerb::Strum { width: 0.75, ramp: 0.0, keep_ends: true },
                seed: None,
                select: Some(TransformSelect::Range { from: 0.0, to: 32.0, ch: Some(31) }),
            },
        ],
    ));
    c.push((
        "main",
        "euclidFill replaces the channel's notes and grows the pattern",
        vec![Op::TransformNotes {
            pattern: 20,
            verb: TransformVerb::EuclidFill { ch: 30, k: 5, n: 8, rotate: 2, vel: 0.8 },
            seed: None,
            select: None,
        }],
    ));
    c.push((
        "main",
        "euclidFill at full velocity writes no velocities",
        vec![Op::TransformNotes {
            pattern: 20,
            verb: TransformVerb::EuclidFill { ch: 30, k: 4, n: 8, rotate: 0, vel: 1.0 },
            seed: None,
            select: None,
        }],
    ));
    c.push((
        "main",
        "melody generates in the project's key and scale",
        vec![Op::TransformNotes {
            pattern: 20,
            verb: TransformVerb::Melody { ch: 31, bars: 2, density: 0.5, repeat: 1 },
            seed: Some(7),
            select: None,
        }],
    ));
    c.push((
        "main",
        "transformNotes refuses melody bars out of range",
        vec![Op::TransformNotes {
            pattern: 20,
            verb: TransformVerb::Melody { ch: 31, bars: 0, density: 0.5, repeat: 1 },
            seed: None,
            select: None,
        }],
    ));
    c.push((
        "main",
        "transformNotes refuses euclid sizes out of range",
        vec![Op::TransformNotes {
            pattern: 20,
            verb: TransformVerb::EuclidFill { ch: 30, k: 0, n: 8, rotate: 0, vel: 0.7 },
            seed: None,
            select: None,
        }],
    ));
    c.push((
        "main",
        "transformNotes refuses drum voices out of range",
        vec![Op::TransformNotes {
            pattern: 20,
            verb: TransformVerb::EuclidDrums {
                voices: vec![wave_engine::transform::DrumVoice { ch: 30, k: 513, n: 8, rotate: 0, vel: 0.7 }],
                bars: 2,
            },
            seed: None,
            select: None,
        }],
    ));
    c.push((
        "main",
        "transformNotes refuses an unknown target channel",
        vec![Op::TransformNotes {
            pattern: 20,
            verb: TransformVerb::EuclidFill { ch: 99, k: 4, n: 8, rotate: 0, vel: 0.7 },
            seed: None,
            select: None,
        }],
    ));
    c.push((
        "main",
        "transformNotes refuses an unknown pattern",
        vec![Op::TransformNotes {
            pattern: 99,
            verb: TransformVerb::Strum { width: 0.5, ramp: 0.0, keep_ends: true },
            seed: None,
            select: None,
        }],
    ));
    c.push((
        "main",
        "transformNotes refuses a selection index out of range",
        vec![Op::TransformNotes {
            pattern: 20,
            verb: TransformVerb::Strum { width: 0.5, ramp: 0.0, keep_ends: true },
            seed: None,
            select: Some(TransformSelect::Indices { indices: vec![99] }),
        }],
    ));
    c.push((
        "main",
        "transformNotes refuses an unknown chord harmony",
        vec![Op::TransformNotes { pattern: 20, verb: TransformVerb::Chord { harmony: "nope".into() }, seed: None, select: None }],
    ));
    c.push((
        "main",
        "chord diatonic needs a key and scale",
        vec![
            Op::SetKey { key: None, scale: 1 },
            Op::TransformNotes { pattern: 20, verb: TransformVerb::Chord { harmony: "diatonic".into() }, seed: None, select: None },
        ],
    ));
    c.push((
        "main",
        "progression refuses an unknown template",
        vec![Op::TransformNotes {
            pattern: 20,
            verb: TransformVerb::Progression { ch: 31, bars: 4, template: "nope".into(), voice_lead: true, degrees: vec![] },
            seed: None,
            select: None,
        }],
    ));
    c.push((
        "main",
        "progression refuses degrees out of the scale",
        vec![Op::TransformNotes {
            pattern: 20,
            verb: TransformVerb::Progression { ch: 31, bars: 4, template: "pop".into(), voice_lead: true, degrees: vec![9] },
            seed: None,
            select: None,
        }],
    ));

    // ---- the rest
    c.push(("main", "setKey sets and clears", vec![Op::SetKey { key: Some(4), scale: 3 }, Op::SetKey { key: None, scale: 1 }]));
    c.push(("main", "setKey refuses a key out of range", vec![Op::SetKey { key: Some(12), scale: 1 }]));
    c.push(("main", "setKey refuses a scale out of range", vec![Op::SetKey { key: Some(0), scale: 12 }]));
    c.push(("main", "setKey takes a mode (Dorian)", vec![Op::SetKey { key: Some(2), scale: 7 }]));
    c.push((
        "main",
        "setProjectMeta sets the song info",
        vec![Op::SetProjectMeta {
            meta: ProjectMeta { title: Some("Nightdrive".into()), creator: Some("A. Musician".into()), license: Some("CC BY 4.0".into()) },
        }],
    ));
    c.push((
        "main",
        "setProjectMeta trims, clears blanks and clamps the length",
        vec![
            Op::SetProjectMeta {
                meta: ProjectMeta { title: Some("  Pads  ".into()), creator: Some(" \t".into()), license: Some("".into()) },
            },
            Op::SetProjectMeta { meta: ProjectMeta { title: Some(format!("x{}", "y".repeat(200))), creator: None, license: None } },
        ],
    ));
    c.push((
        "main",
        "setProjectMeta of an all-blank info clears the fields",
        vec![
            Op::SetProjectMeta { meta: ProjectMeta { title: Some("Nightdrive".into()), creator: None, license: None } },
            Op::SetProjectMeta { meta: ProjectMeta::default() },
        ],
    ));
    c.push(("main", "setBpm moves the tempo", vec![Op::SetBpm { bpm: 140.0 }]));
    c.push(("main", "setBpm refuses a tempo out of range", vec![Op::SetBpm { bpm: 10.0 }]));
    // the tempo map: sorted on the way in, values clamped, two at one beat kept in order
    // (the last of them plays), a ramp glides to the next point
    c.push((
        "main",
        "setTempoPoints writes the map sorted and clamped",
        vec![Op::SetTempoPoints {
            points: vec![
                TempoPoint { beat: 8.0, bpm: 90.0, ramp: false },
                TempoPoint { beat: 0.0, bpm: 1000.0, ramp: true },
                TempoPoint { beat: 4.0, bpm: 60.0, ramp: false },
                TempoPoint { beat: 4.0, bpm: 96.0, ramp: false },
            ],
        }],
    ));
    // the knob edits the constant case: a mapped project loses its map to it (one undo back)
    c.push((
        "main",
        "setBpm clears the tempo map",
        vec![Op::SetTempoPoints { points: vec![TempoPoint { beat: 4.0, bpm: 90.0, ramp: false }] }, Op::SetBpm { bpm: 140.0 }],
    ));
    c.push(("main", "setTempoPoints clears the map", vec![Op::SetTempoPoints { points: vec![] }]));
    // the signature map: sorted on the way in, num clamped, a den off the 1/2/4/8/16 ladder
    // snapped to 4, two points at one beat kept in order (the last of them governs)
    c.push((
        "main",
        "setSigPoints writes the map sorted and clamped",
        vec![Op::SetSigPoints {
            points: vec![
                SigPoint { beat: 8.0, num: 5, den: 4 },
                SigPoint { beat: 0.0, num: 250, den: 4 },
                SigPoint { beat: 4.0, num: 7, den: 9 },
                SigPoint { beat: 4.0, num: 3, den: 8 },
            ],
        }],
    ));
    c.push(("main", "setSigPoints clears the map", vec![Op::SetSigPoints { points: vec![] }]));
    // MIDI learn bindings: one map per CC (a repeat replaces), the range clamped into
    // 0..1 each end with an inverted pair kept (the mappings manager's swap), ids bump
    // nextId; a reserved CC (mod wheel, pedal, all notes off) is refused with the exact
    // user-visible string
    c.push((
        "main",
        "setCcMaps clamps, keeps an inverted range, dedupes by CC",
        vec![Op::SetCcMaps {
            maps: vec![
                MidiMap {
                    id: 70,
                    cc: 7,
                    target: AutoTarget::InsertVol { id: 1 },
                    min: 0.0,
                    max: 1.0,
                    enabled: true,
                    curve: CcCurve::Linear,
                    time_ms: 0,
                },
                MidiMap {
                    id: 71,
                    cc: 10,
                    target: AutoTarget::InsertPan { id: 1 },
                    min: 0.8,
                    max: 0.2,
                    enabled: true,
                    curve: CcCurve::Linear,
                    time_ms: 0,
                },
                MidiMap {
                    id: 72,
                    cc: 7,
                    target: AutoTarget::ChanVol { id: 31 },
                    min: -2.0,
                    max: 0.5,
                    enabled: true,
                    curve: CcCurve::Linear,
                    time_ms: 0,
                },
            ],
        }],
    ));
    c.push(("main", "setCcMaps clears the bindings", vec![Op::SetCcMaps { maps: vec![] }]));
    c.push((
        "main",
        "setCcMaps refuses a reserved cc",
        vec![Op::SetCcMaps {
            maps: vec![MidiMap {
                id: 73,
                cc: 64,
                target: AutoTarget::InsertVol { id: 1 },
                min: 0.0,
                max: 1.0,
                enabled: true,
                curve: CcCurve::Linear,
                time_ms: 0,
            }],
        }],
    ));
    // a valid map before the refused one: the batch leaves the project untouched (the
    // whole list is one op — nothing partial lands), and the ids it carried are not taken
    c.push((
        "main",
        "setCcMaps refuses mid-batch and keeps the project as it was",
        vec![Op::SetCcMaps {
            maps: vec![
                MidiMap {
                    id: 74,
                    cc: 11,
                    target: AutoTarget::InsertVol { id: 1 },
                    min: 0.0,
                    max: 1.0,
                    enabled: true,
                    curve: CcCurve::Linear,
                    time_ms: 0,
                },
                MidiMap {
                    id: 75,
                    cc: 64,
                    target: AutoTarget::InsertPan { id: 1 },
                    min: 0.0,
                    max: 1.0,
                    enabled: true,
                    curve: CcCurve::Linear,
                    time_ms: 0,
                },
            ],
        }],
    ));
    // ids above the project's counter are taken: nextId moves past the largest one
    c.push((
        "main",
        "setCcMaps bumps nextId past the maps' ids",
        vec![Op::SetCcMaps {
            maps: vec![MidiMap {
                id: 500,
                cc: 12,
                target: AutoTarget::InsertVol { id: 1 },
                min: 0.0,
                max: 1.0,
                enabled: true,
                curve: CcCurve::Linear,
                time_ms: 0,
            }],
        }],
    ));
    // the mapping formula and smoothing ride the same op: a curve is stored as sent (the
    // audio thread bends the travel there), the smoothing time clamps to the cap
    c.push((
        "main",
        "setCcMaps keeps the curve and clamps the smoothing time",
        vec![Op::SetCcMaps {
            maps: vec![
                MidiMap {
                    id: 76,
                    cc: 13,
                    target: AutoTarget::InsertVol { id: 1 },
                    min: 0.0,
                    max: 1.0,
                    enabled: true,
                    curve: CcCurve::LogScale,
                    time_ms: 5000,
                },
                MidiMap {
                    id: 77,
                    cc: 14,
                    target: AutoTarget::InsertPan { id: 1 },
                    min: 0.0,
                    max: 1.0,
                    enabled: true,
                    curve: CcCurve::Switch,
                    time_ms: 250,
                },
            ],
        }],
    ));
    // a clip REASSIGNED to another pattern changes neither pattern: each keeps its own
    // stored bar and its length (the stable-sizing policy)
    c.push((
        "main",
        "putClips reassigning a clip resizes no pattern",
        vec![
            Op::PutPattern { pattern: pat(42, "A", 8.0, 5.0, vec![]) },
            Op::PutPattern { pattern: pat(43, "B", 8.0, 8.0, vec![]) },
            Op::SetSigPoints { points: vec![SigPoint { beat: 8.0, num: 7, den: 8 }] },
            Op::PutClips { clips: vec![clip(90, 0, 0.0, 8.0, ClipKind::Pat, 42)] },
            Op::PutClips { clips: vec![clip(90, 0, 8.0, 8.0, ClipKind::Pat, 43)] },
        ],
    ));
    // the refit: a pattern whose length keeps (notes end at beat 10) still re-rounds its
    // min_len to the new grid, so a reload (migrate, the same formula) changes nothing
    c.push((
        "main",
        "setSigPoints refits a kept length's minLen",
        vec![
            Op::PutPattern { pattern: pat(40, "Ten", 12.0, 4.0, vec![Note::new(31, 36.0, 4.0, None)]) },
            Op::SetSigPoints { points: vec![SigPoint { beat: 0.0, num: 3, den: 4 }] },
        ],
    ));
    // a channel loop that would stick out of the shorter pattern refuses the op — and the
    // map (and everything before it) stays out of the project
    c.push((
        "main",
        "setSigPoints refuses when a channel loop would stick out",
        vec![
            Op::PutPattern {
                pattern: Pattern {
                    channel_loops: std::collections::BTreeMap::from([(31, 32)]),
                    ..pat(41, "Loop", 8.0, 4.0, vec![Note::new(31, 16.0, 4.0, None)])
                },
            },
            Op::SetSigPoints { points: vec![SigPoint { beat: 0.0, num: 3, den: 4 }] },
        ],
    ));
    c.push(("main", "setLoop sets the loop", vec![Op::SetLoop { range: Some(LoopRange { a: 4.0, b: 16.0 }) }]));
    c.push(("main", "setLoop clears the loop", vec![Op::SetLoop { range: None }]));
    c.push(("main", "setLoop refuses an empty loop", vec![Op::SetLoop { range: Some(LoopRange { a: 16.0, b: 4.0 }) }]));
    // ---- sidechain (a Compressor listening to another insert)
    let keyed = |id: Id, key: Id| Fx { key: Some(key), ..fx(id, FxKind::Comp) };
    c.push(("main", "putFx adds a compressor with a sidechain", vec![Op::PutFx { insert_id: 2, fx: keyed(950, 1), index: None }]));
    c.push(("main", "putFx refuses the master as a sidechain", vec![Op::PutFx { insert_id: 2, fx: keyed(950, 0), index: None }]));
    c.push(("main", "putFx refuses its own insert as a sidechain", vec![Op::PutFx { insert_id: 2, fx: keyed(950, 2), index: None }]));
    c.push(("main", "putFx refuses a missing sidechain insert", vec![Op::PutFx { insert_id: 2, fx: keyed(950, 77), index: None }]));
    c.push((
        "main",
        "putFx refuses a sidechain on a delay",
        vec![Op::PutFx { insert_id: 2, fx: Fx { key: Some(1), ..delay_fx(951, &[]) }, index: None }],
    ));
    c.push((
        "main",
        "putFx refuses a sidechain from an insert it feeds",
        vec![
            Op::PutInsert { insert: Insert { sends: vec![InsertSend { to: 1, gain: 1.0 }], ..base().inserts[2].clone() } },
            Op::PutFx { insert_id: 2, fx: keyed(950, 1), index: None },
        ],
    ));
    c.push((
        "main",
        "putFx refuses a sidechain loop",
        vec![Op::PutFx { insert_id: 2, fx: keyed(950, 1), index: None }, Op::PutFx { insert_id: 1, fx: keyed(952, 2), index: None }],
    ));
    c.push((
        "main",
        "putInsert refuses a send that loops through a sidechain",
        vec![
            Op::PutFx { insert_id: 2, fx: keyed(950, 1), index: None },
            Op::PutInsert { insert: Insert { sends: vec![InsertSend { to: 1, gain: 1.0 }], ..base().inserts[2].clone() } },
        ],
    ));
    c.push((
        "main",
        "removeInsert returns compressors keyed from it to their own signal",
        vec![Op::PutFx { insert_id: 2, fx: keyed(950, 1), index: None }, Op::RemoveInsert { id: 1 }],
    ));
    // ---- mix assistant: an EQ keyed through the same sidechain, ignored pairs
    let keyed_eq = |key: Id| {
        let mut f = eq_fx(953, vec![eq_band(50.0, 0.0)]);
        if let Some(b) = f.bands.as_mut().and_then(|b| b.first_mut()) {
            b.dynamic = Some(DynBand { range: -6.0, thr: -27.0 });
        }
        f.key = Some(key);
        f
    };
    c.push(("main", "putFx adds an EQ keyed from another insert", vec![Op::PutFx { insert_id: 2, fx: keyed_eq(1), index: None }]));
    c.push(("main", "putFx refuses an EQ keyed from its own insert", vec![Op::PutFx { insert_id: 2, fx: keyed_eq(2), index: None }]));
    c.push((
        "main",
        "removeInsert drops keyed EQs from it and its ignored pairs",
        vec![
            Op::PutFx { insert_id: 2, fx: keyed_eq(1), index: None },
            Op::SetMaskIgnore { pairs: vec![[1, 2]] },
            Op::RemoveInsert { id: 1 },
        ],
    ));
    c.push(("main", "setMaskIgnore sorts and dedupes the pairs", vec![Op::SetMaskIgnore { pairs: vec![[2, 1], [1, 2]] }]));
    c.push((
        "main",
        "setMaskIgnore clears the pairs",
        vec![Op::SetMaskIgnore { pairs: vec![[1, 2]] }, Op::SetMaskIgnore { pairs: vec![] }],
    ));
    c.push(("main", "setMaskIgnore refuses the master", vec![Op::SetMaskIgnore { pairs: vec![[0, 1]] }]));
    c.push(("main", "setMaskIgnore refuses a pair of one insert", vec![Op::SetMaskIgnore { pairs: vec![[1, 1]] }]));
    c.push(("main", "setMaskIgnore refuses a missing insert", vec![Op::SetMaskIgnore { pairs: vec![[1, 77]] }]));
    c.push((
        "main",
        "putComp replaces and normalises the regions",
        vec![Op::PutComp {
            comp: Comp {
                id: 60,
                name: "Vocal Comp".into(),
                takes: vec![take(61, "take-a", 10, 0.0, 2.0), take(62, "take-b", 11, 2.0, 2.0)],
                regions: vec![
                    CompRegion { take: 62, from: 2.0, to: 4.0, xfade: None },
                    CompRegion { take: 61, from: 0.0, to: 2.0, xfade: None },
                ],
                xfade: 0.010,
            },
        }],
    ));
    c.push((
        "main",
        "putComp refuses an empty take group",
        vec![Op::PutComp {
            comp: Comp {
                takes: vec![],
                ..Comp { id: 60, name: "Vocal Comp".into(), takes: vec![take(61, "take-a", 10, 0.0, 2.0)], regions: vec![], xfade: 0.010 }
            },
        }],
    ));
    c.push((
        "main",
        "putComp refuses a take with an invalid range",
        vec![Op::PutComp {
            comp: Comp {
                takes: vec![take(61, "bad", 10, -1.0, 0.0)],
                ..Comp { id: 60, name: "Vocal Comp".into(), takes: vec![], regions: vec![], xfade: 0.010 }
            },
        }],
    ));
    c.push((
        "main",
        "putComp refuses overlapping regions",
        vec![Op::PutComp {
            comp: Comp {
                id: 60,
                name: "Vocal Comp".into(),
                takes: vec![take(61, "take-a", 10, 0.0, 2.0), take(62, "take-b", 11, 2.0, 2.0)],
                regions: vec![
                    CompRegion { take: 61, from: 0.0, to: 3.0, xfade: None },
                    CompRegion { take: 62, from: 2.5, to: 4.0, xfade: None },
                ],
                xfade: 0.010,
            },
        }],
    ));
    c.push((
        "main",
        "putComp refuses a region of an unknown take",
        vec![Op::PutComp {
            comp: Comp {
                regions: vec![CompRegion { take: 99, from: 0.0, to: 2.0, xfade: None }],
                ..Comp { id: 60, name: "Vocal Comp".into(), takes: vec![take(61, "take-a", 10, 0.0, 2.0)], regions: vec![], xfade: 0.010 }
            },
        }],
    ));
    c.push((
        "main",
        "putComp refuses a take of an unknown source",
        vec![Op::PutComp {
            comp: Comp {
                takes: vec![take(61, "gone", 99, 0.0, 2.0)],
                ..Comp { id: 60, name: "Vocal Comp".into(), takes: vec![], regions: vec![], xfade: 0.010 }
            },
        }],
    ));
    c.push((
        "main",
        "putComp refuses a crossfade out of range",
        vec![Op::PutComp {
            comp: Comp {
                xfade: 0.9,
                ..Comp { id: 60, name: "Vocal Comp".into(), takes: vec![take(61, "take-a", 10, 0.0, 2.0)], regions: vec![], xfade: 0.010 }
            },
        }],
    ));
    c.push(("main", "removeComp drops the group and its clips", vec![Op::RemoveComp { id: 60 }]));
    c.push(("main", "removeComp refuses an unknown comp", vec![Op::RemoveComp { id: 99 }]));
    c.push((
        "main",
        "putNotebook writes the pages",
        vec![Op::PutNotebook {
            notebook: Notebook { pages: vec![page(70, "Verse", 1, "[Verse]\nfirst line"), page(71, "Hook", 5, "la la la")] },
        }],
    ));
    c.push((
        "main",
        "putNotebook refuses a page id used twice",
        vec![Op::PutNotebook { notebook: Notebook { pages: vec![page(70, "A", 1, "a"), page(70, "B", 2, "b")] } }],
    ));
    c.push((
        "main",
        "putNotebook refuses a start bar out of range",
        vec![Op::PutNotebook { notebook: Notebook { pages: vec![page(70, "A", 0, "a")] } }],
    ));
    c.push((
        "main",
        "putNotebook refuses a name longer than 80 characters",
        vec![Op::PutNotebook { notebook: Notebook { pages: vec![page(70, &"x".repeat(81), 1, "a")] } }],
    ));

    // ---- markers
    c.push(("main", "putMarker adds a marker in position order", vec![Op::PutMarker { marker: marker(82, 8.0, "Verse") }]));
    c.push(("main", "putMarker moves a marker past another", vec![Op::PutMarker { marker: marker(80, 32.0, "Intro") }]));
    let blue = |c: &str| Marker { color: Some(c.into()), ..marker(81, 16.0, "Hook") };
    c.push(("main", "putMarker colours a marker", vec![Op::PutMarker { marker: blue("#4f8ef7") }]));
    c.push(("main", "putMarker refuses a colour that is not one", vec![Op::PutMarker { marker: blue("blue") }]));
    c.push(("main", "putMarker renames a marker", vec![Op::PutMarker { marker: marker(81, 16.0, "Refren") }]));
    c.push((
        "main",
        "putMarker keeps two markers at one place in id order",
        vec![Op::PutMarker { marker: marker(90, 16.0, "B") }, Op::PutMarker { marker: marker(85, 16.0, "A") }],
    ));
    c.push(("main", "putMarker refuses a negative position", vec![Op::PutMarker { marker: marker(82, -1.0, "x") }]));
    c.push(("main", "putMarker refuses a position past the playlist", vec![Op::PutMarker { marker: marker(82, 20_000.0, "x") }]));
    c.push((
        "main",
        "putMarker refuses a name longer than 80 characters",
        vec![Op::PutMarker { marker: marker(82, 4.0, &"x".repeat(81)) }],
    ));
    c.push(("main", "removeMarker drops a marker", vec![Op::RemoveMarker { id: 80 }]));
    c.push(("main", "removeMarker of the last markers leaves none", vec![Op::RemoveMarker { id: 80 }, Op::RemoveMarker { id: 81 }]));
    c.push(("main", "removeMarker refuses an unknown marker", vec![Op::RemoveMarker { id: 99 }]));

    // ---- groups (clip groups, track groups: `ops::normalize_groups`)
    let gclip = |c: Clip, g: Id| Clip { group: Some(g), ..c };
    c.push((
        "main",
        "putClips groups clips of every kind and bumps nextId past the group id",
        vec![Op::PutClips {
            clips: vec![
                gclip(clip(40, 0, 0.0, 8.0, ClipKind::Pat, 20), 900),
                gclip(Clip { insert: Some(2), gain: -3.0, fade_in: 0.1, ..clip(41, 1, 2.0, 4.0, ClipKind::Audio, 10) }, 900),
                gclip(clip(43, 0, 16.0, 4.0, ClipKind::Auto, 50), 900),
            ],
        }],
    ));
    c.push((
        "main",
        "a clip group of one is not kept",
        vec![Op::PutClips { clips: vec![gclip(clip(40, 0, 0.0, 8.0, ClipKind::Pat, 20), 901)] }],
    ));
    c.push((
        "main",
        "removing a grouped clip dissolves a group left with one",
        vec![
            Op::PutClips {
                clips: vec![gclip(clip(40, 0, 0.0, 8.0, ClipKind::Pat, 20), 902), gclip(clip(43, 0, 16.0, 4.0, ClipKind::Auto, 50), 902)],
            },
            Op::RemoveClips { ids: vec![43] },
        ],
    ));
    c.push((
        "main",
        "removeTrack dissolves a group left with one clip",
        vec![
            Op::PutClips {
                clips: vec![
                    gclip(clip(40, 0, 0.0, 8.0, ClipKind::Pat, 20), 903),
                    gclip(Clip { insert: Some(2), gain: -3.0, fade_in: 0.1, ..clip(41, 1, 2.0, 4.0, ClipKind::Audio, 10) }, 903),
                ],
            },
            Op::RemoveTrack { id: 2 },
        ],
    ));
    c.push((
        "main",
        "putTrack groups a track with the one above and folds the group",
        vec![
            Op::PutTrack { track: Track { grouped: true, ..track(2, "Vocal", 2) } },
            Op::PutTrack { track: Track { collapsed: true, ..track(1, "Drums", 1) } },
        ],
    ));
    c.push((
        "main",
        "the first track is never grouped and a track without sub-tracks never folds",
        vec![Op::PutTrack { track: Track { grouped: true, collapsed: true, ..track(1, "Drums", 1) } }],
    ));
    c.push((
        "main",
        "removing a group's first track hands the group to its first sub-track",
        vec![
            Op::PutTrack { track: track(3, "Bass", 1) },
            Op::PutTrack { track: Track { grouped: true, ..track(2, "Vocal", 2) } },
            Op::PutTrack { track: Track { grouped: true, ..track(3, "Bass", 1) } },
            Op::PutTrack { track: Track { collapsed: true, ..track(1, "Drums", 1) } },
            Op::RemoveTrack { id: 1 },
        ],
    ));

    // ---- Session view (scenes, slots, launch quantize)
    let scene = |id: Id, name: &str| Scene { id, name: name.into(), color: "#8b93a1".into() };
    let slot = |scene: Id, clip: Clip| SessionSlot { scene, clip };
    let scenes = || vec![Op::PutScene { scene: scene(200, "Intro"), index: None }, Op::PutScene { scene: scene(201, "Drop"), index: None }];
    let with_scenes = |more: Vec<Op>| scenes().into_iter().chain(more).collect::<Vec<Op>>();
    let pat_slot = |id: Id, track: u32, scene: Id| slot(scene, clip(id, track, 0.0, 4.0, ClipKind::Pat, 20));
    let audio_slot =
        |id: Id, track: u32, scene: Id| slot(scene, Clip { stretch: 2.0, gain: -3.0, ..clip(id, track, 0.0, 4.0, ClipKind::Audio, 10) });
    let grid = || {
        with_scenes(vec![Op::PutSessionSlots {
            slots: vec![pat_slot(300, 0, 200), audio_slot(301, 1, 200), pat_slot(302, 1, 201), audio_slot(303, 0, 201)],
        }])
    };
    c.push((
        "main",
        "putScene inserts at an index and at the end and renames in place",
        with_scenes(vec![
            Op::PutScene { scene: scene(202, "Verse"), index: Some(0) },
            Op::PutScene { scene: Scene { color: "#ff0000".into(), ..scene(200, "Breakdown") }, index: Some(9) },
        ]),
    ));
    c.push(("main", "putSessionSlots fills slots and replaces one by clip id", {
        let mut ops = grid();
        ops.push(Op::PutSessionSlots { slots: vec![slot(200, clip(300, 0, 0.0, 8.0, ClipKind::Pat, 21))] });
        ops
    }));
    c.push((
        "main",
        "putSessionSlots swaps two columns in one batch",
        with_scenes(vec![
            Op::PutSessionSlots { slots: vec![pat_slot(300, 0, 200), audio_slot(301, 1, 200)] },
            Op::PutSessionSlots { slots: vec![pat_slot(300, 1, 200), audio_slot(301, 0, 200)] },
        ]),
    ));
    c.push((
        "main",
        "putSessionSlots refuses a second clip in a filled slot",
        with_scenes(vec![Op::PutSessionSlots { slots: vec![pat_slot(300, 0, 200), pat_slot(304, 0, 200)] }]),
    ));
    c.push((
        "main",
        "putSessionSlots refuses a missing scene",
        with_scenes(vec![Op::PutSessionSlots { slots: vec![pat_slot(300, 0, 999)] }]),
    ));
    c.push((
        "main",
        "putSessionSlots refuses a clip that does not start at 0",
        with_scenes(vec![Op::PutSessionSlots { slots: vec![slot(200, clip(300, 0, 2.0, 4.0, ClipKind::Pat, 20))] }]),
    ));
    c.push((
        "main",
        "putSessionSlots refuses automation clips",
        with_scenes(vec![Op::PutSessionSlots { slots: vec![slot(200, clip(300, 0, 0.0, 4.0, ClipKind::Auto, 50))] }]),
    ));
    c.push((
        "main",
        "putSessionSlots refuses a grouped clip",
        with_scenes(vec![Op::PutSessionSlots {
            slots: vec![slot(200, Clip { group: Some(400), ..clip(300, 0, 0.0, 4.0, ClipKind::Pat, 20) })],
        }]),
    ));
    c.push((
        "main",
        "putSessionSlots refuses a Playlist clip's id",
        with_scenes(vec![Op::PutSessionSlots { slots: vec![pat_slot(40, 0, 200)] }]),
    ));
    c.push((
        "main",
        "putSessionSlots runs the clip checks (a missing track)",
        with_scenes(vec![Op::PutSessionSlots { slots: vec![pat_slot(300, 5, 200)] }]),
    ));
    c.push(("main", "putClips refuses a Session slot's id", {
        let mut ops = grid();
        ops.push(Op::PutClips { clips: vec![clip(300, 0, 32.0, 4.0, ClipKind::Pat, 20)] });
        ops
    }));
    c.push(("main", "removeSessionSlots removes slots by clip id", {
        let mut ops = grid();
        ops.push(Op::RemoveSessionSlots { ids: vec![300, 302, 999] });
        ops
    }));
    c.push(("main", "removeScene takes its slots", {
        let mut ops = grid();
        ops.push(Op::RemoveScene { id: 200 });
        ops
    }));
    c.push(("main", "removeScene refuses a missing scene", with_scenes(vec![Op::RemoveScene { id: 999 }])));
    c.push((
        "main",
        "removing the last scene and slot writes no Session grid",
        with_scenes(vec![
            Op::PutSessionSlots { slots: vec![pat_slot(300, 0, 201)] },
            Op::RemoveScene { id: 200 },
            Op::RemoveScene { id: 201 },
        ]),
    ));
    c.push((
        "main",
        "moveScene reorders and clamps to the last row",
        with_scenes(vec![
            Op::PutScene { scene: scene(202, "Outro"), index: None },
            Op::MoveScene { id: 202, to: 0 },
            Op::MoveScene { id: 200, to: 99 },
        ]),
    ));
    c.push(("main", "moveScene refuses a missing scene", with_scenes(vec![Op::MoveScene { id: 999, to: 0 }])));
    c.push(("main", "setLaunchQuantize stores the setting", vec![Op::SetLaunchQuantize { quantize: LaunchQuantize::TwoBars }]));
    c.push((
        "main",
        "setLaunchQuantize back to a bar writes nothing",
        vec![Op::SetLaunchQuantize { quantize: LaunchQuantize::Sixteenth }, Op::SetLaunchQuantize { quantize: LaunchQuantize::Bar }],
    ));
    c.push(("main", "removeTrack drops its Session column and shifts the others", {
        let mut ops = grid();
        ops.push(Op::RemoveTrack { id: 1 });
        ops
    }));
    c.push(("main", "removePattern drops the slots that play it", {
        let mut ops = grid();
        ops.push(Op::RemovePattern { id: 20 });
        ops
    }));
    c.push(("main", "removeSource drops the audio slots that play it", {
        let mut ops = grid();
        ops.push(Op::RemoveSource { id: 10 });
        ops
    }));

    // ---- the groove pool and patterns' feel
    let gp = |shift: f32, vel: f32| wave_engine::feel::GroovePoint { shift, vel };
    let groove = |id: Id, name: &str| wave_engine::feel::Groove {
        id,
        name: name.into(),
        base: wave_engine::feel::GrooveBase::Sixteenth,
        points: vec![gp(0.0, 1.0), gp(0.25, 0.5)],
    };
    let felt = |quantize: Vec<(Id, wave_engine::feel::Quantize)>, uses: Option<Id>| Op::PutPattern {
        pattern: Pattern {
            feel: wave_engine::feel::Feel {
                groove: uses.map(|groove| wave_engine::feel::GrooveUse { groove, timing: 1.0, velocity: 0.5, random: 0.0 }),
                quantize: quantize.into_iter().collect(),
            },
            ..pat(21, "Hook", 8.0, 8.0, vec![Note::new(30, 1.25, 1.0, None), Note::new(31, 2.0, 1.0, Some(60))])
        },
    };
    let quant = |grid: f32, amount: f32| wave_engine::feel::Quantize { grid, amount, ends: false };
    c.push(("main", "putGroove adds a groove", vec![Op::PutGroove { groove: groove(500, "Shuffle") }]));
    c.push((
        "main",
        "putGroove replaces a groove by id",
        vec![Op::PutGroove { groove: groove(500, "Shuffle") }, Op::PutGroove { groove: groove(500, "Late") }],
    ));
    c.push((
        "main",
        "putGroove refuses a shift past half a step",
        vec![Op::PutGroove { groove: wave_engine::feel::Groove { points: vec![gp(0.75, 1.0)], ..groove(500, "Far") } }],
    ));
    c.push((
        "main",
        "putGroove refuses a groove without points",
        vec![Op::PutGroove { groove: wave_engine::feel::Groove { points: vec![], ..groove(500, "None") } }],
    ));
    c.push((
        "main",
        "removeGroove clears the feels that use it",
        vec![Op::PutGroove { groove: groove(500, "Shuffle") }, felt(vec![(30, quant(1.0, 1.0))], Some(500)), Op::RemoveGroove { id: 500 }],
    ));
    c.push(("main", "removeGroove refuses a missing groove", vec![Op::RemoveGroove { id: 500 }]));
    c.push(("main", "setGrooveAmount stores the amount", vec![Op::SetGrooveAmount { amount: 1.25 }]));
    c.push((
        "main",
        "setGrooveAmount back to 100 % writes nothing",
        vec![Op::SetGrooveAmount { amount: 0.5 }, Op::SetGrooveAmount { amount: 1.0 }],
    ));
    c.push(("main", "setGrooveAmount refuses more than 130 %", vec![Op::SetGrooveAmount { amount: 1.5 }]));
    c.push(("main", "putPattern keeps a channel's quantize", vec![felt(vec![(30, quant(2.0, 0.5))], None)]));
    c.push(("main", "putPattern refuses a groove that is not in the pool", vec![felt(vec![], Some(500))]));
    c.push(("main", "putPattern refuses a quantize grid under a 64th", vec![felt(vec![(30, quant(0.125, 1.0))], None)]));
    c.push(("main", "putPattern refuses quantize on a missing channel", vec![felt(vec![(999, quant(1.0, 1.0))], None)]));
    c.push(("main", "removeChannel drops its quantize", vec![felt(vec![(30, quant(1.0, 1.0))], None), Op::RemoveChannel { id: 30 }]));
    let snap = |amount: f32, select| Op::TransformNotes {
        pattern: 21,
        verb: TransformVerb::Quantize { grid: 2.0, amount, scale_aware: false },
        seed: None,
        select,
    };
    c.push(("main", "quantize sets the feel of every channel with notes", vec![felt(vec![], None), snap(0.5, None)]));
    c.push((
        "main",
        "quantize with a selection reaches the selected notes' channels",
        vec![felt(vec![], None), snap(1.0, Some(TransformSelect::Indices { indices: vec![1] }))],
    ));
    c.push(("main", "quantize by nothing takes the quantize off", vec![felt(vec![(30, quant(1.0, 1.0))], None), snap(0.0, None)]));

    // ---- the song's Style link (the mixer header's Style macros)
    let link = |value: f32| wave_engine::styles::StyleLink {
        name: "Two-Step Garage 132".into(),
        macros: vec![wave_engine::styles::LinkedMacro {
            name: "Grit".into(),
            value,
            targets: vec![wave_engine::styles::LinkedTarget::InsertWidth { insert: 1, min: 1.0, max: 1.6 }],
        }],
    };
    c.push(("main", "setStyleLink keeps the Style's macros", vec![Op::SetStyleLink { link: Some(link(0.25)) }]));
    c.push((
        "main",
        "setStyleLink null forgets the Style",
        vec![Op::SetStyleLink { link: Some(link(0.25)) }, Op::SetStyleLink { link: None }],
    ));
    c.push(("main", "setStyleLink refuses a macro outside 0..1", vec![Op::SetStyleLink { link: Some(link(1.5)) }]));

    // ---- batches
    c.push((
        "main",
        "a failing batch changes nothing",
        vec![Op::SetBpm { bpm: 140.0 }, Op::PutClips { clips: vec![Clip { len: 0.0, ..good_audio(44) }] }],
    ));
    c.push(("main", "an empty batch changes nothing", vec![]));
    c
}
