import { describe, expect, it } from 'vitest';
import { EDITOR_ALIASES, FX_ALIASES, INST_ALIASES, TOOL_ALIASES, nativeCounterpartIds, matchScore, prepare, soundKey, type SearchDoc } from './fxSearch';
import type { BuiltinKind } from '../api/types';

const builtin = (k: BuiltinKind, name: string, keywords = ''): [string, SearchDoc] => [k, { name, keywords, aliases: FX_ALIASES[k] }];
const DOCS: [string, SearchDoc][] = [
  builtin('eq', 'EQ', 'equalizer filter'),
  builtin('comp', 'Compressor', 'dynamics'),
  builtin('warp', 'Warp', 'stutter glitch'),
  builtin('pump', 'Pump', 'sidechain ducking'),
  builtin('half', 'Half-time'),
  builtin('tune', 'Pitch Correct', 'autotune pitch'),
  builtin('voice', 'Pitch & Formant'),
  builtin('rider', 'Vocal Leveler'),
  builtin('phaser', 'Phaser'),
  builtin('patina', 'Patina', 'lofi vinyl'),
  builtin('multiband', 'Multiband'),
  builtin('reverb', 'Reverb', 'space hall'),
  ['vst:proq', { name: 'Pro-Q 3', vendor: 'FabFilter', category: 'Fx|EQ' }],
  ['vst:proc', { name: 'Pro-C 2', vendor: 'FabFilter', category: 'Fx|Dynamics' }],
  ['vst:ott', { name: 'OTT', vendor: 'Xfer Records', category: 'Fx|Dynamics' }],
  ['vst:vv', { name: 'Valhalla VintageVerb', vendor: 'Valhalla DSP', category: 'Fx|Reverb' }],
];
const P = DOCS.map(([k, d]) => [k, prepare(d)] as const);
/** Keys in ranked order (stable for ties: the list order). */
const search = (q: string) => P.map(([k, p]) => [k, matchScore(q, p)] as const).filter(([, s]) => s >= 0).sort((a, b) => a[1] - b[1]).map(([k]) => k);

describe('effect search', () => {
  it('finds our effect by the name of the plugin people know', () => {
    expect(search('grossbeat')[0]).toBe('warp');
    expect(search('gross beat')[0]).toBe('warp');
    expect(search('melodyne')[0]).toBe('tune');
    expect(search('rc-20')[0]).toBe('patina');
    expect(search('rc20')[0]).toBe('patina');
    expect(search('kickstart')[0]).toBe('pump');
    expect(search('lfotool')[0]).toBe('pump');
  });

  it('forgives typos and spelling by ear', () => {
    expect(search('grosbit')[0]).toBe('warp');
    expect(search('grossbet')[0]).toBe('warp');
    expect(search('melodajn')[0]).toBe('tune');
    expect(search('autotjun')[0]).toBe('tune');
    expect(search('fazer')[0]).toBe('phaser');
    expect(search('kompresor')[0]).toBe('comp');
  });

  it('lists the plugins you own by that maker or name before our stand-in', () => {
    const fab = search('fabfilter');
    expect(fab.slice(0, 2).sort()).toEqual(['vst:proc', 'vst:proq']);
    expect(fab).toContain('eq');
    expect(fab.indexOf('eq')).toBeGreaterThan(1);
    const proq = search('pro-q');
    expect(proq[0]).toBe('vst:proq');
    expect(proq[1]).toBe('eq');
    expect(search('ott')[0]).toBe('vst:ott');
    expect(search('ott')).toContain('multiband');
  });

  it('a word starting the name beats the same word found elsewhere', () => {
    expect(search('reverb')[0]).toBe('reverb');
    expect(search('eq')[0]).toBe('eq');
  });

  it('every word must match; nonsense finds nothing', () => {
    expect(search('fabfilter eq')[0]).toBe('vst:proq');
    expect(search('qqqzzz')).toEqual([]);
    expect(search('   ')).toEqual([]);
  });

  it('a typo never outranks an exact match', () => {
    // "warp" is exact for Warp; nothing reached only by a typo may come first
    expect(search('warp')[0]).toBe('warp');
  });
});

describe('soundKey', () => {
  it('maps words that sound alike to one key', () => {
    expect(soundKey('grossbeat')).toBe(soundKey('grosbit'));
    expect(soundKey('phaser')).toBe(soundKey('fazer'));
    expect(soundKey('melodyne')).toBe(soundKey('melodajn'));
  });
});

describe('aliases', () => {
  it('cover every built-in effect', () => {
    for (const [k, list] of Object.entries(FX_ALIASES)) expect(list.length, k).toBeGreaterThan(0);
  });
});

it('finds renamed effects under their original names', () => {
  expect(search('voice')[0]).toBe('voice');
  expect(search('vocal rider')[0]).toBe('rider');
});

describe("FL Studio's names", () => {
  const all: (readonly [string, ReturnType<typeof prepare>])[] = [
    ...Object.entries(FX_ALIASES).map(([k, a]) => [k, prepare({ name: k, aliases: a })] as const),
    ...Object.entries(INST_ALIASES).map(([k, a]) => [k, prepare({ name: k, aliases: a })] as const),
    ['editor', prepare({ name: 'Sample editor', aliases: EDITOR_ALIASES })] as const,
  ];
  const best = (q: string) => { const r = all.map(([k, p]) => [k, matchScore(q, p)] as const).filter(([, s]) => s >= 0), m = Math.min(...r.map(x => x[1])); return r.filter(x => x[1] === m).map(x => x[0]); };
  it.each([
    ['Fruity Limiter', 'limit'], ['Parametric EQ 2', 'eq'], ['Maximus', 'multiband'], ['Multiband Compressor', 'multiband'], ['Gross Beat', 'warp'],
    ['Pitcher', 'tune'], ['NewTone', 'tune'], ['Vocodex', 'vocoder'], ['Edison', 'editor'], ['Slicex', 'chop'], ['Fruity Slicer', 'chop'], ['FPC', 'pulse'],
    ['Sytrus', 'vertex'], ['Harmor', 'vertex'], ['FLEX', 'vertex'], ['3x Osc', 'synth'], ['Reeverb 2', 'reverb'], ['Luxeverb', 'reverb'], ['Convolver', 'reverb'],
    ['Delay 3', 'delay'], ['Delay Bank', 'delay'], ['Fruity Chorus', 'chorus'], ['Hyper Chorus', 'chorus'], ['Fruity Flanger', 'phaser'], ['Frequency Shifter', 'gyre'],
    ['Fast Dist', 'sat'], ['Blood Overdrive', 'sat'], ['WaveShaper', 'sat'], ['Distructor', 'sat'], ['Transient Processor', 'grip'], ['Love Philter', 'filter'],
    ['Stereo Shaper', 'stereo'], ['Stereo Enhancer', 'stereo'], ['Soundgoodizer', 'enhance'], ['Patcher', 'stinRack'], ['Wave Candy', 'analyzer'],
  ])('%s finds ours', (name, key) => { expect(best(name)).toContain(key); });
});


describe('native counterpart lookup', () => {
  it('resolves every curated instrument, effect and tool alias to its own family', () => {
    for (const [kind, dictionary] of [['instrument', INST_ALIASES], ['effect', FX_ALIASES], ['tool', TOOL_ALIASES]] as const) {
      for (const [id, aliases] of Object.entries(dictionary)) {
        expect(aliases.length, id).toBeGreaterThan(0);
        for (const alias of aliases) expect(nativeCounterpartIds(alias), alias).toContainEqual({ kind, id });
      }
    }
  });
  it.each(['Serum 2', 'serum2', 'SERUM-2', 'Serum 3'])('normalizes familiar synth search: %s', name => {
    expect(nativeCounterpartIds(name)).toContainEqual({ kind: 'instrument', id: 'vertex' });
  });
  it('keeps versioned and ambiguous product names useful without inventing matches', () => {
    expect(nativeCounterpartIds('FabFilter Pro-Q 4')).toContainEqual({ kind: 'effect', id: 'eq' });
    expect(nativeCounterpartIds('Kontakt')).toContainEqual({ kind: 'instrument', id: 'chop' });
    expect(nativeCounterpartIds('Kontakt')).toContainEqual({ kind: 'instrument', id: 'hybrid' });
    expect(nativeCounterpartIds('Splice')).toEqual([{ kind: 'tool', id: 'nebula' }]);
    expect(nativeCounterpartIds('absolutely no such device')).toEqual([]);
  });
});
