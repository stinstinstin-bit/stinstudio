//! Chop Multi's memory on its Multi page: what the zone map holds in RAM and streams from disk,
//! its purged recordings and its underruns ([`Engine::chop_memory`]); Purge's loads on demand
//! (a played note asked for a purged recording's key: [`take_wanted`]) and "Purge again"
//! ([`Engine::chop_purge`]).

use super::*;

/// What a Chop channel's zone map holds (Chop's Multi page shows it).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChopMemory {
    /// Bytes in RAM: whole recordings, the heads of streamed ones, the rings streaming voices use.
    pub ram: u64,
    /// Bytes read from disk as the notes play (streamed recordings past their heads).
    pub disk: u64,
    /// Bytes every recording takes whole as 16-bit PCM (Stream Off, no Purge).
    pub full: u64,
    pub samples: u32,
    pub streamed: u32,
    pub purged: u32,
    pub zones: u32,
    /// Times a voice reached audio the disk had not delivered (it played silence).
    pub underruns: u64,
    /// Recordings held as their stream files (no decoded copy in memory) and still being
    /// written to disk.
    pub on_disk: u32,
    pub writing: u32,
}

impl Engine {
    /// Chop channel `chan`'s zone map figures; `None` while it plays no map.
    pub fn chop_memory(&self, chan: Id) -> Option<ChopMemory> {
        let c = self.core.lock();
        let parts = c.chop_stats.get(&chan)?;
        let ids = &c.chop_srcs.get(&chan)?.1;
        let on_disk = ids.iter().filter(|id| c.sources.is_held(**id)).count() as u32;
        // every part's map, added up
        let mut m = ChopMemory {
            ram: 0,
            disk: 0,
            full: 0,
            samples: 0,
            streamed: 0,
            purged: 0,
            zones: 0,
            underruns: 0,
            on_disk,
            writing: ids.iter().filter(|id| c.sources.is_writing(**id)).count() as u32,
        };
        for (_, st) in parts {
            m.ram += st.ram_now();
            m.disk += st.disk;
            m.full += st.full;
            m.samples += st.samples;
            m.streamed += st.streamed;
            m.purged += st.purged;
            m.zones += st.zones;
            m.underruns += st.underruns();
        }
        Some(m)
    }

    /// Purge again: channel `chan`'s zone map drops the recordings played notes loaded since
    /// the last purge (it holds what the song's notes reach). An error when the channel has no
    /// map with Purge on.
    pub fn chop_purge(&self, chan: Id) -> Result<(), EngineError> {
        let mut c = self.core.lock();
        let on = c
            .project
            .channel(chan)
            .and_then(crate::dsp::suite::cstudio::chop_state)
            .and_then(|v| v.multi.as_deref())
            .is_some_and(|m| m.purge);
        if !on {
            return Err(EngineError::Msg("the channel has no Chop zone map with Purge on".into()));
        }
        c.chop_live.remove(&chan);
        self.sync(&mut c, Dirty::default());
        Ok(())
    }
}

/// Keys played notes asked for on purged recordings since the last look: Purge loads what they
/// reach (the next sync builds the map with them). True when a map must be built again.
pub(crate) fn take_wanted(c: &mut Core) -> bool {
    use crate::dsp::suite::chop::parts::Parts;
    let mut again = false;
    let ids: Vec<Id> = c.chop_stats.keys().copied().collect();
    for id in ids {
        let Some(m) = c.project.channel(id).and_then(crate::dsp::suite::cstudio::chop_state).and_then(|v| v.multi.as_deref()) else {
            continue;
        };
        let (on, parts) = (m.purge, Parts::of(m));
        // each part asked for its own keys: back to the keys the song plays at the Chop
        let mut w = [0u64; 2];
        for (i, st) in &c.chop_stats[&id] {
            let mine = st.take_wanted();
            if mine != [0, 0] {
                let s = parts.song_bits(*i, mine);
                w = [w[0] | s[0], w[1] | s[1]];
            }
        }
        if !on || w == [0, 0] {
            continue;
        }
        let live = c.chop_live.entry(id).or_insert([0; 2]);
        let next = [live[0] | w[0], live[1] | w[1]];
        if next != *live {
            *live = next;
            again = true;
        }
    }
    again
}
