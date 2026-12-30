import { beforeEach, describe, expect, it, vi } from 'vitest';

// The interface scale is a saved choice: one the user picked is kept as it is, and a value the
// app no longer offers (a hand-edited or older profile) falls back to the default.
const zooms: number[] = [], detachedZooms: number[] = [];
// the backend is not up when initPrefs runs at startup: it resolves later
let up: () => void = () => {};
vi.mock('../api/backend', () => ({ getBackend: () => new Promise(res => { up = () => res({ win: { setZoom: async (z: number) => { zooms.push(z); return true; } }, setDetachedZoom: async (z: number) => { detachedZooms.push(z); } }); }) }));
vi.mock('./actions', () => ({ recoveryTick: async () => {} }));
vi.mock('./ui', () => ({ U: {} }));
vi.mock('./fullscreen', () => ({ setFullscreen: async () => {} }));

const store = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => store.get(k) ?? null,
  setItem: (k: string, v: string) => void store.set(k, v),
  removeItem: (k: string) => void store.delete(k),
});

async function boot(saved: object) {
  store.clear();
  store.set('wave.prefs', JSON.stringify(saved));
  vi.resetModules();
  const m = await import('./prefs');
  m.initPrefs();
  return m;
}

describe('interface scale preference', () => {
  beforeEach(() => store.clear());

  it('defaults to 100% and offers it among the scales', async () => {
    const m = await boot({});
    expect(m.prefs().uiScale).toBe(1);
    expect(m.UI_SCALES).toContain(1);
  });

  it('keeps a scale the user chose', async () => {
    const m = await boot({ uiScale: 1.25 });
    expect(m.prefs().uiScale).toBe(1.25);
  });

  it('applies the saved scale once the backend is up (not 100% on every launch)', async () => {
    zooms.length = 0;
    await boot({ uiScale: 1.25 });
    expect(zooms).toEqual([]);
    up();
    await new Promise(r => setTimeout(r, 0));
    expect(zooms).toEqual([1.25]);
  });

  it('zooms the detached panels’ windows with the main one', async () => {
    zooms.length = 0; detachedZooms.length = 0;
    const m = await boot({ uiScale: 1.25 });
    up();
    await new Promise(r => setTimeout(r, 0));
    expect(detachedZooms).toEqual([1.25]);
    m.setPref('uiScale', 1.5);
    up();
    await new Promise(r => setTimeout(r, 0));
    expect(zooms.at(-1)).toBe(1.5);
    expect(detachedZooms.at(-1)).toBe(1.5);
  });

  it('falls back to the default for a scale that is not offered', async () => {
    for (const bad of [1.05, 0, -1, 'big', null]) {
      const m = await boot({ uiScale: bad });
      expect(m.prefs().uiScale).toBe(1);
    }
  });

  it('saves a change for the next start', async () => {
    const m = await boot({});
    m.setPref('uiScale', 1.1);
    expect(JSON.parse(store.get('wave.prefs')!).uiScale).toBe(1.1);
  });
});

describe('plugin icons preference', () => {
  it('draws plugins by their kind unless the user picked initials', async () => {
    expect((await boot({})).prefs().pluginIcons).toBe('glyph');
    expect((await boot({ pluginIcons: 'letters' })).prefs().pluginIcons).toBe('letters');
  });

  it('falls back to the kind of plugin for a value it does not know', async () => {
    expect((await boot({ pluginIcons: 'logos' })).prefs().pluginIcons).toBe('glyph');
  });
});

describe('channel rack icons preference', () => {
  it('icons show unless the user turned them off, and an off stays for the next start', async () => {
    expect((await boot({})).prefs().rackIcons).toBe(true);
    expect((await boot({ rackIcons: false })).prefs().rackIcons).toBe(false);
  });

  it('saves a change for the next start', async () => {
    const m = await boot({});
    m.setPref('rackIcons', false);
    expect(JSON.parse(store.get('wave.prefs')!).rackIcons).toBe(false);
  });
});


describe('push-to-talk preference', () => {
  it('persists valid chords and rejects old or malformed conflicts', async () => {
    expect((await boot({ pttBinding: 'Ctrl+Alt+KeyP' })).prefs().pttBinding).toBe('Ctrl+Alt+KeyP');
    expect((await boot({ pttBinding: 'Space' })).prefs().pttBinding).toBe('');
  });
});
