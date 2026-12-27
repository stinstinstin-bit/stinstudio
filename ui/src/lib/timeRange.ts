// A stretch of time across tracks (Ableton's time selection): what lies in it can be copied, cut,
// repeated and deleted, clips cut at its edges. Pure: the ops; state/timeSel.ts commits them.
import type { Clip, Id, Op, Project } from '../api/types';
import { sliceClip, TOTAL } from './clipOps';
import { ownCopies } from './instrumentTracks';

/** Beats `a`..`b` on the tracks `t0`..`t1` (indices, both included). */
export interface TimeRange { a: number; b: number; t0: number; t1: number }
/** What was copied: clips from beat 0 and track 0 on, and how long the copied time was (its silence too). */
export interface TimeClip { len: number; tracks: number; clips: Clip[] }

const EPS = 1e-6;
const inside = (c: Clip, r: TimeRange) => c.track >= r.t0 && c.track <= r.t1 && c.start < r.b - EPS && c.start + c.len > r.a + EPS;

/** The parts of the clips in `r`, cut at its edges, counted from its start. Their ids are the originals'. */
export function copyTime(p: Project, r: TimeRange): TimeClip {
  const clips = p.clips.filter(c => inside(c, r)).map(c => {
    let x: Clip = { ...c };
    x = sliceClip(x, r.a, x.id)?.[1] ?? x;
    x = sliceClip(x, r.b, x.id)?.[0] ?? x;
    return { ...x, start: x.start - r.a, track: x.track - r.t0 };
  });
  return { len: r.b - r.a, tracks: r.t1 - r.t0 + 1, clips };
}

/** The ops that empty `r`: clips in it go, clips over its edges keep what lies outside. */
export function clearTime(p: Project, r: TimeRange, alloc: () => Id): Op[] {
  const gone: Id[] = [], puts: Clip[] = [], rights: Clip[] = [];
  for (const c of p.clips) {
    if (!inside(c, r)) continue;
    const left = sliceClip(c, r.a, 0)?.[0], right = sliceClip(c, r.b, left ? alloc() : c.id)?.[1];
    if (left) puts.push(left);
    if (right) (left ? rights : puts).push(right);
    if (!left && !right) gone.push(c.id);
  }
  // both sides of a clip cut in the middle: the right one has notes of its own from now on
  const own = ownCopies(p, rights, alloc), all = [...puts, ...own.clips];
  return [
    ...own.before,
    ...(all.length ? [{ op: 'putClips', clips: all } as Op] : []),
    ...(gone.length ? [{ op: 'removeClips', ids: gone } as Op] : []),
  ];
}

/**
 * The ops that put `t` at beat `at` from track `t0` on, `times` in a row, in place of what lies
 * there. Every copy has notes of its own. Tracks past the last one are left out.
 */
export function putTime(p: Project, t: TimeClip, at: number, t0: number, alloc: () => Id, times = 1): { ops: Op[]; ids: Id[]; end: number } {
  const end = Math.min(TOTAL, at + t.len * times), last = Math.min(p.tracks.length, t0 + t.tracks) - 1;
  if (!(end > at)) return { ops: [], ids: [], end: at };
  const copies: Clip[] = [];
  for (let k = 0; k < times; k++) {
    // a group copied stays a group, apart from the first
    const groups = new Map<Id, Id>();
    for (const c of t.clips) {
      const start = at + k * t.len + c.start, track = t0 + c.track;
      if (track > last || start >= end - EPS) continue;
      let group = c.group;
      if (group != null) { if (!groups.has(group)) groups.set(group, alloc()); group = groups.get(group); }
      copies.push({ ...c, id: alloc(), start, track, len: Math.min(c.len, end - start), ...(group != null ? { group } : {}) });
    }
  }
  const own = ownCopies(p, copies, alloc);
  return {
    ops: [...clearTime(p, { a: at, b: end, t0, t1: last }, alloc), ...own.before, ...(own.clips.length ? [{ op: 'putClips', clips: own.clips } as Op] : [])],
    ids: own.clips.map(c => c.id), end,
  };
}
