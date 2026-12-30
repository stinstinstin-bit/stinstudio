// StinStudio racks: channels played as one instrument or kit, or effects side by side on an insert,
// with eight macros that each move several parameters. Mirrors crates/engine/src/rack.rs (the optimistic store and the mock).
import { VOL_UNITY, type AutoTarget, type Catalog, type CcCurve, type Channel, type Fx, type Id, type Insert, type Macro, type MacroVariation, type MacroMap, type Note, type Op, type Project, type RackChain, type RackMode, type RackState } from '../api/types';
import { FX_CHAINS_MAX, fxIn, fxListOf, parseChainParam, rackHolding } from './fxTree';
import { t, tName } from './i18n';
import { denormalize, readTarget, setsLatency as movesLatency, targetKey, writeTargetOps } from './automation';

export const VARIATIONS_MAX = 32;
export const MACROS = 8;
export const MACRO_MAPS_MAX = 16;
export const RACK_CHAINS_MAX = 16;
export const MACRO_NAME_MAX = 24;
/** The first pad of a drum rack: C2, the kick of a General MIDI kit. */
export const PAD_FIRST = 36;

export type RackChannel = Extract<Channel, { kind: 'stinRack' }>;
type Racked = Pick<Project, 'channels'> & { inserts?: readonly Insert[] };

export const isRack = (c: Channel | null | undefined): c is RackChannel => c?.kind === 'stinRack';
/** Always eight macros, whatever the file leaves out. */
export const macrosOf = (r: { macros?: Macro[] }): Macro[] => Array.from({ length: MACROS }, (_, i) => r.macros?.[i] ?? { value: 0 });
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

const c01 = (v: number) => Math.min(1, Math.max(0, v));
const putOp = (channel: Channel, index?: number): Op => ({ op: 'putChannel', channel: JSON.parse(JSON.stringify(channel)) as Channel, ...(index != null ? { index } : {}) });
/** The ops of rack `id` playing `list`: in front of the first of them, the channels right under it (rack.rs `make_ops`). */
export function makeRackOps(id: Id, all: readonly Channel[], list: readonly Channel[], mode: RackMode, name: string, color: string): Op[] {
  const at = all.findIndex(c => list.some(x => x.id === c.id));
  const chains = list.map((c, i): RackChain => ({ ...newChain(c.id), ...(mode === 'drums' ? { pad: PAD_FIRST + i } : {}) }));
  return [putOp(newRack(id, name, list[0]?.color ?? color, mode, chains), at < 0 ? undefined : at), ...list.map((c, i) => putOp(c, at + 1 + i))];
}
export const newRack = (id: Id, name: string, color: string, mode: RackMode, chains: RackChain[] = []): Channel =>
  ({ id, name, color, vol: VOL_UNITY, pan: 0, mute: false, solo: false, insert: null, root: 60, kind: 'stinRack', rack: { mode, chains } });
/** The ops that take a rack apart: its notes become its chains' own, its level, pan and insert theirs (rack.rs `explode_ops`). */
export function explodeOps(c: RackChannel, patterns: Project['patterns'], all: readonly Channel[]): Op[] {
  const ops: Op[] = [];
  const by = new Map(all.map(x => [x.id, x]));
  for (const pt of patterns) {
    if (!pt.notes.some(n => n.ch === c.id)) continue;
    const notes = pt.notes.flatMap((n): Note[] => (n.ch !== c.id ? [n] : c.rack.chains.flatMap(x => {
      const p = chainPlays(x, c.rack.mode, n.p ?? c.root, n.v ?? 1, by.get(x.chan)?.root ?? 60);
      return p == null ? [] : [{ ...n, ch: x.chan, p }];
    })));
    ops.push({ op: 'putPattern', pattern: JSON.parse(JSON.stringify({ ...pt, notes })) as typeof pt });
  }
  ops.push({ op: 'removeChannel', id: c.id });
  for (const x of c.rack.chains) {
    const ch = by.get(x.chan); if (!ch) continue;
    ops.push(putOp({ ...ch, vol: c01(ch.vol * (c.vol / VOL_UNITY)), pan: Math.min(1, Math.max(-1, ch.pan + c.pan)), mute: ch.mute || c.mute, solo: ch.solo || c.solo, insert: ch.insert ?? c.insert }));
  }
  return ops;
}
/**
 * The channels a copy of rack `c` is made of, in rack order (the rack first): each chain's channel copied too, and the
 * macros controlling the copies. `ids`: old channel id → new. A macro's parameter outside the rack (a mixer fader, say)
 * stays with the original: only one macro can control it.
 */
export function cloneRack(c: RackChannel, chans: readonly Channel[], ids: ReadonlyMap<Id, Id>): Channel[] {
  const follow = (m: MacroMap): MacroMap[] => {
    const x = m.target;
    if (x.kind === 'chanVol' || x.kind === 'chanPan') { const id = ids.get(x.id); return id == null ? [] : [{ ...m, target: { ...x, id } }]; }
    if ('chanId' in x) { const chanId = ids.get(x.chanId); return chanId == null ? [] : [{ ...m, target: { ...x, chanId } }]; }
    return [];
  };
  const macros = c.rack.macros?.map(m => { const { maps, ...rest } = m, kept = maps?.flatMap(follow); return kept?.length ? { ...rest, maps: kept } : rest; });
  const chains = c.rack.chains.flatMap(x => { const chan = ids.get(x.chan); return chan == null ? [] : [{ ...x, chan }]; });
  return [
    { ...c, id: ids.get(c.id)!, solo: false, mute: false, rack: { ...c.rack, chains, ...(macros ? { macros } : {}) } },
    // a chain muted in the rack stays muted in the copy: it is part of its sound
    ...chans.filter(x => x.id !== c.id && ids.has(x.id)).map(x => ({ ...x, id: ids.get(x.id)!, solo: false })),
  ];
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
/** The normalized value a mapped parameter has with its macro at `v`. */
export const mapAt = (m: MacroMap, v: number) => c01(m.min + (m.max - m.min) * curveAt(m.curve, c01(v)));

/** Whether a macro may control `t` (rack.rs `mappable`). */
export const mappable = (t: AutoTarget) => !['stinMacro', 'clipGain', 'clipPan', 'selChanVol', 'selChanPan'].includes(t.kind);

/** An effect rack has no name of its own: it goes by its insert's. */
export const fxRackName = (m: Pick<Insert, 'name'>) => tName(m.name) + ' · ' + t('b.rack.name');

export interface MacroDriver { owner: Id; index: number; map: MacroMap; name: string; rack: string }
/** Every mapped parameter by target key, with the macro that controls it. */
export function macroDrivers(p: Racked): Map<string, MacroDriver> {
  const out = new Map<string, MacroDriver>();
  const add = (owner: Id, rack: string, macros?: readonly Macro[]) =>
    macros?.forEach((m, index) => m.maps?.forEach(map => out.set(targetKey(map.target), { owner, index, map, name: m.name ?? '', rack })));
  for (const c of p.channels ?? []) if (isRack(c)) add(c.id, c.name, c.rack.macros);
  for (const m of p.inserts ?? []) for (const f of m.fx) if (f.rack) add(f.id, fxRackName(m), f.rack.macros);
  return out;
}

const live = (p: Project, t: AutoTarget): boolean => {
  if (t.kind === 'pluginInst') return (p.channels ?? []).some(c => c.id === t.chanId && c.kind === 'plugin');
  if (t.kind === 'synth') return (p.channels ?? []).some(c => c.id === t.chanId && (c.kind === 'synth' || c.kind === 'hybrid'));
  // an effect's parameter the project leaves out plays its default: the effect being there is enough
  if (t.kind === 'plugin' || (t.kind === 'fx' && !parseChainParam(t.param))) return p.inserts.some(m => !!fxIn(m, t.fxId));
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
  return variationsError(r.variations) ?? macrosError(p, id, r.macros);
}

export function variationsError(variations?: readonly MacroVariation[]): string | null {
  if ((variations?.length ?? 0) > VARIATIONS_MAX) return 'too many variations';
  const seen = new Set<string>();
  for (const v of variations ?? []) {
    if (!v.name.trim() || v.name !== v.name.trim() || [...v.name].length > MACRO_NAME_MAX || seen.has(v.name)) return 'variation name is invalid or duplicated';
    if (v.values.length !== 8 || v.values.some(x => !(x >= 0 && x <= 1))) return 'invalid macro positions';
    seen.add(v.name);
  }
  return null;
}
/** The parameter changes how long an effect delays the sound: turning one mid-song rebuilds the mixer, so no macro takes them. */
export function setsLatency(p: Pick<Project, 'inserts'>, target: AutoTarget, within?: Fx): boolean {
  if (target.kind !== 'fx') return false;
  const f = (within && fxIn({ fx: [within] }, target.fxId)) ?? p.inserts.map(m => fxIn(m, target.fxId)).find(x => x);
  return !!f && movesLatency(f.type, target.param);
}

/** Why rack `id` cannot have these macros, or null (rack.rs `check_macros`). `within`: the effect rack as it will be. */
export function macrosError(p: Project, id: Id, macros: readonly Macro[] | undefined, within?: Fx): string | null {
  const taken = macroDrivers(p), seen = new Set<string>();
  for (const [i, m] of (macros ?? []).entries()) {
    const n = i + 1;
    if ([...(m.name ?? '')].length > MACRO_NAME_MAX) return `macro ${n}: a name has at most ${MACRO_NAME_MAX} characters`;
    if (!(m.value >= 0 && m.value <= 1)) return `macro ${n}: its value is 0 to 1`;
    if ((m.maps?.length ?? 0) > MACRO_MAPS_MAX) return `macro ${n} controls at most ${MACRO_MAPS_MAX} parameters`;
    for (const x of m.maps ?? []) {
      const k = targetKey(x.target), by = taken.get(k);
      if (!(x.min >= 0 && x.min <= 1 && x.max >= 0 && x.max <= 1)) return `macro ${n}: a range is 0 to 1`;
      if (!mappable(x.target)) return `macro ${n}: this parameter cannot be put on a macro`;
      if (setsLatency(p, x.target, within)) return `macro ${n}: this parameter changes the effect's delay, so a macro cannot move it`;
      if (seen.has(k) || (by && by.owner !== id)) return 'a macro already controls this parameter';
      if ((p.automations ?? []).some(a => targetKey(a.target) === k)) return 'this parameter has its own automation: remove it, then map the parameter and automate the macro';
      if ((p.ccMaps ?? []).some(a => targetKey(a.target) === k)) return 'this parameter is linked to a controller: remove the link, then link the macro instead';
      seen.add(k);
    }
  }
  return null;
}

/** Why effect `fx` cannot be stored as a rack, or null (rack.rs `check_fx`). */
export function fxRackError(p: Project, fx: Fx): string | null {
  if ((fx.type === 'stinRack') !== !!fx.rack) return 'only a rack has `rack`, and it needs one';
  if (!fx.rack) return null;
  if (rackHolding(p.inserts, fx.id)) return 'a rack cannot hold a rack';
  if (fx.rack.chains.length > FX_CHAINS_MAX) return `an effect rack holds at most ${FX_CHAINS_MAX} chains`;
  const seen = new Set<Id>([fx.id]);
  for (const [i, c] of fx.rack.chains.entries()) {
    const n = i + 1;
    if (seen.has(c.id)) return `chain ${n}: its id is taken`;
    seen.add(c.id);
    if ([...(c.name ?? '')].length > MACRO_NAME_MAX) return `chain ${n}: a name has at most ${MACRO_NAME_MAX} characters`;
    if (!(c.vol >= 0 && c.vol <= 1 && c.pan >= -1 && c.pan <= 1)) return `chain ${n}: its volume is 0 to 1 and its pan -1 to 1`;
    for (const x of c.fx) {
      if (x.type === 'stinRack') return 'a rack cannot hold a rack';
      if (seen.has(x.id)) return `effect ${x.id} is in the rack twice`;
      seen.add(x.id);
      const old = p.inserts.map(m => fxIn(m, x.id)).find(f => f); if (!old) continue;
      if (rackHolding(p.inserts, x.id)?.rack.id !== fx.id) return `effect ${x.id} is already on an insert: remove it there first`;
      const plugin = (f: Fx) => [f.type, f.plugin?.format, f.plugin?.path, f.plugin?.cid].join('\n');
      if (plugin(old) !== plugin(x)) return `effect ${x.id} cannot change type; remove and add it`;
    }
  }
  return variationsError(fx.rack.variations) ?? macrosError(p, fx.id, fx.rack.macros, fx);
}

/** Why `t` takes no automation or controller link, or null (rack.rs `check_free`). */
export function drivenError(p: Project, t: AutoTarget): string | null {
  const d = macroDrivers(p).get(targetKey(t));
  return d ? `macro ${d.index + 1} controls this parameter: automate or link the macro instead` : null;
}

/** After a batch: drops chains and maps whose channel or parameter is gone, then writes what every
 *  macro controls (rack.rs `prune` and `settle`). `apply` applies one op to `p`. */
export function settleRacks(p: Project, cat: Catalog | null, apply: (op: Op) => void): void {
  const fxRacks = () => p.inserts.flatMap(m => m.fx.filter(f => f.rack));
  if (!(p.channels ?? []).some(isRack) && !fxRacks().length) return;
  /** The macros without what is gone, or null when nothing is. */
  const pruned = (macros?: Macro[]): Macro[] | null => {
    if (!macros?.some(m => m.maps?.some(x => !live(p, x.target)))) return null;
    return macros.map(m => {
      const { maps: was, ...rest } = m, maps = was?.filter(x => live(p, x.target));
      return maps?.length ? { ...rest, maps } : rest;
    });
  };
  const held = new Set<Id>();
  p.channels = p.channels?.map(c => {
    if (!isRack(c)) return c;
    const chains = c.rack.chains.filter(x => {
      const ch = p.channels!.find(q => q.id === x.chan);
      return !!ch && !isRack(ch) && !held.has(x.chan) && !!held.add(x.chan);
    });
    const macros = pruned(c.rack.macros);
    if (chains.length === c.rack.chains.length && !macros) return c;
    return { ...c, rack: { ...c.rack, chains, ...(macros ? { macros } : {}) } };
  });
  for (const f of fxRacks()) { const macros = pruned(f.rack!.macros); if (macros) f.rack = { ...f.rack!, macros }; }
  const all = [...(p.channels ?? []).filter(isRack).map(c => c.rack.macros), ...fxRacks().map(f => f.rack!.macros)];
  for (const macros of all) for (const m of macros ?? []) for (const x of m.maps ?? []) {
    if (!cat && (x.target.kind === 'synth' || (x.target.kind === 'fx' && !parseChainParam(x.target.param)))) continue;
    const v = denormalize(p, cat, x.target, mapAt(x, m.value)), now = readTarget(p, x.target);
    if (now != null && Math.abs(now - v) < 1e-9) continue;
    for (const op of writeTargetOps(p, x.target, v) ?? []) apply(op);
  }
}

/** The ops that move several parameters at once, after `first`. Two on one channel or effect are folded
 *  into a single op: each op carries the whole object, so the second would undo the first. */
export function foldTargets(p: Project, cat: Catalog | null, moves: readonly (readonly [AutoTarget, number])[], first: readonly Op[] = []): Op[] {
  const lists = (f: Fx): Fx => (f.rack ? { ...f, rack: { ...f.rack, chains: f.rack.chains.map(c => ({ ...c, fx: [...c.fx] })) } } : f);
  const work: Project = { ...p, channels: [...(p.channels ?? [])], inserts: p.inserts.map(m => ({ ...m, fx: m.fx.map(lists) })), tracks: [...p.tracks] };
  // an insert op leaves the effects as they are, and a rack op carries the effects in it as they
  // were when it was made: what is inside comes after what holds it
  const out = new Map<string, { op: Op; rank: number }>();
  const swap = <T extends { id: Id }>(list: T[], v: T) => { const i = list.findIndex(x => x.id === v.id); if (i >= 0) list[i] = v; };
  const take = (op: Op) => {
    if (op.op === 'putChannel') { swap(work.channels!, op.channel); out.set('c' + op.channel.id, { op, rank: 0 }); }
    else if (op.op === 'putFx') {
      const m = work.inserts.find(x => x.id === op.insertId), list = m && fxListOf(m, op.fx.id);
      if (list) swap(list, lists(op.fx));
      out.set('f' + op.fx.id, { op, rank: op.fx.rack ? 1 : 2 });
    } else if (op.op === 'putInsert') { const m = work.inserts.find(x => x.id === op.insert.id); if (m) swap(work.inserts, { ...op.insert, fx: m.fx }); out.set('i' + op.insert.id, { op, rank: 0 }); }
    else if (op.op === 'putTrack') { swap(work.tracks, op.track); out.set('t' + op.track.id, { op, rank: 0 }); }
  };
  first.forEach(take);
  for (const [t, v] of moves) for (const op of writeTargetOps(work, t, denormalize(work, cat, t, v)) ?? []) take(op);
  return [...out.values()].sort((a, b) => a.rank - b.rank).map(x => x.op);
}
