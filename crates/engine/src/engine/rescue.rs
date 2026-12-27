//! Getting the sound back when an instrument or effect hangs on the audio thread (see
//! `crate::part`): the part is found, switched off in the project and left out of every graph
//! until the user switches it on again. Nothing here waits for the hung thread.

use super::*;

/// A part inside one block for this long does not answer: far beyond any real block, well
/// below the two seconds after which the stream is given up.
const HUNG: std::time::Duration = std::time::Duration::from_millis(1000);

impl Engine {
    /// The audio thread stopped answering: switches off the parts it hangs in (an effect is
    /// bypassed, a channel muted; one undo step) and returns their names. Call it before
    /// [`Engine::create_rt`] makes the new stream. Empty: the hang was in no single part.
    pub fn rescue(&self) -> Vec<String> {
        let ids = self.shared.lock().parts.stuck(HUNG);
        let mut names = vec![];
        let mut ops = vec![];
        {
            let mut c = self.core.lock();
            for id in ids {
                if let Some((m, f)) = c.project.find_fx(id) {
                    names.push(f.plugin.as_ref().map_or_else(|| crate::catalog::type_name(f.kind).to_string(), |p| p.name.clone()));
                    ops.push(Op::PutFx { insert_id: m.id, fx: Fx { bypass: true, ..f.clone() }, index: None });
                } else if let Some(ch) = c.project.channel(id) {
                    names.push(ch.name.clone());
                    ops.push(Op::PutChannel { channel: Channel { mute: true, ..ch.clone() }, index: None });
                } else {
                    continue;
                }
                c.off.insert(id);
                self.factory.abandon(id);
            }
        }
        for op in ops {
            if let Err(e) = self.apply_labeled(&[op], false, None, Some("Switch off what stopped answering")) {
                log::error!("a hung part could not be shown as switched off: {e}");
            }
        }
        if !names.is_empty() {
            log::error!("the sound hung in {}; switched off", names.join(", "));
        }
        names
    }

    /// Parts of [`Engine::rescue`] the user switched on again (or whose project is gone) play
    /// again. Part of every sync.
    pub(crate) fn bring_back(&self, c: &mut Core, d: &mut Dirty) {
        if c.off.is_empty() {
            return;
        }
        let back: Vec<Id> = c
            .off
            .iter()
            .copied()
            .filter(|&id| match c.project.find_fx(id) {
                Some((_, f)) => !f.bypass,
                None => c.project.channel(id).is_none_or(|ch| !ch.mute),
            })
            .collect();
        for id in &back {
            c.off.remove(id);
            self.factory.allow(*id);
            // a hosted plugin has no instance since: made again below
            if c.plugs.remove(id).is_some() {
                send(c, Cmd::PlugRemove(*id));
                c.keystone.remove(id);
            }
            if c.live_fx.remove(id).is_some() {
                c.replace_fx.insert(*id);
            }
            c.fx_errors.remove(id);
        }
        if !back.is_empty() {
            self.shared.lock().parts.set_off(c.off.iter().copied());
            *d = Dirty { timeline: true, mixer: true, params: true };
        }
    }
}
