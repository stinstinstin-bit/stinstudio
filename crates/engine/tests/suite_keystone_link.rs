//! Keystone's Link through the engine: a Follower channel plays over the chords a Leader channel
//! plays, in a render as live (one Link bus per song).

use std::sync::Arc;

use wave_engine::*;

const LEAD: Id = 5100;
const FOL: Id = 5200;

fn engine() -> Arc<Engine> {
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    p.key = Some(9);
    for (id, name) in [(LEAD, "Chords"), (FOL, "Bass")] {
        p.channels.push(Channel::new(id, name, "#9b7bff", ChannelSrc::Synth { synth: SynthState::default() }));
    }
    Engine::new(p, Arc::new(NoPlugins))
}

fn set_link(e: &Engine, chan: Id, link: f64) {
    // the Leader plays Epic minor's chords; the Follower a sub bass over its own Slot A (another
    // progression) unless it follows
    let params: std::collections::BTreeMap<String, f64> = if chan == LEAD {
        vec![("gen", 1.0), ("slot_a", 2.0), ("link", link)]
    } else {
        vec![("gen", 2.0), ("slot_a", 5.0), ("bass_style", 8.0), ("link", link)]
    }
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    let k = KeystoneState { params, ..Default::default() };
    e.apply(&[Op::PutKeystone { chan_id: chan, keystone: Some(k) }], false, None).unwrap();
}

#[test]
fn a_follower_plays_over_the_leaders_chords() {
    let e = engine();
    set_link(&e, LEAD, 1.0);
    set_link(&e, FOL, 0.0);
    let alone = e.render(0.0, 16.0, 0.5, 48_000).unwrap();
    set_link(&e, FOL, 2.0);
    let linked = e.render(0.0, 16.0, 0.5, 48_000).unwrap();
    let diff = alone.iter().zip(&linked).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(diff > 1e-3, "the Follower changes its notes to the Leader's chords ({diff})");
    // with the Leader's Link off, the Follower has nothing to follow and plays its own
    set_link(&e, LEAD, 0.0);
    let unled = e.render(0.0, 16.0, 0.5, 48_000).unwrap();
    let back = alone.iter().zip(&unled).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(back < 1e-4, "no Leader: the Follower plays as before ({back})");
}

#[test]
fn teach_names_the_chords_keystone_plays_in_its_key() {
    let e = engine();
    set_link(&e, LEAD, 0.0);
    let p = e.project();
    let s = p.stin.keystone.get(&LEAD).cloned().unwrap();
    let (key, bars) = wave_engine::dsp::suite::kstudio::teach(&s, &p, LEAD, 4);
    assert!(key.starts_with("A "), "{key}");
    assert_eq!(bars.len(), 4);
    assert!(bars.iter().all(|b| !b.name.is_empty() && b.name != "—"), "{bars:?}");
    assert!(bars.iter().filter(|b| b.numeral.is_some()).count() >= 3, "{bars:?}");
}
