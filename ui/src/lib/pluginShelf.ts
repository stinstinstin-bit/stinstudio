import { instrumentDisplayName } from './brandNames';
// The Plugins tab of the Browser: every instrument and effect in one list (the suite's, the
// built-in ones and the scanned VST3 / CLAP plugins, the bundled Surge XT, Vaporizer2 and
// Cardinal among them). Pure: what is listed, from the catalog and the last plugin scan; the
// actions are in state/pluginShelf.ts.
import { FAMILY } from './color';
import type { BuiltinKind, Catalog, PluginInfo, PluginScan } from '../api/types';

/** An instrument the tab lists. `suite` and `builtin` ones are made by `state/pluginShelf`. */
export type ShelfInst =
  | { key: string; kind: 'suite'; inst: 'vertex' | 'pulse' | 'grove' | 'chop'; name: string; color: string }
  | { key: string; kind: 'builtin'; inst: 'synth' | 'hybrid' | 'keys' | 'musicbox' | 'resonator'; name: string; color: string }
  | { key: string; kind: 'plugin'; plugin: PluginInfo; name: string; color: string };

/** An effect the tab lists: a built-in one (its catalog type) or a scanned plugin. */
export type ShelfFx =
  | { key: string; kind: 'builtin'; type: BuiltinKind; name: string }
  | { key: string; kind: 'plugin'; plugin: PluginInfo; name: string };

/** The suite's panels that are not on a channel or an insert (they open their own window). */
export type ShelfTool = { key: string; tool: 'nebula' | 'compass' | 'dig' | 'styles' | 'trackpad'; name: string };

const SUITE: { inst: 'vertex' | 'pulse' | 'grove' | 'chop'; name: string; color: string; has: (c: Catalog) => boolean }[] = [
  { inst: 'vertex', name: instrumentDisplayName('vertex', 'Vertex'), color: FAMILY.melodic, has: c => !!c.vertex },
  { inst: 'pulse', name: instrumentDisplayName('pulse', 'Pulse'), color: FAMILY.melodic, has: c => !!c.pulse },
  { inst: 'grove', name: instrumentDisplayName('grove', 'Grove'), color: FAMILY.melodic, has: c => !!c.grove },
  { inst: 'chop', name: instrumentDisplayName('chop', 'Chop'), color: FAMILY.melodic, has: c => !!c.chop },
];
const BUILTIN: { inst: 'synth' | 'hybrid' | 'keys' | 'musicbox' | 'resonator'; name: string; color: string; has: (c: Catalog) => boolean }[] = [
  { inst: 'synth', name: 'Synth', color: FAMILY.melodic, has: c => !!c.synth },
  { inst: 'hybrid', name: instrumentDisplayName('hybrid', 'Hybrid'), color: FAMILY.melodic, has: c => !!c.synth && !!c.hybrid },
  { inst: 'keys', name: 'Keys', color: FAMILY.melodic, has: () => true },
  { inst: 'musicbox', name: 'Music Box', color: FAMILY.melodic, has: () => true },
  { inst: 'resonator', name: 'Resonator', color: FAMILY.melodic, has: () => true },
];

// The bundled VST3 fixture is for host diagnostics, not a production instrument.
// Leave the raw scanner and existing project plug-in identity untouched.
export const isHostTestInstrument = (p: PluginInfo) => /^(?:StinStudio|WAVE) Demo Synth$/i.test(p.name) && /^(?:StinStudio|WAVE)$/i.test(p.vendor);

const byName = <T extends { name: string }>(a: T, b: T) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' });

/** The instruments: the suite's, the built-in ones, then the scanned plugins by name. */
export function shelfInstruments(cat: Catalog | null | undefined, scan: PluginScan | null): { suite: ShelfInst[]; builtin: ShelfInst[]; plugins: ShelfInst[] } {
  const suite: ShelfInst[] = cat ? SUITE.filter(s => s.has(cat)).map(s => ({ key: 'suite:' + s.inst, kind: 'suite', inst: s.inst, name: s.name, color: s.color })) : [];
  const builtin: ShelfInst[] = cat ? BUILTIN.filter(s => s.has(cat)).map(s => ({ key: 'inst:' + s.inst, kind: 'builtin', inst: s.inst, name: s.name, color: s.color })) : [];
  const plugins: ShelfInst[] = (scan?.instruments ?? [])
    .filter(p => !isHostTestInstrument(p))
    .map(p => ({ key: `${p.format}:${p.cid}`, kind: 'plugin' as const, plugin: p, name: p.name, color: FAMILY.melodic }))
    .sort(byName);
  return { suite, builtin, plugins };
}

/** The effects: the built-in ones in `order` (the picker's), then the scanned plugins by name. */
export function shelfEffects(cat: Catalog | null | undefined, scan: PluginScan | null, order: readonly BuiltinKind[], name: (t: BuiltinKind) => string): { builtin: ShelfFx[]; plugins: ShelfFx[] } {
  const builtin: ShelfFx[] = cat ? order.filter(t => t !== 'fet' && cat.types[t]).map(t => ({ key: 'fx:' + t, kind: 'builtin', type: t, name: name(t) })) : [];
  const plugins: ShelfFx[] = (scan?.plugins ?? [])
    .map(p => ({ key: `${p.format}:${p.cid}`, kind: 'plugin' as const, plugin: p, name: p.name }))
    .sort(byName);
  return { builtin, plugins };
}

/** Whether `name` (or the plugin's vendor) holds every word of `q` (case and accents ignored). */
export function shelfMatches(q: string, name: string, vendor = ''): boolean {
  const norm = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
  const hay = norm(name + ' ' + vendor);
  return norm(q).split(/\s+/).filter(Boolean).every(w => hay.includes(w));
}
