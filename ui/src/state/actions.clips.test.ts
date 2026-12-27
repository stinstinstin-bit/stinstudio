import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MockBackend } from '../api/mock';
import { syncEngine } from '../test/engine';

// Playlist clip edits: copy → paste chains (the next paste follows the last), duplicates that
// do not fit say so, slicing with the selection splits every selected clip crossing the point,
// and deleting selection members cleans the selection.
vi.mock('../ui/Confirm', () => ({ confirmUnsaved: async () => 'discard', confirmRecover: async () => 'later' }));
const noop = () => {};
beforeAll(() => {
  const doc = { addEventListener: noop, removeEventListener: noop };
  vi.stubGlobal('window', { addEventListener: noop, removeEventListener: noop, innerWidth: 1600, innerHeight: 900, setTimeout, document: doc });
  vi.stubGlobal('document', doc);
  vi.stubGlobal('requestAnimationFrame', (cb: () => void) => setTimeout(cb, 0));
});

let mock: MockBackend;
let store: typeof import('./store');
let ui: typeof import('./ui');
let edit: typeof import('./edit');
let A: typeof import('./actions');
const sync = () => syncEngine(mock, store, edit);

const trackClips = (t: number) => store.S.project.clips.filter(c => c.track === t);

beforeEach(async () => {
  vi.resetModules();
  vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {}, removeItem: () => {} });
  const backend = await import('../api/backend');
  mock = (await backend.getBackend()) as MockBackend;
  edit = await import('./edit');
  store = await import('./store');
  ui = await import('./ui');
  A = await import('./actions');
  await mock.on('state', edit.onStateEvent);
  await mock.projectOpen();
  await sync();
});
afterEach(() => {
  mock.dispose(); // the backend's interval outlives resetModules otherwise
});

describe('copy and paste chains', () => {
  it('the first paste lands after the copied block, the second after the first paste', async () => {
    const src = store.S.project.clips.find(c => c.track === 0)!; // 0..16
    ui.setU('sel', [src.id]);
    const before = new Set(trackClips(0).map(c => c.id)); // the track already holds another clip

    A.copy();
    expect(ui.U.readout).toContain('1');
    A.paste();
    await sync();
    const first = store.S.project.clips.find(c => c.id === ui.U.sel[0])!; // paste selects what it put
    expect(before.has(first.id), 'the pasted clip is a new one, not the other clip the track already had').toBe(false);
    expect(first.start).toBe(16); // right after the copied block
    expect(first.len).toBe(src.len);

    A.paste();
    await sync();
    const second = store.S.project.clips.find(c => c.id === ui.U.sel[0])!;
    expect(second.start, 'the chain grows: the second paste follows the first').toBe(32);
    expect(second.track).toBe(0);
  });

  it('a paste at an explicit beat and track goes exactly there', async () => {
    const src = store.S.project.clips.find(c => c.track === 0)!;
    ui.setU('sel', [src.id]);
    A.copy();

    A.paste({ beat: 100, track: 5 });
    await sync();

    const pasted = trackClips(5);
    expect(pasted.length).toBe(1);
    expect(pasted[0]).toMatchObject({ start: 100, len: src.len });
    // the copy plays the same notes from a pattern of its own: changing one leaves the other
    const notes = (ref: number) => store.S.project.patterns.find(p => p.id === ref)!.notes;
    expect(pasted[0].ref).not.toBe(src.ref);
    expect(notes(pasted[0].ref)).toEqual(notes(src.ref));
    expect(store.S.project.stin?.clipPatterns).toContain(pasted[0].ref);
  });
});

describe('duplicate', () => {
  it('a copy that would run past the song end says so and commits nothing', async () => {
    const clipOps = await import('../lib/clipOps');
    const pt = store.S.project.patterns[0].id;
    await mock.applyOps([{ op: 'putClips', clips: [clipOps.newClip(900, 4, clipOps.TOTAL - 8, 8, 'pat', pt)] }]);
    await sync();
    const before = store.S.project.clips.length;
    ui.setU('sel', [900]);

    A.duplicate();
    await sync();

    expect(store.S.project.clips.length).toBe(before);
    expect(ui.U.readout).toBe('No room for a duplicate');
  });
});

describe('sliceAt', () => {
  it('with the selection, every selected clip crossing the point is split in one undo step', async () => {
    const two = trackClips(0); // 0..16 and 16..32 on one track
    expect(two.length).toBe(2);
    ui.setU('sel', two.map(c => c.id));

    A.sliceAt(two[0].id, 20, true); // only the second clip crosses beat 20
    await sync();

    const parts = trackClips(0);
    expect(parts.length, 'the crossing clip became two, the other stayed whole').toBe(3);
    expect(parts.find(c => c.start === 16)!.len).toBe(4);
    expect(parts.find(c => c.start === 20)!.len).toBe(12);
    expect(parts.find(c => c.id === two[0].id)!.len, 'the clicked clip was left alone (it ends at 16)').toBe(16);
    expect(ui.U.readout).toContain('Cut at');
  });

  it('a slice where nothing crosses commits nothing', async () => {
    const src = trackClips(0)[0];
    ui.setU('sel', [src.id]);
    const before = store.S.project.clips.length;
    A.sliceAt(src.id, src.start + src.len + 1, true);
    await sync();
    expect(store.S.project.clips.length).toBe(before);
  });
});

describe('selection cleanup', () => {
  it('deleting selected clips removes them from the selection too', async () => {
    const [a, b] = store.S.project.clips;
    ui.setU('sel', [a.id, b.id]);

    A.delIds([a.id]);
    await sync();

    expect(store.S.project.clips.some(c => c.id === a.id)).toBe(false);
    expect(ui.U.sel).toEqual([b.id]);
  });

  it('deleting nothing at all commits nothing', async () => {
    const before = store.S.project.clips.length;
    A.delIds([]);
    await sync();
    expect(store.S.project.clips.length).toBe(before);
  });
});

describe('deleteAutoPoints', () => {
  /** A two-point envelope on the sketch, with its clip selected in the automation editor. */
  async function envelope(): Promise<{ autoId: number; clipId: number }> {
    const lib = await import('../lib/automation');
    const ch = store.S.project.channels![0].id;
    const r = lib.createAutomationOps(store.S.project, null, { kind: 'chanVol', id: ch }, 'Test', '#e0a44a', 0, 8, () => 500);
    await mock.applyOps(r.ops);
    await sync();
    return { autoId: r.autoId, clipId: r.clipId };
  }

  it('refuses to delete every point of an envelope and says so', async () => {
    const { autoId, clipId } = await envelope();
    const before = store.plain(store.S.project.automations!.find(a => a.id === autoId)!);
    ui.setU('autoSel', { clip: clipId, idx: [0, 1] });

    A.deleteAutoPoints();
    await sync();

    expect(ui.U.readout).toBe('An automation needs at least one point');
    expect(store.plain(store.S.project.automations!.find(a => a.id === autoId)!)).toEqual(before);
  });

  it('deleting several of several leaves the rest and counts them in the readout', async () => {
    const lib = await import('../lib/automation');
    const { autoId, clipId } = await envelope();
    // a third point, so deleting two keeps one besides the envelope's own ends
    const a = store.S.project.automations!.find(x => x.id === autoId)!;
    const pts = [...store.plain(a).points, { t: 4, v: 0.5 }].sort((x, y) => x.t - y.t);
    await mock.applyOps([{ op: 'putAutomation', automation: { ...store.plain(a), points: pts } }]);
    await sync();
    ui.setU('autoSel', { clip: clipId, idx: [1, 2] });

    A.deleteAutoPoints();
    await sync();

    const after = store.S.project.automations!.find(x => x.id === autoId)!.points;
    expect(after.length).toBe(pts.length - 2);
    expect(ui.U.readout).toContain('2');
    expect(ui.U.autoSel, 'the editor cleared its selection').toBeNull();
    void lib;
  });
});

it('Make unique isolates later note edits and restores the original link on undo', async () => {
  const clip = store.S.project.clips.find(c => c.kind === 'pat')!;
  const ref = clip.ref, id = clip.id;
  const original = store.plain(store.S.project.patterns.find(p => p.id === ref)!);
  A.makeUnique(clip);
  await sync();
  const copy = store.S.project.clips.find(c => c.id === id)!.ref;
  expect(copy).not.toBe(ref);
  const pattern = store.plain(store.S.project.patterns.find(p => p.id === copy)!);
  expect(pattern.notes).toEqual(original.notes);
  expect(pattern.notes.length).toBeGreaterThan(0);
  await edit.commit([{ op: 'putPattern', pattern: { ...pattern, notes: [] } }], 'Clear copy');
  await sync();
  expect(store.S.project.patterns.find(p => p.id === ref)!.notes).toEqual(original.notes);
  await mock.undo();
  await mock.undo();
  await sync();
  expect(store.S.project.clips.find(c => c.id === id)!.ref).toBe(ref);
  expect(store.S.project.patterns.some(p => p.id === copy)).toBe(false);
});

it('Merge pattern clips replaces the selected pattern clips with one clip in one undo step', async () => {
  const pats = store.S.project.clips.filter(c => c.kind === 'pat' && store.S.project.patterns.find(p => p.id === c.ref)?.notes.length);
  expect(pats.length).toBeGreaterThanOrEqual(2);
  const [a, b] = pats;
  const clipsBefore = store.plain(store.S.project.clips);
  const patsBefore = store.S.project.patterns.length;

  ui.setU('sel', [a.id]);
  A.mergePatternClips();
  await sync();
  expect(store.S.project.clips).toEqual(clipsBefore); // one clip: nothing to merge, said so
  expect(ui.U.readout).toMatch(/two or more/);

  ui.setU('sel', [a.id, b.id]);
  expect(A.selPatClipCount()).toBe(2);
  A.mergePatternClips();
  await sync();
  const merged = store.S.project.clips.find(c => c.id === ui.U.sel[0])!;
  expect(merged.kind).toBe('pat');
  expect(merged.start).toBe(Math.min(a.start, b.start));
  expect(merged.track).toBe(Math.min(a.track, b.track));
  expect(store.S.project.clips.some(c => c.id === a.id || c.id === b.id)).toBe(false);
  expect(store.S.project.patterns).toHaveLength(patsBefore + 1);
  expect(store.S.project.patterns.find(p => p.id === merged.ref)!.notes.length).toBeGreaterThan(0);
  expect(ui.U.cur).toMatchObject({ kind: 'pat', ref: merged.ref });

  await mock.undo();
  await sync();
  expect(store.plain(store.S.project.clips)).toEqual(clipsBefore);
  expect(store.S.project.patterns).toHaveLength(patsBefore);
});
