import { describe, expect, it } from 'vitest';
import type { BuiltinKind, Catalog, PluginInfo, PluginScan } from '../api/types';
import { shelfEffects, shelfInstruments, shelfMatches } from './pluginShelf';

const plug = (name: string, vendor: string, category = 'Instrument'): PluginInfo => ({ format: 'vst3', path: `/plugins/${name}.vst3`, cid: name, name, vendor, category });
const scan: PluginScan = {
  plugins: [plug('Surge XT Effects', 'Surge Synth Team', 'Fx'), plug('CardinalFX', 'DISTRHO', 'Fx')],
  instruments: [plug('Vaporizer2', 'VAST Dynamics'), plug('Surge XT', 'Surge Synth Team'), plug('Cardinal', 'DISTRHO')],
  unavailable: {},
};
const cat = { synth: {}, hybrid: {}, vertex: {}, pulse: {}, grove: {}, chop: {}, types: { eq: { name: 'EQ' }, crest: { name: 'Crest' }, fet: { name: 'FET' } } } as unknown as Catalog;

describe('the Plugins tab lists', () => {
  it('the suite, the built-in instruments and every scanned instrument plugin by name', () => {
    const l = shelfInstruments(cat, scan);
    expect(l.suite.map(x => x.name)).toEqual(['Signalcut', 'Pocket', 'Aftergroove', 'Cutshop']);
    expect(l.builtin.map(x => x.name)).toEqual(['Synth', 'Collage', 'Keys', 'Music Box', 'Resonator']);
    expect(l.plugins.map(x => x.name)).toEqual(['Cardinal', 'Surge XT', 'Vaporizer2']);
  });

  it('keeps the host test synth out of production browsing without filtering third-party names', () => {
    const extra = [plug('StinStudio Demo Synth', 'StinStudio'), plug('WAVE Demo Synth', 'WAVE'), plug('Demo Synth', 'Other')];
    const l = shelfInstruments(cat, { ...scan, instruments: [...(scan.instruments ?? []), ...extra] });
    expect(l.plugins.map(p => p.name)).toContain('Demo Synth');
    expect(l.plugins.map(p => p.name)).not.toContain('StinStudio Demo Synth');
    expect(l.plugins.map(p => p.name)).not.toContain('WAVE Demo Synth');
  });

  it('the built-in effects in the given order (no FET row: it sits under Compressor) and the effect plugins', () => {
    const order: BuiltinKind[] = ['crest', 'fet', 'eq', 'lens'];
    const l = shelfEffects(cat, scan, order, t => t.toUpperCase());
    expect(l.builtin.map(x => x.name)).toEqual(['CREST', 'EQ']);
    expect(l.plugins.map(x => x.name)).toEqual(['CardinalFX', 'Surge XT Effects']);
  });

  it('nothing from a scan that has not finished, and only what the search words find', () => {
    expect(shelfInstruments(cat, null).plugins).toEqual([]);
    expect(shelfMatches('surge', 'Surge XT')).toBe(true);
    expect(shelfMatches('vast', 'Vaporizer2', 'VAST Dynamics')).toBe(true);
    expect(shelfMatches('surge fx', 'Surge XT')).toBe(false);
    expect(shelfMatches('', 'Anything')).toBe(true);
  });
});
