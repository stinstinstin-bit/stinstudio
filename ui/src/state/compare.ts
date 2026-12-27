// Before / After for a change made for the user (auto mix, the clash fixes): undo and redo of its one
// step, on offer while nothing else changed since. While comparing, the louder side is turned down to
// the quieter one (the song's own loudness, measured by the engine), so louder does not pass for better.
import { createRoot } from 'solid-js';
import { be } from '../api/backend';
import { t } from '../lib/i18n';
import { createSignal, effect } from '../lib/reactive';
import { redo, undo } from './actions';
import { setListenTrim } from './programVolume';
import { S } from './store';
import { say } from './ui';

export type CompareKind = 'mix' | 'clash';
type Side = 'before' | 'after';
interface Compare { kind: CompareKind; rev: Record<Side, number | null>; showing: Side; lufs: Partial<Record<Side, number>> }

const [cmp, setCmp] = createSignal<Compare | null>(null);
const [moving, setMoving] = createSignal(false);
export { moving as comparing };
/** More than this apart is a reading gone wrong (a silent side), not a loudness to match. */
const MAX_TRIM_DB = 24;

/** The side on screen, or null when there is nothing to compare (any more). */
export function compareSide(kind?: CompareKind): Side | null {
  const c = cmp();
  if (!c || (kind && c.kind !== kind)) return null;
  return moving() || c.rev[c.showing] === S.revision ? c.showing : null;
}

/** The last undo step can be compared from now on. `beforeLufs`: already known loudness of the song without it. */
export function offerCompare(kind: CompareKind, beforeLufs?: number) {
  setListenTrim(0);
  setCmp({ kind, rev: { before: null, after: S.revision }, showing: 'after', lufs: beforeLufs == null ? {} : { before: beforeLufs } });
}
/** Stops comparing: what is heard now stays, at its own loudness. */
export function endCompare() { setCmp(null); setListenTrim(0); }
export const beforeLufs = () => cmp()?.lufs.before;

async function measure(): Promise<number | undefined> {
  try {
    const l = (await be().compass('compass_analyze', {})) as { loudness?: { integrated?: number } };
    const v = l.loudness?.integrated;
    return v != null && Number.isFinite(v) && v > -70 ? v : undefined;
  } catch { return undefined; }
}

export async function toggleCompare() {
  let c = cmp();
  if (!c || moving() || !compareSide()) return;
  setMoving(true);
  try {
    const from = c.showing, to: Side = from === 'after' ? 'before' : 'after';
    const lufs = { ...c.lufs };
    if (lufs[from] == null) { say(t('c.cmp.matching')); lufs[from] = await measure(); }
    // an edit made while it listened: that is the song now, nothing is taken back
    if (cmp() !== c || S.revision !== c.rev[from]) return;
    await (to === 'before' ? undo() : redo());
    const rev = S.revision;
    if (lufs[to] == null) lufs[to] = await measure();
    if (cmp() !== c || S.revision !== rev) return;
    c = { ...c, showing: to, lufs, rev: { ...c.rev, [to]: rev } };
    setCmp(c);
    const { before, after } = lufs;
    const matched = before != null && after != null && Math.abs(before - after) <= MAX_TRIM_DB;
    setListenTrim(matched ? Math.min(before, after) - lufs[to]! : 0);
    say(t(to === 'before' ? 'c.cmp.before' : 'c.cmp.after') + ' · ' + t(matched ? 'c.cmp.matched' : 'c.cmp.unmatched'));
  } finally { setMoving(false); }
}

// an edit, another song: the comparison is over and the volume is the user's own again
createRoot(() => effect(() => { if (cmp() && !compareSide()) endCompare(); }));
