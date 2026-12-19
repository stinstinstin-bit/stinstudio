// Chop, the suite sampler, on a sampler channel (`chop` on the channel; the engine side is
// crates/engine/src/dsp/suite/cstudio.rs): its values, presets, mode and "Restore original sound".
import type { Channel, ChopState, ParamDef, SuiteInstCatalog } from '../api/types';

type Sample = Extract<Channel, { kind: 'sample' }>;

export const chopCatalog = (cat: { chop?: SuiteInstCatalog } | null | undefined) => cat?.chop ?? null;

/** The channel's Chop state, if Chop is on it. */
export const chopOf = (c: Channel): ChopState | null => (c.kind === 'sample' ? c.chop ?? null : null);

/** A row's value: the channel's own, else its default. */
export function stateValue(v: { params: Record<string, number> }, d: ParamDef): number {
  const x = v.params[d.id];
  return x == null || !Number.isFinite(x) ? d.def : Math.min(d.max, Math.max(d.min, d.options ? Math.round(x) : x));
}

/** Modes: Slice 0, Multi 1, Classic 2, Loop 3, Vocal 4 (chop/params.rs). */
export const MODE_CLASSIC = 2, MODE_MULTI = 1;
/** Rows Classic reads on top of the sampler (cstudio.rs `CLASSIC_ROWS`). */
const CLASSIC_ROWS = ['start', 'pitch', 'tune', 'snap', 'trigger', 'tone', 'era', 'gain', 'pan', 'formant'];

/** Whether `v` plays a Chop instance (cstudio.rs `is_full`); false: the channel's own sampler path. */
export function chopFull(cat: SuiteInstCatalog, v: ChopState): boolean {
  const def = (id: string) => cat.params.find(d => d.id === id);
  const m = def('mode'), mode = m ? stateValue(v, m) : 0;
  if (mode === MODE_MULTI && hasMap(v)) return true;
  if (mode !== MODE_CLASSIC && mode !== MODE_MULTI) return true;
  return CLASSIC_ROWS.some(id => { const d = def(id); return !!d && stateValue(v, d) !== d.def; });
}

export function withChop(c: Channel, v: ChopState | null): Channel {
  if (c.kind !== 'sample') return c;
  const n: Sample = { ...c };
  if (v) n.chop = v; else delete n.chop;
  return n;
}

/** Whether `v` holds a Multi zone map (made by auto-sampling); Multi plays it, the other modes keep it. */
export const hasMap = (v: ChopState) => !!v.multi?.sfz.trim();
/** The zone map, kept through row and preset changes. */
const keepMap = (v: ChopState | null) => (v?.multi ? { multi: v.multi } : {});

export const withChopParam = (c: Channel, id: string, x: number) => { const v = chopOf(c); return v ? withChop(c, { params: { ...v.params, [id]: x }, ...keepMap(v) }) : c; };

/** Factory preset `i` (its overrides on the defaults, as cstudio.rs `load_preset` saves them). */
export function withChopPreset(cat: SuiteInstCatalog, c: Channel, i: number): Channel {
  const p = cat.presets[i];
  if (!p) return c;
  const params: Record<string, number> = {};
  for (const d of cat.params) { const x = p.params[d.id]; if (x != null && x !== d.def) params[d.id] = x; }
  return withChop(c, { params, preset: i, ...keepMap(chopOf(c)) });
}

/** Chop put on a sampler channel that has none: Slice mode, the first preset. */
export const withChopOn = (cat: SuiteInstCatalog, c: Channel) => withChopPreset(cat, c, 0);

/** Instrument channels that can be auto-sampled into a Chop Multi (anything that plays notes with its own sound). */
export const canAutoSample = (c: Channel) =>
  !c.frozen && !c.midiOut && (c.kind === 'synth' || c.kind === 'hybrid' || c.kind === 'keys' || c.kind === 'musicbox' || c.kind === 'resonator' || c.kind === 'plugin');

/** The auto-sampler's starting plan: two octaves either side of C4, every minor third, three velocity layers. */
export const AUTO_SAMPLE_DEFAULT = { lo: 36, hi: 96, step: 3, layers: 3, rr: 1, hold: 3, tail: 2 };

/** How many takes a plan makes (the engine refuses more than 1024). */
export function autoSampleTakes(s: { lo: number; hi: number; step: number; layers: number; rr: number }): number {
  if (!(s.step >= 1) || s.hi < s.lo) return 0;
  return (Math.floor((s.hi - s.lo) / s.step) + 1) * s.layers * s.rr;
}
