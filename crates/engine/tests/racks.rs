//! StinStudio racks: channels played as one instrument, and macros that move several parameters.

use std::sync::Arc;
use wave_engine::rack::*;
use wave_engine::*;

const SR: u32 = 48000;
const A: Id = 7001;
const B: Id = 7002;
const RACK: Id = 7010;

fn synth(id: Id) -> Channel {
    Channel::new(id, "S", "#4f8ef7", ChannelSrc::Synth { synth: poly::preset_state("Pad Warm").unwrap() })
}

fn rack(chains: Vec<RackChain>, mode: RackMode) -> Channel {
    Channel::new(RACK, "Rack", "#9b7cf8", ChannelSrc::Rack { rack: RackState { mode, chains, macros: Macros::default() } })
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
        color: "#e0a44a".into(),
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
