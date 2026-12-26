// Vertex, the suite synth, on a Synth or Hybrid channel (`SynthState.vertex`; the engine side is
// crates/engine/src/dsp/suite/vstudio.rs): its values, presets, Engine switch and "Restore
// original sound".
import { untrack } from 'solid-js';
import type { Catalog, Channel, ParamDef, SynthState, VertexCatalog, VertexState } from '../api/types';

/** The row that picks the engine: 0 Full, 1 Classic. */
export const ENGINE = 'engine';

/** The synth state of a Synth or Hybrid channel (where Vertex can be). */
export const synthStateOf = (c: Channel): SynthState | null => (c.kind === 'synth' ? c.synth : c.kind === 'hybrid' ? c.hybrid : null);

/** The channel's Vertex state, if Vertex is on it. */
export const vertexOf = (c: Channel): VertexState | null => synthStateOf(c)?.vertex ?? null;

/** Whether `v` plays Vertex's own (Full) engine; Classic plays the built-in synth's patch. */
export const isFull = (v: VertexState) => (v.params[ENGINE] ?? 0) < 0.5;

/** The channel plays Vertex's Full engine. */
export const vertexFull = (c: Channel) => { const v = vertexOf(c); return !!v && isFull(v); };

export const vertexCatalog = (cat: Catalog | null | undefined): VertexCatalog | null => cat?.vertex ?? null;

/** A row's value: the channel's own, else its default (`vstudio::values`, before sanitizing). */
export function vertexValue(v: VertexState, d: ParamDef): number {
  const x = v.params[d.id];
  return x == null || !Number.isFinite(x) ? d.def : Math.min(d.max, Math.max(d.min, d.options ? Math.round(x) : x));
}

/** `c` with its Vertex state replaced (a Synth's or a Hybrid's). */
export function withVertex(c: Channel, v: VertexState | null): Channel {
  const put = (s: SynthState): SynthState => { const n = { ...s }; if (v) n.vertex = v; else delete n.vertex; return n; };
  if (c.kind === 'synth') return { ...c, synth: put(c.synth) };
  if (c.kind === 'hybrid') return { ...c, hybrid: { ...c.hybrid, ...put(c.hybrid) } };
  return c;
}

/** One row set (the preset mark goes: an edit is not the preset any more). */
export function withVertexParam(c: Channel, id: string, x: number): Channel {
  const v = vertexOf(c);
  if (!v) return c;
  const { preset: _was, ...rest } = v;
  return withVertex(c, { ...rest, params: { ...v.params, [id]: x } });
}

/** Which layer an edit goes to: A (the channel's own values) or B (Layers and Morph's second layer). */
export type VertexLayer = 'a' | 'b';

/** The values of layer `l`: Layer B starts as a copy of A until it is edited. */
export const layerState = (v: VertexState, l: VertexLayer): VertexState => (l === 'b' ? { params: v.layerB ?? v.params } : v);

/** One row set on layer `l` (Layer B made from A's values on its first edit). */
export function withVertexLayerParam(c: Channel, l: VertexLayer, id: string, x: number): Channel {
  if (l === 'a') return withVertexParam(c, id, x);
  const v = vertexOf(c);
  if (!v) return c;
  const { preset: _was, ...rest } = v;
  return withVertex(c, { ...rest, layerB: { ...(v.layerB ?? v.params), [id]: x } });
}

/** Factory preset `i` on the channel (its overrides on the defaults, as the engine's
 *  `vstudio::load_preset` saves them; the engine Full; a layered preset's Layer B with it). */
export function withVertexPreset(cat: VertexCatalog, c: Channel, i: number): Channel {
  const p = cat.presets[i];
  if (!p || !synthStateOf(c)) return c;
  const params: Record<string, number> = {};
  for (const d of cat.params) { const x = p.params[d.id]; if (x != null && x !== d.def) params[d.id] = x; }
  const layerB = cat.layerB?.[String(i)];
  return withVertex(c, layerB ? { params, preset: i, layerB: { ...layerB } } : { params, preset: i });
}

/** Vertex put on a channel that has none: its Full engine on the first ("Init") preset. */
export const withVertexOn = (cat: VertexCatalog, c: Channel) => withVertexPreset(cat, c, 0);

/** "Restore original sound": Vertex off, the built-in synth (or Hybrid) playing the patch the
 *  channel holds (`vstudio::restore`). */
export const restoredChannel = (c: Channel) => withVertex(c, null);

/** The names of the eight big controls: the preset's while one is loaded, else Init's. */
export function macroNames(cat: VertexCatalog, v: VertexState): string[] {
  return cat.face.macros[v.preset ?? 0] ?? cat.face.macros[0] ?? cat.params.slice(0, 8).map(d => d.label);
}

/** The rows of every group "All controls" shows, in table order. */
export const vertexGroups = (cat: VertexCatalog) => cat.face.groups.map(g => ({ group: g.group, rows: cat.params.slice(g.from, g.to) }));

/** Several rows set on layer `l` as one edit. */
export const withVertexLayerParams = (c: Channel, l: VertexLayer, rows: Record<string, number>): Channel =>
  Object.entries(rows).reduce((n, [id, x]) => withVertexLayerParam(n, l, id, x), c);

/** Matrix destinations whose name is not the row's label. */
const DST_NAMES: Record<string, string> = {
  tune: 'Pitch', pan: 'Pan', bus_drive: 'Bus drive', bus_dim: 'Bus dimension', bus_chorus: 'Bus chorus', bus_delay: 'Bus delay', bus_reverb: 'Bus reverb', bus_width: 'Width',
};

interface VertexIndex { rows: Map<string, ParamDef>; at: Map<string, number>; dst: Map<string, number | null>; slots: { n: number; src: ParamDef; dst: ParamDef; amt: ParamDef }[] }
const indexes = new WeakMap<VertexCatalog, VertexIndex>();
/** The table's 2,225 rows by id, and its matrix slots: made once per catalog (every knob asks). */
export function vertexIndex(cat: VertexCatalog): VertexIndex {
  let x = indexes.get(cat);
  if (!x) {
    // untracked: the catalog does not change, and the knob that asks first must not watch all of it
    const list = untrack(() => cat.params.map(d => ({ ...d })));
    const rows = new Map(list.map(d => [d.id, d])), slots: VertexIndex['slots'] = [];
    for (let n = 1; rows.has(`m${n}_src`); n++) slots.push({ n, src: rows.get(`m${n}_src`)!, dst: rows.get(`m${n}_dst`)!, amt: rows.get(`m${n}_amt`)! });
    x = { rows, at: new Map(list.map((d, i) => [d.id, i])), dst: new Map(), slots };
    indexes.set(cat, x);
  }
  return x;
}

/** The matrix destination that moves row `id` (its choice number), or null when none does. */
export function vertexDst(cat: VertexCatalog, id: string): number | null {
  const x = vertexIndex(cat), had = x.dst.get(id);
  if (had !== undefined) return had;
  const names = x.rows.get('m1_dst')?.options, d = x.rows.get(id);
  if (!names || !d) return null;
  const osc = /^(osc[a-f])_(semi|warp[12]_amt|fm_fb)$/.exec(id);
  const name = osc ? `Osc ${osc[1][3].toUpperCase()} ${{ semi: 'pitch', warp1_amt: 'warp 1', warp2_amt: 'warp 2', fm_fb: 'feedback' }[osc[2]]}` : DST_NAMES[id] ?? d.label;
  const i = names.indexOf(name), dst = i > 0 ? i : null;
  x.dst.set(id, dst);
  return dst;
}

export interface VertexRoute { slot: number; src: number; dst: number; amt: number }

/** How many matrix slots the table has. */
export const vertexSlots = (cat: VertexCatalog) => vertexIndex(cat).slots.length;

/** Every matrix slot in use (a source and a destination picked). */
export function vertexRoutes(cat: VertexCatalog, v: VertexState): VertexRoute[] {
  const out: VertexRoute[] = [];
  for (const s of vertexIndex(cat).slots) {
    const src = vertexValue(v, s.src), dst = src > 0 ? vertexValue(v, s.dst) : 0;
    if (dst > 0) out.push({ slot: s.n, src, dst, amt: vertexValue(v, s.amt) });
  }
  return out;
}

/** The rows that route source `src` to destination `dst`: the slot that already does (25 % more), else
 *  the first free one at 25 %. Null when all the slots are taken. */
export function routeRows(cat: VertexCatalog, v: VertexState, src: number, dst: number): Record<string, number> | null {
  const used = vertexRoutes(cat, v), had = used.find(r => r.src === src && r.dst === dst);
  if (had) return { [`m${had.slot}_amt`]: Math.min(100, had.amt + 25) };
  const n = vertexSlots(cat);
  for (let slot = 1; slot <= n; slot++) {
    if (used.some(r => r.slot === slot)) continue;
    // a slot's leftovers (its scaler and polarity) go with its old route
    return { [`m${slot}_src`]: src, [`m${slot}_dst`]: dst, [`m${slot}_amt`]: 25, [`m${slot}_aux`]: 0, [`m${slot}_pol`]: 0 };
  }
  return null;
}
