// *Consolidate track* (FL's "Consolidate this track", Ableton's Freeze) and *Unfreeze*, as the
// engine decides them (crates/engine/src/engine/render.rs `consolidate_clips`, `freezable_channels`,
// `consolidated_track`, `unfreeze_ops`; ops.rs `thaw_played`). The mock and the track menu use these.
import type { Channel, Clip, Id, Op, Project } from '../api/types';

/** The clips a consolidate of track `track` renders: those that play there (not muted, not automation). */
export const consolidateClips = (p: Project, track: number): Clip[] =>
  p.clips.filter(c => c.track === track && !c.muted && c.kind !== 'auto');

const notesOf = (p: Project, ref: Id) => p.patterns.find(x => x.id === ref)?.notes ?? [];

/** The channels a consolidate of `picked` (already muted in `p`) freezes: those with notes in a picked pattern clip
 *  that no unmuted pattern clip plays any more, not frozen already. */
export function freezableChannels(p: Project, picked: Clip[]): Id[] {
  const plays = (ch: Id) => p.clips.some(c => c.kind === 'pat' && !c.muted && c.track < p.tracks.length && notesOf(p, c.ref).some(n => n.ch === ch));
  const out: Id[] = [];
  for (const c of picked.filter(x => x.kind === 'pat')) {
    for (const n of notesOf(p, c.ref)) {
      const ch = (p.channels ?? []).find(x => x.id === n.ch);
      if (!out.includes(n.ch) && ch && !ch.frozen && !plays(n.ch)) out.push(n.ch);
    }
  }
  return out;
}

/** The consolidated track `track` stands for: itself when it is one, else the last track consolidated from it. */
export function consolidatedTrack(p: Project, track: number): number | null {
  const t = p.tracks[track]; if (!t) return null;
  if (t.consolidated) return track;
  for (let k = p.tracks.length - 1; k >= 0; k--) if (p.tracks[k].consolidated?.track === t.id) return k;
  return null;
}

const unfrozen = (c: Channel): Channel => { const { frozen: _, ...rest } = c; return rest as Channel; };

/** The edit *Unfreeze* applies: the muted clips play again, the frozen channels (and any frozen channel those clips
 *  play) are unfrozen, the consolidated track goes, and its audio with it when nothing else uses it. */
export function unfreezeOps(p: Project, track: number): Op[] {
  const t0 = p.tracks[track];
  if (!t0) throw new Error(`there is no track ${track + 1}`);
  const k = consolidatedTrack(p, track);
  if (k === null) throw new Error(`track '${t0.name}' was not consolidated: nothing to unfreeze`);
  const t = p.tracks[k], rec = t.consolidated!;
  const back = p.clips.filter(c => rec.clips.includes(c.id) && c.muted).map(c => ({ ...c, muted: false }));
  const plays = (ch: Id) => back.some(c => c.kind === 'pat' && notesOf(p, c.ref).some(n => n.ch === ch));
  const ops: Op[] = [];
  if (back.length) ops.push({ op: 'putClips', clips: back });
  for (const c of p.channels ?? []) if (c.frozen && (rec.channels.includes(c.id) || plays(c.id))) ops.push({ op: 'putChannel', channel: unfrozen(c), index: null });
  ops.push({ op: 'removeTrack', id: t.id });
  const mine = new Set(p.clips.filter(c => c.track === k && c.kind === 'audio').map(c => c.ref));
  for (const sid of mine) {
    const elsewhere = p.clips.some(c => c.track !== k && c.kind === 'audio' && c.ref === sid)
      || (p.channels ?? []).some(c => c.kind === 'sample' && c.source === sid)
      || (p.comps ?? []).some(cp => cp.takes.some(tk => tk.ref === sid));
    if (!elsewhere) ops.push({ op: 'removeSource', id: sid });
  }
  return ops;
}

/** ops.rs `thaw_played`: a frozen channel an unmuted pattern clip plays is unfrozen, in the same edit. Replaces
 *  `p.channels` (never mutates the channels it was given) and returns whether any changed. */
export function thawPlayed(p: Project): boolean {
  if (!p.channels?.some(c => c.frozen)) return false;
  const played = new Set<Id>();
  const slots = (p.stin?.session?.slots ?? []).map(s => s.clip);
  for (const c of [...p.clips, ...slots]) if (c.kind === 'pat' && !c.muted && c.track < p.tracks.length) for (const n of notesOf(p, c.ref)) played.add(n.ch);
  if (!p.channels.some(c => c.frozen && played.has(c.id))) return false;
  p.channels = p.channels.map(c => (c.frozen && played.has(c.id) ? unfrozen(c) : c));
  return true;
}
