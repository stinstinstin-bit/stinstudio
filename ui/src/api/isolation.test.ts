import { beforeAll, describe, expect, it, vi } from 'vitest';
import { MockBackend } from './mock';
import { loadErrorClause, PLUGIN_STOPPED, stoppedReason, unsafeReason } from './types';

// the mock publishes itself on `window` for dev tools; node has none
beforeAll(() => { vi.stubGlobal('window', {}); });

const CRASHY = { format: 'lv2' as const, path: '/usr/lib/lv2/crashy.lv2', cid: 'urn:example:lv2:crashy-vinyl', name: 'Crashy Vinyl', vendor: 'Example' };

async function withCrashy(n = 1) {
  const be = new MockBackend();
  const s0 = await be.getState();
  const ins = s0.project.inserts[1].id;
  const ids = Array.from({ length: n }, (_, i) => s0.project.nextId + 50 + i);
  await be.applyOps(ids.map(id => ({ op: 'putFx' as const, insertId: ins, fx: { id, type: 'plugin' as const, bypass: false, preset: null, params: {}, plugin: CRASHY } })));
  return { be, ids };
}

describe('plugins in a separate process', () => {
  it('reads a stopped plugin\'s sentence without the marker, and nothing from other errors', () => {
    expect(stoppedReason(`Amp: ${PLUGIN_STOPPED}it crashed (abort, signal 6) in its separate process.`)).toBe('Amp: it crashed (abort, signal 6) in its separate process.');
    expect(stoppedReason('Amp (LV2): the LV2 plugin x is not installed')).toBeNull();
    expect(stoppedReason(undefined)).toBeNull();
    // inside a sentence that goes on, the reason drops its own full stop (not "plugin.. The")
    expect(loadErrorClause(`Amp: ${PLUGIN_STOPPED}it crashed in its separate process. StinStudio kept running.`)).toBe('Amp: it crashed in its separate process. StinStudio kept running');
    expect(loadErrorClause('Amp: not installed')).toBe('Amp: not installed');
  });

  it('a plugin the safety check refused loads in a separate process, in every slot, without an edit', async () => {
    const { be, ids: [a, b] } = await withCrashy(2);
    const before = await be.getState();
    expect(unsafeReason(before.fxErrors?.[a])).toContain('crashed');
    expect(await be.pluginIsolation({ fxId: a })).toBe(false);
    expect(await be.pluginIsolation({ fxId: a }, true)).toBe(true);
    const after = await be.getState();
    expect(after.fxErrors?.[a]).toBeUndefined();
    expect(after.fxErrors?.[b]).toBeUndefined();
    expect(after.revision).toBe(before.revision);
    // the choice belongs to the plugin, so it reads the same from a named plugin (the crash dialog's suspects)
    expect(await be.pluginIsolation({ format: CRASHY.format, cid: CRASHY.cid, path: CRASHY.path })).toBe(true);
    // and back: refused again
    expect(await be.pluginIsolation({ fxId: b }, false)).toBe(false);
    expect(unsafeReason((await be.getState()).fxErrors?.[a])).toContain('crashed');
  });

  it('a stopped process is reported on its slot until that slot is reloaded', async () => {
    const { be, ids: [a, b] } = await withCrashy(2);
    expect(() => be.mockPluginStop(a)).toThrow('does not run in a separate process');
    await be.pluginIsolation({ fxId: a }, true);
    be.mockPluginStop(a);
    const s = await be.getState();
    expect(stoppedReason(s.fxErrors?.[a])).toContain('StinStudio kept running');
    expect(s.fxErrors?.[b]).toBeUndefined();
    await be.pluginReload(a);
    expect((await be.getState()).fxErrors?.[a]).toBeUndefined();
  });

  it('"Separate process instead" on a slot held by "Open without plugins" loads that slot alone', async () => {
    const { be, ids: [a, b] } = await withCrashy(2);
    (be as unknown as { holdProject(): void }).holdProject(); // what opening the project without plugins leaves
    const held = (e?: string) => expect(unsafeReason(e)).toContain('opened without plugins');
    let s = await be.getState();
    held(s.fxErrors?.[a]);
    held(s.fxErrors?.[b]);
    expect(await be.pluginIsolation({ fxId: a }, true)).toBe(true);
    s = await be.getState();
    expect(s.fxErrors?.[a]).toBeUndefined();
    held(s.fxErrors?.[b]); // isolated now, but still held: its own click lifts it
    expect(await be.pluginIsolation({ fxId: b }, true)).toBe(true);
    expect((await be.getState()).fxErrors?.[b]).toBeUndefined();
  });

  it('refuses what is not a hosted plugin', async () => {
    const be = new MockBackend();
    await expect(be.pluginIsolation({ fxId: 999999 }, true)).rejects.toThrow('no plugin effect or plugin channel has id 999999');
    await expect(be.pluginReload(999999)).rejects.toThrow();
    await expect(be.pluginIsolation({ format: 'au', cid: 'x', path: '' }, true)).rejects.toThrow('unknown plugin format');
  });
});
