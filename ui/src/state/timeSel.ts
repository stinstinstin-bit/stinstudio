// The time selection on the Playlist: a stretch of time across tracks to copy, cut, repeat, loop or
// delete as one (`U.timeSel`). The ops are lib/timeRange.
import { t } from '../lib/i18n';
import { fmtPos } from '../lib/format';
import { compiledSig } from '../lib/signatures';
import { clearTime, copyTime, putTime, type TimeClip, type TimeRange } from '../lib/timeRange';
import { commit } from './edit';
import { allocId, rawOf, S } from './store';
import { say, setU, U } from './ui';

let held: TimeClip | null = null;
/** Where the next paste goes when nothing is selected: after the last one. */
let next = 0;

export const timeSel = (): TimeRange | null => U.timeSel;
export const selectTime = (r: TimeRange | null) => setU(r ? { timeSel: r, sel: [] } : { timeSel: null });
/** A stretch of time was copied last (not clips): paste brings it. */
export const holdsTime = () => held != null;
/** Clips were copied after it: they are what paste brings now. */
export const forgetTime = () => { held = null; };
const pos = (b: number) => fmtPos(b, compiledSig(S.project.sigPoints));

export function copyTimeSel() {
  const r = U.timeSel; if (!r) return;
  held = copyTime(rawOf(S.project), r); next = r.b;
  say(t('a.ts.copied', { a: pos(r.a), b: pos(r.b) }));
}
export function deleteTimeSel(label = t('a.ts.delete')) {
  const r = U.timeSel; if (!r) return;
  const ops = clearTime(rawOf(S.project), r, allocId);
  if (ops.length) void commit(ops, label);
  say(t('a.ts.deleted', { a: pos(r.a), b: pos(r.b) }));
}
export function cutTimeSel() { copyTimeSel(); deleteTimeSel(t('a.ts.cut')); }

/** Puts the copied time at the selection, else after what was pasted last, and selects it. */
export function pasteTime(at = U.timeSel?.a ?? next, track = U.timeSel?.t0 ?? 0) {
  if (!held) return;
  const { ops, end } = putTime(rawOf(S.project), held, at, track, allocId);
  if (!ops.length && end <= at) return;
  if (ops.length) void commit(ops, t('a.ts.paste'));
  next = end;
  selectTime({ a: at, b: end, t0: track, t1: Math.min(S.project.tracks.length, track + held.tracks) - 1 });
}
/** The selected time once more right after itself; the repeat is selected, so pressing again goes on. */
export function repeatTimeSel() {
  const r = U.timeSel; if (!r) return;
  const p = rawOf(S.project), { ops, end } = putTime(p, copyTime(p, r), r.b, r.t0, allocId);
  if (end <= r.b) return say(t('d.act.nospace'));
  if (ops.length) void commit(ops, t('a.ts.repeat'));
  selectTime({ ...r, a: r.b, b: end });
  say(t('a.ts.repeated', { a: pos(r.b), b: pos(end) }));
}
export function loopTimeSel() {
  const r = U.timeSel; if (!r) return;
  void commit([{ op: 'setLoop', loop: { a: r.a, b: r.b } }], t('d.act.loop'));
}
