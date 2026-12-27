// The built-in synth's channel data: presets, parameter values and new channels. Pure logic over
// the catalog (`Catalog.synth`, served by the engine; the mock serves the generated copy in
// api/synthCatalog.ts). Mirrors crates/engine/src/poly/params.rs.
import { FAMILY } from './color';
import { HYBRID_MACRO_MAX, HYBRID_TEX, VOL_UNITY, type Catalog, type Channel, type HybridCatalog, type HybridPreset, type HybridState, type HybridTexture, type Id, type ParamDef, type SynthCatalog, type SynthPreset, type SynthState } from '../api/types';
import { tName } from './i18n';
import { keysInstrument } from './keysCatalog';
import { HYBRID_CATALOG } from '../api/hybridCatalog';

/** Every parameter definition, in panel order. */
export const synthParams = (cat: SynthCatalog): ParamDef[] => cat.sections.flatMap(s => s.params);

export function synthParam(cat: SynthCatalog, id: string): ParamDef | undefined {
  for (const s of cat.sections) for (const d of s.params) if (d.id === id) return d;
  return undefined;
}

/** The default value of every parameter (a blank patch). */
export function synthDefaults(cat: SynthCatalog): Record<string, number> {
  return Object.fromEntries(synthParams(cat).map(d => [d.id, d.def]));
}

/** The value a channel plays for `id` (its own, else the default). */
export function synthValue(cat: SynthCatalog, s: SynthState, id: string): number {
  return s.params[id] ?? synthParam(cat, id)?.def ?? 0;
}

/** Clamps like the engine (`params::clamp`): into the range, choices rounded to an option. */
export function clampSynth(d: ParamDef, v: number): number {
  if (!isFinite(v)) return d.def;
  const x = Math.min(d.max, Math.max(d.min, v));
  return d.options ? Math.round(x) : x;
}

export const synthPreset = (cat: SynthCatalog, name: string): SynthPreset | undefined => cat.presets.find(p => p.name === name);

/** A synth state holding preset `name` (the blank patch when there is no such preset). */
export function presetState(cat: SynthCatalog, name: string | null): SynthState {
  const p = name ? synthPreset(cat, name) : undefined;
  return p ? { preset: p.name, params: { ...p.params } } : { preset: null, params: synthDefaults(cat) };
}

/** Key a step plays: basses an octave and a half lower than everything else. */
export const synthRoot = (category: string | undefined) => (category === '808' || category === 'Bas' ? 36 : 60);

/** The synth patch a channel plays: a synth's, or a Hybrid's (its instrument is beside it). */
export const synthOf = (c: Channel): SynthState | null => (c.kind === 'synth' ? c.synth : c.kind === 'hybrid' ? c.hybrid : null);

const hybridViews = new WeakMap<HybridCatalog, SynthCatalog>();
/**
 * A Hybrid's parameters and presets as a synth catalog: the synth's sections with the Hybrid's
 * starting values, then the Hybrid's own sections (sample layer, layer filter, layer envelope,
 * granular, sculpt); the Hybrid's own categories and presets. One object per catalog, so it can
 * be a component's stable input.
 */
export function hybridView(synth: SynthCatalog, h: HybridCatalog): SynthCatalog {
  let v = hybridViews.get(h);
  if (!v) {
    const based = (d: ParamDef): ParamDef => (d.id in h.base ? { ...d, def: h.base[d.id] } : d);
    v = {
      ...synth,
      sections: [...synth.sections, ...h.sections].map(s => ({ ...s, params: s.params.map(based) })),
      categories: h.categories,
      presets: h.presets,
    };
    hybridViews.set(h, v);
  }
  return v;
}

/** The catalog a channel's patch is read against: the synth's, or the Hybrid's view of it. */
export const catalogFor = (cat: Catalog, c: Pick<Channel, 'kind'>): SynthCatalog => (c.kind === 'hybrid' ? hybridView(cat.synth, cat.hybrid) : cat.synth);

/**
 * The mod matrix destinations a channel offers: a synth channel stops before the Hybrid's own
 * (`HybridCatalog.hybridDests`), a Hybrid has them all. `all` is the catalog's option list.
 */
export function matrixDests(all: string[], kind: Channel['kind'], hybridDests: number | undefined): string[] {
  return kind === 'hybrid' || hybridDests == null ? all : all.slice(0, hybridDests);
}

/** The instrument a Hybrid plays when it names none (`keys::DEFAULT_INSTRUMENT`). */
export const HYBRID_DEFAULT_INSTRUMENT = 'grand-piano';

/** The built-in texture a Hybrid instrument id names (`tex:` + id), else undefined. */
export function hybridTexture(h: Pick<HybridCatalog, 'textures'>, instrument: string): HybridTexture | undefined {
  return instrument.startsWith(HYBRID_TEX) ? h.textures.find(x => x.id === instrument.slice(HYBRID_TEX.length)) : undefined;
}

/** What a Hybrid's sample layer plays, by name: the user's own recording (a project source),
 *  a texture, or an instrument (its id when the catalogs do not know it). */
export function hybridLayerName(h: Pick<HybridState, 'instrument' | 'sample'>, sources: readonly { id: Id; name: string }[], textures: Pick<HybridCatalog, 'textures'> = HYBRID_CATALOG): string {
  if (h.sample != null) return sources.find(s => s.id === h.sample)?.name ?? `#${h.sample}`;
  return hybridTexture(textures, h.instrument)?.name ?? keysInstrument(h.instrument)?.name ?? h.instrument;
}

/** The names a Hybrid shows on its four macros: its own, else "Macro 1".."Macro 4". */
export function macroNames(s: Pick<HybridState, 'macros'>): string[] {
  return [0, 1, 2, 3].map(i => s.macros?.[i]?.trim() || `Macro ${i + 1}`);
}

/** The macro names to store after renaming Macro `n` (1..4) to `name`: trimmed and cut to
 *  24 characters, an empty name is the default again, and four defaults are stored as none. */
export function withMacroName(s: Pick<HybridState, 'macros'>, n: number, name: string): string[] {
  const names = macroNames(s);
  names[n - 1] = [...name.trim()].slice(0, HYBRID_MACRO_MAX).join('') || `Macro ${n}`;
  return names.every((x, i) => x === `Macro ${i + 1}`) ? [] : names;
}

/**
 * A new Hybrid channel playing preset `name`, or the grand piano's recordings alone. `cat` is
 * the Hybrid's view ([`hybridView`]).
 */
export function newHybridChannel(cat: SynthCatalog, id: Id, name: string | null, color: string = FAMILY.melodic): Channel {
  const p = name ? (synthPreset(cat, name) as HybridPreset | undefined) : undefined;
  return {
    id, name: p ? tName(p.name) : 'Hybrid', color, kind: 'hybrid',
    hybrid: { instrument: p?.instrument ?? HYBRID_DEFAULT_INSTRUMENT, ...(p?.macros?.length ? { macros: [...p.macros] } : {}), ...presetState(cat, p?.name ?? null) },
    vol: VOL_UNITY, pan: 0, mute: false, solo: false, insert: null, root: 60,
  };
}

/** A new synth channel playing preset `name` (or the blank patch). */
export function newSynthChannel(cat: SynthCatalog, id: Id, name: string | null, color: string = FAMILY.melodic): Channel {
  const synth = presetState(cat, name);
  return {
    // named in the interface's language (a factory name is English in the engine)
    id, name: synth.preset ? tName(synth.preset) : 'Synth', color, kind: 'synth', synth,
    vol: VOL_UNITY, pan: 0, mute: false, solo: false, insert: null, root: synthRoot(name ? synthPreset(cat, name)?.category : undefined),
  };
}

/** `c` with one parameter changed (clamped); the preset name is dropped (the sound is edited). */
export function withSynthParam(cat: SynthCatalog, c: Channel, id: string, v: number): Channel {
  const d = synthParam(cat, id);
  if (!d) return c;
  if (c.kind === 'hybrid') return { ...c, hybrid: { ...c.hybrid, preset: null, params: { ...c.hybrid.params, [id]: clampSynth(d, v) } } };
  if (c.kind !== 'synth') return c;
  return { ...c, synth: { ...c.synth, preset: null, params: { ...c.synth.params, [id]: clampSynth(d, v) } } };
}

/** `c` switched to preset `name` (keeps the channel's name, routing and levels). */
export function withSynthPreset(cat: SynthCatalog, c: Channel, name: string): Channel {
  const p = synthPreset(cat, name);
  if (!p) return c;
  // a Hybrid preset brings what its sample layer plays (the user's own recording gives way, as
  // in the engine's `preset_state`) and the names of its macros
  if (c.kind === 'hybrid') {
    const hp = p as HybridPreset;
    return { ...c, hybrid: { instrument: hp.instrument ?? c.hybrid.instrument, ...(hp.macros?.length ? { macros: [...hp.macros] } : {}), ...presetState(cat, name), ...keepVertex(c.hybrid) } };
  }
  if (c.kind !== 'synth') return c;
  return { ...c, synth: { ...presetState(cat, name), ...keepVertex(c.synth) } };
}

/** The Vertex state a synth state carries (its Classic engine plays the patch: a patch edit or a
 *  Classic preset keeps Vertex on the channel). */
export const keepVertex = (s: SynthState): Pick<SynthState, 'vertex'> => (s.vertex ? { vertex: s.vertex } : {});

/** Engine validation of a synth state (`ops.rs` PutChannel): null when valid, else the error.
 * `hybridDests` (a synth channel's state only): the matrix destinations from there on are a
 * Hybrid's own. */
export function synthError(cat: SynthCatalog, s: SynthState, hybridDests?: number): string | null {
  for (const [k, v] of Object.entries(s.params ?? {})) {
    if (!synthParam(cat, k)) return `synth has no parameter \`${k}\``;
    if (typeof v !== 'number' || !isFinite(v)) return `synth parameter \`${k}\` must be a number`;
    if (hybridDests != null && /^m.*_dst$/.test(k) && v >= hybridDests) return `synth matrix target ${v} is a Hybrid's own (\`${k}\`)`;
  }
  return null;
}

/** Filter models and modes (`params::MODELS`, `params::FILTERS`). */
export const MODEL = { clean: 0, ladder: 1, cascade: 2, bite: 3 } as const;

/** Small-signal magnitude (dB) of the synth's filter at `f` Hz: model, mode (LP12, LP24, BP, HP,
 * notch), cutoff, resonance 0..1 and the high pass after the voices (≤ 20.5 Hz = off). Mirrors
 * `poly::analog` (loop gains Ladder 4.8·res, Cascade 4.6·res with bass make-up 1 + 0.7·k in the
 * low-pass modes, Bite 2.6·res of band feedback) and
 * the Clean SVF; the analog models' saturation only caps the peak, so the curve is what a quiet
 * signal meets. The cutoff of Ladder and Cascade is the frequency the resonance sings at: with
 * four poles they are 12 dB down there, like the transistor ladder. */
export function filterDb(model: number, mode: number, fc: number, res: number, hpf: number, f: number): number {
  const x = f / fc;
  // complex helpers: [re, im]
  type C = [number, number];
  const mul = (a: C, b: C): C => [a[0] * b[0] - a[1] * b[1], a[0] * b[1] + a[1] * b[0]];
  const div = (a: C, b: C): C => { const d = b[0] * b[0] + b[1] * b[1]; return [(a[0] * b[0] + a[1] * b[1]) / d, (a[1] * b[0] - a[0] * b[1]) / d]; };
  const add = (...cs: C[]): C => cs.reduce((s, c) => [s[0] + c[0], s[1] + c[1]], [0, 0] as C);
  const sc = (k: number, a: C): C => [k * a[0], k * a[1]];
  const abs2 = (a: C) => a[0] * a[0] + a[1] * a[1];
  const s: C = [0, x], one: C = [1, 0];
  let mag2: number;
  if (model === MODEL.ladder || model === MODEL.cascade) {
    // display: just under the self-oscillation threshold, so the peak stays finite
    const k = Math.min((model === MODEL.cascade ? 4.6 : 4.8) * res, 3.96);
    const comp = model === MODEL.cascade && mode <= 1 ? 1 + 0.7 * k : 1;
    const a = div(one, add(one, s)), a2 = mul(a, a), a3 = mul(a2, a), a4 = mul(a2, a2);
    const u = div([comp, 0], add(one, sc(k, a4)));
    const tap: C = mode === 0 ? a2 : mode === 2 ? sc(4, add(a2, sc(-2, a3), a4)) : mode === 3 ? add(one, sc(-2, a), a2) : mode === 4 ? add(one, sc(-2, a), sc(2, a2)) : a4;
    mag2 = abs2(mul(tap, u));
  } else if (model === MODEL.bite) {
    // two one-poles with positive feedback of their band a(1 − a): u = x / (1 − k·a(1 − a))
    const k = Math.min(2.6 * res, 1.97);
    const a = div(one, add(one, s)), a2 = mul(a, a), band = add(a, sc(-1, a2));
    const u = div(one, add(one, sc(-k, band)));
    const tap: C = mode === 2 ? sc(2, band) : mode === 3 ? add(one, sc(-2, a), a2) : mode === 4 ? add(one, sc(-2, a), sc(2, a2)) : a2;
    let h = mul(tap, u);
    if (mode === 1) { const s2 = mul(s, s); h = mul(h, div(one, add(s2, sc(1 / 0.5412, s), one))); }
    mag2 = abs2(h);
  } else {
    // the Clean SVF (LP24: a fixed Butterworth pair, then the resonant one)
    const Q = 0.707 * Math.pow(18, res * res);
    const re = 1 - x * x, im = x / Q, den = re * re + im * im;
    mag2 = mode === 0 ? 1 / den : mode === 1 ? 1 / (den * den) : mode === 2 ? im * im / den : mode === 3 ? x ** 4 / den : (re * re) / den;
  }
  if (hpf > 20.5) {
    const y = f / hpf;
    mag2 *= y ** 4 / ((1 - y * y) ** 2 + 2 * y * y);
  }
  return 10 * Math.log10(Math.max(1e-12, mag2));
}
