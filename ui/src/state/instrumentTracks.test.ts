// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import type { Channel, Id } from '../api/types';
import { libPath } from '../lib/factory';
import { syncEngine } from '../test/engine';

// A sound put on a track: an 808 starts with slide bass on, everything else as it is.
let mock: MockBackend;
let store: typeof import('./store');
let edit: typeof import('./edit');
let P: typeof import('./pattern');
let IT: typeof import('./instrumentTracks');
const sync = () => syncEngine(mock, store, edit);

beforeEach(async () => {
  vi.resetModules();
  mock = (await (await import('../api/backend')).getBackend()) as MockBackend;
  edit = await import('./edit'); store = await import('./store'); P = await import('./pattern'); IT = await import('./instrumentTracks');
  await mock.on('state', edit.onStateEvent);
  await mock.projectOpen();
  store.setS('catalog', await mock.fxCatalog());
  await sync();
});
afterEach(() => mock.dispose());

const source = async (file: string): Promise<Id> => { const [id] = await P.importSources([{ path: libPath(file) }]); await sync(); return id; };
const drop = async (file: string): Promise<Channel> => {
  const id = await source(file), src = store.S.project.sources.find(s => s.id === id)!, ch = store.allocId();
  IT.putSoundOnTrack(P.samplerChannel(ch, src, 36), store.S.project.tracks.length, 0);
  await sync();
  return P.chanById(ch)!;
};

describe('slide bass on a new track sound', () => {
  it('an 808 slides from the start, a snare does not', async () => {
    expect((await drop('bass-808-metro.flac')).func).toMatchObject({ mono: true, glide: 100 });
    expect((await drop('snare-808.flac')).func?.mono ?? false).toBe(false);
  });
  it('an 808 dropped over a track\'s snare slides; a sampler no track plays is left alone', async () => {
    const snare = await drop('snare-808.flac'), bass = await source('bass-808-metro.flac');
    P.replaceWithSource(snare, bass); await sync();
    expect(P.chanById(snare.id)!.func).toMatchObject({ mono: true, glide: 100 });
    P.addSampler(await source('snare-808-dark.flac')); await sync();
    const rack = P.channels().at(-1)!;
    P.replaceWithSource(rack, bass); await sync();
    expect(P.chanById(rack.id)!.func?.mono ?? false).toBe(false);
  });
});
