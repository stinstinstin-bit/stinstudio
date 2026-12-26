// Vertex's main screen: its drawings are asked from the engine, the controls edit the channel, and a
// modulation source dropped on a knob is routed in the matrix — against the MockBackend.
import { fireEvent, render } from '@solidjs/testing-library';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import type { Channel } from '../api/types';
import { routeRows, vertexDst, vertexOf, vertexRoutes, vertexSlots, withVertexOn } from '../lib/vertex';
import { syncEngine } from '../test/engine';
import { nextTask, settle } from '../test/settle';

vi.mock('../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));

let mock: MockBackend;
let store: typeof import('../state/store');
let P: typeof import('../state/pattern');
let VP: typeof import('./VertexPanel');
let id = 0;
const cat = () => store.S.catalog!.vertex!;
const chan = () => P.chanById(id) as Channel;
const land = async () => { for (let i = 0; i < 4; i++) { await nextTask(); settle(); } };
const $ = (sel: string) => document.querySelector<HTMLElement>(sel)!;

beforeEach(async () => {
  mock = (await (await import('../api/backend')).getBackend()) as MockBackend;
  store = await import('../state/store');
  const edit = await import('../state/edit');
  P = await import('../state/pattern');
  VP = await import('./VertexPanel');
  await syncEngine(mock, store, edit);
  if (!store.S.catalog) store.setS('catalog', await mock.fxCatalog());
  if (!P.channels().some(c => c.kind === 'synth')) P.addSynth(null);
  id = P.channels().find(c => c.kind === 'synth')!.id;
  edit.commit([P.chanOp(withVertexOn(cat(), chan()))], 'Vertex');
  await land();
}, 30_000);

describe('Vertex screen', () => {
  it('asks the engine for the picture, and again after an edit', async () => {
    const ask = vi.spyOn(mock, 'vertexView');
    render(() => <VP.VertexPanel c={chan()} />);
    await vi.waitFor(() => expect(ask).toHaveBeenCalledWith(id, false));
    expect(document.querySelectorAll('.vd-osc')).toHaveLength(3);
    const n = ask.mock.calls.length;
    const oscB = document.querySelectorAll<HTMLElement>('.vd-osc')[1];
    expect(oscB.classList.contains('dim')).toBe(true);
    fireEvent.click(oscB.querySelector('.vd-pow')!);
    await land();
    expect(vertexOf(chan())!.params).toMatchObject({ oscb_on: 1, oscb_level: 75 }); // and it is heard
    expect(document.querySelectorAll('.vd-osc')[1].classList.contains('dim')).toBe(false);
    await vi.waitFor(() => expect(ask.mock.calls.length).toBeGreaterThan(n));
    ask.mockRestore();
  });

  it('dropping an LFO on a knob routes it, and dropping it again adds more', async () => {
    render(() => <VP.VertexPanel c={chan()} />);
    await land();
    const src = $('.vd-src[data-src="9"]'), knob = $('.vd-k[data-param="osca_pos"]'), dst = vertexDst(cat(), 'osca_pos')!;
    const drag = async () => { fireEvent.dragStart(src); settle(); fireEvent.dragOver(knob); fireEvent.drop(knob); await land(); };
    const amt = () => vertexRoutes(cat(), vertexOf(chan())!).find(r => r.src === 9 && r.dst === dst)?.amt;
    expect(amt()).toBeUndefined();
    await drag();
    expect(amt()).toBe(25);
    expect($('.vd-k[data-param="osca_pos"]').classList.contains('modulated')).toBe(true);
    await drag();
    expect(amt()).toBe(50);
  });

  it('the arrows step through the presets shown', async () => {
    render(() => <VP.VertexPanel c={chan()} />);
    await land();
    const [prev, next] = [...document.querySelectorAll<HTMLElement>('.vd-head > .smallbtn[aria-label]')];
    fireEvent.click(next); await land();
    const at = vertexOf(chan())!.preset;
    expect(at).toBeGreaterThan(0);
    expect($('.vd-preset')).toHaveProperty('value', String(at));
    fireEvent.click(prev); await land();
    expect(vertexOf(chan())!.preset).toBe(0);
  });

  it('the matrix page lists the routes and removes one', async () => {
    render(() => <VP.VertexPanel c={chan()} />);
    await land();
    fireEvent.click([...document.querySelectorAll<HTMLElement>('.vdeck [role=tab]')][1]);
    await land();
    const rows = () => document.querySelectorAll('.vd-mrow:not(.vd-mhead)').length, was = rows();
    expect(was).toBe(vertexRoutes(cat(), vertexOf(chan())!).length);
    fireEvent.click($('.vd-mrow:not(.vd-mhead) button'));
    await land();
    expect(rows()).toBe(was - 1);
  });
});

describe('Vertex matrix helpers', () => {
  it('find a destination for the knobs the matrix moves, and none for the others', () => {
    const names = cat().params.find(d => d.id === 'm1_dst')!.options!, of = (p: string) => names[vertexDst(cat(), p) ?? 0];
    expect(of('oscb_warp1_amt')).toBe('Osc B warp 1');
    expect(of('oscc_semi')).toBe('Osc C pitch');
    expect(of('f2_cutoff')).toBe('Filter 2 cutoff');
    expect(of('lfo3_rate')).toBe('LFO 3 rate');
    expect(of('bus_reverb')).toBe('Bus reverb');
    expect(vertexDst(cat(), 'osca_phase')).toBeNull();
  });
  it('a full matrix takes no more routes', () => {
    const params: Record<string, number> = {};
    for (let n = 1; n <= vertexSlots(cat()); n++) { params[`m${n}_src`] = 1; params[`m${n}_dst`] = 1; }
    expect(vertexSlots(cat())).toBe(128);
    expect(routeRows(cat(), { params }, 9, 41)).toBeNull();
  });
});
