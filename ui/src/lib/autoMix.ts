// What auto mix changed, as edits of the song before it: all of it, or the share the Amount knob asks
// for. The engine makes the choices (crates/engine/src/automix.rs, mastering.rs); this only scales them.
import type { Fx, Insert, Op } from '../api/types';
import { projectEq } from './projectEq';
import { HP_OFF } from './stripEq';

/** The Master settings a listen turns, and where each does nothing (catalog.rs `master`). */
const MASTER_NEUTRAL: Record<string, number> = { drive: 0, sub: 0, low: 0, mid: 0, pres: 0, air: 0, ratio: 1, punch: 0, clip: 0, wl: 100, wm: 100, wh: 100 };

const between = (a: number, b: number, k: number) => a + (b - a) * k;
const share = (a: number, b: number, k: number) => (k >= 1 ? b : a > 0 && b > 0 ? a * Math.pow(b / a, k) : between(a, b, k));

function scaleFx(now: Fx, was: Fx | undefined, k: number): Fx {
  if (k >= 1) return now;
  const fx = structuredClone(now);
  if (fx.type === 'master') {
    for (const [id, neutral] of Object.entries(MASTER_NEUTRAL)) if (fx.params[id] != null) fx.params[id] = between(was?.params[id] ?? neutral, fx.params[id], k);
    delete fx.listen; // its report is of the full amount
  } else if (!was) {
    for (const b of fx.bands ?? []) if (b.dynamic) b.dynamic.range *= k;
  }
  return fx;
}

/** The ops that take the inserts from `before` to `k` (0..1) of the way to `after`. */
export function mixOps(before: readonly Insert[], after: readonly Insert[], k: number): Op[] {
  if (!(k > 0)) return [];
  const ops: Op[] = [], old = new Map(before.map(m => [m.id, m]));
  for (const m of after) {
    const b = old.get(m.id); if (!b) continue;
    for (const f of m.fx) {
      const was = b.fx.find(x => x.id === f.id);
      if (!was || !projectEq(was, f)) ops.push({ op: 'putFx', insertId: m.id, fx: scaleFx(f, was, k) });
    }
    // an insert without the field has a flat strip EQ
    const insert: Insert = { ...structuredClone(b), vol: share(b.vol, m.vol, k) };
    if (m.eq && !projectEq(m.eq, b.eq)) insert.eq = { ...m.eq, hp: share(b.eq?.hp ?? HP_OFF, m.eq.hp ?? HP_OFF, k) };
    if (!projectEq(insert, b)) ops.push({ op: 'putInsert', insert });
  }
  return ops;
}

/** The `auto_mix` action's report (automix.rs). */
export interface MixReport { fixed: { masker: string; protect: string; lo?:number; hi?:number; maxDb?:number; overlap?:number }[]; levelled: { name: string; db: number }[]; lowCut: { name: string; hz: number }[] }
export function mixReport(r: Record<string, unknown>): MixReport {
  const list = (k: string) => (Array.isArray(r[k]) ? r[k] : []);
  return { fixed: list('fixed') as MixReport['fixed'], levelled: list('levelled') as MixReport['levelled'], lowCut: list('lowCut') as MixReport['lowCut'] };
}
/** The low cuts by frequency: one line each, not one per track. */
export function cutsByHz(r: MixReport): { hz: number; names: string[] }[] {
  const by = new Map<number, string[]>();
  for (const c of r.lowCut) by.set(c.hz, [...(by.get(c.hz) ?? []), c.name]);
  return [...by].map(([hz, names]) => ({ hz, names }));
}
