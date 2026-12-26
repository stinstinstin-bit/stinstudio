// @vitest-environment jsdom
// Chop's factory instruments from the preset browser (state/chopImport.ts `chopKitPreset`) against the MockBackend, which
// fakes the engine's chop_kit_prepare / chop_kit_load: a "Start here" preset that plays an instrument (Felt Keys, Choir Ahh,
// Dusty Keys) renders it the first time with progress, then puts the preset's values and the instrument's zone map on the
// channel in one undo step with its recordings; a second instrument preset reuses the recordings the project has; an
// ordinary preset afterwards keeps the map; a failure changes nothing.
import { beforeEach, describe, expect, it } from 'vitest';
import type { MockBackend } from '../api/mock';
import type { Channel, SuiteInstCatalog } from '../api/types';
import { syncEngine } from '../test/engine';
import { nextTask, settle } from '../test/settle';

let mock: MockBackend;
let store: typeof import('./store');
let edit: typeof import('./edit');
let ui: typeof import('./ui');
let ci: typeof import('./chopImport');
let chop: typeof import('../lib/chop');
let A: typeof import('./actions');
let pat: typeof import('./pattern');
let chan: number;

type Sample = Extract<Channel, { kind: 'sample' }>;
const live = () => pat.chanById(chan) as Sample;
const cat = () => store.S.catalog!.chop as SuiteInstCatalog;
const preset = (name: string) => cat().presets.findIndex(p => p.name === name);
const sync = () => syncEngine(mock, store, edit);
async function land() { for (let i = 0; i < 6; i++) { await nextTask(); settle(); } }

beforeEach(async () => {
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('./store');
  edit = await import('./edit');
  ui = await import('./ui');
  ci = await import('./chopImport');
  chop = await import('../lib/chop');
  A = await import('./actions');
  pat = await import('./pattern');
  if (!store.S.catalog?.chop) store.setS('catalog', await mock.fxCatalog());
  await sync();
  const r = await mock.importAudio({ paths: ['/samples/vox.wav'], step: false });
  await sync();
  await land();
  pat.addSampler(r.sourceIds[0]);
  await land();
  chan = pat.channels().filter(c => c.kind === 'sample').at(-1)!.id;
  edit.commit([pat.chanOp(chop.withChopOn(cat(), live()))], 'Chop on');
  await land();
}, 30000);

describe('factory instrument presets', () => {
  it('the catalog names the presets that play an instrument', () => {
    const kits = cat().kits ?? [];
    expect(kits.map(k => cat().presets[k.preset].name).sort()).toEqual(['Choir Ahh', 'Dusty Keys', 'Felt Keys']);
    expect(chop.kitOf(cat(), preset('Felt Keys'))?.kit).toBe('felt-keys');
    expect(chop.kitOf(cat(), preset('Dusty Keys'))?.kit).toBe('felt-keys');
    expect(chop.kitOf(cat(), preset('Choir Ahh'))?.kit).toBe('choir-ahh');
    expect(chop.kitOf(cat(), preset('Vocal Chop'))).toBeNull();
    for (const k of kits) expect(cat().face.presets[k.preset].startHere).toBe(true);
  });

  it('Felt Keys renders the first time, then plays its map with the preset values, undone in one step', async () => {
    const sources = store.S.project.sources.length, own = live().source;
    const said: string[] = [];
    const stop = setInterval(() => { if (ui.U.readout && said.at(-1) !== ui.U.readout) said.push(ui.U.readout); }, 0);
    const ok = await ci.chopKitPreset(live(), preset('Felt Keys'));
    clearInterval(stop);
    await sync();
    expect(ok).toBe(true);
    const v = live().chop!;
    expect(v.preset).toBe(preset('Felt Keys'));
    expect(v.params.mode).toBe(chop.MODE_MULTI);
    expect(v.params.morph).toBe(100);
    expect(v.multi?.from).toBe('Felt Keys');
    expect(chop.isKitMap(cat(), v)).toBe(true);
    expect(chop.hasMap(v)).toBe(true);
    expect(chop.chopFull(cat(), v)).toBe(true);
    const named = [...v.multi!.sfz.matchAll(/sample=src(\d+)/g)].map(m => +m[1]);
    expect(named.length).toBe(9);
    expect(named.every(id => store.S.project.sources.some(s => s.id === id))).toBe(true);
    expect(live().source).toBe(own);
    expect(said.some(s => s.includes('first use'))).toBe(true);
    expect(ui.U.readout).toContain('Felt Keys ready');
    expect(ci.kitLoading()).toBeNull();
    await A.undo(); await sync();
    expect(store.S.project.sources.length).toBe(sources);
    expect(live().chop?.multi).toBeUndefined();
  });

  it('Dusty Keys after Felt Keys reuses its recordings; an ordinary preset keeps the map; Choir Ahh brings its own', async () => {
    await ci.chopKitPreset(live(), preset('Felt Keys'));
    await sync();
    const n = store.S.project.sources.length, felt = live().chop!.multi!.sfz;
    expect(await ci.chopKitPreset(live(), preset('Dusty Keys'))).toBe(true);
    await sync();
    expect(store.S.project.sources.length).toBe(n);
    expect(live().chop!.params.era).toBe(1);
    expect(live().chop!.multi!.sfz).toBe(felt);
    edit.commit([pat.chanOp(chop.withChopPreset(cat(), live(), preset('Init Classic')))], 'Init Classic');
    await land(); await sync();
    expect(live().chop!.multi!.sfz).toBe(felt);
    expect(await ci.chopKitPreset(live(), preset('Choir Ahh'))).toBe(true);
    await sync();
    const choir = live().chop!;
    expect(choir.params.rr_mode).toBe(2);
    expect(choir.multi!.from).toBe('Choir Ahh');
    expect(choir.multi!.sfz).toContain('seq_length=4');
    // the Felt Keys recordings nothing plays any more left in the same step
    const playing = new Set([...choir.multi!.sfz.matchAll(/sample=src(\d+)/g)].map(m => +m[1]));
    const feltIds = [...felt.matchAll(/sample=src(\d+)/g)].map(m => +m[1]);
    expect(feltIds.some(id => store.S.project.sources.some(s => s.id === id))).toBe(false);
    expect([...playing].every(id => store.S.project.sources.some(s => s.id === id))).toBe(true);
  });

  it('a preset without an instrument is not loaded this way; a failed load changes nothing', async () => {
    expect(await ci.chopKitPreset(live(), preset('Vocal Chop'))).toBe(false);
    const before = JSON.parse(JSON.stringify(live().chop));
    const load = mock.chopKitLoad.bind(mock);
    mock.chopKitLoad = async () => { throw new Error('disk full'); };
    try {
      expect(await ci.chopKitPreset(live(), preset('Choir Ahh'))).toBe(false);
    } finally {
      mock.chopKitLoad = load;
    }
    await sync();
    expect(live().chop).toEqual(before);
    expect(ui.U.readout).toContain('disk full');
  });
});
