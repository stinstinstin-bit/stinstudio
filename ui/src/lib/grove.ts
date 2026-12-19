// Grove, the suite's texture instrument, on a Synth channel (`synth.grove`; the engine side is
// crates/engine/src/dsp/suite/gstudio.rs): its values and presets (Layers and Morph; Audio in
// runs on an insert).
import type { Channel, GroveState, SuiteInstCatalog, SynthState } from '../api/types';

export const groveCatalog = (cat: { grove?: SuiteInstCatalog } | null | undefined) => cat?.grove ?? null;

/** The channel's Grove state, if Grove is on it. */
export const groveOf = (c: Channel): GroveState | null => (c.kind === 'synth' ? c.synth.grove ?? null : null);

/** Grove plays the channel (a Pulse on it plays instead). */
export const grovePlays = (c: Channel) => !!groveOf(c) && !(c.kind === 'synth' && c.synth.pulse);

export function withGrove(c: Channel, v: GroveState | null): Channel {
  if (c.kind !== 'synth') return c;
  const s: SynthState = { ...c.synth };
  if (v) s.grove = v; else delete s.grove;
  return { ...c, synth: s };
}

/** One row set (the preset mark goes). */
export function withGroveParam(c: Channel, id: string, x: number): Channel {
  const v = groveOf(c);
  if (!v) return c;
  return withGrove(c, { params: { ...v.params, [id]: x } });
}

/** Channel preset `i` (its overrides on the defaults, as `gstudio::load_preset` saves them). */
export function withGrovePreset(cat: SuiteInstCatalog, c: Channel, i: number): Channel {
  const p = cat.presets[i];
  if (!p || c.kind !== 'synth') return c;
  const params: Record<string, number> = {};
  for (const d of cat.params) { const x = p.params[d.id]; if (x != null && x !== d.def) params[d.id] = x; }
  return withGrove(c, { params, preset: i });
}

/** Grove put on a channel that has none: the first "Start here" preset (`gstudio::first_open`). */
export function withGroveOn(cat: SuiteInstCatalog, c: Channel): Channel {
  const i = cat.face.presets.findIndex(p => p.startHere);
  return withGrovePreset(cat, c, Math.max(0, i));
}
