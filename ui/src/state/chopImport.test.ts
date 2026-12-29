// @vitest-environment jsdom
// Chop's instrument loading from the UI (state/chopImport.ts) against the MockBackend, which fakes
// the engine's chop_import: a new channel or a Chop Multi's zones replaced, each one undo step with
// its recordings; a SoundFont's preset picked from a menu; a channel replaced in place; a sample put
// in Chop; the SFZ save; a refusal that changes nothing; and the add / Replace menus' entries.
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import type { Channel } from '../api/types';
import { syncEngine } from '../test/engine';
import { settle } from '../test/settle';
import type { MenuItem } from './ui';

let mock: MockBackend;
let store: typeof import('./store');
let edit: typeof import('./edit');
let ui: typeof import('./ui');
let ci: typeof import('./chopImport');
let A: typeof import('./actions');
let pat: typeof import('./pattern');

beforeEach(async () => {
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('./store');
  edit = await import('./edit');
  ui = await import('./ui');
  ci = await import('./chopImport');
  A = await import('./actions');
  pat = await import('./pattern');
  if (!store.S.catalog?.chop) store.setS('catalog', await mock.fxCatalog());
  await syncEngine(mock, store, edit);
  ui.setU({ menu: null });
}, 30000);

type Sample = Extract<Channel, { kind: 'sample' }>;
const chans = () => store.S.project.channels ?? [];
const byId = (id: number) => chans().find(c => c.id === id) as Sample | undefined;
const sync = () => syncEngine(mock, store, edit);

describe('loading an instrument into Chop', () => {
  it('makes a sampler channel in Chop Multi whose zones name the new sources, undone in one step', async () => {
    const n = chans().length, sources = store.S.project.sources.length;
    const id = await ci.chopImportPath('C:/Libs/Grand Piano.sfz');
    await sync();
    const c = byId(id!)!;
    expect(c.kind).toBe('sample');
    expect(c.chop?.params.mode).toBe(1);
    expect(c.chop?.multi?.from).toBe('Grand Piano.sfz');
    const named = [...c.chop!.multi!.sfz.matchAll(/sample=src(\d+)/g)].map(m => Number(m[1]));
    expect(named.length).toBe(6);
    expect(named.every(s => store.S.project.sources.some(x => x.id === s))).toBe(true);
    expect(store.S.project.sources.some(s => s.id === c.source)).toBe(true);
    expect(c.root).toBe(60);
    expect(ui.U.readout).toContain('6 zones');
    await A.undo(); await sync();
    expect(chans().length).toBe(n);
    expect(store.S.project.sources.length).toBe(sources);
  });

  it('replaces the zones of a Chop in Multi mode, keeping its other settings, in one step', async () => {
    const id = (await ci.chopImportPath('C:/Libs/Strings.dspreset'))!;
    await sync();
    edit.commit([pat.chanOp({ ...byId(id)!, chop: { ...byId(id)!.chop!, params: { mode: 1, tone: 0.3 } } } as Channel)], 'tone');
    await sync();
    const before = byId(id)!.chop!.multi!.sfz, n = chans().length;
    expect(ci.loadsInto(byId(id))).toBe(true);
    expect(await ci.chopImportPath('C:/Libs/Pads', { into: byId(id) })).toBe(id);
    await sync();
    const c = byId(id)!;
    expect(chans().length).toBe(n);
    expect(c.chop!.multi!.sfz).not.toBe(before);
    expect(c.chop!.multi!.from).toBe('Pads/');
    expect(c.chop!.params).toEqual({ mode: 1, tone: 0.3 });
    await A.undo(); await sync();
    expect(byId(id)!.chop!.multi!.sfz).toBe(before);
  });

  it('loads into the part the zone editor shows, keeping Stream, Purge and the other parts; the old recordings leave in the same step', async () => {
    const id = (await ci.chopImportPath('C:/Libs/Strings.dspreset'))!;
    await sync();
    const v0 = byId(id)!.chop!;
    const old1 = [...v0.multi!.sfz.matchAll(/sample=src(\d+)/g)].map(m => +m[1]);
    // a second part with its own map (the first map's recordings), Stream On, Purge
    const multi = { ...v0.multi!, stream: 'on' as const, purge: true, parts: [{ lokey: 72, transpose: -12, sfz: v0.multi!.sfz }] };
    edit.commit([pat.chanOp({ ...byId(id)!, chop: { ...v0, multi } } as Channel)], 'parts');
    await sync();
    // part 2 shown: a load replaces its map alone
    ci.setShownPart({ [id]: 1 });
    expect(ci.chopPartShown(byId(id)!)).toBe(1);
    const sources = store.S.project.sources.length;
    expect(await ci.chopImportPath('C:/Libs/Pads', { into: byId(id) })).toBe(id);
    await sync();
    let m = byId(id)!.chop!.multi!;
    expect(m.sfz).toBe(v0.multi!.sfz);
    expect(m.parts?.[0].sfz).not.toBe(v0.multi!.sfz);
    expect(m.parts?.[0].sfz).toContain('sample=src');
    expect([m.parts?.[0].lokey, m.parts?.[0].transpose, m.stream, m.purge]).toEqual([72, -12, 'on', true]);
    expect(m.from).toBe('Strings.dspreset');
    // part 1 still plays the first map's recordings: none left the project
    expect(old1.every(s => store.S.project.sources.some(x => x.id === s))).toBe(true);
    // part 1 shown: its map replaced too, and now nothing plays the first map's recordings
    ci.setShownPart({ [id]: 0 });
    const withPads = store.S.project.sources.length;
    expect(withPads).toBeGreaterThan(sources);
    expect(await ci.chopImportPath('C:/Libs/Keys.sfz', { into: byId(id) })).toBe(id);
    await sync();
    m = byId(id)!.chop!.multi!;
    expect(m.from).toBe('Keys.sfz');
    // (but the channel's own recording, which Classic plays)
    const own = byId(id)!.source;
    expect(old1.includes(own)).toBe(true);
    expect(old1.filter(s => s !== own).some(s => store.S.project.sources.some(x => x.id === s))).toBe(false);
    expect(store.S.project.sources.some(x => x.id === own)).toBe(true);
    expect(m.parts?.length).toBe(1);
    // one undo brings the map and its recordings back together
    await A.undo(); await sync();
    m = byId(id)!.chop!.multi!;
    expect(m.sfz).toBe(v0.multi!.sfz);
    expect(old1.every(s => store.S.project.sources.some(x => x.id === s))).toBe(true);
    expect(store.S.project.sources.length).toBe(withPads);
    // the SFZ save names the part shown
    ci.setShownPart({ [id]: 1 });
    const spy = vi.spyOn(mock, 'chopExportSfz');
    const pick = vi.spyOn(mock, 'pickSfzSave');
    expect(await ci.chopSaveSfz(byId(id)!)).toBe(true);
    expect(spy.mock.calls[0][2]).toBe(1);
    expect(pick.mock.calls[0][0]).toMatch(/part 2\.sfz$/);
  });

  it('plays a part loaded into an older Multi at its file level while the older parts keep theirs', async () => {
    const id = (await ci.chopImportPath('C:/Libs/Strings.dspreset'))!;
    await sync();
    const v0 = byId(id)!.chop!;
    // an older map (before build 5: no unity) with two parts that both have zones
    const { unity: _, ...older } = v0.multi!;
    edit.commit([pat.chanOp({ ...byId(id)!, chop: { ...v0, multi: { ...older, parts: [{ lokey: 72, sfz: v0.multi!.sfz }] } } } as Channel)], 'older');
    await sync();
    ci.setShownPart({ [id]: 1 });
    expect(await ci.chopImportPath('C:/Libs/Pads', { into: byId(id) })).toBe(id);
    await sync();
    let m = byId(id)!.chop!.multi!;
    expect([!!m.unity, !!m.part?.unity, m.parts?.[0].unity, m.parts?.[0].lokey]).toEqual([false, false, true, 72]);
    expect(m.sfz).toBe(v0.multi!.sfz);
    // part 1 loaded too: its own flag, part 2's stays
    ci.setShownPart({ [id]: 0 });
    expect(await ci.chopImportPath('C:/Libs/Keys.sfz', { into: byId(id) })).toBe(id);
    await sync();
    m = byId(id)!.chop!.multi!;
    expect([!!m.unity, m.part?.unity, m.parts?.[0].unity]).toEqual([false, true, true]);
    // undone: the older map as it was
    await A.undo(); await A.undo(); await sync();
    m = byId(id)!.chop!.multi!;
    expect([!!m.unity, !!m.part?.unity, !!m.parts?.[0].unity]).toEqual([false, false, false]);
    // an older map with one part: the whole Multi turns to its recordings' level
    edit.commit([pat.chanOp({ ...byId(id)!, chop: { ...v0, multi: older } } as Channel)], 'older one');
    await sync();
    expect(await ci.chopImportPath('C:/Libs/Pads', { into: byId(id) })).toBe(id);
    await sync();
    m = byId(id)!.chop!.multi!;
    expect([m.unity, !!m.part?.unity]).toEqual([true, false]);
  });

  it('asks which preset of a SoundFont with several, and loads that one', async () => {
    const pending = ci.chopLoadPath('C:/Libs/General.sf2', {}, { x: 10, y: 10 });
    await new Promise(r => setTimeout(r, 30)); settle();
    const items = ui.U.menu!.items.filter((i): i is Extract<MenuItem, { t: 'item' }> => i.t === 'item');
    expect(items.map(i => i.label)).toEqual(['Grand Piano', 'Strings', 'Standard Kit']);
    expect(items[1].kbd).toBe('0:48');
    items[1].act();
    const id = await pending;
    await sync();
    expect(byId(id!)!.name).toBe('Strings');
  });

  it('groups a big SoundFont by bank and in runs of programs', () => {
    const list = [...Array.from({ length: 128 }, (_, k) => ({ index: k, name: 'GM ' + k, bank: 0, program: k })), { index: 128, name: 'Kit', bank: 128, program: 0 }];
    const items = ci.presetItems(list, () => {});
    expect(items.map(i => (i.t === 'sub' ? i.label : i.t))).toEqual(['Bank 0', 'Bank 128']);
    const gm = items[0] as Extract<MenuItem, { t: 'sub' }>;
    expect(gm.items.length).toBe(8);
    expect((gm.items[0] as Extract<MenuItem, { t: 'sub' }>).label).toBe('Programs 0–15');
  });

  it('replaces a channel picked in Replace, keeping its place, mixer and colour', async () => {
    pat.addSynth(null);
    await sync();
    const synth = chans()[chans().length - 1];
    expect(synth.kind).toBe('synth');
    const at = chans().indexOf(synth);
    expect(await ci.chopImportPath('C:/Libs/Keys.sfz', { replace: synth })).toBe(synth.id);
    await sync();
    const c = byId(synth.id)!;
    expect(c.kind).toBe('sample');
    expect(c.chop?.multi?.sfz).toContain('sample=src');
    expect(chans().indexOf(c)).toBe(at);
    expect(c.color).toBe(synth.color);
  });

  it('refuses a broken file with a message and changes nothing', async () => {
    const rev = store.S.revision, n = chans().length;
    expect(await ci.chopImportPath('C:/Libs/broken.sfz')).toBeNull();
    await sync();
    expect(ui.U.readout).toContain('no playable regions');
    expect(chans().length).toBe(n);
    expect(store.S.revision).toBe(rev);
  });

  it('puts one sample in Chop, and saves a Chop Multi as an SFZ', async () => {
    vi.spyOn(mock, 'pickAudioFiles').mockResolvedValue(['C:/Music/Vocal hit.wav']);
    const id = await ci.chopFromSample();
    await sync();
    expect(byId(id!)!.chop).toBeTruthy();
    const multi = (await ci.chopImportPath('C:/Libs/Grand Piano.sfz'))!;
    await sync();
    expect(await ci.chopSaveSfz(byId(multi)!)).toBe(true);
    expect(ui.U.readout).toContain('6 recordings');
  });

  it('is in the add menu, and Replace offers the same entries', async () => {
    const { addChannelMenu, chanMenu } = await import('../views/patternShared');
    addChannelMenu(10, 10);
    const sub = ui.U.menu!.items.find(i => i.t === 'sub' && i.label === 'Cutshop') as Extract<MenuItem, { t: 'sub' }>;
    expect(sub.items.map(i => ('label' in i ? i.label : i.t))).toEqual(['Load instrument (SFZ, SF2, Decent Sampler)…', 'Map a folder of samples…', 'Chop a sample…']);
    chanMenu(chans()[0], 10, 10, []);
    const replace = ui.U.menu!.items.find(i => i.t === 'sub' && i.label === 'Replace') as Extract<MenuItem, { t: 'sub' }>;
    expect(replace.items.some(i => i.t === 'sub' && i.label === 'Cutshop')).toBe(true);
  });
});
