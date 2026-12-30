// Racks in the UI: making and taking apart a rack, its chains, and putting parameters on macros.
import { createMemo, createRoot } from 'solid-js';
import { createSignal } from '../lib/reactive';
import { be } from '../api/backend';
import { VOL_UNITY, type AutoTarget, type Channel, type Fx, type FxChain, type Id, type Insert, type Macro, type MacroVariation, type Op, type RackChain, type RackMode, type RackState } from '../api/types';
import { denormalize, normalize, readTarget, targetKey, targetLabel } from '../lib/automation';
import { t } from '../lib/i18n';
import { foldTargets, fxRackName, isRack, macroDrivers, macrosOf, MACRO_MAPS_MAX, MACRO_NAME_MAX, VARIATIONS_MAX, mapAt, mappable, newChain, ownerOf, PAD_FIRST, RACK_CHAINS_MAX, setsLatency, type MacroDriver, type RackChannel } from '../lib/stinRack';
import { clamp } from '../lib/format';
import { commit, enqueue, resync } from './edit';
import { allocId, findFx, rawOf, S } from './store';
import { say, type MenuItem } from './ui';

const chans = () => S.project.channels ?? [];
const plain = <V,>(v: V): V => JSON.parse(JSON.stringify(v)) as V;
const put = (channel: Channel, index?: number): Op => ({ op: 'putChannel', channel: plain(channel), ...(index != null ? { index } : {}) });

const drivers = createRoot(() => createMemo(() => macroDrivers(S.project)));
/** The macro that controls `target`, if one does. */
export const driverOf = (target: AutoTarget): MacroDriver | undefined => (drivers().size ? drivers().get(targetKey(target)) : undefined);
export const macroName = (d: { name?: string; index: number }) => d.name || t('b.rack.macroN', { n: d.index + 1 });

// ---- rack rows folded in the Channel Rack
const [folded, setFolded] = createSignal<readonly Id[]>([]);
export const rackFolded = (id: Id) => folded().includes(id);
export const toggleRackFold = (id: Id) => setFolded(f => (f.includes(id) ? f.filter(x => x !== id) : [...f, id]));
export const rackOf = (id: Id): RackChannel | undefined => ownerOf(S.project, id);
/** Hidden: a chain of a rack that is folded. */
export const chainHidden = (id: Id) => { const o = folded().length ? rackOf(id) : undefined; return !!o && rackFolded(o.id); };

const freeFor = (list: readonly Channel[]) => list.filter(c => !isRack(c) && !rackOf(c.id));

/** One rack playing `list` in front of its first channel, the channels under it (the shared action
 *  `rack_make`). One undo step; resolves to the rack's id, null when it could not be made. */
export async function makeRack(list: readonly Channel[], mode: RackMode): Promise<Id | null> {
  const free = freeFor(list).slice(0, RACK_CHAINS_MAX);
  if (!free.length) { say(t('b.rack.noFree')); return null; }
  const name = t(mode === 'drums' ? 'b.rack.drums' : 'b.rack.name');
  try {
    const r = await enqueue(() => be().rack('rack_make', { channels: free.map(c => c.id), mode, name, label: t('b.rack.make') }));
    await resync();
    say(t('b.rack.made', { name, n: free.length }));
    return r.id as Id;
  } catch (e) { void resync(e); return null; }
}
/** The rack's notes and levels go to its channels: it sounds the same (`rack_explode`). One undo step. */
export async function explodeRack(c: RackChannel): Promise<void> {
  try {
    await enqueue(() => be().rack('rack_explode', { id: c.id, label: t('b.rack.explode') }));
    await resync();
    say(t('b.rack.exploded', { name: c.name }));
  } catch (e) { void resync(e); }
}

export const setRack = (c: RackChannel, patch: Partial<RackState>, label: string) => commit([put({ ...c, rack: { ...c.rack, ...patch } } as Channel)], label);
export const setChain = (c: RackChannel, i: number, patch: Partial<RackChain>): Op =>
  put({ ...c, rack: { ...c.rack, chains: c.rack.chains.map((x, k) => (k === i ? { ...x, ...patch } : x)) } } as Channel);
export function setRackMode(c: RackChannel, mode: RackMode): void {
  if (mode === c.rack.mode) return;
  const used = new Set(c.rack.chains.map(x => x.pad));
  let next = PAD_FIRST;
  const chains = mode === 'layers' ? c.rack.chains : c.rack.chains.map(x => {
    if (x.pad != null) return x;
    while (used.has(next)) next++;
    used.add(next);
    return { ...x, pad: next };
  });
  setRack(c, { mode, chains }, t('b.rack.mode'));
}
export function addChain(c: RackChannel, chan: Channel): void {
  if (c.rack.chains.length >= RACK_CHAINS_MAX) { say(t('b.rack.full', { n: RACK_CHAINS_MAX })); return; }
  const pads = c.rack.chains.map(x => x.pad ?? 0);
  const pad = Math.min(127, Math.max(PAD_FIRST - 1, ...pads) + 1);
  setRack(c, { chains: [...c.rack.chains, { ...newChain(chan.id), ...(c.rack.mode === 'drums' && !pads.includes(pad) ? { pad } : {}) }] }, t('b.rack.addChain'));
}
export const chainChoices = () => freeFor(chans());

// ---------------------------------------------------------------- macros

/** What has macros: a rack channel, or an effect rack on an insert. */
export { VARIATIONS_MAX };
export interface MacroHost { id: Id; name: string; color: string; macros: Macro[]; variations: MacroVariation[]; put: (macros: Macro[], variations?: MacroVariation[]) => Op }
const chanHost = (c: RackChannel): MacroHost => ({ id: c.id, name: c.name, color: c.color, macros: macrosOf(c.rack), variations: c.rack.variations ?? [], put: (macros, variations) => put({ ...c, rack: { ...c.rack, macros, ...(variations ? { variations } : {}) } } as Channel) });
const fxHost = (m: Insert, f: Fx): MacroHost => ({ id: f.id, name: fxRackName(m), color: m.color, macros: macrosOf(f.rack!), variations: f.rack!.variations ?? [], put: (macros, variations) => fxPut(m.id, { ...f, rack: { ...f.rack!, macros, ...(variations ? { variations } : {}) } }) });
const fxPut = (insertId: Id, fx: Fx): Op => ({ op: 'putFx', insertId, fx: plain(fx) });
export function macroHost(id: Id): MacroHost | undefined {
  const c = chans().find(x => x.id === id);
  if (c) return isRack(c) ? chanHost(c) : undefined;
  const ff = findFx(id);
  return ff?.f.rack ? fxHost(ff.m, ff.f) : undefined;
}
const macroHosts = (): MacroHost[] => [...chans().filter(isRack).map(chanHost), ...S.project.inserts.flatMap(m => m.fx.filter(f => f.rack).map(f => fxHost(m, f)))];
const withMacro = (h: MacroHost, i: number, m: Macro): Op => h.put(h.macros.map((x, k) => (k === i ? m : x)));

/** The ops of turning macro `i` to `v`: the knob, and what it controls (shown at once; the engine writes the same). */
export function macroOps(owner: Id, i: number, v: number): Op[] {
  const h = macroHost(owner); if (!h) return [];
  const m = h.macros[i], value = clamp(v, 0, 1);
  return foldTargets(rawOf(S.project), S.catalog, (m.maps ?? []).map(x => [x.target, mapAt(x, value)]), [withMacro(h, i, { ...m, value })]);
}
/** Snapshot names are rack-local and explicit; saved slots never overwrite each other. */
export function variationNameOk(h: MacroHost, name: string, except?: string): boolean {
  const n = name.trim();
  return n.length > 0 && [...n].length <= MACRO_NAME_MAX && !h.variations.some(v => v.name === n && v.name !== except);
}
export function saveVariation(owner: Id, name: string): boolean {
  const h = macroHost(owner);
  if (!h || h.variations.length >= VARIATIONS_MAX || !variationNameOk(h, name)) return false;
  commit([h.put(h.macros, [...h.variations, { name: name.trim(), values: h.macros.map(m => m.value) }])], t('b.rack.variationSave'));
  return true;
}
export function renameVariation(owner: Id, old: string, name: string): boolean {
  const h = macroHost(owner);
  if (!h || !h.variations.some(v => v.name === old) || !variationNameOk(h, name, old)) return false;
  if (old !== name.trim()) commit([h.put(h.macros, h.variations.map(v => v.name === old ? { ...v, name: name.trim() } : v))], t('b.rack.variationRename'));
  return true;
}
export function removeVariation(owner: Id, name: string): void {
  const h = macroHost(owner);
  if (h?.variations.some(v => v.name === name)) commit([h.put(h.macros, h.variations.filter(v => v.name !== name))], t('b.rack.variationRemove'));
}
/** Recall all eight positions with one operation batch, preserving current maps and applying every target. */
export function recallVariation(owner: Id, name: string): void {
  const h = macroHost(owner), v = h?.variations.find(v => v.name === name);
  if (!h || !v || v.values.length !== h.macros.length || v.values.some(n => !Number.isFinite(n) || n < 0 || n > 1)) return;
  const macros = h.macros.map((m, i) => ({ ...m, value: v.values[i] }));
  const moves = macros.flatMap(m => (m.maps ?? []).map(x => [x.target, mapAt(x, m.value)] as const));
  commit(foldTargets(rawOf(S.project), S.catalog, moves, [h.put(macros)]), t('b.rack.variationRecall'));
}
/** Macro `i` with `patch`, as an op. */
export function macroPatch(h: MacroHost, i: number, patch: Partial<Macro>): Op {
  const m = { ...h.macros[i], ...patch };
  if (!m.name) delete m.name;
  if (!m.maps?.length) delete m.maps;
  return withMacro(h, i, m);
}
export const setMacro = (h: MacroHost, i: number, patch: Partial<Macro>, label: string): void => { commit([macroPatch(h, i, patch)], label); };
export function unmap(target: AutoTarget): void {
  const d = driverOf(target), h = d && macroHost(d.owner); if (!d || !h) return;
  const k = targetKey(target);
  setMacro(h, d.index, { maps: (h.macros[d.index].maps ?? []).filter(x => targetKey(x.target) !== k) }, t('b.rack.unmap'));
  say(t('b.rack.unmapped', { name: targetLabel(S.project, S.catalog, target) }));
}
/** Puts `target` on a macro. An empty macro takes the parameter's own position, so nothing jumps:
 *  the parameter runs from its lowest to its highest over the knob's travel. */
export function mapTo(target: AutoTarget, c: MacroHost, i: number, current?: number, label?: string): void {
  const m = c.macros[i], maps = m.maps ?? [];
  if (maps.length >= MACRO_MAPS_MAX) { say(t('b.rack.mapsFull', { n: MACRO_MAPS_MAX })); return; }
  const plainNow = readTarget(S.project, target);
  const now = plainNow == null ? current ?? null : normalize(S.project, S.catalog, target, plainNow);
  const value = maps.length || now == null ? m.value : now;
  setMacro(c, i, { value, maps: [...maps, { target: plain(target), min: 0, max: 1 }] }, t('b.rack.map'));
  say(t('b.rack.mapped', { name: label ?? targetLabel(S.project, S.catalog, target), macro: macroName({ name: m.name, index: i }), rack: c.name }));
}
/** The position a parameter takes from its macro at `v`, in its own unit. */
export const drivenValue = (d: MacroDriver, target: AutoTarget, v: number) => denormalize(S.project, S.catalog, target, mapAt(d.map, v));

/** The macro part of a control's right-click menu. `blocked`: it has its own automation or controller link. */
export function macroItems(target: AutoTarget, blocked: boolean, open: (id: Id) => void, opts?: { current?: number; paramLabel?: string }): MenuItem[] {
  if (!mappable(target)) return [];
  const d = driverOf(target);
  if (d) return [
    { t: 'sec', label: t('b.rack.drivenBy', { macro: macroName(d), rack: d.rack }) },
    { t: 'item', label: t('b.rack.openRack'), act: () => open(d.owner) },
    { t: 'item', label: t('b.rack.unmap'), act: () => unmap(target) },
  ];
  const racks = macroHosts();
  if (!racks.length) return [];
  const macros = (c: MacroHost): MenuItem[] => c.macros.map((m, i): MenuItem => ({
    t: 'item', label: macroName({ name: m.name, index: i }), kbd: m.maps?.length ? String(m.maps.length) : undefined,
    act: () => mapTo(target, c, i, opts?.current, opts?.paramLabel),
  }));
  if (setsLatency(S.project, target)) return [{ t: 'item', label: t('b.rack.mapTo'), disabled: true, title: t('b.rack.mapLatency'), act: () => {} }];
  if (blocked) return [{ t: 'item', label: t('b.rack.mapTo'), disabled: true, title: t('b.rack.mapBlocked'), act: () => {} }];
  return [{ t: 'sub', label: t('b.rack.mapTo'), items: racks.length === 1 ? macros(racks[0]) : racks.map((c): MenuItem => ({ t: 'sub', label: c.name, items: macros(c) })) }];
}

// ---------------------------------------------------------------- effect racks

export const newFxChain = (fx: Fx[] = []): FxChain => ({ id: allocId(), vol: VOL_UNITY, pan: 0, fx: fx.map(plain) });
const newFxRack = (chains: FxChain[]): Fx => ({ id: allocId(), type: 'stinRack', bypass: false, mix: 1, preset: null, params: {}, rack: { chains } });
export const chainName = (c: { name?: string }, i: number) => c.name || t('b.rack.chainN', { n: i + 1 });

/** An insert's effects `ids` into one rack with one chain, where the first of them was: it sounds the same. */
export function groupFx(m: Insert, ids: readonly Id[]): Id | null {
  const list = m.fx.filter(f => ids.includes(f.id) && f.type !== 'stinRack');
  if (!list.length) { say(t('b.rack.noFx')); return null; }
  const at = m.fx.findIndex(f => f.id === list[0].id), rack = newFxRack([newFxChain(list)]);
  commit([...list.map((f): Op => ({ op: 'removeFx', fxId: f.id })), { op: 'putFx', insertId: m.id, fx: rack, index: at }], t('b.rack.group'));
  say(t('b.rack.grouped', { n: list.length }));
  return rack.id;
}
/** A rack's effects back on its insert, chain after chain. */
export function ungroupFx(id: Id): void {
  const ff = findFx(id); if (!ff?.f.rack) return;
  const at = ff.m.fx.findIndex(f => f.id === id), { chains } = ff.f.rack;
  // what was silent in the rack stays off outside it
  const list = chains.flatMap(c => c.fx.map(f => (c.muted || ff.f.bypass ? { ...plain(f), bypass: true } : plain(f))));
  const on = chains.filter(c => !c.muted), only = on[0];
  const same = ff.f.bypass || !chains.length || (on.length === 1 && only.vol === VOL_UNITY && !only.pan && (ff.f.mix ?? 1) === 1);
  commit([{ op: 'removeFx', fxId: id }, ...list.map((fx, i): Op => ({ op: 'putFx', insertId: ff.m.id, fx, index: at + i }))], t('b.rack.ungroup'));
  say(t(same ? 'b.rack.ungrouped' : 'b.rack.ungroupedMany'));
}
/** The op that leaves a rack with these chains. */
export const fxChainsOp = (id: Id, edit: (chains: FxChain[]) => FxChain[]): Op[] => {
  const ff = findFx(id); if (!ff?.f.rack) return [];
  return [fxPut(ff.m.id, { ...ff.f, rack: { ...ff.f.rack, chains: edit(plain(ff.f.rack.chains)) } })];
};
export const patchFxChain = (id: Id, chain: Id, patch: Partial<FxChain>): Op[] => fxChainsOp(id, list => list.map(c => {
  if (c.id !== chain) return c;
  const next = { ...c, ...patch };
  if (!next.name) delete next.name;
  if (!next.muted) delete next.muted;
  return next;
}));
