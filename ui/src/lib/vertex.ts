// Vertex, the suite synth, on a Synth or Hybrid channel (`SynthState.vertex`; the engine side is
// crates/engine/src/dsp/suite/vstudio.rs): its values, presets, Engine switch and "Restore
// original sound".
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
