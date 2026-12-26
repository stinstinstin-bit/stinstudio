// Non-overlapping FL-style "Split by channel" planner: splits a multi-channel pattern into one
// pattern per used channel, reuses completely empty default tracks below if available, and inserts
// fresh tracks below otherwise so existing clips on lower tracks are never overlapped. Destination
// tracks with default names also receive the channel's name, icon and semantic role colour.
import type { Channel, Clip, Id, Op, Pattern, Project, Track } from '../api/types';
import { channelIcon, type SourceOf } from '../ui/instIcons';
import { insertTrackOps, newTrack } from './clipOps';
import { isInRolePalette, nextRoleColor } from './color';
import { barOf, laneFieldsOf } from './pattern';
import { isDefaultTrackName } from './smartTrack';

export interface SplitPlan {
  ops: Op[];
  made: Pattern[];
  /** Track indices where new lanes were inserted (in order of insertion, for shifting UI state). */
  inserted: { at: number; newId: Id }[];
}

function freshPatternName(existing: ReadonlySet<string>, base: string): string {
  if (!existing.has(base)) return base;
  for (let k = 2; ; k++) {
    const cand = `${base} ${k}`;
    if (!existing.has(cand)) return cand;
  }
}

/** Whether lane `idx` is an untouched empty slot that Split by channel may reuse without shifting. */
function isReusableEmptyLane(p: Project, idx: number, ignorePatId: Id): boolean {
  const tr = p.tracks[idx];
  if (!tr) return false;
  if (!isDefaultTrackName(tr.name) || tr.insert !== 0 || tr.icon) return false;
  return !p.clips.some(c => c.track === idx && !(c.kind === 'pat' && c.ref === ignorePatId));
}

/** Applies a minimal subset of track/clip/automation ops to our local working copy during planning. */
function applyLocalInsert(p: Project, at: number, newId: Id): Op[] {
  const ops = insertTrackOps(p, at, newId);
  // Use the very ops that will be committed. Never mutate an earlier op or the source project.
  let slot = at;
  for (const op of ops) {
    if (op.op === 'putTrack') p.tracks[slot++] = op.track;
    if (op.op === 'putClips') {
      const moved = new Map(op.clips.map(c => [c.id, c]));
      p.clips = p.clips.map(c => moved.get(c.id) ?? c);
    }
    if (op.op === 'putAutomation' && p.automations) {
      const i = p.automations.findIndex(a => a.id === op.automation.id);
      if (i >= 0) p.automations[i] = op.automation;
    }
  }
  return ops;
}

export function planSplitByChannel(
  project: Project,
  pt: Pattern,
  allocId: () => Id,
): SplitPlan | null {
  const byChannel = new Map<Id, Pattern['notes']>();
  for (const n of pt.notes) {
    const row = byChannel.get(n.ch);
    if (row) row.push({ ...n });
    else byChannel.set(n.ch, [{ ...n }]);
  }
  const used = (project.channels ?? []).filter(c => byChannel.has(c.id));
  if (used.length < 2) return null;

  // Only these two arrays change in place. Clip moves replace the array.
  const work = { ...project, tracks: project.tracks.slice(), automations: project.automations?.slice() };
  const srcs = new Map(work.sources.map(s => [s.id, s]));
  const srcOf: SourceOf = id => srcs.get(id);

  const patNames = new Set(work.patterns.map(p => p.name));
  const usedColors = work.tracks.map(t => t.color);
  const ops: Op[] = [];
  const made: Pattern[] = [];
  const chanMeta: { ch: Channel; role: string; color: string }[] = [];

  for (const c of used) {
    const role = channelIcon(c, srcOf);
    const color = isInRolePalette(role, c.color) ? c.color : nextRoleColor(role, usedColors);
    usedColors.push(color);
    const name = freshPatternName(patNames, `${pt.name} – ${c.name}`);
    patNames.add(name);
    const np: Pattern = {
      id: allocId(),
      name,
      color,
      len: pt.len,
      minLen: pt.minLen ?? barOf(pt),
      bar: barOf(pt),
      swing: pt.swing,
      notes: byChannel.get(c.id)!,
      ...laneFieldsOf(pt, c.id),
    };
    // the channel's controller lanes go with its notes
    const cc = (pt.cc ?? []).filter(l => l.ch === c.id).map(l => ({ ...l, points: l.points.map(q => ({ ...q })) }));
    if (cc.length) np.cc = cc;
    made.push(np);
    chanMeta.push({ ch: c, role, color });
    ops.push({ op: 'putPattern', pattern: np });
  }

  const inserted: { at: number; newId: Id }[] = [];
  const sourceTracks = [...new Set(work.clips.filter(c => c.kind === 'pat' && c.ref === pt.id).map(c => c.track))]
    .sort((a, b) => b - a); // descending so inserting below a lower track never shifts higher source tracks

  for (const t0 of sourceTracks) {
    // Ensure lanes t0 + 1 .. t0 + made.length - 1 are free without overlapping existing clips.
    for (let k = 1; k < made.length; k++) {
      const slot = t0 + k;
      if (slot >= work.tracks.length) {
        const nt = newTrack(allocId(), work.tracks.length);
        work.tracks.push(nt);
        ops.push({ op: 'putTrack', track: nt });
      } else if (!isReusableEmptyLane(work, slot, pt.id)) {
        const newId = allocId();
        ops.push(...applyLocalInsert(work, slot, newId));
        inserted.push({ at: slot, newId });
      }
    }

    // Auto-name, colour and icon destination tracks that still have default names.
    // Emit immediately (before later insertions shift contents across slot IDs).
    for (let k = 0; k < made.length; k++) {
      const idx = t0 + k;
      const tr = work.tracks[idx];
      if (!tr) continue;
      const { ch, role, color } = chanMeta[k];
      if (isDefaultTrackName(tr.name)) {
        const updated: Track = { ...tr, name: ch.name, color, icon: tr.icon ?? role };
        work.tracks[idx] = updated;
        ops.push({ op: 'putTrack', track: updated });
      }
    }
  }

  // Replace all original clips of `pt` (now at their post-shift track indices) with the split clips.
  const oldClips = work.clips.filter(c => c.kind === 'pat' && c.ref === pt.id);
  const newClips: Clip[] = [];
  for (const c of oldClips) {
    for (let k = 0; k < made.length; k++) {
      newClips.push({ ...c, id: allocId(), track: c.track + k, ref: made[k].id });
    }
  }
  if (oldClips.length) {
    ops.push({ op: 'removeClips', ids: oldClips.map(c => c.id) }, { op: 'putClips', clips: newClips });
  }
  ops.push({ op: 'removePattern', id: pt.id });

  return { ops, made, inserted };
}
