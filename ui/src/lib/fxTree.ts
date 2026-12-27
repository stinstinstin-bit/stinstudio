// The effects of an insert, those inside its effect racks included. Everything that looks an effect
// up by id, or asks what an insert's effects do, goes through here (crates/engine/src/rack.rs `list_in`).
import type { Fx, FxChain, Id, Insert, MacroMap } from '../api/types';

export const FX_CHAINS_MAX = 8;
type Holder = Pick<Insert, 'fx'>;

/** The effects in a rack's chains (none for any other effect). */
export const innerFx = (f: Pick<Fx, 'rack'>): Fx[] => f.rack?.chains.flatMap(c => c.fx) ?? [];
/** Every effect of an insert: each rack, then what is in it. */
export const allFx = (m: Holder): Fx[] => (m.fx.some(f => f.rack) ? m.fx.flatMap(f => (f.rack ? [f, ...innerFx(f)] : [f])) : m.fx);
export const fxIn = (m: Holder, id: Id): Fx | undefined => {
  for (const f of m.fx) {
    if (f.id === id) return f;
    if (f.rack) for (const c of f.rack.chains) { const x = c.fx.find(q => q.id === id); if (x) return x; }
  }
  return undefined;
};
/** The list that holds effect `id`: its insert's, or its chain's in a rack. */
export function fxListOf(m: Holder, id: Id): Fx[] | undefined {
  if (m.fx.some(f => f.id === id)) return m.fx;
  for (const f of m.fx) for (const c of f.rack?.chains ?? []) if (c.fx.some(x => x.id === id)) return c.fx;
  return undefined;
}
/** The rack and chain effect `id` is in, if it is in one. */
export function rackHolding(inserts: readonly Insert[], id: Id): { m: Insert; rack: Fx; chain: FxChain } | undefined {
  for (const m of inserts) for (const f of m.fx) for (const c of f.rack?.chains ?? []) if (c.fx.some(x => x.id === id)) return { m, rack: f, chain: c };
  return undefined;
}

/** A rack's own parameters: `chain:<id>:v` (a chain's level) and `chain:<id>:p` (its pan). */
export const chainParam = (id: Id, k: 'v' | 'p') => `chain:${id}:${k}`;
export function parseChainParam(param: string): { id: Id; k: 'v' | 'p' } | null {
  const m = /^chain:(\d+):([vp])$/.exec(param);
  return m ? { id: Number(m[1]), k: m[2] as 'v' | 'p' } : null;
}

/** `fx` with new ids for it and all it holds; a macro keeps what it controls inside it (rack.rs `renumber`, sidechains kept). */
export function renumberFx(fx: Fx, alloc: () => Id): Fx {
  const ids = new Map<Id, Id>(), chains = new Map<Id, Id>(), own = fx.id, id = alloc();
  ids.set(own, id);
  if (!fx.rack) return { ...fx, id };
  const next = fx.rack.chains.map((c): FxChain => {
    const cid = alloc(); chains.set(c.id, cid);
    return { ...c, id: cid, fx: c.fx.map(x => { const n = alloc(); ids.set(x.id, n); return { ...x, id: n }; }) };
  });
  const follow = (m: MacroMap): MacroMap[] => {
    const t = m.target;
    if (t.kind !== 'fx' && t.kind !== 'mix' && t.kind !== 'plugin') return [];
    const to = ids.get(t.fxId); if (to == null) return [];
    const c = t.kind === 'fx' && t.fxId === own ? parseChainParam(t.param) : null;
    if (!c) return [{ ...m, target: { ...t, fxId: to } }];
    const cid = chains.get(c.id);
    return cid == null ? [] : [{ ...m, target: { kind: 'fx', fxId: to, param: chainParam(cid, c.k) } }];
  };
  const macros = fx.rack.macros?.map(m => { const { maps, ...rest } = m, kept = maps?.flatMap(follow); return kept?.length ? { ...rest, maps: kept } : rest; });
  return { ...fx, id, rack: { ...fx.rack, chains: next, ...(macros ? { macros } : {}) } };
}
