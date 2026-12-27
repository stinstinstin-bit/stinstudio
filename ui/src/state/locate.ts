// Locate-to-control (the mappings manager's Locate button, #416): one live pulse at a
// time. Surfaces bind `locateMatches(theirTarget)` into the control's class, so the bound
// fader/knob rings for a moment — and a window that owns the control can be opened first,
// because a surface mounted while the pulse is live still sees it. The pulse dies with its
// timer, on the dialog closing, or as soon as another project replaced this one
// (`replacedAt` moved: those ids may mean a different clip or insert now).
import { createSignal } from '../lib/reactive';
import type { AutoTarget, Id } from '../api/types';
import { replacedAtOf } from './edit';

export interface LocateReq { target: AutoTarget; replacedAt: number; gen: number }

const [locate, setLocate] = createSignal<LocateReq | null>(null);
export const locateReq = locate;

let gen = 0;
let timer: ReturnType<typeof setTimeout> | null = null;

/** How long a pulse stays lit (the ring animation runs twice within this). */
export const LOCATE_MS = 2200;

/** Identity, not looks: two inserts both named "Drums" are different controls, and the
 *  same id under two kinds is too (a channel's fader is not its pan). The kind is part of
 *  the key, so equal keys mean the same kind as well. */
export function sameTarget(a: AutoTarget, b: AutoTarget): boolean {
  return targetKey(a) === targetKey(b);
}

function targetKey(t: AutoTarget): string {
  switch (t.kind) {
    case 'fx': return `fx:${t.fxId}:${t.param}`;
    case 'mix': return `mix:${t.fxId}`;
    case 'stinMacro': return `macro:${t.owner}:${t.index}`;
    case 'synth': return `syn:${t.chanId}:${t.param}`;
    case 'keys': return `keys:${t.chanId}:${t.param}`;
    case 'musicBox': return `mb:${t.chanId}:${t.param}`;
    case 'resonator': return `res:${t.chanId}:${t.param}`;
    case 'plugin': return `plug:${t.fxId}:${t.paramId}`;
    case 'pluginInst': return `pinst:${t.chanId}:${t.paramId}`;
    default: return `${t.kind}:${(t as { id: Id }).id}`;
  }
}

/** True while `mine` is the located control and the pulse is still valid. */
export function locateMatches(mine: AutoTarget): boolean {
  const r = locate();
  return !!r && r.replacedAt === (replacedAtOf() ?? -1) && sameTarget(r.target, mine);
}

export function pulseLocate(target: AutoTarget): void {
  gen += 1;
  setLocate({ target, replacedAt: replacedAtOf() ?? -1, gen });
  if (timer) clearTimeout(timer);
  timer = setTimeout(() => {
    if (locate()?.gen === gen) setLocate(null);
    timer = null;
  }, LOCATE_MS);
}

export function clearLocate(): void {
  if (timer) { clearTimeout(timer); timer = null; }
  setLocate(null);
}
