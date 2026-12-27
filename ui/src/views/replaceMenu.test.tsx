// Right-click a channel → Replace lists the same instruments as "+ Channel" (no sample library
// tree), and picking a plugin there swaps the instrument while the channel keeps its notes.
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import type { MenuItem } from '../state/ui';
import { syncEngine } from '../test/engine';
import { settle } from '../test/settle';

vi.mock('../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));

let mock: MockBackend;
let store: typeof import('../state/store');
let edit: typeof import('../state/edit');
let ui: typeof import('../state/ui');

beforeEach(async () => {
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('../state/store');
  edit = await import('../state/edit');
  ui = await import('../state/ui');
  await syncEngine(mock, store, edit);
  ui.setU({ menu: null });
}, 30000);
afterEach(() => { vi.restoreAllMocks(); });

const labels = (items: MenuItem[]) => items.map(i => ('label' in i ? `${i.t}:${i.label}` : i.t));

it('Replace offers the "+ Channel" list, and a plugin picked there keeps the notes', async () => {
  const { addChannelMenu, chanMenu } = await import('./patternShared');
  const { runPluginScan } = await import('../state/pluginScan');
  const { curPat } = await import('../state/pattern');
  await runPluginScan(false);
  addChannelMenu(10, 10);
  const add = ui.U.menu!.items;
  const pt = curPat()!;
  const c = store.S.project.channels!.find(ch => pt.notes.some(n => n.ch === ch.id))!;
  const notes = pt.notes.filter(n => n.ch === c.id).length;
  chanMenu(c, 10, 10, []);
  const replace = ui.U.menu!.items.find(i => i.t === 'sub' && i.label === 'Replace') as Extract<MenuItem, { t: 'sub' }>;
  // a rack is a new channel, not a sound for this one
  expect(labels(add)).toContain('sub:Rack');
  expect(labels(replace.items)).toEqual(labels(add).filter(x => x !== 'sub:Rack'));
  expect(labels(replace.items)).not.toContain('sub:Kicks');
  const plugin = replace.items.find(i => i.t === 'item' && i.device?.t === 'plugin') as Extract<MenuItem, { t: 'item' }>;
  expect(plugin).toBeTruthy();
  plugin.act();
  await settle();
  const now = store.S.project.channels!.find(ch => ch.id === c.id)!;
  expect(now.kind).toBe('plugin');
  expect(now.name).toBe(plugin.label);
  expect(curPat()!.notes.filter(n => n.ch === c.id).length).toBe(notes);
});

it.each([18, 19, 64, 500])('keeps %i scanned instruments reachable without long menus', async count => {
  const { addChannelMenu, chanMenu } = await import('./patternShared');
  const { runPluginScan } = await import('../state/pluginScan');
  const scan = await mock.pluginScan(false);
  const instruments = Array.from({ length: count }, (_, i) => ({
    ...scan.instruments![0], name: 'Synth ' + (count - i), cid: String(i),
  }));
  vi.spyOn(mock, 'pluginScan').mockResolvedValue({ ...scan, instruments });
  await runPluginScan(true);
  addChannelMenu(10, 10);
  const add = ui.U.menu!.items;
  const section = add.slice(add.findIndex(i => i.t === 'sec' && i.label === 'Plugin instruments') + 1);
  const plugins = section.slice(0, -1); // the last entry is Rescan
  expect(plugins.length).toBeLessThanOrEqual(count <= 18 ? 18 : 12);
  expect(plugins.every(i => i.t === (count <= 18 ? 'item' : 'sub'))).toBe(true);
  const names = (items: MenuItem[]): string[] => {
    expect(items.length).toBeLessThanOrEqual(18);
    return items.flatMap(i => i.t === 'sub' ? names(i.items) : i.t === 'item' ? [i.label] : []);
  };
  const expected = instruments.map(p => p.name);
  expect(names(plugins)).toEqual(count <= 18 ? expected : expected.reverse());
  expect(labels(section)).toContain('item:Rescan plugins');
  chanMenu(store.S.project.channels![0], 10, 10, []);
  const replace = ui.U.menu!.items.find(i => i.t === 'sub' && i.label === 'Replace');
  expect(replace?.t === 'sub' && labels(replace.items)).toEqual(labels(add).filter(x => x !== 'sub:Rack'));
});

it('keeps both imports and MIDI routing one level below the channel menu', async () => {
  const { chanMenu } = await import('./patternShared');
  chanMenu({ ...store.S.project.channels![0], midiOut: { device: 'Keys', chan: 2 } }, 10, 10, []);
  const root = ui.U.menu!.items;
  const midi = root.find(i => i.t === 'sub' && i.label === 'MIDI / MusicXML');
  expect(labels(root).filter(label => label.includes('MIDI') || label.includes('MusicXML'))).toEqual(['sub:MIDI / MusicXML']);
  expect(midi?.t === 'sub' && labels(midi.items)).toEqual(expect.arrayContaining([
    'item:Import MIDI into this channel…', 'item:Import MusicXML into this channel…',
    'sec:Output over MIDI', 'item:Play locally', 'item:MIDI channel…',
  ]));
});
