// Playlist track groups (FL Studio 20.8's "Group with above track") and the invariants every
// batch of ops ends with (`normalizeGroups`, the port of `ops::normalize_groups`).
//
// A group is positional: a track flagged `grouped` belongs to the nearest track above it that is
// not grouped (the group's first track, which leads it). So groups are always contiguous, one
// level deep, and lane reorders that move a track's data between slots (ids stay with their slots,
// lib/clipOps.ts) carry the membership along with the rest of the lane.
import type { Clip, Id, Op, Project, Track } from '../api/types';
import { relinkConsolidated } from './clipOps';

/** Height of a sub-track while its group is folded: a strip that still shows where its clips are. */
export const FOLDED_H = 12;

/** Engine `ops::normalize_groups`: a clip group needs two clips; the first track is never a sub-track;
 *  only a track with sub-tracks stays folded. Copy on write: a changed clip or track is replaced (with its
 *  array), never mutated, so a project that shares objects with an older state (a gesture frame) is safe. */
export function normalizeGroups(p: Pick<Project, 'clips' | 'tracks'>): void {
  if (p.clips.some(c => c.group != null)) {
    const n = new Map<Id, number>();
    for (const c of p.clips) if (c.group != null) n.set(c.group, (n.get(c.group) ?? 0) + 1);
    if ([...n.values()].some(k => k < 2)) {
      p.clips = p.clips.map(c => {
        if (c.group == null || n.get(c.group)! >= 2) return c;
        const { group: _g, ...rest } = c;
        return rest;
      });
    }
  }
  const ts = p.tracks;
  const bad = (t: Track, i: number) => (i === 0 && t.grouped) || (t.collapsed && !leads(ts, i));
  if (!ts.some(bad)) return;
  p.tracks = ts.map((t, i) => {
    if (!bad(t, i)) return t;
    const { grouped: _g, collapsed: _c, ...rest } = t;
    const keepG = i > 0 && t.grouped, keepC = t.collapsed && leads(ts, i);
    return { ...rest, ...(keepG ? { grouped: true } : {}), ...(keepC ? { collapsed: true } : {}) };
  });
}

/** Engine `RemoveTrack`: a group's first track removed, its first sub-track leads the group (and keeps the fold). */
export function promoteAfterRemoval(tracks: Track[], idx: number, gone: Track): void {
  const next = tracks[idx];
  if (gone.grouped || !next?.grouped) return;
  delete next.grouped;
  if (gone.collapsed) next.collapsed = true; else delete next.collapsed;
}

/** True when track `i` leads a group: not a sub-track itself, and the track below is one. */
export function leads(ts: readonly Track[], i: number): boolean {
  return !!ts[i] && !(i > 0 && ts[i].grouped) && !!ts[i + 1]?.grouped;
}
/** True when track `i` is a sub-track (the first track never is). */
export const isSub = (ts: readonly Track[], i: number) => i > 0 && !!ts[i]?.grouped;

/** The group's lanes around track `i`: `[first, last]` (first = the leading track); a lone track is `[i, i]`. */
export function groupSpan(ts: readonly Track[], i: number): [number, number] {
  let a = i;
  while (a > 0 && ts[a]?.grouped) a--;
  let b = a;
  while (b + 1 < ts.length && ts[b + 1].grouped) b++;
  return [a, b];
}

/** Per lane: its group's first track (itself when it leads or stands alone). One pass. */
export function groupHeads(ts: readonly Track[]): Int32Array {
  const out = new Int32Array(ts.length);
  let head = 0;
  for (let i = 0; i < ts.length; i++) { if (!isSub(ts, i)) head = i; out[i] = head; }
  return out;
}

/** Per lane: true while it is a sub-track of a folded group (drawn as a `FOLDED_H` strip). */
export function foldedLanes(ts: readonly Track[]): boolean[] {
  const heads = groupHeads(ts);
  return ts.map((_, i) => isSub(ts, i) && !!ts[heads[i]].collapsed);
}

/** The lane heights the Playlist draws: a folded sub-track is a strip, every other lane its own `h`. */
export function laneHeights(ts: readonly Track[]): number[] {
  const f = foldedLanes(ts);
  return ts.map((t, i) => (f[i] ? FOLDED_H : t.h));
}

/** The lanes as blocks a move keeps together: a group (its first track and sub-tracks) or a lone track. */
export function blocks(ts: readonly Track[]): [number, number][] {
  const out: [number, number][] = [];
  for (let i = 0; i < ts.length;) { const [a, b] = groupSpan(ts, i); out.push([a, b]); i = b + 1; }
  return out;
}

/** The track with its membership written out (false, not absent): the store merges a put into the
 *  lane it lands on, so an absent flag would keep the slot's old one until the engine answers. */
export function withMembership(t: Track, grouped: boolean, collapsed = !!t.collapsed): Track {
  return { ...t, grouped, collapsed };
}

/**
 * The lanes rearranged: `order[k]` is the old index of the lane that ends up at index k, and
 * `grouped[k]` its membership there. Ids stay with their slots (the op set has no reorder): each
 * slot whose content changes takes the data of the lane that lands there, its clips follow, and a
 * track-volume automation follows its lane to the slot's id. Like `insertTrackOps`, one batch.
 */
export function reorderTrackOps(p: Project, order: readonly number[], grouped: readonly boolean[]): Op[] {
  const ts = p.tracks, n = ts.length;
  if (order.length !== n) return [];
  const newIndex = new Map(order.map((old, k) => [old, k]));
  const ops: Op[] = [];
  for (let k = 0; k < n; k++) {
    const src = ts[order[k]], g = k > 0 && grouped[k];
    if (order[k] === k && !!src.grouped === g) continue;
    ops.push({ op: 'putTrack', track: withMembership({ ...src, id: ts[k].id }, g) });
  }
  const moved = p.clips.filter(c => newIndex.get(c.track) !== c.track).map(c => ({ ...c, track: newIndex.get(c.track)! }));
  if (moved.length) ops.push({ op: 'putClips', clips: moved });
  // the Session columns follow their lanes (one batch: two columns may swap)
  const slots = (p.stin?.session?.slots ?? []).filter(s => newIndex.get(s.clip.track) !== s.clip.track).map(s => ({ ...s, clip: { ...s.clip, track: newIndex.get(s.clip.track)! } }));
  if (slots.length) ops.push({ op: 'putSessionSlots', slots });
  for (const au of p.automations ?? []) {
    const t = au.target;
    if (t.kind !== 'trackVol') continue;
    const old = ts.findIndex(tr => tr.id === t.id);
    if (old < 0) continue;
    const id = ts[newIndex.get(old)!].id;
    if (id !== t.id) ops.push({ op: 'putAutomation', automation: { ...au, target: { kind: 'trackVol', id } } });
  }
  return relinkConsolidated(p, ops, old => ts[newIndex.get(old)!].id);
}

const ident = (n: number) => Array.from({ length: n }, (_, k) => k);

/**
 * Track `from` dragged to the gap before lane `gap` (0 = above the first, n = below the last), keeping
 * every group one block:
 * - a group's first track takes its sub-tracks along and lands between blocks: dropped inside another
 *   group it goes past it (below it moving down, above it moving up);
 * - any other track moves alone: dropped inside a group it joins it; a sub-track dropped at the end of a
 *   group stays in that group; anywhere else the track stands alone.
 * Returns `null` when nothing changes.
 */
export function planTrackMove(ts: readonly Track[], from: number, gap: number): { order: number[]; grouped: boolean[] } | null {
  const n = ts.length;
  if (from < 0 || from >= n) return null;
  gap = Math.max(0, Math.min(n, gap));
  const flags = ts.map((_, i) => isSub(ts, i));
  const [a, b] = leads(ts, from) ? groupSpan(ts, from) : [from, from];
  if (gap >= a && gap <= b + 1) return null; // dropped where it is
  const all = ident(n), moving = all.slice(a, b + 1), rest = all.filter(k => k < a || k > b);
  // the gap's place among the lanes that stay
  let at = rest.findIndex(k => k >= gap);
  if (at < 0) at = rest.length;
  let mine: boolean[];
  if (a !== b) {
    const after = rest[at];
    if (after != null && flags[after]) {
      const [ga, gb] = groupSpan(ts, after);
      at = gap > b ? rest.indexOf(gb) + 1 : rest.indexOf(ga);
    }
    mine = moving.map(k => flags[k]);
  } else {
    const before = rest[at - 1], after = rest[at];
    mine = [(after != null && flags[after]) || (flags[from] && before != null && flags[before])];
  }
  const order = [...rest.slice(0, at), ...moving, ...rest.slice(at)];
  const grouped = order.map(k => (k >= a && k <= b ? mine[k - a] : flags[k]));
  grouped[0] = false;
  if (order.every((k, i) => k === i) && grouped.every((g, i) => g === flags[i])) return null;
  return { order, grouped };
}

/**
 * Move up / Move down (the lane menu) as blocks: a group's first track moves its group past the
 * neighbouring block; a sub-track moves one lane inside its group (not out of it: "Group with above
 * track" does that); a lone track moves past the neighbouring block (a whole group). `null` = at the edge.
 */
export function planStep(ts: readonly Track[], i: number, d: -1 | 1): { order: number[]; grouped: boolean[] } | null {
  const n = ts.length;
  if (i < 0 || i >= n) return null;
  if (isSub(ts, i)) {
    const [a, b] = groupSpan(ts, i), j = i + d;
    if (j <= a || j > b) return null;
    const order = ident(n); order[i] = j; order[j] = i;
    return { order, grouped: order.map(k => isSub(ts, k)) };
  }
  const bs = blocks(ts), k = bs.findIndex(([a]) => a === i), other = bs[k + d];
  if (!other) return null;
  return planTrackMove(ts, i, d < 0 ? other[0] : other[1] + 1);
}

/**
 * "Group with above track" (FL, the lane menu or Right-click+G): track `i` becomes a sub-track of the group above
 * it, or of the lone track above (which then leads a new group); a track leading a group of its own brings its
 * sub-tracks (the groups merge). On a sub-track it leaves the group: the sub-tracks below it leave with it, led
 * by it, so every group stays one block.
 * Returns the tracks to put.
 */
export function toggleGroupAbove(ts: readonly Track[], i: number): Track[] {
  if (i <= 0 || i >= ts.length) return [];
  if (isSub(ts, i)) {
    // leaving: this lane and the sub-tracks below it would follow the lane above; this lane leads them instead
    return [withMembership(ts[i], false, !!ts[groupHeads(ts)[i]].collapsed && !!ts[i + 1]?.grouped)];
  }
  // a track leading a group of its own takes it along: the groups merge into the one above
  return [withMembership(ts[i], true, false)];
}

/** The ops that fold or unfold the group led by track `i` (view state: no undo step, like a height). */
export function setFolded(ts: readonly Track[], i: number, folded: boolean): Track[] {
  return leads(ts, i) && !!ts[i].collapsed !== folded ? [withMembership(ts[i], false, folded)] : [];
}

/** The lanes of the group of track `i`. */
export function groupLanes(ts: readonly Track[], i: number): number[] {
  const [a, b] = groupSpan(ts, i);
  return ident(b - a + 1).map(k => a + k);
}

/** Clips on lanes `lanes` (e.g. to select every clip of a group). */
export const clipsOnLanes = (clips: readonly Clip[], lanes: readonly number[]) => {
  const s = new Set(lanes);
  return clips.filter(c => s.has(c.track));
};
