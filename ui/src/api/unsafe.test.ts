import { beforeAll, describe, expect, it, vi } from 'vitest';
import { MockBackend } from './mock';
import { UNSAFE_PLUGIN, unsafeReason } from './types';

// the mock publishes itself on `window` for dev tools; node has none
beforeAll(() => { vi.stubGlobal('window', {}); });

describe('plugins refused by the safety check', () => {
  it('reads the reason without the marker, and nothing from other load errors', () => {
    expect(unsafeReason(`Vinyl: ${UNSAFE_PLUGIN}it crashed in StinStudio's safety check.`)).toBe("Vinyl: it crashed in StinStudio's safety check.");
    expect(unsafeReason('Amp (LV2): the LV2 plugin x is not installed')).toBeNull();
    expect(unsafeReason(undefined)).toBeNull();
  });

  it('the mock refuses a crashing plugin until it is loaded anyway, without an edit', async () => {
    const be = new MockBackend();
    const s0 = await be.getState();
    const ins = s0.project.inserts[1].id;
    const fxId = s0.project.nextId + 50;
    await be.applyOps([{ op: 'putFx', insertId: ins, fx: { id: fxId, type: 'plugin', bypass: false, preset: null, params: {},
      plugin: { format: 'lv2', path: '/usr/lib/lv2/crashy.lv2', cid: 'urn:example:lv2:crashy-vinyl', name: 'Crashy Vinyl', vendor: 'Example' } } }]);
    const before = await be.getState();
    expect(unsafeReason(before.fxErrors?.[fxId])).toContain('crashed');
    await be.pluginLoadAnyway(fxId);
    const after = await be.getState();
    expect(after.fxErrors?.[fxId]).toBeUndefined();
    expect(after.revision).toBe(before.revision);
    await expect(be.pluginLoadAnyway(999999)).rejects.toThrow();
  });

  it('a project opened without plugins holds its own plugins until each is loaded anyway; one added later and the next open are not held', async () => {
    const be = new MockBackend();
    const s0 = await be.getState();
    const ins = s0.project.inserts[1].id;
    const [a, b, c] = [s0.project.nextId + 50, s0.project.nextId + 51, s0.project.nextId + 52];
    const fx = (id: number, cid: string) => ({ op: 'putFx' as const, insertId: ins, fx: { id, type: 'plugin' as const, bypass: false, preset: null, params: {},
      plugin: { format: 'vst3' as const, path: `C:/VST3/${cid}.vst3`, cid, name: cid, vendor: 'Example' } } });
    // the mock's open loads a fixed project: put the plugins on it after a plain open, then
    // reopen without plugins through the same engine path (`holdProject` reads the open project)
    await be.applyOps([fx(a, 'Pads'), fx(b, 'Pads')]);
    (be as unknown as { holdProject(): void }).holdProject();
    const held = await be.getState();
    expect(unsafeReason(held.fxErrors?.[a])).toContain('opened without plugins');
    expect(unsafeReason(held.fxErrors?.[b])).toContain('opened without plugins');
    await be.applyOps([fx(c, 'Pads')]);
    expect((await be.getState()).fxErrors?.[c]).toBeUndefined();
    await be.pluginLoadAnyway(a);
    const one = await be.getState();
    expect(one.fxErrors?.[a]).toBeUndefined();
    expect(unsafeReason(one.fxErrors?.[b])).toContain('opened without plugins');
    expect((await be.getState()).fxErrors?.[c]).toBeUndefined();
    await be.projectOpen('C:/Music/Other.synkopa', (await be.getState()).revision);
    await be.applyOps([fx(b, 'Pads')]);
    expect((await be.getState()).fxErrors?.[b]).toBeUndefined();
  });
});
