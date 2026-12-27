// Channel Rack window logic: how wide the window wants to be, where a channel moves.
import type { Channel, Id, Note, Pattern, StinProject } from '../api/types';
import { gridW, isRollRow, keyOf, laneUnitOf, loop16Of, stepSpans } from './pattern';
import { placer } from './feel';

/**
 * The widest grid the window grows to on its own, in steps (16 bars). In practice the screen is
 * the limit: the window grows until it spans it, and only then does the grid scroll.
 */
export const RACK_FIT_STEPS = 256;
/** Docked at its automatic width, the rack shows at most one bar (FL); a longer pattern scrolls (it shares the row with the Playlist). */
export const RACK_DOCK_FIT_STEPS = 16;

/**
 * The Channel Rack's width (px) for a pattern of `steps` steps: exactly the pattern at step width
 * `cw` (2 bars show 2 bars), at most `RACK_FIT_STEPS` steps' worth, then no more than `room` (the
 * space to the screen's right edge) and no less than `min`. `left`: the channel strip; `pad`:
 * the frame around the grid. The greyed steps past the pattern (a click there lengthens it) show
 * when the user drags the window wider, as in FL; the fit no longer adds a greyed bar of its own.
 */
export function rackFitWidth(steps: number, o: { left: number; cw: number; pad: number; min: number; room: number }): number {
  const shown = Math.min(steps, RACK_FIT_STEPS);
  const want = o.left + gridW(shown, o.cw) + o.pad;
  return Math.round(Math.max(o.min, Math.min(want, o.room)));
}

/**
 * A width the user drags the floating rack to, snapped to the grid (FL): the nearest width that
 * shows whole beats (4 steps), so the window never ends in a cut-off step. Kept within `min`
 * and `max` (the screen), in beats while those allow it.
 */
export function rackSnapWidth(w: number, o: { left: number; cw: number; pad: number; min: number; max: number }): number {
  const at = (beats: number) => o.left + gridW(beats * 4, o.cw) + o.pad;
  const beat = at(2) - at(1);
  let n = Math.max(1, Math.round((w - at(1)) / beat) + 1);
  while (n > 1 && at(n) > o.max) n--;
  while (at(n) < o.min && at(n + 1) <= o.max) n++;
  return Math.round(Math.max(o.min, Math.min(at(n), o.max)));
}

/**
 * The docked Channel Rack's width (px) when the user has not set one: the pattern's own steps
 * (no greyed extra bar) at the compact step width `cw`, no less than `min`. Docked, the rack shares
 * the row with the Playlist, so it takes what the beat needs, up to `RACK_DOCK_FIT_STEPS` (a 4-bar
 * pattern took over 1000 px and left the Playlist at its minimum); the grid scrolls for longer ones.
 */
export function rackDockFitWidth(steps: number, o: { left: number; cw: number; pad: number; min: number }): number {
  return Math.round(Math.max(o.min, o.left + gridW(Math.min(Math.max(steps, 1), RACK_DOCK_FIT_STEPS), o.cw) + o.pad));
}

/**
 * Where a window of width `w` at `x` goes so that it stays on a screen `screen` px wide with
 * `margin` px to spare: it keeps its place while it fits and slides left when it has grown past
 * the right edge (the Channel Rack widening with its pattern).
 */
export function fitOnScreen(x: number, w: number, screen: number, margin = 10): { x: number; w: number } {
  const ww = Math.min(w, Math.max(0, screen - 2 * margin));
  return { x: Math.max(margin, Math.min(x, screen - margin - ww)), w: ww };
}

/** Alt+↑ / ↓: the index channel `i` of `n` moves to by `d`, or null at the top / bottom. */
export function moveIndex(i: number, n: number, d: number): number | null {
  const to = i + d;
  return i < 0 || to < 0 || to >= n || to === i ? null : to;
}

/** Convert a gap in the current list to the index after removing the dragged channel. */
export function rackMoveIndex(from: number, slot: number): number | null {
  if (from < 0) return null;
  const index = slot > from ? slot - 1 : slot;
  return index === from ? null : index;
}

/** A sample dropped near a row boundary creates a channel. The middle replaces its sound. */
export function rackSampleDrop(offset: number, height: number): 'before' | 'after' | 'replace' {
  const edge = Math.min(6, height / 4);
  if (offset < edge) return 'before';
  if (offset >= height - edge) return 'after';
  return 'replace';
}

/** Sorted activity intervals, built lazily for visible rows. Prefix ends keep a held
 * note lit through shorter overlapping notes without scanning chords every frame. */
function activityIndex(notes: Note[], channel: Channel, place: ReturnType<typeof placer>, loop: number, unit: number) {
  const events: { start: number; end: number }[] = [];
  for (const n of notes) {
    if (n.muted || n.slide || n.v === 0 || (loop && n.step >= loop - 1e-4)) continue;
    const key = keyOf(n, channel), f = channel.func;
    if (f && (key < f.keyLo || key > f.keyHi)) continue;
    const { step: start, len, vel } = place(channel.id, key, f?.swing ?? 0, { step: n.step, len: n.len, vel: n.v ?? 1 });
    if (vel === 0) continue;
    // Give step triggers a short pulse, even for adjacent hits.
    events.push({ start, end: start + (n.trig ? Math.min(unit * .65, .65) : len) });
  }
  events.sort((a, b) => a.start - b.start);
  for (let i = 1; i < events.length; i++) events[i].end = Math.max(events[i].end, events[i - 1].end);
  return (pos: number) => {
    const at = loop > 0 ? pos % loop : pos;
    let lo = 0, hi = events.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (events[mid].start <= at) lo = mid + 1;
      else hi = mid;
    }
    return lo > 0 && at < events[lo - 1].end;
  };
}

/** One snapshot per pattern edit. Scrolling and graph changes reuse the visible rows' widths. */
export function rackRows(p: Pattern, channels: readonly Channel[], stin?: StinProject) {
  const place = placer({ stin }, p);
  const grouped = new Map<Id, Note[]>();
  for (const n of p.notes) {
    const row = grouped.get(n.ch);
    if (row) row.push(n);
    else grouped.set(n.ch, [n]);
  }
  return new Map(channels.map(c => {
    const notes = grouped.get(c.id) ?? [], unit = laneUnitOf(p, c.id);
    const roll = isRollRow(notes, c, unit);
    let spans: number[] | undefined;
    const loop = loop16Of(p, c.id);
    let activity: ReturnType<typeof activityIndex> | undefined;
    const activeAt = (pos: number) => pos >= 0 && notes.length > 0 &&
      (activity ??= activityIndex(notes, c, place, loop, unit))(pos);
    return [c.id, { notes, unit, roll, loop, activeAt, spans: () => spans ??= stepSpans(notes, unit) }];
  }));
}

export type RackRows = ReturnType<typeof rackRows>;
