// Chop Multi's parts list and zone editor against the MockBackend: each gesture (a field, an edge drag, a body drag,
// add, duplicate, delete, a part setting, a sample dropped on the map) is one undo step that rewrites the channel's
// zone map, read back from the engine's project.
import { fireEvent, render } from '@solidjs/testing-library';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import type { Channel, Id } from '../api/types';
import { parseSfz, zonesOf, zoneView } from '../lib/chop';
import { syncEngine } from '../test/engine';
import { nextTask, settle } from '../test/settle';

vi.mock('../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));

let mock: MockBackend;
let store: typeof import('../state/store');
let edit: typeof import('../state/edit');
let P: typeof import('../state/pattern');
let A: typeof import('../state/actions');
let CZ: typeof import('./ChopZones');
let src: Id[];
let chan: Id;

type Smp = Extract<Channel, { kind: 'sample' }>;
const live = () => P.chanById(chan) as Smp;
const engineChop = async () => ((await mock.getState()).project.channels?.find(c => c.id === chan) as Smp).chop!;
const $ = <T extends Element = HTMLElement>(sel: string) => document.querySelector<T & HTMLElement>(sel)!;
const $$ = (sel: string) => [...document.querySelectorAll<HTMLElement>(sel)];
async function land() { for (let i = 0; i < 6; i++) { await nextTask(); settle(); } }
const zonesNow = async (part = 0) => {
  const c = await engineChop();
  const text = part === 0 ? c.multi?.sfz ?? '' : c.multi?.parts?.[part - 1]?.sfz ?? '';
  return zonesOf(parseSfz(text)).map(zoneView);
};

beforeEach(async () => {
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../state/store');
  edit = await import('../state/edit');
  P = await import('../state/pattern');
  A = await import('../state/actions');
  CZ = await import('./ChopZones');
  await syncEngine(mock, store, edit);
  const r = await mock.importAudio({ paths: ['/samples/kick.wav', '/samples/snare.wav', '/samples/hat.wav'], step: false });
  src = r.sourceIds;
  await syncEngine(mock, store, edit); // the store hears of the new sources
  await land();
  P.addSampler(src[0]);
  await land();
  chan = P.channels().filter(c => c.kind === 'sample').at(-1)!.id;
  const sfz = `<global> amp_veltrack=0\n<region> sample=src${src[0]} lokey=36 hikey=47 pitch_keycenter=36 lovel=1 hivel=127\n<region> sample=src${src[1]} lokey=48 hikey=59 pitch_keycenter=48 lovel=1 hivel=63 loop_mode=no_loop\n`;
  edit.commit([P.chanOp({ ...live(), chop: { params: { mode: 1 }, multi: { sfz } } } as Channel)], 'setup');
  await land();
}, 30_000);

async function open() {
  render(() => <CZ.ChopParts c={live()} />);
  await land();
  const map = $('.chopmap');
  map.getBoundingClientRect = () => ({ left: 0, top: 0, width: 1280, height: 128, right: 1280, bottom: 128, x: 0, y: 0, toJSON: () => ({}) });
  return map;
}

describe('Chop zone editor', () => {
  it('draws every zone; a click selects (Shift adds) and auditions the zone\'s own sample', async () => {
    await open();
    const zs = $$('.chopzone');
    expect(zs).toHaveLength(2);
    expect(zs[0].style.left).toBe(`${(36 / 128) * 100}%`);
    const prev = vi.spyOn(mock, 'previewSource');
    fireEvent.pointerDown(zs[1], { button: 0, clientX: 600, clientY: 100 });
    fireEvent.pointerUp(window, {});
    settle();
    expect(zs[1].getAttribute('aria-selected')).toBe('true');
    expect(prev).toHaveBeenCalledWith(src[1]);
    fireEvent.pointerDown(zs[0], { button: 0, clientX: 400, clientY: 100, shiftKey: true });
    fireEvent.pointerUp(window, {});
    settle();
    expect(zs.map(z => z.getAttribute('aria-selected'))).toEqual(['true', 'true']);
  });

  it('a field edit is one undo step that rewrites only that zone', async () => {
    await open();
    fireEvent.pointerDown($$('.chopzone')[1], { button: 0, clientX: 600, clientY: 100 });
    fireEvent.pointerUp(window, {});
    settle();
    const tune = $$('.chopfield').find(f => f.textContent?.startsWith('Tune'))!.querySelector('input')!;
    fireEvent.change(tune, { target: { value: '-35' } });
    await land();
    const root = $$('.chopfield').find(f => f.textContent?.startsWith('Root key'))!.querySelector('select')!;
    fireEvent.change(root, { target: { value: '50' } });
    await land();
    let z = await zonesNow();
    expect(z[1]).toMatchObject({ tune: -35, root: 50, lovel: 1, hivel: 63, loop: false });
    expect(z[0]).toMatchObject({ tune: 0, root: 36, lokey: 36, hikey: 47 });
    expect((await engineChop()).multi?.sfz).toContain('<global> amp_veltrack=0');
    await A.undo();
    await land();
    z = await zonesNow();
    expect(z[1]).toMatchObject({ tune: -35, root: 48 });
    // a loop toggle and a release trigger
    const loop = $$('.chopfields .smallbtn').find(b => b.textContent === 'Loop')!;
    fireEvent.click(loop);
    await land();
    expect((await zonesNow())[1].loop).toBe(true);
  });

  it('dragging an edge resizes and dragging the body moves, each one undo step', async () => {
    const map = await open();
    void map;
    const z1 = $$('.chopzone')[1];
    // the right edge 4 keys to the right (1280 px wide: 10 px a key)
    fireEvent.pointerDown(z1.querySelector('.chopedge.r')!, { button: 0, clientX: 600, clientY: 100 });
    fireEvent.pointerMove(window, { clientX: 640, clientY: 100, buttons: 1 });
    fireEvent.pointerUp(window, {});
    await land();
    expect((await zonesNow())[1]).toMatchObject({ lokey: 48, hikey: 63 });
    // the top edge 20 velocities down (128 px high: a pixel a velocity)
    fireEvent.pointerDown($$('.chopzone')[1].querySelector('.chopedge.t')!, { button: 0, clientX: 600, clientY: 60 });
    fireEvent.pointerMove(window, { clientX: 600, clientY: 80, buttons: 1 });
    fireEvent.pointerUp(window, {});
    await land();
    expect((await zonesNow())[1]).toMatchObject({ hivel: 43 });
    // the body 12 keys up, root along
    fireEvent.pointerDown($$('.chopzone')[0], { button: 0, clientX: 400, clientY: 100 });
    fireEvent.pointerMove(window, { clientX: 520, clientY: 100, buttons: 1 });
    fireEvent.pointerUp(window, {});
    await land();
    expect((await zonesNow())[0]).toMatchObject({ lokey: 48, hikey: 59, root: 48 });
    await A.undo();
    await land();
    expect((await zonesNow())[0]).toMatchObject({ lokey: 36, hikey: 47 });
    expect((await zonesNow())[1]).toMatchObject({ hivel: 43 });
  });

  it('adds from the project samples, duplicates and deletes', async () => {
    await open();
    const add = $<HTMLSelectElement>('.chopzones .chophead select');
    fireEvent.change(add, { target: { value: String(src[2]) } });
    await land();
    let z = await zonesNow();
    expect(z).toHaveLength(3);
    expect(z[2]).toMatchObject({ lokey: 60, hikey: 60, root: 60, source: src[2] });
    // the new zone is selected: duplicate it, then delete both copies with the Delete key
    fireEvent.click($$('.chopzones .chophead .smallbtn').find(b => b.textContent === 'Duplicate')!);
    await land();
    expect(await zonesNow()).toHaveLength(4);
    fireEvent.pointerDown($$('.chopzone')[2], { button: 0, clientX: 605, clientY: 100 });
    fireEvent.pointerUp(window, {});
    fireEvent.pointerDown($$('.chopzone')[3], { button: 0, clientX: 605, clientY: 100, shiftKey: true });
    fireEvent.pointerUp(window, {});
    settle();
    fireEvent.keyDown($('.chopmap'), { key: 'Delete' });
    await land();
    z = await zonesNow();
    expect(z.map(x => x.source)).toEqual([src[0], src[1]]);
  });

  it('a sample dropped on the map becomes zones from that key up', async () => {
    const map = await open();
    const at = CZ.chopZoneTarget(map, 725);
    expect(at).toEqual({ chanId: chan, part: 0, key: 72 });
    CZ.chopDropZones(chan, 0, 72, [src[2], src[1]]);
    await land();
    const z = await zonesNow();
    expect(z.slice(2)).toMatchObject([{ lokey: 72, hikey: 72, root: 72, source: src[2] }, { lokey: 73, hikey: 73, root: 73, source: src[1] }]);
  });
});

describe('Chop parts list', () => {
  it('adds a part, sets its channel, keys, level, pan, transpose, mute and solo, edits its own zones, removes it', async () => {
    await open();
    fireEvent.click($$('.chopparts > .chophead .smallbtn').find(b => b.textContent === 'Add part')!);
    await land();
    expect((await engineChop()).multi?.parts).toEqual([{ sfz: '' }]);
    const row = () => $$('.chopprow')[1];
    expect(row().classList.contains('on')).toBe(true);
    const sels = () => row().querySelectorAll('select');
    fireEvent.change(sels()[0], { target: { value: '2' } });
    await land();
    fireEvent.change(sels()[1], { target: { value: '60' } });
    await land();
    const nums = () => row().querySelectorAll('input');
    fireEvent.change(nums()[0], { target: { value: '-6' } });
    await land();
    fireEvent.change(nums()[1], { target: { value: '-50' } });
    await land();
    fireEvent.change(nums()[2], { target: { value: '12' } });
    await land();
    fireEvent.click(row().querySelectorAll('button')[1]); // M
    await land();
    fireEvent.click(row().querySelectorAll('button')[2]); // S
    await land();
    expect((await engineChop()).multi?.parts?.[0]).toEqual({ chan: 2, lokey: 60, level: -6, pan: -0.5, transpose: 12, mute: true, solo: true, sfz: '' });
    // the zone editor shows part 2: a zone added there lands in part 2's map, part 1 keeps its own
    expect($('.chopzones .chophead .lab').textContent).toContain('2');
    expect($$('.chopzone')).toHaveLength(0);
    fireEvent.change($<HTMLSelectElement>('.chopzones .chophead select'), { target: { value: String(src[2]) } });
    await land();
    expect(await zonesNow(1)).toMatchObject([{ lokey: 0, hikey: 127, source: src[2] }]);
    expect(await zonesNow(0)).toHaveLength(2);
    // back to part 1, then part 2 removed
    fireEvent.click($$('.chopppick')[0]);
    settle();
    expect($$('.chopzone')).toHaveLength(2);
    fireEvent.click($$('.chopprow')[1].querySelectorAll('button')[3]);
    await land();
    expect((await engineChop()).multi?.parts).toBeUndefined();
  });

  it('routes a part to its own insert, a new one made for it, and back to Main; a removed insert sends it to Main', async () => {
    await open();
    fireEvent.click($$('.chopparts > .chophead .smallbtn').find(b => b.textContent === 'Add part')!);
    await land();
    const outSel = () => $$('.chopprow')[1].querySelector<HTMLSelectElement>('select[aria-label="Part 2: Output"]')!;
    // Main, every insert by name, and a new insert
    const opts = [...outSel().options].map(o => o.textContent);
    expect(opts[0]).toBe('Main');
    expect(opts.at(-1)).toBe('New insert…');
    expect(opts).toContain('Master');
    expect(opts.length).toBe(store.S.project.inserts.length + 2);
    expect(outSel().value).toBe('');
    // an existing insert
    const ins = store.S.project.inserts[1].id;
    fireEvent.change(outSel(), { target: { value: String(ins) } });
    await land();
    expect((await engineChop()).multi?.parts?.[0]).toEqual({ out: ins, sfz: '' });
    expect(outSel().value).toBe(String(ins));
    // a new insert, named after the channel and the part, in the same undo step as the route
    const n = (await mock.getState()).project.inserts.length;
    fireEvent.change(outSel(), { target: { value: 'new' } });
    await land();
    const p = (await mock.getState()).project;
    expect(p.inserts).toHaveLength(n + 1);
    const made = p.inserts.at(-1)!;
    expect(made.name).toBe(`${live().name} part 2`);
    expect((await engineChop()).multi?.parts?.[0].out).toBe(made.id);
    await A.undo();
    await land();
    expect((await mock.getState()).project.inserts).toHaveLength(n);
    expect((await engineChop()).multi?.parts?.[0].out).toBe(ins);
    // removing the insert the part plays into sends it back to Main
    edit.commit([{ op: 'removeInsert', id: ins }], 'test');
    await land();
    expect((await engineChop()).multi?.parts?.[0]).toEqual({ sfz: '' });
    await A.undo();
    await land();
    expect((await engineChop()).multi?.parts?.[0].out).toBe(ins);
    // back to Main: nothing saved for it
    fireEvent.change(outSel(), { target: { value: '' } });
    await land();
    expect((await engineChop()).multi?.parts?.[0]).toEqual({ sfz: '' });
    // an insert that is not there is refused, as the engine does
    const bad = { ...live(), chop: { ...live().chop!, multi: { ...live().chop!.multi!, part: { out: 987_654 } } } } as Channel;
    await expect(mock.applyOps([P.chanOp(bad)])).rejects.toThrow(/no insert with id 987654/);
  });
});
