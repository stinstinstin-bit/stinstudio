import { defaultHomes, defaultSizes } from './dock';
import { describe, expect, it } from 'vitest';
import { freeInsert, freeInserts, isDefaultInsertName, planRoute, rangeSelect, restoreArrange, routeNewChannels, routeToFreeInsert, stripLabel, takeArrange, toggleSelect, type Arrange } from './mixer';
import { emptyProject } from './factory';
import type { Project } from '../api/types';

describe('stripLabel', () => {
  it('shows the Master by name, without a number', () => {
    expect(stripLabel('Master', 0)).toEqual({ num: '', name: 'Master', full: 'Master' });
  });
  it('shows a default "Insert N" as just its place', () => {
    expect(stripLabel('Insert 7', 7)).toEqual({ num: '7', name: '', full: '7 · Insert 7' });
    // after inserts were removed or moved the default name and the place can differ: the place wins, the tooltip too
    expect(stripLabel('Insert 9', 4)).toEqual({ num: '4', name: '', full: '4 · Insert 4' });
    expect(stripLabel('', 3)).toEqual({ num: '3', name: '', full: '3 · Insert 3' });
  });
  it('keeps a name the user gave, next to the number', () => {
    expect(stripLabel('Drums', 1)).toEqual({ num: '1', name: 'Drums', full: '1 · Drums' });
    expect(stripLabel('Insert vocals', 2)).toMatchObject({ num: '2', name: 'Insert vocals' });
  });
  it('knows the default names', () => {
    expect(isDefaultInsertName('Insert 12')).toBe(true);
    expect(isDefaultInsertName('insert 3')).toBe(true);
    expect(isDefaultInsertName('Insert')).toBe(false);
    expect(isDefaultInsertName('Bass')).toBe(false);
  });
});

describe('planRoute (Ctrl+L / Shift+Ctrl+L)', () => {
  const ins = [{ id: 0 }, { id: 10 }, { id: 11 }, { id: 12 }];
  const ch = (id: number, name: string) => ({ id, name });
  const ids = (start: number) => { let n = start; return () => n++; };

  it('routes every selected channel to the insert', () => {
    expect(planRoute([ch(1, 'Kick'), ch(2, 'Snare')], ins, 11, false, ids(100))).toEqual({ assign: [[1, 11], [2, 11]], create: [] });
  });
  it('can route to the Master', () => {
    expect(planRoute([ch(1, 'Kick')], ins, 0, false, ids(100))).toEqual({ assign: [[1, 0]], create: [] });
  });
  it('spreads over consecutive inserts', () => {
    expect(planRoute([ch(1, 'Kick'), ch(2, 'Snare')], ins, 10, true, ids(100))).toEqual({ assign: [[1, 10], [2, 11]], create: [] });
  });
  it('creates the missing inserts, named after their channel', () => {
    const p = planRoute([ch(1, 'Kick'), ch(2, 'Snare'), ch(3, 'Hat')], ins, 12, true, ids(100))!;
    expect(p.assign).toEqual([[1, 12], [2, 100], [3, 101]]);
    expect(p.create).toEqual([{ id: 100, name: 'Snare' }, { id: 101, name: 'Hat' }]);
  });
  it('does nothing without a selection, an insert, or when spreading from the Master', () => {
    expect(planRoute([], ins, 10, false, ids(100))).toBeNull();
    expect(planRoute([ch(1, 'Kick')], ins, 99, false, ids(100))).toBeNull();
    expect(planRoute([ch(1, 'Kick')], ins, 0, true, ids(100))).toBeNull();
  });
});

describe('channel multi-selection', () => {
  const order = [1, 2, 3, 4, 5];
  it('Shift+click selects the range from the anchor, either way', () => {
    expect(rangeSelect(order, 2, 4)).toEqual([2, 3, 4]);
    expect(rangeSelect(order, 4, 2)).toEqual([2, 3, 4]);
    expect(rangeSelect(order, 3, 3)).toEqual([3]);
  });
  it('without an anchor a range is the clicked channel', () => {
    expect(rangeSelect(order, null, 4)).toEqual([4]);
    expect(rangeSelect(order, 99, 4)).toEqual([4]);
    expect(rangeSelect(order, 2, 99)).toEqual([]);
  });
  it('Shift+Ctrl+click adds and removes one channel', () => {
    expect(toggleSelect([], 2, 4)).toEqual([2, 4]);
    expect(toggleSelect([2, 4], 2, 4)).toEqual([2]);
    expect(toggleSelect([2, 4], 2, 2)).toEqual([4]);
    expect(toggleSelect([], null, 4)).toEqual([4]);
  });
});

describe('Mix view snapshot of the arrange layout', () => {
  const arrange = (): Arrange => ({
    rackWin: { x: 10, y: 60, w: 700, h: 400, z: 3 }, rollWin: null,
    dock: { left: [], right: [], bottom: [[{ id: 'roll', share: 1 }], [{ id: 'mix', share: 1 }]] }, paneSize: defaultSizes(), dockHome: defaultHomes(),
    rollMax: false, rackFloat: { x: 10, y: 60, w: 700, h: 400 }, rollFloat: null, plugsHidden: false, mixMin: true, pickOpen: true, pickW: 240,
  });
  it('gives back exactly what was taken', () => {
    const u = arrange();
    const snap = takeArrange(u);
    expect(restoreArrange(snap)).toEqual(arrange());
  });
  it('is detached from the live state (moving a window later does not change it)', () => {
    const u = arrange();
    const snap = takeArrange(u);
    u.rackWin!.x = 500; u.paneSize.mix.h = 400; u.dock.bottom[0][0].share = 3; u.dock.bottom.shift();
    const back = restoreArrange(snap);
    expect(back.rackWin).toEqual({ x: 10, y: 60, w: 700, h: 400, z: 3 });
    expect(back).toMatchObject({ paneSize: { mix: { h: defaultSizes().mix.h } }, mixMin: true });
    // the dock layout is copied deep: strips and shares too
    expect(back.dock).toEqual(arrange().dock);
    // and the restore patch is a copy too: the snapshot can be restored again
    back.rackWin!.y = 0;
    expect(restoreArrange(snap).rackWin!.y).toBe(60);
  });
  it('holds only layout fields', () => {
    const snap = takeArrange({ ...arrange(), tool: 'paint', mixView: true } as Arrange);
    expect(Object.keys(snap).sort()).toEqual(Object.keys(arrange()).sort());
  });
});

describe('route to a free insert (FL)', () => {
  const proj = (): Project => {
    const p = emptyProject();
    // a fresh project: Kick, Clap, Hat, Snare on inserts 1-4; 5-8 free
    return p;
  };
  it('picks the first insert without effects that nothing plays into, and names and colours it', () => {
    const p = proj();
    const ins = p.inserts;
    expect(freeInsert(p)?.id).toBe(ins[5].id);
    // an effect, a track or a send into it makes an insert taken
    ins[5].fx.push({ id: 1, type: 'eq', params: {} } as never);
    p.tracks[0].insert = ins[6].id;
    ins[1].sends = [{ to: ins[7].id, gain: 1 }];
    expect(freeInsert(p)?.id).toBe(ins[8].id);
    const ch = p.channels![0];
    const r = routeToFreeInsert(p, 'Vox', '#ff8fc4', () => 999, id => [{ op: 'putChannel', channel: { ...ch, insert: id } }]);
    expect(r.created).toBe(false);
    expect(r.insert).toMatchObject({ id: ins[8].id, name: 'Vox', color: '#ff8fc4' });
    expect(r.ops).toHaveLength(2);
  });
  it('skips inserts the user muted, renamed, moved or automates', () => {
    const p = proj();
    const ins = p.inserts;
    ins[5].muted = true;
    ins[6].name = 'Vox bus';
    ins[7].vol = 0;
    p.automations = [{ id: 77, name: 'A', color: '#fff', target: { kind: 'insertVol', id: ins[8].id }, points: [] }];
    // 1-4 play the starter kit and 5-8 are the user's now: none is free, so a new insert is made
    expect(freeInsert(p)).toBeNull();
    ins[5].muted = false;
    expect(freeInsert(p)?.id).toBe(ins[5].id);
  });
  it('skips an insert an effect listens to as its sidechain key', () => {
    const p = proj(), ins = p.inserts;
    // a compressor on the Kick insert listens to insert 8: routing a channel there would feed
    // the detector (the engine walks fx keys like sends in its routing checks)
    ins[1].fx.push({ id: 700, type: 'comp', bypass: false, params: {}, key: ins[8].id } as never);
    expect(freeInserts(p).map(m => m.id)).toEqual([ins[5].id, ins[6].id, ins[7].id]);
    // the key gone: 8 is free again
    delete ins[1].fx[0].key;
    expect(freeInserts(p).map(m => m.id)).toEqual([ins[5].id, ins[6].id, ins[7].id, ins[8].id]);
  });
  it('skips an insert with its own EQ set, or with EQ automation', () => {
    const p = proj(), ins = p.inserts;
    ins[5].eq = { hp: 120 };
    p.automations = [{ id: 78, name: 'A', color: '#fff', target: { kind: 'insertEq', id: ins[6].id, param: 'lp' }, points: [] }];
    expect(freeInserts(p).map(m => m.id)).toEqual([ins[7].id, ins[8].id]);
    // an EQ object holding only the defaults is a pristine insert
    ins[5].eq = { hp: 20 };
    expect(freeInserts(p).map(m => m.id)).toEqual([ins[5].id, ins[7].id, ins[8].id]);
  });
  it('makes a new insert when every one is in use', () => {
    const p = proj();
    for (const m of p.inserts.slice(1)) m.fx.push({ id: m.id + 500, type: 'eq', params: {} } as never);
    expect(freeInsert(p)).toBeNull();
    const r = routeToFreeInsert(p, 'Bass', '#ffc2de', () => 4242, () => []);
    expect(r.created).toBe(true);
    expect(r.insert).toMatchObject({ id: 4242, name: 'Bass', color: '#ffc2de', fx: [] });
  });
});

describe('routeNewChannels (the routing setting)', () => {
  // a fresh project: Kick, Clap, Hat, Snare on inserts 1-4; 5-8 free
  const proj = (): Project => emptyProject();
  it('gives each channel the next free insert, named and coloured after it', () => {
    const p = proj(), ins = p.inserts;
    const r = routeNewChannels(p, [{ name: 'Kick 2', color: '#111111' }, { name: 'Vox', color: '#ff8fc4' }], () => 900);
    expect(r.ids).toEqual([ins[5].id, ins[6].id]);
    expect(r.inserts[0]).toMatchObject({ id: ins[5].id, name: 'Kick 2', color: '#111111' });
    expect(r.inserts[1]).toMatchObject({ id: ins[6].id, name: 'Vox', color: '#ff8fc4' });
  });
  it('never shares an insert inside one batch, and makes new ones after the last when out', () => {
    const p = proj(), ins = p.inserts;
    let next = 900;
    const r = routeNewChannels(p, Array.from({ length: 6 }, (_, i) => ({ name: 'S' + i, color: '#ffc2de' })), () => ++next);
    expect(r.ids.slice(0, 4)).toEqual([ins[5].id, ins[6].id, ins[7].id, ins[8].id]);
    expect(r.ids.slice(4)).toEqual([901, 902]);
    expect(new Set(r.ids).size).toBe(6);
    expect(r.inserts[4]).toMatchObject({ id: 901, name: 'S4', fx: [] });
  });
  it('leaves the user\'s inserts alone and never takes the Master', () => {
    const p = proj(), ins = p.inserts;
    ins[5].name = 'Vox bus';
    const r = routeNewChannels(p, [{ name: 'Kick 2', color: '#111111' }], () => 900);
    expect(r.ids).toEqual([ins[6].id]);
    expect(r.ids.every(id => id !== 0)).toBe(true);
  });
  it('routes nothing when there is nothing to add', () => {
    const p = proj();
    expect(routeNewChannels(p, [], () => 900)).toEqual({ inserts: [], ids: [] });
  });
});
