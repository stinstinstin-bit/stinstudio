// Chop Multi's zone editor, the rest of the map (ChopZoneMore.tsx) against the MockBackend: the Layer-select axis and a
// zone's layer range, a group's "plays when", the loop list and the drawn envelopes are each one undo step that rewrites
// the channel's zone map, read back from the engine's project.
import { fireEvent, render } from '@solidjs/testing-library';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import type { Channel, Id } from '../api/types';
import { parseSfz, zonesOf } from '../lib/chop';
import { syncEngine } from '../test/engine';
import { bendAt } from './ChopZoneMore';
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


const pickZone = (i: number) => {
  fireEvent.pointerDown($$('.chopzone')[i], { button: 0, clientX: i ? 600 : 400, clientY: 100 });
  fireEvent.pointerUp(window, {});
  settle();
};
/** The store reads the engine's state back (its own reconcile waits for the UI to be idle), so Undo knows the edits. */
async function caughtUp() {
  await edit.resync();
  await land();
}
const sfzNow = async () => (await engineChop()).multi?.sfz ?? '';
const field = (label: string) => $$('.chopfield').find(f => f.querySelector('span')?.textContent === label)!.querySelector<HTMLInputElement | HTMLSelectElement>('input, select')!;

describe('Chop zone editor: layers, groups, loops and envelopes', () => {
  it('the layer axis follows the Layer knob, a zone gets a layer range, and the view dims the zones outside it', async () => {
    await open();
    pickZone(1);
    fireEvent.change($('select[aria-label="Layer by"]'), { target: { value: 'knob' } });
    await land();
    expect(await sfzNow()).toContain('chop_layer_cc=1 chop_layer_src=knob');
    fireEvent.change(field('Layer from'), { target: { value: '64' } });
    await land();
    expect(await sfzNow()).toMatch(/locc1=64 sample=src/);
    await caughtUp();
    await A.undo();
    await land();
    expect(await sfzNow()).not.toContain('locc1=64');
    expect(await sfzNow()).toContain('chop_layer_src=knob');
    await caughtUp();
    await A.redo();
    await land();
    const view = $('input[type="range"]');
    fireEvent.input(view, { target: { value: '20' } });
    settle();
    expect($$('.chopzone').map(z => z.classList.contains('dim'))).toEqual([false, true]);
    // the range dragged on the layer strip: its top end to 100, then the whole range down by 30
    const strip = $('.choplayerstrip');
    strip.getBoundingClientRect = () => ({ left: 0, top: 0, width: 127, height: 14, right: 127, bottom: 14, x: 0, y: 0, toJSON: () => ({}) });
    fireEvent.pointerDown($('.choplayerend.hi'), { button: 0, clientX: 127 });
    fireEvent.pointerMove(window, { clientX: 100, buttons: 1 });
    fireEvent.pointerUp(window, {});
    await land();
    expect(await sfzNow()).toMatch(/locc1=64 hicc1=100 /);
    fireEvent.pointerDown($('.choplayerrange'), { button: 0, clientX: 80 });
    fireEvent.pointerMove(window, { clientX: 50, buttons: 1 });
    fireEvent.pointerUp(window, {});
    await land();
    expect(await sfzNow()).toMatch(/locc1=34 hicc1=70 /);
    await caughtUp();
    await A.undo();
    await land();
    expect(await sfzNow()).toMatch(/locc1=64 hicc1=100 /);
  });

  it('a group plays on a keyswitch, and New group gives the selected zone its own', async () => {
    await open();
    pickZone(1);
    fireEvent.click($$('.chopfields .smallbtn').find(b => b.textContent === 'New group')!);
    await land();
    expect(zonesOf(parseSfz(await sfzNow()))).toHaveLength(2);
    pickZone(1);
    fireEvent.change(field('Plays when'), { target: { value: 'keyswitch' } });
    await land();
    fireEvent.change(field('Key'), { target: { value: '26' } });
    await land();
    const t = await sfzNow();
    expect(t).toMatch(/<group>[^\n]*sw_last=26[^\n]*sw_lokey=26 sw_hikey=26/);
    expect(t.split('\n').find(l => l.includes(`sample=src${src[0]}`))).not.toContain('sw_last');
  });

  it('loops: add one over the recording, make it ping-pong with repeats, add a release loop, remove it', async () => {
    await open();
    pickZone(0);
    fireEvent.click($$('.chopfields .smallbtn').find(b => b.textContent === 'Add loop')!);
    await land();
    let t = await sfzNow();
    expect(t).toMatch(/loop_mode=loop_continuous loop_start=\d+ loop_end=\d+ loop_crossfade=0.01/);
    fireEvent.change($$('.choploop')[0].querySelector('select[aria-label="Direction"]')!, { target: { value: 'alternate' } });
    await land();
    fireEvent.change($$('.choploop')[0].querySelector('input[aria-label="Repeats (0 = endless)"]')!, { target: { value: '4' } });
    await land();
    fireEvent.click($$('.chopfields .smallbtn').find(b => b.textContent === 'Add loop')!);
    await land();
    t = await sfzNow();
    expect(t).toContain('loop_type=alternate loop_count=4');
    expect(t).toMatch(/loop2_mode=loop_release loop2_start=\d+ loop2_end=\d+/);
    expect($$('.choploop')).toHaveLength(2);
    fireEvent.click($$('.choploop')[1].querySelector('button')!);
    await land();
    expect(await sfzNow()).not.toContain('loop2_');
    await caughtUp();
    await A.undo();
    await land();
    expect(await sfzNow()).toContain('loop2_mode=loop_release');
  });

  it('a drawn volume envelope: draw, add a point by double-click, move the hold point, and Off', async () => {
    await open();
    pickZone(0);
    fireEvent.click($$('.chopfields .smallbtn').find(b => b.textContent === 'Draw envelope')!);
    await land();
    expect(await sfzNow()).toContain('eg01_ampeg=1');
    const svg = $('.chopenvsvg');
    svg.getBoundingClientRect = () => ({ left: 0, top: 0, width: 320, height: 90, right: 320, bottom: 90, x: 0, y: 0, toJSON: () => ({}) });
    expect($$('.chopenvpt')).toHaveLength(4);
    fireEvent.dblClick(svg, { clientX: 300, clientY: 45 });
    await land();
    expect($$('.chopenvpt')).toHaveLength(5);
    expect(await sfzNow()).toContain('eg01_level4=');
    // drag the second point down to half
    fireEvent.pointerDown($$('.chopenvpt')[1], { button: 0, clientX: 5, clientY: 0 });
    fireEvent.pointerMove(window, { clientX: 5, clientY: 45, buttons: 1 });
    fireEvent.pointerUp(window, {});
    await land();
    expect(await sfzNow()).toContain('eg01_level1=0.5');
    fireEvent.click($$('.chopenvbar .smallbtn').find(b => b.textContent === 'Hold here')!);
    await land();
    expect(await sfzNow()).toContain('eg01_sustain=1');
    // bend the segment from 0.7 down to 0 (points 3 to 4): its middle dragged up to 0.6, a late fall
    expect($$('.chopenvseg')).toHaveLength(4);
    fireEvent.pointerDown($$('.chopenvseg')[2], { button: 0, clientX: 140, clientY: 60 });
    fireEvent.pointerMove(window, { clientX: 140, clientY: 36, buttons: 1 });
    fireEvent.pointerUp(window, {});
    await land();
    const shape = Number(/eg01_shape3=([-\d.]+)/.exec(await sfzNow())?.[1]);
    expect(shape).toBeCloseTo(Math.log(6) / Math.log(8), 2);
    expect(bendAt(0.5, shape)).toBeCloseTo((0.6 - 0.7) / (0 - 0.7), 3);
    // one undo step: straight again
    await A.undo();
    await land();
    expect(await sfzNow()).not.toContain('eg01_shape3');
    // pitch: its own envelope with a depth
    fireEvent.click($$('.chopenvtabs .smallbtn').find(b => b.textContent === 'Pitch')!);
    fireEvent.click($$('.chopfields .smallbtn').find(b => b.textContent === 'Draw envelope')!);
    await land();
    fireEvent.change(field('Depth (cents)'), { target: { value: '-700' } });
    await land();
    expect(await sfzNow()).toContain('eg03_pitch=-700');
    fireEvent.click($$('.chopfields .smallbtn').find(b => b.textContent === 'Off')!);
    await land();
    expect(await sfzNow()).not.toContain('eg03_');
    expect(await sfzNow()).toContain('eg01_ampeg=1');
  });
});
