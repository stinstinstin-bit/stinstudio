import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { syncEngine } from '../test/engine';
import type { PluginInfo } from '../api/types';

// FL's plugin wrapper: opening an external plugin shows its own window under StinStudio's header; the header's
// gear (or a plugin without a window) brings StinStudio's window. The header's pin is remembered per plugin.
vi.mock('../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));
const localStorageMap = new Map<string, string>();
beforeAll(() => {
  const noop = () => {};
  vi.stubGlobal('window', { addEventListener: noop, removeEventListener: noop, innerWidth: 1600, innerHeight: 900, setTimeout, setInterval, clearInterval });
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => localStorageMap.get(k) ?? null,
    setItem: (k: string, v: string) => void localStorageMap.set(k, v),
    removeItem: (k: string) => void localStorageMap.delete(k),
  });
  vi.stubGlobal('document', { querySelector: () => null, activeElement: null });
  vi.stubGlobal('requestAnimationFrame', (f: () => void) => setTimeout(f, 0));
});

let mock: MockBackend;
let A: typeof import('./actions');
let store: typeof import('./store');
let ui: typeof import('./ui');
let pw: typeof import('./pluginWindows');
let edit: typeof import('./edit');
const sync = () => syncEngine(mock, store, edit);

beforeEach(async () => {
  vi.resetModules();
  localStorageMap.clear();
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  edit = await import('./edit');
  A = await import('./actions');
  store = await import('./store');
  ui = await import('./ui');
  pw = await import('./pluginWindows');
  await sync();
});

const vst3 = (name: string): PluginInfo => ({ format: 'vst3', path: `/vst3/${name}.vst3`, cid: name.padEnd(32, '0').slice(0, 32), name, vendor: 'Test', category: 'Fx' });
const insert = () => store.S.project.inserts.find(m => m.id !== 0)!;

describe('plugin windows (FL wrapper)', () => {
  it('adding a plugin effect shows its own window under a header naming it and its insert, not StinStudio\'s window', async () => {
    const m = insert();
    expect(A.addPlugin(m.id, vst3('Vitalium'))).toBe(true);
    await sync();
    const fx = store.S.project.inserts.find(x => x.id === m.id)!.fx.at(-1)!;
    await vi.waitFor(() => expect(mock.editorLabel(fx.id)).toBeDefined());
    expect(mock.editorLabel(fx.id)).toEqual({ title: 'Vitalium', subtitle: `VST3 · ${store.insName(m)}` });
    expect(pw.editorOpen(fx.id)).toBe(true);
    expect(ui.U.plugs.some(p => p.fxId === fx.id)).toBe(false);
    // the gear: StinStudio's window for it takes the plugin window's place (that one stays above
    // the app and would hide it); "Show plugin window" brings it back
    A.plugSettings(fx.id); // what App does on the header gear's `plugin-settings`
    await vi.waitFor(() => expect(ui.U.plugs.some(p => p.fxId === fx.id)).toBe(true));
    await vi.waitFor(() => expect(pw.editorOpen(fx.id)).toBe(false));
    expect(mock.editorLabel(fx.id)).toBeUndefined();
    await pw.openEditor(fx.id);
    expect(pw.editorOpen(fx.id)).toBe(true);
    expect(ui.U.plugs.some(p => p.fxId === fx.id)).toBe(true);
  });

  it('a second click closes the plugin window; one closed with its own X is noticed', async () => {
    const m = insert();
    A.addPlugin(m.id, vst3('Surge XT'));
    await sync();
    const id = store.S.project.inserts.find(x => x.id === m.id)!.fx.at(-1)!.id;
    await vi.waitFor(() => expect(pw.editorOpen(id)).toBe(true));
    pw.togglePlugin(id, () => { throw new Error('no fallback expected'); });
    await vi.waitFor(() => expect(mock.editorLabel(id)).toBeUndefined());
    expect(pw.editorOpen(id)).toBe(false);
    await pw.showPlugin(id, () => {});
    expect(pw.editorOpen(id)).toBe(true);
    mock.closeEditorWindow(id);
    await vi.waitFor(() => expect(pw.editorOpen(id)).toBe(false), { timeout: 2000 });
  });

  it('a plugin with no window of its own opens StinStudio\'s window, and is remembered', async () => {
    const m = insert();
    A.addPlugin(m.id, vst3('WAVE Demo Synth'));
    await sync();
    const f = store.S.project.inserts.find(x => x.id === m.id)!.fx.at(-1)!;
    await vi.waitFor(() => expect(ui.U.plugs.some(p => p.fxId === f.id)).toBe(true));
    expect(pw.knownWithoutEditor(f.plugin)).toBe(true);
    expect(pw.editorOpen(f.id)).toBe(false);
    let fell = false;
    await pw.showPlugin(f.id, () => { fell = true; });
    expect(fell).toBe(true);
  });

  it('a plugin in a separate process opens its own window there; switching it closes the old instance\'s window', async () => {
    const m = insert();
    A.addPlugin(m.id, vst3('Surge XT'));
    await sync();
    const f = store.S.project.inserts.find(x => x.id === m.id)!.fx.at(-1)!;
    await vi.waitFor(() => expect(pw.editorOpen(f.id)).toBe(true));
    // the instance it belonged to is replaced: the window is gone, and StinStudio notices
    await mock.pluginIsolation({ fxId: f.id }, true);
    await sync();
    await vi.waitFor(() => expect(pw.editorOpen(f.id)).toBe(false), { timeout: 3000 });
    await pw.showPlugin(f.id, () => { throw new Error('no fallback expected'); });
    expect(pw.editorOpen(f.id)).toBe(true);
    expect(pw.knownWithoutEditor(f.plugin)).toBe(false);
    // its process stops: so does its window
    mock.mockPluginStop(f.id);
    await vi.waitFor(() => expect(pw.editorOpen(f.id)).toBe(false), { timeout: 3000 });
  });

  it('a change of where a plugin runs, made from any view, tells every view showing that choice', async () => {
    const m = insert();
    A.addPlugin(m.id, vst3('Surge XT'));
    await sync();
    const f = store.S.project.inserts.find(x => x.id === m.id)!.fx.at(-1)!;
    const before = pw.isolationChanged();
    expect(await pw.setPluginIsolation({ fxId: f.id }, true)).toBe(true);
    expect(pw.isolationChanged()).toBe(before + 1);
    // a refused change too: the views read the choice again rather than trust their own
    await expect(pw.setPluginIsolation({ fxId: 987654 }, true)).rejects.toThrow();
    expect(pw.isolationChanged()).toBe(before + 2);
  });

  it('a plugin instrument\'s header names the channel', async () => {
    const pattern = await import('./pattern');
    pattern.addPlugin(vst3('Nekobi'));
    await sync();
    const c = pattern.channels().at(-1)!;
    expect(pw.pluginLabel(c.id)).toEqual({ title: c.name, subtitle: 'VST3 instrument' });
  });

  it('a pin in the header is remembered per plugin: the next window opens pinned, unpinning is kept too', async () => {
    const m = insert();
    A.addPlugin(m.id, vst3('Vitalium'));
    await sync();
    const fx = store.S.project.inserts.find(x => x.id === m.id)!.fx.at(-1)!;
    await vi.waitFor(() => expect(pw.editorOpen(fx.id)).toBe(true));
    expect(mock.editorPinned(fx.id)).toBe(false);
    // the user clicks the header's pin; the app reports back and the choice is kept
    mock.on('plugin-pin', ({ id, pinned }) => pw.reportPin(id, pinned));
    mock.pressEditorPin(fx.id);
    await vi.waitFor(() => expect(localStorageMap.get('wave.pluginPin')).toContain('Vitalium'), { timeout: 2000 });
    await pw.closeEditor(fx.id);
    await pw.openEditor(fx.id);
    await vi.waitFor(() => expect(mock.editorPinned(fx.id)).toBe(true));
    // unpinning survives the same way
    mock.pressEditorPin(fx.id);
    await vi.waitFor(() => expect(JSON.parse(localStorageMap.get('wave.pluginPin') ?? '{}')).toEqual({}), { timeout: 2000 });
    await pw.closeEditor(fx.id);
    await pw.openEditor(fx.id);
    await vi.waitFor(() => expect(mock.editorPinned(fx.id)).toBe(false));
  });

  it('the header keyboard button (keys to plugin) is remembered per plugin and opens the next window the same way', async () => {
    const m = insert();
    A.addPlugin(m.id, vst3('Kontakt'));
    await sync();
    const fx = store.S.project.inserts.find(x => x.id === m.id)!.fx.at(-1)!;
    await vi.waitFor(() => expect(pw.editorOpen(fx.id)).toBe(true));
    expect(mock.editorKeysToPlugin(fx.id)).toBe(false);
    mock.on('plugin-keys', ({ id, toPlugin }) => pw.reportKeys(id, toPlugin));
    mock.pressEditorKeys(fx.id);
    await vi.waitFor(() => expect(localStorageMap.get('wave.pluginKeys')).toContain('Kontakt'), { timeout: 2000 });
    await pw.closeEditor(fx.id);
    await pw.openEditor(fx.id);
    await vi.waitFor(() => expect(mock.editorKeysToPlugin(fx.id)).toBe(true));
    mock.pressEditorKeys(fx.id);
    await vi.waitFor(() => expect(JSON.parse(localStorageMap.get('wave.pluginKeys') ?? '{}')).toEqual({}), { timeout: 2000 });
    await pw.closeEditor(fx.id);
    await pw.openEditor(fx.id);
    await vi.waitFor(() => expect(mock.editorKeysToPlugin(fx.id)).toBe(false));
  });

  it('a focused plugin window hands StinStudio its keys like the engine: typing keys only while typing is on, never with keys to plugin', async () => {
    const m = insert();
    A.addPlugin(m.id, vst3('Vitalium'));
    await sync();
    const fx = store.S.project.inserts.find(x => x.id === m.id)!.fx.at(-1)!;
    await vi.waitFor(() => expect(pw.editorOpen(fx.id)).toBe(true));
    const got: string[] = [];
    mock.on('plugin-key', k => got.push((k.down ? '+' : '-') + k.code));
    await mock.pluginTypingKeys(false);
    expect(mock.pluginWindowKey(fx.id, 'KeyZ', true)).toBe(false);
    expect(mock.pluginWindowKey(fx.id, 'KeyZ', false)).toBe(false);
    expect(mock.pluginWindowKey(fx.id, 'Space', true)).toBe(true);
    expect(mock.pluginWindowKey(fx.id, 'Space', false)).toBe(true);
    await mock.pluginTypingKeys(true);
    expect(mock.pluginWindowKey(fx.id, 'KeyZ', true, { shift: true })).toBe(true);
    expect(mock.pluginWindowKey(fx.id, 'KeyZ', true)).toBe(true); // auto-repeat: swallowed, not reported
    expect(mock.pluginWindowKey(fx.id, 'KeyZ', true, { ctrl: true })).toBe(true);
    expect(mock.pluginWindowKey(fx.id, 'KeyA', true)).toBe(false);
    expect(mock.pluginWindowKey(fx.id, 'KeyZ', false)).toBe(true);
    // the song scale layout: its middle row and chord keys 1 to 7 play, the piano's other digits go to the plugin (engine keys.rs)
    await mock.pluginTypingKeys(true, true);
    expect(mock.pluginWindowKey(fx.id, 'Digit9', true)).toBe(false);
    expect(mock.pluginWindowKey(fx.id, 'Digit2', true)).toBe(true);
    expect(mock.pluginWindowKey(fx.id, 'Digit2', false)).toBe(true);
    expect(mock.pluginWindowKey(fx.id, 'KeyA', true)).toBe(true);
    expect(mock.pluginWindowKey(fx.id, 'KeyA', false)).toBe(true);
    await mock.pluginTypingKeys(true);
    mock.pressEditorKeys(fx.id);
    expect(mock.pluginWindowKey(fx.id, 'KeyX', true)).toBe(false);
    expect(mock.pluginWindowKey(fx.id, 'Space', true)).toBe(false);
    mock.pressEditorKeys(fx.id);
    // a note held when the window loses the focus ends then
    mock.pluginWindowKey(fx.id, 'KeyQ', true);
    mock.pluginWindowBlur(fx.id);
    mock.pluginWindowKey(fx.id, 'KeyX', true);
    mock.closeEditorWindow(fx.id);
    expect(mock.editorKeysToPlugin(fx.id)).toBeUndefined();
    await vi.waitFor(() => expect(got).toEqual(['+Space', '-Space', '+KeyZ', '-KeyZ', '+Digit2', '-Digit2', '+KeyA', '-KeyA', '+KeyQ', '-KeyQ', '+KeyX', '-KeyX']));
  });
});
