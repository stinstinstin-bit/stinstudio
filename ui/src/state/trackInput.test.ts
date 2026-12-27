// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { syncEngine } from '../test/engine';
import { nextTask, settle } from '../test/settle';

let mock: MockBackend;
let store: typeof import('./store'), edit: typeof import('./edit'), I: typeof import('./trackInput'), A: typeof import('./actions'), N: typeof import('./notice'), ui: typeof import('./ui');
const sync = async () => { settle(); await syncEngine(mock, store, edit); await nextTask(); settle(); };
const armed = () => store.S.project.tracks.flatMap((t, i) => (t.arm ? [i] : []));
beforeEach(async () => {
  mock = (await (await import('../api/backend')).getBackend()) as MockBackend;
  store = await import('./store'); edit = await import('./edit'); I = await import('./trackInput'); A = await import('./actions'); N = await import('./notice'); ui = await import('./ui');
  await mock.projectOpen(); await sync();
  for (const i of armed()) A.armTrack(i);
  await sync();
  mock.mockInputs = { name: 'Scarlett 4i4', channels: 4, names: ['Mic', 'Guitar', '', ''] };
  await I.refreshInputs(); settle();
});
afterEach(async () => { vi.restoreAllMocks(); N.dismissNotice(); await sync(); });

describe('a track\u2019s input', () => {
  it('offers every channel by its name, and the stereo pairs', () => {
    const l = I.inputItems(0).filter(x => x.t === 'item').map(x => (x as { label: string }).label);
    expect(l.slice(1, 7)).toEqual(['1 · Mic', '2 · Guitar', 'Input 3', 'Input 4', 'Mic + Guitar', 'Inputs 3 + 4']);
  });
  it('is saved with the track, and "as in Settings" takes it off again', async () => {
    I.setInput(1, { ch: 2, stereo: true }); await sync();
    expect((await mock.getState()).project.tracks[1].input).toEqual({ ch: 2, stereo: true });
    I.setInput(1, undefined); await sync();
    expect((await mock.getState()).project.tracks[1].input).toBeUndefined();
  });
});

describe('arming', () => {
  it('tracks on different inputs record together; one on the same input hands over', async () => {
    I.setInput(0, { ch: 0 }); I.setInput(1, { ch: 1 }); I.setInput(2, { ch: 0, stereo: true }); await sync();
    A.armTrack(0); await sync(); A.armTrack(1); await sync();
    expect(armed()).toEqual([0, 1]);
    A.armTrack(2); await sync(); // takes 1 and 2: both hand over
    expect(armed()).toEqual([2]);
    A.armTrack(2); await sync();
    expect(armed()).toEqual([]);
  });
  it('without inputs of their own it is one track at a time, as before', async () => {
    A.armTrack(0); await sync(); A.armTrack(1); await sync();
    expect(armed()).toEqual([1]);
  });
});

it('an interface plugged in is offered, and used on a yes', async () => {
  const stop = I.startInputs(); await nextTask();
  const set = vi.spyOn(mock, 'audioSetConfig');
  mock.mockPlugIn('Scarlett 4i4'); await nextTask(); settle();
  expect(N.notice()!.msg).toContain('Scarlett 4i4');
  await (await import('./audioWatch')).refreshAudioStatus();
  N.notice()!.actions[0].act(); await nextTask();
  expect(set.mock.calls[0][0]).toMatchObject({ input: 'Scarlett 4i4', inputChannel: null });
  stop();
});

it('a hardware synth is lined up by its measured delay, once an instrument plays it', async () => {
  const ch = store.S.project.channels![0];
  ui.setU('selCh', ch.id); settle();
  await I.lineUpSynth(0);
  expect(N.notice()!.msg).toContain('Output over MIDI');
  store.setS('project', 'channels', c => c.id === ch.id, 'midiOut', { device: 'Minilogue', channel: 0 } as never); settle();
  await I.lineUpSynth(0); await sync();
  expect(store.S.project.tracks[0].input?.synthMs).toBe(12.34);
});
