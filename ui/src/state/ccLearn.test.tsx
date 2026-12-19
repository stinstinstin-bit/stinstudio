// @vitest-environment jsdom
// MIDI learn (FL Studio's "Link to controller"): the parameter menu arms a target, the next
// controller move binds with the pickup anchor behind it, a reserved CC keeps the arm and
// explains itself, Esc cancels, re-learning a CC moves the binding, and the menu can find
// and remove the map.
import { cleanup } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTask, settle } from '../test/settle';
import { t } from '../lib/i18n';
import type { MockBackend } from '../api/mock';
import type { MidiMap } from '../api/types';

let mock: MockBackend;
let store: typeof import('./store');
let ui: typeof import('./ui');
let learn: typeof import('./ccLearn');
let armSpy: ReturnType<typeof vi.spyOn>;

/** The mock's events ride setTimeout(0) and its replies take a few more timers: a fixed wait
 *  is a race on a loaded runner (149 files in parallel). Waits until a macrotask passed (the
 *  'midi-cc' emit landed and queued its commit), the edit queue answered everything, and a
 *  flush ran — at once when idle, bounded at 5 s. */
const tick = async () => {
  const A = await import('./edit');
  await vi.waitFor(async () => { await nextTask(); await A.settled(); settle(); }, { timeout: 5000, interval: 25 });
};
/** A fixed short wait, for a test that holds the queue on purpose. */
const fixedTick = async () => { await new Promise(r => setTimeout(r, 10)); settle(); };
/** A global learn or remove runs on ccLearn's own queue, not the edit queue `tick` waits for:
 *  wait for its outcome instead (bounded like `tick`). */
const until = (check: () => void) => vi.waitFor(check, { timeout: 5000, interval: 10 });

beforeEach(async () => {
  localStorage.clear();
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  store = await import('./store');
  ui = await import('./ui');
  learn = await import('./ccLearn');
  // each case starts from the sketch on both sides: an earlier case's binding lives on in the
  // mock's project and in the store, and would leak into the next case's maps. The switch
  // goes through the mock's real open path, which also drops the anchors the earlier case
  // left behind (as the engine's does)
  await mock.projectOpen();
  await mock.applyOps([{ op: 'setCcMaps', maps: [] }]);
  await mock.setGlobalMidiMaps([]); // the app-level list outlives a project: clear it per case
  store.replaceState(await mock.getState());
  store.setS('globalMaps', []); // and the store's copy too (replaceState carries no globals: not in the DTO)
  await settle();
  // the open above emitted a landing 'state' on a timer; on a loaded runner it can still be
  // queued (or stashed behind the edit queue) when the case arms its learn, and landing then
  // disarms it, so the case's controller move is never heard. Let it land first.
  await tick();
  // the spy exists before the subscription: armMidiCc is the contract to observe
  armSpy = vi.spyOn(mock, 'armMidiCc');
  await learn.startCcLearn();
  await settle();
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe('MIDI learn', () => {
  it('binds the next controller move, arms the pickup anchor, and says so', async () => {
    const rev = store.S.revision;
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    expect(learn.ccLearning()).toEqual({ target: { kind: 'insertVol', id: 1 }, label: 'Drums volume' });
    mock.sendMidiCc(7, 100);
    await tick();
    // the binding lands in the project (id is whatever the allocator gave)
    expect(store.S.project.ccMaps).toEqual([
      // defaults ride along: a fresh learn maps 1:1 with no smoothing (the engine fills
      // them for maps that predate the fields)
      { id: expect.any(Number), cc: 7, target: { kind: 'insertVol', id: 1 }, min: 0, max: 1, enabled: true, curve: 'linear', timeMs: 0 },
    ]);
    // the pickup anchor went to the backend after the commit: the Drums insert's fader
    // position is the envelope domain's normalized value (unity sits at 0.7937, the 0.5
    // fallback would be a jump)
    expect(armSpy).toHaveBeenCalledTimes(1);
    const [cc, anchor, since] = armSpy.mock.calls[0] as [number, number, number];
    expect(cc).toBe(7);
    expect(anchor).toBe(0.7937);
    // it names the revision the fader was read at — BEFORE the learn's own edit, which moved
    // the project's revision on — and the backend still holds it: a successful learn keeps
    // its anchor (the mock applies the engine's rule: only a project replacement drops it)
    expect(since).toBe(rev);
    expect((await mock.getState()).revision).toBeGreaterThan(rev);
    expect(mock.midiCcAnchors()[7]).toBe(0.7937);
    expect(learn.ccLearning()).toBeNull();
    // the toast lands after the commit's backend round trip (finish awaits the settled queue):
    // one more macrotask than the binding itself needed
    await tick();
    expect(ui.U.readout).toBe(t('a.au.ccLearned', { label: 'Drums volume', cc: 7 }));
  });

  it('a reserved CC keeps the arm and explains itself', async () => {
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    mock.sendMidiCc(64, 100); // the sustain pedal keeps its fixed meaning
    await tick();
    expect(store.S.project.ccMaps ?? []).toEqual([]);
    expect(learn.ccLearning()).not.toBeNull();
    expect(armSpy).not.toHaveBeenCalled();
    expect(ui.U.readout).toBe(t('a.au.ccReserved', { cc: 64 }));
    // the arm survives the refusal: the next free controller still binds
    mock.sendMidiCc(11, 90);
    await tick();
    expect((store.S.project.ccMaps ?? []).map(m => m.cc)).toEqual([11]);
    expect(learn.ccLearning()).toBeNull();
  });

  it('cancel (the Esc key chain) disarms, and re-learning the same CC moves the binding', async () => {
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    learn.cancelCcLearn();
    await settle();
    expect(learn.ccLearning()).toBeNull();
    mock.sendMidiCc(7, 100);
    await tick();
    expect(store.S.project.ccMaps ?? []).toEqual([]);
    // re-learning the same CC moves the binding to the new target (one map per CC)
    learn.armCcLearn({ kind: 'insertPan', id: 1 }, 'Drums pan');
    mock.sendMidiCc(7, 100);
    await tick();
    const maps = store.S.project.ccMaps ?? [];
    expect(maps.map(m => m.cc)).toEqual([7]);
    expect(maps[0]?.target).toEqual({ kind: 'insertPan', id: 1 });
  });

  it('a second binding lands while one exists (store proxies must not reach the op)', async () => {
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    mock.sendMidiCc(7, 100);
    await tick();
    expect(store.S.project.ccMaps).toHaveLength(1);
    // the second learn reads the first binding out of the store: its maps must arrive as
    // plain objects (a store proxy cannot be cloned into the op or across the backend)
    learn.armCcLearn({ kind: 'insertPan', id: 1 }, 'Drums pan');
    mock.sendMidiCc(11, 90);
    await tick();
    const maps = store.S.project.ccMaps ?? [];
    expect(maps.map(m => m.cc)).toEqual([7, 11]);
    expect(maps[1]?.target).toEqual({ kind: 'insertPan', id: 1 });
    // and removing one link while the other remains works the same way
    learn.removeCcMap({ kind: 'insertVol', id: 1 }, 'Drums volume');
    await settle();
    expect((store.S.project.ccMaps ?? []).map(m => m.cc)).toEqual([11]);
  });

  it('a project that lands disarms the learn and arms the bindings it brings', async () => {
    const A = await import('./edit');
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    mock.sendMidiCc(7, 100);
    await tick();
    expect(learn.ccLearning()).toBeNull();
    learn.armCcLearn({ kind: 'insertPan', id: 1 }, 'Drums pan');
    expect(learn.ccLearning()).not.toBeNull();
    armSpy.mockClear();
    // another project lands through the door every whole state takes (a load, undo, a CLI
    // edit, the one the app boots with): on the audio thread its bindings are inert until
    // their anchors arrive
    const s = await mock.getState();
    // the engine's replacedAt moved with it: that is what says "another project landed"
    const landed: Parameters<typeof A.acceptReply>[0] = { ...s, replacedAt: (s.replacedAt ?? 0) + 1, project: { ...s.project, ccMaps: [{ id: 77, cc: 7, target: { kind: 'insertVol', id: 1 }, min: 0, max: 1, enabled: true }] } };
    A.acceptReply(landed);
    await settle();
    expect(learn.ccLearning()).toBeNull();
    // the binding the state brought was armed at the parameter's true position (the Drums
    // fader's 0.7937, not a guessed mid-travel), naming the revision the state landed at
    expect(armSpy).toHaveBeenCalledTimes(1);
    expect(armSpy.mock.calls[0]?.slice(0, 2)).toEqual([7, 0.7937]);
    expect(armSpy.mock.calls[0]?.[2]).toBe(store.S.revision);
  });


  it('a queued learn dies with the project it was built for (a load landing mid-queue)', async () => {
    const A = await import('./edit');
    ui.setU('readout', ''); // an earlier case's toast must not vouch for this one
    const applySpy = vi.spyOn(mock, 'applyOps');
    let release!: (v: { revision: number }) => void;
    // the first backend call holds the edit queue, like a projectOpen in flight would
    applySpy.mockImplementationOnce(() => new Promise(r => { release = r; }));
    void A.commit([{ op: 'setBpm', bpm: 150 }], 'held');
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    mock.sendMidiCc(7, 100);
    await fixedTick(); // the queue is held on purpose: wait for the emit only
    expect(store.S.project.ccMaps).toHaveLength(1); // applied optimistically
    // the load's state event lands while the learn sits queued behind it: the project it
    // was built for is gone (its revision moved), and the optimistic copy went with it
    // a revision the shared mock could never have reached on its own: the load moved the
    // project far past the one the learn was built for
    store.replaceState({ ...(await mock.getState()), revision: 999_999 });
    await settle();
    expect(store.S.project.ccMaps ?? []).toEqual([]);
    release({ revision: 2 }); // the queue proceeds: the learn's guard now refuses
    await tick();
    await settle();
    expect((await mock.getState()).project.ccMaps ?? []).toEqual([]);
    expect(learn.ccLearning()).toBeNull();
    expect(ui.U.readout).not.toContain('←');
  });

  it('a refused edit never says it learned', async () => {
    vi.spyOn(mock, 'applyOps').mockRejectedValueOnce(new Error('backend refused'));
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    mock.sendMidiCc(11, 90);
    await tick();
    await settle();
    expect(store.S.project.ccMaps ?? []).toEqual([]);
    expect(ui.U.readout).not.toContain('←');
  });

  it('a refused re-learn of a linked parameter keeps the old binding and stays quiet', async () => {
    // link cc7 → Drums volume for real, then refuse a re-learn of the same parameter:
    // the recovery restores the OLD binding, which must not read as success
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    mock.sendMidiCc(7, 100);
    await tick();
    expect((store.S.project.ccMaps ?? []).map(m => m.cc)).toEqual([7]);
    const originalId = store.S.project.ccMaps?.[0]?.id;
    ui.setU('readout', '');
    vi.spyOn(mock, 'applyOps').mockRejectedValueOnce(new Error('backend refused'));
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    mock.sendMidiCc(7, 100);
    await tick();
    await settle();
    // the recovery restored the old binding, but the new edit was refused: no toast.
    // The ID proves it is the ORIGINAL binding (a fresh learn would carry a new id).
    expect(ui.U.readout).not.toContain('←');
    expect((store.S.project.ccMaps ?? []).map(m => m.cc)).toEqual([7]);
    expect(store.S.project.ccMaps?.[0]?.id).toBe(originalId);
  });

  it('a failed recovery after a refusal also stays quiet', async () => {
    ui.setU('readout', '');
    const applySpy = vi.spyOn(mock, 'applyOps').mockRejectedValueOnce(new Error('backend refused'));
    const stateSpy = vi.spyOn(mock, 'getState').mockRejectedValueOnce(new Error('recovery read failed'));
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    mock.sendMidiCc(12, 90);
    await tick();
    await settle();
    // the test only means something if both rejection paths were really reached
    expect(applySpy).toHaveBeenCalled();
    expect(stateSpy).toHaveBeenCalled();
    expect(ui.U.readout).not.toContain('←');
  });

  // a held read of a hosted plugin's parameter: the test resolves it when it chooses
  type Held = (ps: { id: number; value: number }[]) => void;
  const holdParams = (mock: MockBackend, pending: Held[]) =>
    vi.spyOn(mock, 'pluginParams').mockImplementation(() => new Promise(r => { pending.push(r as unknown as Held); }));
  const pluginBinding = { id: 41, cc: 9, target: { kind: 'plugin' as const, fxId: 903, paramId: 7 }, min: 0, max: 1, enabled: true };

  /** Another project carrying CC bindings lands (the UI sees one state for it). */
  const landBindings = async (A: typeof import('./edit'), maps: MidiMap[]) => {
    await mock.projectNew();
    await mock.applyOps([{ op: 'setCcMaps', maps }]);
    A.acceptReply(await mock.getState());
    await settle();
  };

  it('a plugin binding that arrives with a state is armed once the plugin\'s value arrives', async () => {
    ui.setU('readout', '');
    const A = await import('./edit');
    const pending: Held[] = [];
    holdParams(mock, pending);
    await landBindings(A, [pluginBinding]);
    // nothing to arm yet: a hosted plugin's value lives in the plugin. The binding is inert
    // on the audio thread meanwhile — nothing has to race ahead of a controller move
    expect(pending).toHaveLength(1);
    expect(armSpy).not.toHaveBeenCalled();
    pending[0]?.([{ id: 7, value: 0.8 }]);
    await tick();
    expect(mock.midiCcAnchors()[9]).toBe(0.8);
  });


  it('a plugin instrument binding is armed from the instrument channel value', async () => {
    const A = await import('./edit');
    const pending: Held[] = [];
    const spy = holdParams(mock, pending);
    await landBindings(A, [{ id: 42, cc: 9, target: { kind: 'pluginInst' as const, chanId: 9100, paramId: 7 }, min: 0, max: 1, enabled: true }]);
    expect(spy).toHaveBeenCalledWith(9100);
    expect(armSpy).not.toHaveBeenCalled();
    pending[0]?.([{ id: 7, value: 0.35 }]);
    await tick();
    expect(mock.midiCcAnchors()[9]).toBe(0.35);
  });

  it('a project switch while a plugin anchor is being fetched drops the stale anchor', async () => {
    ui.setU('readout', '');
    const A = await import('./edit');
    const pending: Held[] = [];
    holdParams(mock, pending);
    await landBindings(A, [pluginBinding]);
    expect(pending).toHaveLength(1);
    // another project lands while that read is out — one holding the very same binding, so
    // only the project the value was read IN can tell the two anchors apart
    A.acceptReply(await mock.projectNew());
    await settle();
    await landBindings(A, [pluginBinding]);
    expect(pending).toHaveLength(2);
    pending[1]?.([{ id: 7, value: 0.8 }]); // the new project's value lands first
    await tick();
    expect(mock.midiCcAnchors()[9]).toBe(0.8);
    pending[0]?.([{ id: 7, value: 0.3 }]); // the old project's read resolves behind the switch
    await tick();
    expect(mock.midiCcAnchors()[9]).toBe(0.8);
  });


  it('another project holding the very same binding gets its own anchor (no empty state in between)', async () => {
    ui.setU('readout', '');
    const A = await import('./edit');
    const pending: Held[] = [];
    holdParams(mock, pending);
    await landBindings(A, [pluginBinding]);
    pending[0]?.([{ id: 7, value: 0.8 }]);
    await tick();
    expect(mock.midiCcAnchors()[9]).toBe(0.8);
    // the next project binds the same parameter on the same CC: nothing in between says the
    // binding is new, yet the switch made it inert — its anchor must be armed again
    await landBindings(A, [pluginBinding]);
    expect(pending).toHaveLength(2);
    pending[1]?.([{ id: 7, value: 0.3 }]);
    await tick();
    expect(mock.midiCcAnchors()[9]).toBe(0.3);
  });

  it('an unrelated edit from outside the UI leaves an unchanged plugin binding alone', async () => {
    ui.setU('readout', '');
    const A = await import('./edit');
    const pending: Held[] = [];
    holdParams(mock, pending);
    await landBindings(A, [pluginBinding]);
    expect(pending).toHaveLength(1);
    armSpy.mockClear();
    // the engine pushes a state for an edit that does not touch the bindings (a CLI edit, a
    // take that landed): its anchor is not re-fetched — a second read of the plugin could
    // replace the anchor of a binding that has not picked up yet, and reset its crossing
    const s = await mock.getState();
    A.onStateEvent({ ...s, revision: s.revision + 1, project: { ...s.project, bpm: 140 } });
    await settle();
    await fixedTick();
    expect(pending).toHaveLength(1);
    expect(armSpy).not.toHaveBeenCalled();
  });

  it('a project opened from outside the UI, holding the very same binding, gets its own anchor', async () => {
    ui.setU('readout', '');
    const A = await import('./edit');
    const pending: Held[] = [];
    holdParams(mock, pending);
    await landBindings(A, [pluginBinding]);
    pending[0]?.([{ id: 7, value: 0.8 }]);
    await tick();
    expect(mock.midiCcAnchors()[9]).toBe(0.8);
    // opened through the bridge or the CLI: the state just arrives, with the engine's
    // replacedAt moved — the switch made the identical binding inert, so it is armed again
    const s = await mock.getState();
    A.onStateEvent({ ...s, revision: s.revision + 1, replacedAt: (s.replacedAt ?? 0) + 1 });
    await settle();
    expect(pending).toHaveLength(2);
    pending[1]?.([{ id: 7, value: 0.3 }]);
    await tick();
    expect(mock.midiCcAnchors()[9]).toBe(0.3);
  });

  it('a binding re-learned while its plugin anchor is being fetched keeps the newer anchor', async () => {
    ui.setU('readout', '');
    const A = await import('./edit');
    const pending: Held[] = [];
    holdParams(mock, pending);
    await landBindings(A, [pluginBinding]);
    // meanwhile CC 9 is linked to a project parameter: that learn arms its own anchor
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    mock.sendMidiCc(9, 100);
    await tick();
    await tick();
    expect((store.S.project.ccMaps ?? []).map(m => m.cc)).toEqual([9]);
    // the landed project's fader position (not quite the sketch's 0.7937)
    const learned = mock.midiCcAnchors()[9];
    expect(learned).toBeCloseTo(0.7937, 4);
    pending[0]?.([{ id: 7, value: 0.3 }]); // the plugin's value arrives late
    await tick();
    expect(mock.midiCcAnchors()[9]).toBe(learned);
  });

  it('a plugin lookup still out when its binding is removed and restored by undo arms nothing', async () => {
    ui.setU('readout', '');
    const A = await import('./edit');
    const pending: Held[] = [];
    holdParams(mock, pending);
    await landBindings(A, [pluginBinding]);
    expect(pending).toHaveLength(1);
    // the binding is removed and brought back by undo while that read is still out: what
    // sits on the CC afterwards looks the same, but it is another incarnation with its own read
    learn.removeCcMap(pluginBinding.target, 'Reverb mix');
    await tick(); // the removal reached the backend: undo takes it back
    expect((await mock.getState()).project.ccMaps ?? []).toEqual([]);
    A.acceptReply(await mock.undo());
    await settle();
    expect((store.S.project.ccMaps ?? []).map(m => m.cc)).toEqual([9]);
    expect(pending).toHaveLength(2);
    pending[1]?.([{ id: 7, value: 0.8 }]); // the restored binding's read lands first
    await tick();
    expect(mock.midiCcAnchors()[9]).toBe(0.8);
    pending[0]?.([{ id: 7, value: 0.3 }]); // the read from before the removal resolves last
    await tick();
    expect(mock.midiCcAnchors()[9]).toBe(0.8);
  });

  it('a binding restored by undo is armed again', async () => {
    const A = await import('./edit');
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    mock.sendMidiCc(7, 100);
    await tick();
    await tick();
    learn.removeCcMap({ kind: 'insertVol', id: 1 }, 'Drums volume');
    await tick(); // the removal reached the backend: undo takes it back
    expect(store.S.project.ccMaps ?? []).toEqual([]);
    armSpy.mockClear();
    // undo lands the state from before the removal through the same door as a load: the
    // binding is back on the audio thread, inert until its anchor arrives again
    A.acceptReply(await mock.undo());
    await settle();
    expect((store.S.project.ccMaps ?? []).map(m => m.cc)).toEqual([7]);
    expect(armSpy.mock.calls.map((c: unknown[]) => c[0])).toEqual([7]);
    expect(armSpy.mock.calls[0]?.[1]).toBe(0.7937);
  });

  it('a state from outside the UI that brings a binding arms it (a CLI edit, the state the app boots with)', async () => {
    const A = await import('./edit');
    const s = await mock.getState();
    // the engine pushes a state (a CLI `setCcMaps`), or the app boots into a project
    const dto: Parameters<typeof A.onStateEvent>[0] = { ...s, revision: s.revision + 1, project: { ...s.project, ccMaps: [{ id: 91, cc: 11, target: { kind: 'insertVol', id: 1 }, min: 0, max: 1, enabled: true }] } };
    A.onStateEvent(dto);
    await settle();
    expect(armSpy.mock.calls.map((c: unknown[]) => c[0])).toEqual([11]);
    expect(armSpy.mock.calls[0]?.[1]).toBe(0.7937);
  });


  it('an anchor delayed behind a project switch arms nothing in the new project', async () => {
    ui.setU('readout', '');
    // the learn's op lands, and the anchor's call is still on its way when another project
    // opens (a projectOpen in flight on the same bridge)
    const realApply = mock.applyOps.bind(mock);
    let openOther!: () => void;
    vi.spyOn(mock, 'applyOps').mockImplementation(async (ops, opts) => {
      const r = await realApply(ops, opts);
      setTimeout(() => openOther(), 0);
      return r;
    });
    const realArm = mock.armMidiCc.bind(mock);
    vi.spyOn(mock, 'armMidiCc').mockImplementation(
      (cc, anchor, since) => new Promise<void>(resolve => { setTimeout(() => resolve(realArm(cc, anchor, since)), 0); }),
    );
    openOther = () => { void mock.projectNew().then(s => store.replaceState(s)); };
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    mock.sendMidiCc(7, 100);
    await tick();
    await tick();
    // the op landed in the project it was built for; the project on screen is another one
    expect((await mock.getState()).project.ccMaps ?? []).toEqual([]);
    expect(store.S.project.ccMaps ?? []).toEqual([]);
    expect(mock.midiCcAnchors()[7]).toBeUndefined();
  });

  it('cancels the armed learn when a CLI open arrives as a state event', async () => {
    const A = await import('./edit');
    A.install(await mock.getState());
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    const opened = await mock.projectOpen();
    if (opened.cancelled) throw new Error("project open cancelled");
    A.onStateEvent(opened.state);
    mock.sendMidiCc(7, 100);
    await tick();
    expect(learn.ccLearning()).toBeNull();
    expect((await mock.getState()).project.ccMaps ?? []).toEqual([]);
  });

  it('rejects a learn if the CLI has switched projects before the UI hears about it', async () => {
    const A = await import('./edit');
    A.install(await mock.getState());
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    await mock.projectOpen();
    mock.sendMidiCc(7, 100);
    await tick();
    expect((await mock.getState()).project.ccMaps ?? []).toEqual([]);
    expect(store.S.project.ccMaps ?? []).toEqual([]);
    expect(armSpy).not.toHaveBeenCalled();
  });

  it('the menu finds the map, and its remove item clears it', async () => {
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    mock.sendMidiCc(7, 100);
    await tick();
    expect(learn.ccMapOf({ kind: 'insertVol', id: 1 })?.cc).toBe(7);
    learn.removeCcMap({ kind: 'insertVol', id: 1 }, 'Drums volume');
    await settle();
    expect(store.S.project.ccMaps ?? []).toEqual([]);
    expect(learn.ccMapOf({ kind: 'insertVol', id: 1 })).toBeUndefined();
    // the backend forgets the removed binding's anchor (as the engine does), and undo
    // restoring the binding does not bring it back: the UI arms it afresh
    await tick();
    expect(armSpy).toHaveBeenCalledTimes(1);
    expect(mock.midiCcAnchors()[7]).toBeUndefined();
    await mock.undo();
    expect(mock.midiCcAnchors()[7]).toBeUndefined();
  });

  it('controller moves reach the UI only while a learn is armed', async () => {
    const { be } = await import('../api/backend');
    const heard: number[] = [];
    await be().on('midi-cc', (ev: { cc: number }) => { heard.push(ev.cc); });
    mock.sendMidiCc(21, 10);
    await tick();
    expect(heard).toEqual([]);
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    mock.sendMidiCc(22, 10);
    await tick();
    expect(heard).toEqual([22]);
    // the learn landed (the arm is gone): the app stops forwarding again
    expect(learn.ccLearning()).toBeNull();
    mock.sendMidiCc(23, 10);
    await tick();
    expect(heard).toEqual([22]);
    learn.armCcLearn({ kind: 'insertVol', id: 1 }, 'Drums volume');
    learn.cancelCcLearn();
    mock.sendMidiCc(24, 10);
    await tick();
    expect(heard).toEqual([22]);
  });

  it('an audio clip\'s gain and pan offer no Learn MIDI CC (the knob edits every clip of the sample)', async () => {
    const { paramMenu } = await import('./automation');
    const learnItem = () => (ui.U.menu?.items ?? []).some(i => 'label' in i && i.label === t('a.au.learnCc'));
    paramMenu(10, 10, { kind: 'insertVol', id: 1 }, null);
    expect(learnItem()).toBe(true);
    const clip = store.S.project.clips[0]?.id ?? 1;
    paramMenu(10, 10, { kind: 'clipGain', id: clip }, null);
    expect(learnItem()).toBe(false);
    paramMenu(10, 10, { kind: 'clipPan', id: clip }, null);
    expect(learnItem()).toBe(false);
  });

  it('a global learn lands on the app-level list, not the project', async () => {
    const setSpy = vi.spyOn(mock, 'setGlobalMidiMaps');
    learn.armCcLearn({ kind: 'insertVol', id: 0 }, 'Master volume', undefined, 'global');
    mock.sendMidiCc(20, 100);
    await tick();
    await until(() => expect(store.S.globalMaps.some(m => m.cc === 20)).toBe(true));
    expect(setSpy).toHaveBeenCalledTimes(1);
    const sent = setSpy.mock.calls[0][0];
    expect(sent.some(m => m.cc === 20 && m.target.kind === 'insertVol')).toBe(true);
    expect(store.S.globalMaps.some(m => m.cc === 20)).toBe(true);
    expect(store.S.project.ccMaps ?? []).toEqual([]);
    expect(armSpy).toHaveBeenCalledWith(20, expect.any(Number), expect.any(Number));
  });

  it('a global learn of a channel knob follows the selection and reads its anchor there', async () => {
    // the arm anchor comes from the selected channel's own position; with none, no anchor is
    // sent and the binding waits for the crossing instead
    learn.armCcLearn({ kind: 'selChanVol' }, 'Selected volume', undefined, 'global');
    mock.sendMidiCc(21, 90);
    await tick();
    await until(() => expect(store.S.globalMaps.some(m => m.cc === 21 && m.target.kind === 'selChanVol')).toBe(true));
    const setSpy = vi.spyOn(mock, 'setGlobalMidiMaps');
    learn.removeCcMapGlobal({ kind: 'selChanVol' }, 'Selected volume');
    await tick();
    await until(() => expect(store.S.globalMaps.some(m => m.cc === 21)).toBe(false));
    expect(setSpy).toHaveBeenCalled();
  });

  it('globalLearnTarget converts what can be global and refuses the rest', () => {
    expect(learn.globalLearnTarget({ kind: 'insertVol', id: 0 })).toEqual({ kind: 'insertVol', id: 0 });
    expect(learn.globalLearnTarget({ kind: 'insertEq', id: 0, param: 'lo' })).toEqual({ kind: 'insertEq', id: 0, param: 'lo' });
    expect(learn.globalLearnTarget({ kind: 'chanVol', id: 1021 })).toEqual({ kind: 'selChanVol' });
    expect(learn.globalLearnTarget({ kind: 'chanPan', id: 1021 })).toEqual({ kind: 'selChanPan' });
    expect(learn.globalLearnTarget({ kind: 'insertVol', id: 5 })).toBeNull();
    expect(learn.globalLearnTarget({ kind: 'fx', fxId: 9, param: 'x' })).toBeNull();
    expect(learn.globalLearnTarget({ kind: 'trackVol', id: 2 })).toBeNull();
  });

  it('the parameter menu offers the global link only where it is legal, and the global remove rides the list', async () => {
    const { paramMenu } = await import('./automation');
    // the master insert's volume: the global item is there
    paramMenu(10, 10, { kind: 'insertVol', id: 0 }, null);
    expect((ui.U.menu?.items ?? []).some(i => 'label' in i && i.label === t('a.au.learnCcGlobal'))).toBe(true);
    // another insert's volume: not
    paramMenu(10, 10, { kind: 'insertVol', id: 1 }, null);
    expect((ui.U.menu?.items ?? []).some(i => 'label' in i && i.label === t('a.au.learnCcGlobal'))).toBe(false);
    // a channel's pan: offered, and the conversion targets the selection
    paramMenu(10, 10, { kind: 'chanPan', id: 1021 }, null);
    expect((ui.U.menu?.items ?? []).some(i => 'label' in i && i.label === t('a.au.learnCcGlobal'))).toBe(true);
    ui.setU('menu', null);
    // a global link already on the master volume: the menu tags it app-wide and removes it
    learn.armCcLearn({ kind: 'insertVol', id: 0 }, 'Master volume', undefined, 'global');
    const setSpy = vi.spyOn(mock, 'setGlobalMidiMaps');
    mock.sendMidiCc(22, 100);
    // a global learn rides ccLearn's own queue, not the edit queue: wait for its outcome only.
    // On CI this case alone timed out here; say what state it was stuck in if it ever does again
    await until(() => expect(store.S.globalMaps.some(m => m.cc === 22)).toBe(true)).catch(async e => {
      const A = await import('./edit');
      const queueIdle = await Promise.race([A.settled().then(() => true), new Promise(r => setTimeout(() => r(false), 200))]);
      console.error('[ccLearn global learn stuck]', JSON.stringify({
        armed: learn.ccLearning(), listening: (mock as unknown as { ccLearnListen: boolean }).ccLearnListen,
        sent: setSpy.mock.calls.length, globals: store.S.globalMaps, queueIdle, readout: ui.U.readout,
      }));
      throw e;
    });
    paramMenu(10, 10, { kind: 'insertVol', id: 0 }, null);
    expect((ui.U.menu?.items ?? []).some(i => 'label' in i && i.label === t('a.au.ccTagGlobal', { cc: 22 }))).toBe(true);
    ui.setU('menu', null);
  }, 15000);

  it('the mock refuses a global batch whose target cannot be global', async () => {
    await expect(mock.setGlobalMidiMaps([{ id: 1, cc: 30, target: { kind: 'chanVol', id: 1 }, min: 0, max: 1, enabled: true }])).rejects.toThrow(/cannot be a global link/);
    expect(store.S.globalMaps).toEqual([]);
  });
});
