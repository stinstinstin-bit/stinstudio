//! The live screen's needs from the machine: pads that launch instead of playing a note, and a computer
//! that does not fall asleep in the middle of a show.

use std::collections::HashSet;
use std::process::{Child, Command};

use parking_lot::Mutex;
use wave_engine::midi::MidiMsg;

/// Pads (channel, key) that belong to the live screen; `learn`: the next one, whichever it is.
#[derive(Default)]
struct Pads {
    linked: HashSet<(u8, u8)>,
    learn: bool,
    /// Taken while they went down: their release is taken too, whatever changed meanwhile.
    down: HashSet<(u8, u8)>,
}
static PADS: Mutex<Option<Pads>> = Mutex::new(None);

/// The live screen opened, changed (`Some`) or closed (`None`).
pub fn set_pads(linked: Option<Vec<(u8, u8)>>, learn: bool) {
    let mut g = PADS.lock();
    let down = g.take().map(|p| p.down).unwrap_or_default();
    *g = match linked {
        Some(l) => Some(Pads { linked: l.into_iter().collect(), learn, down }),
        None if !down.is_empty() => Some(Pads { down, ..Default::default() }),
        None => None,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Pad {
    pub channel: u8,
    pub key: u8,
    pub on: bool,
}

/// A key press the live screen takes; it then never sounds.
pub fn take(raw: &[u8]) -> Option<Pad> {
    let mut g = PADS.lock();
    let p = g.as_mut()?;
    match MidiMsg::parse(raw)? {
        MidiMsg::NoteOn { ch, key, vel } if vel > 0 => {
            let at = (ch, key);
            (p.learn || p.linked.contains(&at)).then(|| {
                p.down.insert(at);
                Pad { channel: ch, key, on: true }
            })
        }
        MidiMsg::NoteOn { ch, key, .. } | MidiMsg::NoteOff { ch, key, .. } => {
            p.down.remove(&(ch, key)).then_some(Pad { channel: ch, key, on: false })
        }
        _ => None,
    }
}

static AWAKE: Mutex<Option<Child>> = Mutex::new(None);

/// Keeps the screen and the computer on while a show runs. macOS: its own `caffeinate`, tied to this
/// process, so nothing is left behind if the app goes. Elsewhere it does nothing. Says whether it holds.
pub fn stay_awake(on: bool) -> bool {
    let mut g = AWAKE.lock();
    if let Some(mut c) = g.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
    if on && cfg!(target_os = "macos") {
        *g = Command::new("/usr/bin/caffeinate").args(["-d", "-i", "-w", &std::process::id().to_string()]).spawn().ok();
    }
    g.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linked_pad_launches_and_never_sounds_and_the_others_play_on() {
        set_pads(None, false);
        assert_eq!(take(&[0x99, 36, 100]), None);
        set_pads(Some(vec![(9, 36)]), false);
        assert_eq!(take(&[0x99, 36, 100]), Some(Pad { channel: 9, key: 36, on: true }));
        assert_eq!(take(&[0x99, 38, 100]), None, "a pad that is not linked plays its drum");
        assert_eq!(take(&[0x90, 36, 100]), None, "the same key on another channel is the keyboard's");
        // closed while it is held: the release does not turn up alone at the instrument
        set_pads(None, false);
        assert_eq!(take(&[0x89, 36, 0]), Some(Pad { channel: 9, key: 36, on: false }));
        assert_eq!(take(&[0x89, 36, 0]), None);
        // learning takes any
        set_pads(Some(vec![]), true);
        assert!(take(&[0x90, 60, 1]).is_some_and(|p| p.on));
        assert!(take(&[0x90, 60, 0]).is_some_and(|p| !p.on), "a note-on of velocity 0 is a release");
        assert_eq!(take(&[0xB0, 1, 64]), None, "knobs stay knobs");
        set_pads(None, false);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_computer_is_kept_awake_only_while_asked() {
        assert!(stay_awake(true));
        assert!(!stay_awake(false));
    }
}
