//! StinStudio racks: channels played as one instrument, and macros that move several parameters.

use std::sync::Arc;
use wave_engine::rack::*;
use wave_engine::*;

const SR: u32 = 48000;
const A: Id = 7001;
const B: Id = 7002;
const RACK: Id = 7010;

fn synth(id: Id) -> Channel {
    Channel::new(id, "S", "#e0a3da", ChannelSrc::Synth { synth: poly::preset_state("Pad Warm").unwrap() })
}

fn rack(chains: Vec<RackChain>, mode: RackMode) -> Channel {
    Channel::new(
        RACK,
        "Rack",
        "#9b7cf8",
        ChannelSrc::Rack { rack: RackState { mode, chains, macros: Macros::default(), ..Default::default() } },
    )
}

/// Two synth chains in a rack; `notes` are (channel, key, velocity) held for four beats.
fn song(rack_ch: Option<Channel>, notes: &[(Id, u8, f32)]) -> Project {
    let mut p = Project::sketch();
    p.inserts.iter_mut().for_each(|m| m.fx.clear());
    p.channels = vec![synth(A), synth(B)];
    p.channels.extend(rack_ch);
    let pat = p.patterns[0].id;
    p.patterns.truncate(1);
    p.patterns[0].notes = notes.iter().map(|&(ch, k, v)| Note { v, ..Note::new(ch, 0.0, 16.0, Some(k)) }).collect();
    p.clips.retain(|c| c.kind == ClipKind::Pat && c.source == pat);
    p.clips.truncate(1);
    p.clips[0].start = 0.0;
    p.automations.clear();
    p.next_id = 9000;
    p
}

fn render(p: &Project) -> Vec<f32> {
    Engine::new(p.clone(), Arc::new(NoPlugins)).render(0.0, 4.0, 0.0, SR).unwrap()
}
fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}
/// The largest difference between two renders.
fn gap(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}
fn layers() -> Channel {
    rack(vec![RackChain::new(A), RackChain { transpose: 7, ..RackChain::new(B) }], RackMode::Layers)
}
fn map(target: AutoTarget, min: f32, max: f32) -> MacroMap {
    MacroMap { target, min, max, curve: CcCurve::Linear }
}
fn with_macro(mut c: Channel, value: f32, maps: Vec<MacroMap>) -> Channel {
    let ChannelSrc::Rack { rack } = &mut c.src else { unreachable!() };
    rack.macros.0[0] = Macro { name: String::new(), value, maps };
    c
}

#[test]
fn a_note_on_the_rack_plays_every_chain_like_notes_on_the_channels() {
    let direct = render(&song(None, &[(A, 60, 0.8), (B, 67, 0.8)]));
    let racked = render(&song(Some(layers()), &[(RACK, 60, 0.8)]));
    assert!(rms(&direct) > 1e-3);
    assert!(gap(&direct, &racked) < 1e-5, "{}", gap(&direct, &racked));
}

#[test]
fn zones_choose_which_chain_plays() {
    let split = |k, v| {
        let lo = RackChain { key_hi: 59, ..RackChain::new(A) };
        let hi = RackChain { key_lo: 60, vel_lo: 0.5, ..RackChain::new(B) };
        rms(&render(&song(Some(rack(vec![lo, hi], RackMode::Layers)), &[(RACK, k, v)])))
    };
    assert!(split(48, 0.8) > 1e-3 && split(72, 0.8) > 1e-3);
    assert!(split(72, 0.3) < 1e-6, "too soft for the only chain of its key");
}

#[test]
fn a_drum_rack_plays_each_pad_at_its_channels_root() {
    let pad = |c, k| RackChain { pad: Some(k), ..RackChain::new(c) };
    let r = rack(vec![pad(A, 36), pad(B, 38)], RackMode::Drums);
    let hit = render(&song(Some(r.clone()), &[(RACK, 38, 0.8)]));
    assert!(gap(&hit, &render(&song(None, &[(B, 60, 0.8)]))) < 1e-5);
    assert!(rms(&render(&song(Some(r), &[(RACK, 40, 0.8)]))) < 1e-6, "no pad on this key");
}

#[test]
fn the_racks_level_and_mute_hold_for_its_chains() {
    let full = rms(&render(&song(Some(layers()), &[(RACK, 60, 0.8)])));
    let mut r = layers();
    r.vol = 0.5;
    let want = full * fader_gain(0.5) / fader_gain(VOL_UNITY);
    let got = rms(&render(&song(Some(r.clone()), &[(RACK, 60, 0.8)])));
    assert!((got / want - 1.0).abs() < 0.02, "{got} {want}");
    r.mute = true;
    assert!(rms(&render(&song(Some(r), &[(RACK, 60, 0.8)]))) < 1e-6);
}

#[test]
fn turning_a_macro_stores_every_parameter_and_undo_takes_one_step() {
    let e = Engine::new(song(Some(layers()), &[]), Arc::new(NoPlugins));
    let before = e.project();
    let maps = vec![
        map(AutoTarget::ChanVol { id: A }, 0.0, 0.8),
        map(AutoTarget::ChanPan { id: B }, 1.0, 0.0),
        map(AutoTarget::InsertWidth { id: 0 }, 0.5, 1.0),
    ];
    e.apply(&[ops::Op::PutChannel { channel: with_macro(layers(), 0.25, maps), index: None }], false, None).unwrap();
    let p = e.project();
    assert!((p.channel(A).unwrap().vol - 0.2).abs() < 1e-6);
    assert!((p.channel(B).unwrap().pan - 0.5).abs() < 1e-6);
    assert!((p.inserts[0].width - 1.25).abs() < 1e-6);
    let back = Project::from_json(serde_json::to_value(&p).unwrap()).unwrap();
    assert_eq!(back.channels, p.channels, "a saved rack opens as it was");
    e.undo();
    assert_eq!(e.project().channels, before.channels);
}

#[test]
fn an_automated_macro_moves_what_it_controls() {
    let c = with_macro(
        layers(),
        1.0,
        vec![map(AutoTarget::ChanVol { id: A }, 0.0, VOL_UNITY), map(AutoTarget::ChanVol { id: B }, 0.0, VOL_UNITY)],
    );
    let mut p = song(Some(c), &[(RACK, 60, 0.8)]);
    p.automations.push(Automation {
        id: 8000,
        name: "m".into(),
        color: "#eba9cf".into(),
        target: AutoTarget::Macro { owner: RACK, index: 0 },
        points: vec![AutoPoint::at(0.0, 1.0), AutoPoint::at(1.99, 1.0), AutoPoint::at(2.0, 0.0)],
    });
    let mut clip = p.clips[0].clone();
    (clip.id, clip.kind, clip.source, clip.len) = (8001, ClipKind::Auto, 8000, 4.0);
    p.clips.push(clip);
    let x = render(&p);
    let (a, b) = x.split_at(x.len() / 2);
    let tail = &b[b.len() / 4..];
    assert!(rms(a) > 1e-3 && rms(tail) < 1e-5, "{} {}", rms(a), rms(tail));
}

#[test]
fn what_a_rack_cannot_hold_is_refused() {
    let p = song(Some(layers()), &[]);
    let refused = |c: Channel| ops::apply_all(&mut p.clone(), &[ops::Op::PutChannel { channel: c, index: None }]).is_err();
    let mut other = layers();
    other.id = 7011;
    assert!(refused(other), "a channel in two racks");
    let mut nested = rack(vec![RackChain::new(RACK)], RackMode::Layers);
    nested.id = 7012;
    assert!(refused(nested), "a rack in a rack");
    let vol = || map(AutoTarget::ChanVol { id: A }, 0.0, 1.0);
    assert!(refused(with_macro(layers(), 0.0, vec![vol(), vol()])), "one parameter twice");
    assert!(refused(with_macro(layers(), 0.0, vec![map(AutoTarget::Macro { owner: RACK, index: 1 }, 0.0, 1.0)])), "a macro on a macro");
    assert!(refused(with_macro(layers(), f32::NAN, vec![])));
}

#[test]
fn removing_a_channel_takes_it_out_of_the_rack_and_off_the_macros() {
    let mut p = song(Some(with_macro(layers(), 0.5, vec![map(AutoTarget::ChanVol { id: A }, 0.0, 1.0)])), &[]);
    ops::apply_all(&mut p, &[ops::Op::RemoveChannel { id: A }]).unwrap();
    let r = rack::state(p.channel(RACK).unwrap()).unwrap();
    assert_eq!(r.chains.iter().map(|c| c.chan).collect::<Vec<_>>(), [B]);
    assert!(r.macros.0[0].maps.is_empty());
}

// ---- effect racks

const FX: Id = 8000;
const C1: Id = 8001;
const C2: Id = 8002;

fn fx_chain(id: Id, fx: Vec<Fx>) -> FxChain {
    FxChain { id, name: String::new(), vol: VOL_UNITY, pan: 0.0, muted: false, fx }
}
fn fx_rack(chains: Vec<FxChain>) -> Fx {
    Fx { rack: Some(FxRack { chains, ..Default::default() }), ..catalog::new_fx(FX, FxKind::Rack, 128.0) }
}
/// A Saturator whose HQ mode delays the sound; `mix` 0 makes it that delay alone.
fn late(id: Id, mix: f32) -> Fx {
    let mut f = catalog::new_fx(id, FxKind::Sat, 128.0);
    f.params.insert("hq".into(), 1.0);
    f.mix = mix;
    assert!(catalog::latency(&f, SR as f32) > 0);
    f
}
/// One synth note into insert 1, which holds `fx`.
fn through(fx: Vec<Fx>) -> Project {
    let mut p = song(None, &[(A, 60, 0.8)]);
    let ins = p.inserts[1].id;
    p.channels[0].insert = Some(ins);
    p.inserts[1].fx = fx;
    p
}
fn ins(p: &Project) -> Id {
    p.inserts[1].id
}

#[test]
fn an_effect_rack_sounds_like_its_chain_and_an_empty_one_passes_the_sound() {
    let plain = render(&through(vec![]));
    assert!(rms(&plain) > 1e-3);
    assert_eq!(gap(&plain, &render(&through(vec![fx_rack(vec![])]))), 0.0);
    let alone = render(&through(vec![late(8010, 1.0), catalog::new_fx(8011, FxKind::Delay, 128.0)]));
    let racked = render(&through(vec![fx_rack(vec![fx_chain(C1, vec![late(8010, 1.0), catalog::new_fx(8011, FxKind::Delay, 128.0)])])]));
    assert!(gap(&plain, &alone) > 1e-2, "the effects do something");
    assert!(gap(&alone, &racked) < 1e-5, "{}", gap(&alone, &racked));
}

#[test]
fn parallel_chains_line_up_whatever_delay_each_adds() {
    // a pure delay beside an empty chain: twice the sound, not a comb
    let one = through(vec![late(8010, 0.0)]);
    let two = through(vec![fx_rack(vec![fx_chain(C1, vec![late(8010, 0.0)]), fx_chain(C2, vec![])])]);
    assert_eq!(engine::playback_latency(&one, SR as f32), engine::playback_latency(&two, SR as f32));
    let (a, b) = (render(&one), render(&two));
    let twice: Vec<f32> = a.iter().map(|x| x * 2.0).collect();
    assert!(rms(&a) > 1e-3);
    assert!(gap(&twice, &b) < 1e-4, "{}", gap(&twice, &b));
}

#[test]
fn a_chains_level_mute_and_the_racks_bypass_and_mix_hold() {
    let plain = render(&through(vec![]));
    let with = |edit: &dyn Fn(&mut Fx)| {
        let mut f = fx_rack(vec![fx_chain(C1, vec![]), fx_chain(C2, vec![catalog::new_fx(8010, FxKind::Reverb, 128.0)])]);
        edit(&mut f);
        render(&through(vec![f]))
    };
    let chains = |f: &mut Fx, e: &dyn Fn(&mut FxChain)| f.rack.as_mut().unwrap().chains.iter_mut().for_each(e);
    assert!(gap(&plain, &with(&|_| {})) > 1e-2);
    assert!(gap(&plain, &with(&|f| f.rack.as_mut().unwrap().chains[1].muted = true)) < 1e-6);
    assert!(rms(&with(&|f| chains(f, &|c| c.muted = true))) < 1e-6);
    assert!(rms(&with(&|f| chains(f, &|c| c.vol = 0.0))) < 1e-6);
    assert!(gap(&plain, &with(&|f| f.bypass = true)) < 1e-6);
    assert!(gap(&plain, &with(&|f| f.mix = 0.0)) < 1e-6);
}

#[test]
fn a_rack_macro_moves_effects_and_chain_levels_and_can_be_automated() {
    let e = Engine::new(through(vec![]), Arc::new(NoPlugins));
    let insert_id = ins(&e.project());
    let vol = |c: Id| AutoTarget::Fx { fx_id: FX, param: format!("chain:{c}:v") };
    let mut f = fx_rack(vec![fx_chain(C1, vec![]), fx_chain(C2, vec![catalog::new_fx(8010, FxKind::Reverb, 128.0)])]);
    f.rack.as_mut().unwrap().macros.0[0] = Macro {
        name: "Space".into(),
        value: 0.25,
        maps: vec![map(vol(C1), 1.0, 0.0), map(vol(C2), 0.0, 1.0), map(AutoTarget::Mix { fx_id: 8010 }, 0.0, 1.0)],
    };
    e.apply(&[Op::PutFx { insert_id, fx: f, index: None }], false, None).unwrap();
    let read = || {
        let p = e.project();
        let r = p.find_fx(FX).unwrap().1.rack.clone().unwrap();
        (r.macros.0[0].value, r.chains[0].vol, r.chains[1].vol, r.chains[1].fx[0].mix)
    };
    assert_eq!(read(), (0.25, 0.75, 0.25, 0.25), "stored where the macro puts them");
    // an effect in a rack is edited like any other, but not past its macro
    let mut inner = e.project().find_fx(8010).unwrap().1.clone();
    inner.mix = 0.9;
    e.apply(&[Op::PutFx { insert_id, fx: inner, index: None }], false, None).unwrap();
    assert_eq!(read().3, 0.25);

    let own = Automation { id: 8100, name: "x".into(), color: "#eba9cf".into(), target: vol(C1), points: vec![AutoPoint::at(0.0, 1.0)] };
    let err = e.apply(&[Op::PutAutomation { automation: own.clone() }], false, None).unwrap_err().to_string();
    assert!(err.contains("macro 1 controls"), "{err}");
    let macro_auto = Automation { target: AutoTarget::Macro { owner: FX, index: 0 }, ..own };
    e.apply(&[Op::PutAutomation { automation: macro_auto }], false, None).unwrap();
}

#[test]
fn what_an_effect_rack_cannot_hold_is_refused() {
    let p = through(vec![late(8010, 1.0)]);
    let e = Engine::new(p, Arc::new(NoPlugins));
    let insert_id = ins(&e.project());
    let put = |fx: Fx| e.apply(&[Op::PutFx { insert_id, fx, index: None }], false, None).map_err(|x| x.to_string());
    let inner = Fx { id: 8020, ..fx_rack(vec![]) };
    assert!(put(fx_rack(vec![fx_chain(C1, vec![inner])])).unwrap_err().contains("cannot hold a rack"));
    assert!(put(fx_rack(vec![fx_chain(C1, vec![late(8010, 1.0)])])).unwrap_err().contains("already on an insert"));
    assert!(put(fx_rack((0..9).map(|i| fx_chain(8030 + i, vec![])).collect())).unwrap_err().contains("at most 8"));
    let mut f = fx_rack(vec![fx_chain(C1, vec![late(8040, 1.0)])]);
    f.rack.as_mut().unwrap().macros.0[0].maps = vec![map(AutoTarget::Fx { fx_id: 8040, param: "hq".into() }, 0.0, 1.0)];
    assert!(put(f).unwrap_err().contains("delay"));
    // moved in with one batch: off the insert, into the rack
    let ops = [Op::RemoveFx { fx_id: 8010 }, Op::PutFx { insert_id, fx: fx_rack(vec![fx_chain(C1, vec![late(8010, 1.0)])]), index: None }];
    e.apply(&ops, false, None).unwrap();
    assert_eq!(parent_of(&e.project(), 8010), Some(FX));
    e.apply(&[Op::RemoveFx { fx_id: 8010 }], false, None).unwrap();
    assert!(e.project().find_fx(8010).is_none() && e.project().find_fx(FX).is_some());
}

#[test]
fn wrapping_a_playing_effect_in_a_rack_keeps_its_tail() {
    let play = |wrap: bool| {
        let delay = || {
            let mut f = catalog::new_fx(8010, FxKind::Delay, 128.0);
            f.mix = 0.5;
            f
        };
        let e = Engine::new(through(vec![delay()]), Arc::new(NoPlugins));
        let insert_id = ins(&e.project());
        let mut rt = e.create_rt(SR as f32, 256);
        e.play(0.0);
        let (mut l, mut r) = (vec![0f32; 256], vec![0f32; 256]);
        let mut out = vec![];
        for b in 0..400 {
            if b == 200 && wrap {
                let ops =
                    [Op::RemoveFx { fx_id: 8010 }, Op::PutFx { insert_id, fx: fx_rack(vec![fx_chain(C1, vec![delay()])]), index: None }];
                e.apply(&ops, false, None).unwrap();
            }
            rt.process(&mut l, &mut r, None);
            out.extend_from_slice(&l);
        }
        out
    };
    let (kept, wrapped) = (play(false), play(true));
    assert!(rms(&kept) > 1e-3);
    assert!(gap(&kept, &wrapped) < 1e-4, "{}", gap(&kept, &wrapped));
}

#[test]
fn a_rack_survives_saving_and_a_portable_copy_points_only_inside() {
    let mut f = fx_rack(vec![fx_chain(C1, vec![late(8010, 0.5)])]);
    f.rack.as_mut().unwrap().macros.0[2].maps = vec![
        map(AutoTarget::Mix { fx_id: 8010 }, 0.0, 1.0),
        map(AutoTarget::Fx { fx_id: FX, param: format!("chain:{C1}:p") }, 0.0, 1.0),
        map(AutoTarget::ChanVol { id: A }, 0.0, 1.0),
    ];
    let p = through(vec![f.clone()]);
    let back = Project::from_json(serde_json::to_value(&p).unwrap()).unwrap();
    assert_eq!(back.find_fx(FX).unwrap().1, &f);
    let mut next = 100;
    let mut copy = portable(&f);
    assert_eq!(copy.id, 0);
    renumber(&mut copy, &mut || {
        next += 1;
        next
    });
    let r = copy.rack.as_ref().unwrap();
    let (chain, inner) = (r.chains[0].id, r.chains[0].fx[0].id);
    let targets: Vec<_> = r.macros.0[2].maps.iter().map(|m| m.target.clone()).collect();
    assert_eq!(targets, [AutoTarget::Mix { fx_id: inner }, AutoTarget::Fx { fx_id: copy.id, param: format!("chain:{chain}:p") }]);
}

#[test]
fn an_automated_macro_moves_a_chain_and_an_effect_inside_the_rack() {
    let song = |target: AutoTarget| {
        let mut f = fx_rack(vec![fx_chain(C1, vec![catalog::new_fx(8010, FxKind::Stereo, 128.0)])]);
        // at 0 the chain is silent, or the effect inside is all dry
        f.rack.as_mut().unwrap().macros.0[0].maps = vec![map(target, 0.0, VOL_UNITY)];
        let mut p = through(vec![f]);
        p.inserts[1].fx[0].rack.as_mut().unwrap().chains[0].fx[0].params.insert("width".into(), 0.0);
        p.automations.push(Automation {
            id: 8200,
            name: "m".into(),
            color: "#eba9cf".into(),
            target: AutoTarget::Macro { owner: FX, index: 0 },
            points: vec![AutoPoint::at(0.0, 1.0), AutoPoint::at(1.99, 1.0), AutoPoint::at(2.0, 0.0)],
        });
        let mut clip = p.clips[0].clone();
        (clip.id, clip.kind, clip.source, clip.len) = (8201, ClipKind::Auto, 8200, 4.0);
        p.clips.push(clip);
        render(&p)
    };
    let x = song(AutoTarget::Fx { fx_id: FX, param: format!("chain:{C1}:v") });
    let (a, b) = x.split_at(x.len() / 2);
    assert!(rms(a) > 1e-3 && rms(&b[b.len() / 4..]) < 1e-5, "{} {}", rms(a), rms(&b[b.len() / 4..]));
    // the same song with the mix held instead of automated differs only once the macro moves
    let moved = song(AutoTarget::Mix { fx_id: 8010 });
    assert!(rms(&moved[moved.len() / 2..]) > 1e-3, "the sound goes on when only the mix goes to dry");
}

// The same native PutChannel op as the UI: eight values travel together and mappings settle.
#[test]
fn variations_roundtrip_and_recall_together() {
    let c = with_macro(layers(), 0.2, vec![map(AutoTarget::ChanVol { id: A }, 0.0, 0.8)]);
    let e = Engine::new(song(Some(c), &[]), Arc::new(NoPlugins));
    let mut c = e.project().channel(RACK).unwrap().clone();
    let ChannelSrc::Rack { rack } = &mut c.src else { unreachable!() };
    rack.macros.0[1].maps = vec![map(AutoTarget::ChanPan { id: B }, 0.0, 1.0)];
    rack.variations = vec![
        MacroVariation { name: "Verse".into(), values: [0.2, 0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
        MacroVariation { name: "Drop".into(), values: [0.9, 0.7, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6] },
    ];
    e.apply(&[ops::Op::PutChannel { channel: c, index: None }], false, None).unwrap();
    let before = e.project();
    let mut c = before.channel(RACK).unwrap().clone();
    let ChannelSrc::Rack { rack } = &mut c.src else { unreachable!() };
    for (m, value) in rack.macros.0.iter_mut().zip(rack.variations[1].values) {
        m.value = value;
    }
    e.apply(&[ops::Op::PutChannel { channel: c, index: None }], false, None).unwrap();
    let after = e.project();
    assert!((after.channel(A).unwrap().vol - 0.72).abs() < 1e-6);
    assert!((after.channel(B).unwrap().pan - 0.4).abs() < 1e-6);
    let back = Project::from_json(serde_json::to_value(&after).unwrap()).unwrap();
    assert_eq!(back.channels, after.channels);
    assert!(e.undo());
    assert_eq!(e.project().channels, before.channels);
}

#[test]
fn effect_rack_variations_survive_portable_preset_and_old_projects_default_empty() {
    let mut f = fx_rack(vec![fx_chain(C1, vec![catalog::new_fx(8010, FxKind::Reverb, 128.0)])]);
    let old = serde_json::to_value(&f).unwrap();
    let old: Fx = serde_json::from_value(old).unwrap();
    assert!(old.rack.unwrap().variations.is_empty());
    f.rack.as_mut().unwrap().variations = vec![MacroVariation { name: "Space".into(), values: [0.5; MACROS] }];
    let mut portable: Fx = serde_json::from_value(serde_json::to_value(portable(&f)).unwrap()).unwrap();
    let mut id = 9001;
    renumber(&mut portable, &mut || {
        id += 1;
        id
    });
    assert_eq!(portable.rack.unwrap().variations, f.rack.unwrap().variations);
}

#[test]
fn duplicate_variations_are_refused_without_editing_the_project() {
    let e = Engine::new(song(Some(layers()), &[]), Arc::new(NoPlugins));
    let before = e.project();
    let mut c = before.channel(RACK).unwrap().clone();
    let ChannelSrc::Rack { rack } = &mut c.src else { unreachable!() };
    rack.variations = vec![MacroVariation { name: "One".into(), values: [0.5; MACROS] }; 2];
    assert!(e.apply(&[ops::Op::PutChannel { channel: c, index: None }], false, None).is_err());
    assert_eq!(e.project().channels, before.channels);
}
