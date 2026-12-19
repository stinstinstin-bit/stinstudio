// Dig: the modes switch what the panel shows, the face's filters reach the engine's query, a
// press auditions with the song's key and tempo, and Kit's lock survives a roll.
import { fireEvent, render } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import type { DigArgs } from '../api/types';
import { syncEngine } from '../test/engine';
import { nextTask, settle } from '../test/settle';

let mock: MockBackend;
let dig: typeof import('../state/dig');
let sent: DigArgs[] = [];

beforeEach(async () => {
  localStorage.clear();
  Element.prototype.scrollIntoView ??= function () { /* jsdom has no scrolling */ };
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  const store = await import('../state/store');
  const edit = await import('../state/edit');
  store.setS('catalog', await mock.fxCatalog());
  await mock.projectNew(true);
  await syncEngine(mock, store, edit);
  dig = await import('../state/dig');
  sent = [];
  const real = mock.dig.bind(mock);
  vi.spyOn(mock, 'dig').mockImplementation(<T,>(args: DigArgs) => { sent.push(args); return real<T>(args); });
  const { Dig } = await import('./Dig');
  render(() => <Dig />);
});
afterEach(async () => { dig.resetDig(); vi.restoreAllMocks(); settle(); await breathe(); });

const breathe = async (n = 6) => { for (let i = 0; i < n; i++) { await nextTask(); settle(); } };
const q = <T extends HTMLElement = HTMLElement>(s: string) => document.querySelector<T>(s);
const rows = () => [...document.querySelectorAll<HTMLElement>('[data-dig-row]')];
const last = (op: string) => [...sent].reverse().find(a => a.op === op);

describe('Dig', () => {
  it('opens on Library, scans, and lists sounds ranked for the song', async () => {
    await dig.openDig('library');
    await breathe();
    expect(q('[data-dig]')).not.toBeNull();
    expect(sent.some(a => a.op === 'scan')).toBe(true);
    expect(rows().length).toBeGreaterThan(0);
    const s = last('search')!;
    expect((s.song as { bpm: number }).bpm).toBeGreaterThan(0);
  });

  it('sends the face\'s filters and switches modes', async () => {
    await dig.openDig('library');
    await breathe();
    const role = q<HTMLSelectElement>('[data-dig-role]')!;
    role.value = 'kick';
    fireEvent.change(role);
    await breathe();
    const query = last('search')!.query as { roles: string[]; keyMode: string; tempoMatch: boolean };
    expect(query.roles).toEqual(['kick']);
    expect(query.keyMode).toBe('friendly');
    expect(query.tempoMatch).toBe(true);
    expect(rows().every(r => /kick|bd|bass ?drum/i.test(r.textContent ?? ''))).toBe(true);
    fireEvent.click(q('[data-dig-mode="match"]')!);
    await breathe();
    expect(last('match')).toBeTruthy();
    fireEvent.click(q('[data-dig-mode="map"]')!);
    await breathe();
    expect(q('[data-dig-map]')).not.toBeNull();
    expect(last('map')).toBeTruthy();
  });

  it('auditions on a press, in key and in time, and stops', async () => {
    await dig.openDig('library');
    await breathe();
    fireEvent.click(rows()[0]);
    await breathe();
    const a = last('audition')!;
    expect(a.path).toBe(rows()[0].dataset.digRow);
    expect(a.fitKey).toBe(true);
    expect(a.tempo).toBe(true);
    expect(mock.digAuditioned).toBe(a.path);
    fireEvent.click(q('[data-dig-stop]')!);
    await breathe();
    expect(mock.digAuditioned).toBeNull();
  });

  it('keeps a locked kit slot through a roll', async () => {
    await dig.openDig('kit');
    await breathe();
    expect(q('[data-dig-kit]')).not.toBeNull();
    const kick = dig.DIG.kit.find(s => s.lane === 0)!.sound!.path;
    fireEvent.click(q('[data-dig-lock="0"]')!);
    fireEvent.click(q('[data-dig-roll]')!);
    await breathe();
    const k = last('kit')!;
    expect(k.locks).toEqual([{ lane: 0, path: kick }]);
    expect(k.seed).toBe(2);
    expect(dig.DIG.kit.find(s => s.lane === 0)!.sound!.path).toBe(kick);
    expect(dig.DIG.kit.find(s => s.lane === 0)!.locked).toBe(true);
  });
});
