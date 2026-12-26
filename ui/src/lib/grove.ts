// Grove, the suite's texture instrument, on a Synth channel (`synth.grove`; the engine side is
// crates/engine/src/dsp/suite/gstudio.rs): its values and presets (Layers and Morph), and in Audio in
// the mixer insert it listens to (`input`).
import type { Channel, GroveState, Id, Insert, SuiteInstCatalog, SynthState } from '../api/types';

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

/** The mode row's value for Audio in (`grove::params::MODE_AUDIO_IN`). */
export const GROVE_AUDIO_IN = 2;

/** Grove is in Audio in: it plays another mixer insert's audio, not notes. */
export const groveListens = (c: Channel) => (groveOf(c)?.params.mode ?? 0) === GROVE_AUDIO_IN;

/** The inserts Audio in can listen to: any but the master and the channel's own (ops.rs PutChannel). */
export const groveSources = (inserts: Insert[], c: Channel) => inserts.filter(m => m.id !== 0 && m.id !== c.insert);

/** `v` keeping the insert Grove listens to (`input`) from `old`. */
const keepInput = (v: GroveState, old: GroveState | null): GroveState => (old?.input != null ? { ...v, input: old.input } : v);

/** One row set (the preset mark goes; the insert it listens to stays). */
export function withGroveParam(c: Channel, id: string, x: number): Channel {
  const v = groveOf(c);
  if (!v) return c;
  return withGrove(c, keepInput({ params: { ...v.params, [id]: x } }, v));
}

/** The insert Audio in listens to (`null`: none, it plays silence). */
export function withGroveInput(c: Channel, id: Id | null): Channel {
  const v = groveOf(c);
  if (!v) return c;
  const n: GroveState = { ...v };
  if (id == null) delete n.input; else n.input = id;
  return withGrove(c, n);
}

/** Channel preset `i` (its overrides on the defaults, as `gstudio::load_preset` saves them). */
export function withGrovePreset(cat: SuiteInstCatalog, c: Channel, i: number): Channel {
  const p = cat.presets[i];
  if (!p || c.kind !== 'synth') return c;
  const params: Record<string, number> = {};
  for (const d of cat.params) { const x = p.params[d.id]; if (x != null && x !== d.def) params[d.id] = x; }
  return withGrove(c, keepInput({ params, preset: i }, groveOf(c)));
}

/** Grove put on a channel that has none: the first "Start here" preset (`gstudio::first_open`). */
export function withGroveOn(cat: SuiteInstCatalog, c: Channel): Channel {
  const i = cat.face.presets.findIndex(p => p.startHere);
  return withGrovePreset(cat, c, Math.max(0, i));
}
