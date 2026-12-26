// Pulse, the suite drum machine, on a Synth channel (`synth.pulse`; the engine side is
// crates/engine/src/dsp/suite/pstudio.rs): its values, presets and genre styles. A preset's or a
// style's kit is built by the engine (op `pulseKit`); single rows are edited here.
import type { Channel, Op, PulseCatalog, PulseState, SynthState } from '../api/types';

export const pulseCatalog = (cat: { pulse?: PulseCatalog } | null | undefined) => cat?.pulse ?? null;

export const pulseOf = (c: Channel): PulseState | null => (c.kind === 'synth' ? c.synth.pulse ?? null : null);

export function withPulse(c: Channel, v: PulseState | null): Channel {
  if (c.kind !== 'synth') return c;
  const s: SynthState = { ...c.synth };
  if (v) s.pulse = v; else delete s.pulse;
  return { ...c, synth: s };
}

/** One row set (the preset mark goes; the style and its grooves stay). */
export function withPulseParam(c: Channel, id: string, x: number): Channel {
  const v = pulseOf(c);
  if (!v) return c;
  const n: PulseState = { ...v, params: { ...v.params, [id]: x } };
  delete n.preset;
  return withPulse(c, n);
}

/** Lane `lane` (0..31) playing project source `id` as its sample layer, or (`null`) not. */
export function withPulseSample(c: Channel, lane: number, id: number | null): Channel {
  const v = pulseOf(c);
  if (!v) return c;
  const samples = { ...(v.samples ?? {}) };
  if (id == null) delete samples[String(lane)]; else samples[String(lane)] = id;
  const n: PulseState = { ...v, samples };
  if (!Object.keys(samples).length) delete n.samples;
  return withPulse(c, n);
}

/** The lanes with a sample layer, in lane order: lane index and source. */
export function pulseSamples(v: PulseState | null): { lane: number; source: number }[] {
  return Object.entries(v?.samples ?? {}).map(([l, s]) => ({ lane: +l, source: s })).sort((a, b) => a.lane - b.lane);
}

/** The op that loads preset `i` (the engine builds its kit and grooves). */
export const pulsePresetOp = (chanId: number, i: number): Op => ({ op: 'pulseKit', chanId, preset: i });

/** The op that loads style `style` (a generated kit with `kitSeed`, a generated groove with `grooveSeed`). */
export const pulseStyleOp = (chanId: number, style: number, kitSeed = 0, grooveSeed = 0): Op => ({ op: 'pulseKit', chanId, style, kitSeed, grooveSeed });

/** Pulse off: the channel's synth plays again. */
export const pulseOffOp = (chanId: number): Op => ({ op: 'pulseKit', chanId });

/** A seed for "New kit" / "New groove" (1..999999). */
export const newSeed = () => 1 + Math.floor(Math.random() * 999_999);

/** Styles grouped for the browser, in catalog order. */
export function styleGroups(cat: PulseCatalog): { group: string; styles: { i: number; name: string; bpm: number }[] }[] {
  return cat.groups.map(group => ({ group, styles: cat.styles.map((s, i) => ({ i, name: s.name, bpm: s.bpm })).filter(s => cat.styles[s.i].group === group) }));
}
