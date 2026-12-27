// StinStudio racks: channels played as one instrument or kit, with eight macros that each move
// several parameters. Mirrors crates/engine/src/rack.rs (the optimistic store and the mock).
import type { AutoTarget, Catalog, CcCurve, Channel, Id, Macro, MacroMap, Op, Project, RackChain, RackMode, RackState } from '../api/types';
import { denormalize, readTarget, targetKey, writeTargetOps } from './automation';

export const MACROS = 8;
export const MACRO_MAPS_MAX = 16;
export const RACK_CHAINS_MAX = 16;
export const MACRO_NAME_MAX = 24;
/** The first pad of a drum rack: C2, the kick of a General MIDI kit. */
export const PAD_FIRST = 36;

export type RackChannel = Extract<Channel, { kind: 'stinRack' }>;
type Racked = Pick<Project, 'channels'>;

export const isRack = (c: Channel | null | undefined): c is RackChannel => c?.kind === 'stinRack';
/** Always eight macros, whatever the file leaves out. */
export const macrosOf = (r: RackState): Macro[] => Array.from({ length: MACROS }, (_, i) => r.macros?.[i] ?? { value: 0 });
export const newChain = (chan: Id): RackChain => ({ chan, keyLo: 0, keyHi: 127, velLo: 0, velHi: 1 });

/** The rack that plays channel `id`. */
export const ownerOf = (p: Racked, id: Id): RackChannel | undefined =>
  (p.channels ?? []).filter(isRack).find(c => c.rack.chains.some(x => x.chan === id));

/** The key `x` plays for a note, or null when the note is not its own (rack.rs `RackChain::plays`). */
export function chainPlays(x: RackChain, mode: RackMode, key: number, vel: number, root: number): number | null {
  if (mode === 'drums') return x.pad === key ? root : null;
  const k = key + (x.transpose ?? 0);
  return key >= x.keyLo && key <= x.keyHi && vel >= x.velLo && vel <= x.velHi && k >= 0 && k <= 127 ? k : null;
}

/** CcCurve::apply (model.rs). */
export function curveAt(c: CcCurve | undefined, v: number): number {
  switch (c) {
    case 'inverted': return 1 - v;
    case 'logScale': return Math.log10(1 + 9 * v);
    case 'invertedLog': return 1 - Math.log10(1 + 9 * (1 - v));
    case 'switch': return v > 0.5 ? 1 : 0;
    case 'steppy': return Math.min(1, Math.floor(v * 10) / 9);
    case 'firstHalf': return v * 0.5;
    case 'lastHalf': return 0.5 + v * 0.5;
    default: return v;
  }
}
const c01 = (v: number) => Math.min(1, Math.max(0, v));
/** The normalized value a mapped parameter has with its macro at `v`. */
export const mapAt = (m: MacroMap, v: number) => c01(m.min + (m.max - m.min) * curveAt(m.curve, c01(v)));

/** Whether a macro may control `t` (rack.rs `mappable`). */
export const mappable = (t: AutoTarget) => !['stinMacro', 'clipGain', 'clipPan', 'selChanVol', 'selChanPan'].includes(t.kind);

export interface MacroDriver { owner: Id; index: number; map: MacroMap; name: string; rack: string }
/** Every mapped parameter by target key, with the macro that controls it. */
export function macroDrivers(p: Racked): Map<string, MacroDriver> {
  const out = new Map<string, MacroDriver>();
  for (const c of p.channels ?? []) {
    if (!isRack(c)) continue;
    c.rack.macros?.forEach((m, index) => m.maps?.forEach(map => out.set(targetKey(map.target), { owner: c.id, index, map, name: m.name ?? '', rack: c.name })));
  }
  return out;
}

const live = (p: Project, t: AutoTarget): boolean => {
  if (t.kind === 'plugin') return p.inserts.some(m => m.fx.some(f => f.id === t.fxId));
  if (t.kind === 'pluginInst') return (p.channels ?? []).some(c => c.id === t.chanId && c.kind === 'plugin');
  if (t.kind === 'synth') return (p.channels ?? []).some(c => c.id === t.chanId && (c.kind === 'synth' || c.kind === 'hybrid'));
  // an effect's parameter the project leaves out plays its default: the effect being there is enough
  if (t.kind === 'fx') return p.inserts.some(m => m.fx.some(f => f.id === t.fxId));
  return readTarget(p, t) != null;
};

/** Why a rack cannot be stored as channel `id`, or null (rack.rs `check`). */
export function rackError(p: Project, id: Id, r: RackState): string | null {
  const chans = p.channels ?? [];
  if (r.chains.length > RACK_CHAINS_MAX) return `a rack holds at most ${RACK_CHAINS_MAX} chains`;
  const pads = new Set<number>();
  for (const [i, c] of r.chains.entries()) {
    const ch = chans.find(x => x.id === c.chan);
    if (!ch) return `chain ${i + 1}: channel ${c.chan} does not exist`;
    if (c.chan === id || isRack(ch)) return 'a rack cannot hold a rack';
    if (r.chains.slice(0, i).some(x => x.chan === c.chan)) return `"${ch.name}" is in this rack twice`;
    const o = ownerOf(p, c.chan);
    if (o && o.id !== id) return `"${ch.name}" is already in another rack`;
    const vel = (v: number) => v >= 0 && v <= 1;
    if (c.keyLo > c.keyHi || c.keyHi > 127 || !vel(c.velLo) || !vel(c.velHi) || c.velLo > c.velHi) return `chain ${i + 1}: its key or velocity zone is empty`;
    if (r.mode === 'drums' && c.pad != null) {
      if (c.pad > 127 || pads.has(c.pad)) return `two chains cannot share pad ${c.pad}`;
      pads.add(c.pad);
    }
  }
  const taken = macroDrivers(p), seen = new Set<string>();
  for (const [i, m] of (r.macros ?? []).entries()) {
    const n = i + 1;
    if ([...(m.name ?? '')].length > MACRO_NAME_MAX) return `macro ${n}: a name has at most ${MACRO_NAME_MAX} characters`;
    if (!(m.value >= 0 && m.value <= 1)) return `macro ${n}: its value is 0 to 1`;
    if ((m.maps?.length ?? 0) > MACRO_MAPS_MAX) return `macro ${n} controls at most ${MACRO_MAPS_MAX} parameters`;
    for (const x of m.maps ?? []) {
      const k = targetKey(x.target), by = taken.get(k);
      if (!(x.min >= 0 && x.min <= 1 && x.max >= 0 && x.max <= 1)) return `macro ${n}: a range is 0 to 1`;
      if (!mappable(x.target)) return `macro ${n}: this parameter cannot be put on a macro`;
      if (seen.has(k) || (by && by.owner !== id)) return 'a macro already controls this parameter';
      if ((p.automations ?? []).some(a => targetKey(a.target) === k)) return 'this parameter has its own automation: remove it, then map the parameter and automate the macro';
      if ((p.ccMaps ?? []).some(a => targetKey(a.target) === k)) return 'this parameter is linked to a controller: remove the link, then link the macro instead';
      seen.add(k);
    }
  }
  return null;
}

/** Why `t` takes no automation or controller link, or null (rack.rs `check_free`). */
export function drivenError(p: Project, t: AutoTarget): string | null {
  const d = macroDrivers(p).get(targetKey(t));
  return d ? `macro ${d.index + 1} controls this parameter: automate or link the macro instead` : null;
}

/** After a batch: drops chains and maps whose channel or parameter is gone, then writes what every
 *  macro controls (rack.rs `prune` and `settle`). `apply` applies one op to `p`. */
export function settleRacks(p: Project, cat: Catalog | null, apply: (op: Op) => void): void {
  if (!(p.channels ?? []).some(isRack)) return;
  const held = new Set<Id>();
  p.channels = p.channels!.map(c => {
    if (!isRack(c)) return c;
    const chains = c.rack.chains.filter(x => {
      const ch = p.channels!.find(q => q.id === x.chan);
      return !!ch && !isRack(ch) && !held.has(x.chan) && !!held.add(x.chan);
    });
    const gone = c.rack.macros?.some(m => m.maps?.some(x => !live(p, x.target)));
    if (chains.length === c.rack.chains.length && !gone) return c;
    const macros = c.rack.macros?.map(m => {
      const maps = m.maps?.filter(x => live(p, x.target)), { maps: _was, ...rest } = m;
      return maps?.length ? { ...rest, maps } : rest;
    });
    return { ...c, rack: { ...c.rack, chains, ...(macros ? { macros } : {}) } };
  });
  for (const c of p.channels) {
    if (!isRack(c)) continue;
    for (const m of c.rack.macros ?? []) for (const x of m.maps ?? []) {
      if (!cat && (x.target.kind === 'fx' || x.target.kind === 'synth')) continue;
      const v = denormalize(p, cat, x.target, mapAt(x, m.value)), now = readTarget(p, x.target);
      if (now != null && Math.abs(now - v) < 1e-9) continue;
      for (const op of writeTargetOps(p, x.target, v) ?? []) apply(op);
    }
  }
}

/** The ops that move several parameters at once. Two on one channel or effect are folded into a
 *  single op: each op carries the whole object, so the second would undo the first. */
export function foldTargets(p: Project, cat: Catalog | null, moves: readonly (readonly [AutoTarget, number])[]): Op[] {
  const work: Project = { ...p, channels: [...(p.channels ?? [])], inserts: p.inserts.map(m => ({ ...m, fx: [...m.fx] })), tracks: [...p.tracks] };
  const out = new Map<string, Op>();
  const swap = <T extends { id: Id }>(list: T[], v: T) => { const i = list.findIndex(x => x.id === v.id); if (i >= 0) list[i] = v; };
  for (const [t, v] of moves) for (const op of writeTargetOps(work, t, denormalize(work, cat, t, v)) ?? []) {
    if (op.op === 'putChannel') { swap(work.channels!, op.channel); out.set('c' + op.channel.id, op); }
    else if (op.op === 'putFx') { const m = work.inserts.find(x => x.id === op.insertId); if (m) swap(m.fx, op.fx); out.set('f' + op.fx.id, op); }
    else if (op.op === 'putInsert') { swap(work.inserts, op.insert); out.set('i' + op.insert.id, op); }
    else if (op.op === 'putTrack') { swap(work.tracks, op.track); out.set('t' + op.track.id, op); }
  }
  // an insert op carries its effects as they were: the effects' own ops come after it
  return [...out].sort(([a], [b]) => Number(a[0] === 'f') - Number(b[0] === 'f')).map(([, op]) => op);
}
