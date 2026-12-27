// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { comboOf, comboText, refusal, takenBy } from '../lib/keyCombo';
import { syncEngine } from '../test/engine';
import { nextTask, settle } from '../test/settle';

let mock: MockBackend;
let store: typeof import('./store'), edit: typeof import('./edit'), L: typeof import('./keyLinks'), N: typeof import('./notice'), Arm: typeof import('./ccArm');
const sync = async () => { settle(); await syncEngine(mock, store, edit); await nextTask(); settle(); };
const ev = (code: string, o: Partial<KeyboardEvent> = {}) => ({ code, key: '', shiftKey: false, ctrlKey: false, altKey: false, metaKey: false, repeat: false, preventDefault() {}, ...o }) as unknown as KeyboardEvent;
const label = 'Save';

beforeEach(async () => {
  localStorage.clear();
  mock = (await (await import('../api/backend')).getBackend()) as MockBackend;
  store = await import('./store'); edit = await import('./edit'); L = await import('./keyLinks'); N = await import('./notice'); Arm = await import('./ccArm');
  store.setS('catalog', await mock.fxCatalog());
  await mock.projectOpen(); await sync();
  L.followSong(); L.resetKeys(); N.dismissNotice();
});
afterEach(async () => { L.resetKeys(); L.cancelKeyLink(); Arm.setCcLearning(null); await sync(); });

describe('keys', () => {
  it('are told apart with what is held, and written as the menus write them', () => {
    expect(comboOf(ev('KeyG', { metaKey: true, shiftKey: true }))).toBe('Mod+Shift+KeyG');
    expect(comboOf(ev('ShiftLeft', { shiftKey: true }))).toBeNull();
    expect(comboText('Mod+Shift+KeyG')).toBe('Ctrl+Shift+G');
  });
  it('the system and the way out are not given away; one in use says by what', () => {
    expect(refusal('Mod+KeyQ')).toContain('system');
    expect(refusal('Escape')).not.toBeNull();
    expect(refusal('KeyJ')).toBeNull();
    expect(takenBy('KeyR')).not.toBeNull();
    expect(takenBy('Mod+KeyL')).not.toBeNull();
    expect(takenBy('Shift+KeyJ')).toBeNull();
  });
});

describe('a command on a key', () => {
  it('waits for the key, runs with it, and lets go when removed', () => {
    const act = vi.fn();
    L.setCommands(() => [{ label, sub: '', act }]);
    L.linkCommand({ label, sub: '' });
    expect(L.armingName()).toBe(label);
    expect(L.linkKeyDown(ev('ShiftLeft', { shiftKey: true }))).toBe(true); // still waiting
    expect(L.linkKeyDown(ev('KeyJ', { shiftKey: true }))).toBe(true);
    expect(L.keyArming()).toBeNull();
    expect(act).not.toHaveBeenCalled();
    L.linkKeyDown(ev('KeyJ', { shiftKey: true })); L.linkKeyDown(ev('KeyJ', { shiftKey: true, repeat: true }));
    expect(act).toHaveBeenCalledTimes(1);
    expect(L.linkKeyDown(ev('KeyJ'))).toBe(false);
    expect(L.keyOfCommand({ label, sub: '' })).toBe('Shift+J');
    L.unlinkKey(L.keyLinks()[0]);
    expect(L.linkKeyDown(ev('KeyJ', { shiftKey: true }))).toBe(false);
  });
  it('asks before it takes a key that does something else', () => {
    L.linkCommand({ label, sub: '' });
    L.linkKeyDown(ev('KeyR'));
    expect(L.keyLinks()).toHaveLength(0);
    N.notice()!.actions[0].act();
    expect(L.keyLinks()).toMatchObject([{ combo: 'KeyR' }]);
  });
  it('a command named after something in the song is not offered', () => { expect(L.refOf({ label: 'My beat 3', sub: '' })).toBeNull(); });
});

describe('a knob on a key', () => {
  const vol = () => store.S.project.inserts[1].vol;
  const link = (code: string) => { Arm.setCcLearning({ target: { kind: 'insertVol', id: store.S.project.inserts[1].id }, label: 'Volume' }); L.linkKeyDown(ev(code)); };
  it('switches it off and back on, or steps it, or holds it up, as chosen', () => {
    const was = vol(); link('KeyJ');
    expect(Arm.ccLearning()).toBeNull();
    L.linkKeyDown(ev('KeyJ')); expect(vol()).toBe(0);
    L.linkKeyDown(ev('KeyJ')); expect(vol()).toBeCloseTo(was, 2);
    L.setMode('KeyJ', 'down'); L.linkKeyDown(ev('KeyJ')); expect(vol()).toBeLessThan(was);
    const low = vol(); L.setMode('KeyJ', 'hold');
    L.linkKeyDown(ev('KeyJ')); expect(vol()).toBeGreaterThan(low);
    L.linkKeyDown(ev('KeyJ', { repeat: true })); L.linkKeyUp({ code: 'KeyJ' });
    expect(vol()).toBeCloseTo(low, 2);
  });
  it('belongs to its song', async () => {
    link('KeyJ');
    expect(L.keyLinks()).toHaveLength(1);
    store.setS('path', '/a/Song.stinstudio'); settle(); L.followSong(); // saved: it goes along
    expect(L.keyLinks()).toHaveLength(1);
    store.setS('path', '/a/Other.stinstudio'); settle();
    expect(L.keyLinks()).toHaveLength(0);
    store.setS('path', null); settle();
  });
});
