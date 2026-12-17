import { describe, expect, it } from 'vitest';
import type { Clip, Project, Track } from '../api/types';
import { applyAll } from './applyOps';
import { insertTrackOps, newClip } from './clipOps';
import {
  blocks, FOLDED_H, foldedLanes, groupHeads, groupSpan, laneHeights, leads, normalizeGroups, planStep, planTrackMove,
  promoteAfterRemoval, reorderTrackOps, setFolded, toggleGroupAbove,
} from './trackGroups';

const tr = (id: number, name: string, extra: Partial<Track> = {}): Track =>
  ({ id, name, color: '#888', muted: false, solo: false, arm: false, vol: 0.8, h: 56, insert: 0, ...extra });
/** "A", "B>", ... : a `>` marks a sub-track, a `*` a folded group's first track. */
const lanes = (spec: string): Track[] => spec.split(' ').map((s, i) => tr(i + 1, s.replace(/[>*]/g, ''), { grouped: s.includes('>') || undefined, collapsed: s.includes('*') || undefined }));
const names = (ts: readonly Track[], order: number[], grouped: boolean[]) => order.map((k, i) => (grouped[i] ? '>' : '') + ts[k].name).join(' ');

describe('track groups: structure', () => {
  const ts = lanes('A B* C> D> E F> G');
  it('finds groups, heads and blocks', () => {
    expect([...groupHeads(ts)]).toEqual([0, 1, 1, 1, 4, 4, 6]);
    expect(groupSpan(ts, 3)).toEqual([1, 3]);
    expect(groupSpan(ts, 0)).toEqual([0, 0]);
    expect(blocks(ts)).toEqual([[0, 0], [1, 3], [4, 5], [6, 6]]);
    expect(leads(ts, 1)).toBe(true);
    expect(leads(ts, 0)).toBe(false);
    expect(leads(ts, 2)).toBe(false);
  });
  it('draws a folded group\'s sub-tracks as strips and keeps every lane in place', () => {
    expect(foldedLanes(ts)).toEqual([false, false, true, true, false, false, false]);
    expect(laneHeights(ts)).toEqual([56, 56, FOLDED_H, FOLDED_H, 56, 56, 56]);
  });
  it('never treats the first track as a sub-track', () => {
    const odd = lanes('A> B>');
    expect(groupSpan(odd, 1)).toEqual([0, 1]);
    expect(leads(odd, 0)).toBe(true);
  });
});

describe('track groups: moving lanes keeps every group one block', () => {
  const ts = lanes('A B C> D> E F> G');
  const move = (from: number, gap: number) => { const p = planTrackMove(ts, from, gap); return p && names(ts, p.order, p.grouped); };
  it('a group\'s first track takes its sub-tracks along', () => {
    expect(move(1, 7)).toBe('A E >F G B >C >D');
    expect(move(4, 0)).toBe('E >F A B >C >D G');
  });
  it('a group dropped inside another goes past it', () => {
    // dragged down into E's group: lands below it; dragged up into B's group: lands above it
    expect(move(1, 5)).toBe('A E >F B >C >D G');
    expect(move(4, 3)).toBe('A E >F B >C >D G');
  });
  it('a lone track dropped inside a group joins it; a sub-track dropped outside stands alone', () => {
    expect(move(6, 3)).toBe('A B >C >G >D E >F');
    expect(move(2, 7)).toBe('A B >D E >F G C');
    expect(move(2, 0)).toBe('C A B >D E >F G');
  });
  it('a sub-track dropped at the end of a group stays in it', () => {
    expect(move(2, 4)).toBe('A B >D >C E >F G');
    expect(move(5, 4)).toBe('A B >C >D >F E G');
  });
  it('nothing changes when dropped where it is', () => {
    expect(planTrackMove(ts, 1, 1)).toBeNull();
    expect(planTrackMove(ts, 1, 4)).toBeNull();
    expect(planTrackMove(ts, 6, 7)).toBeNull();
  });
  it('steps by blocks (Move up / down)', () => {
    const step = (i: number, d: -1 | 1) => { const p = planStep(ts, i, d); return p && names(ts, p.order, p.grouped); };
    expect(step(0, 1)).toBe('B >C >D A E >F G');
    expect(step(1, -1)).toBe('B >C >D A E >F G');
    expect(step(6, -1)).toBe('A B >C >D G E >F');
    expect(step(2, 1)).toBe('A B >D >C E >F G');
    expect(step(2, -1)).toBeNull(); // a sub-track stays inside its group
    expect(step(3, 1)).toBeNull();
    expect(step(0, -1)).toBeNull();
    expect(step(6, 1)).toBeNull();
  });
});

describe('track groups: ops', () => {
  const project = (ts: Track[], clips: Clip[] = []): Project => ({
    version: 2, bpm: 120, tracks: ts, inserts: [{ id: 0, name: 'Master', color: '#fff', vol: 0.8, pan: 0, muted: false, solo: false, fx: [] }],
    patterns: [{ id: 50, name: 'P', color: '#888', len: 4, notes: [] }], sources: [], clips, loop: null, automations: [], nextId: 100,
  } as unknown as Project);
  it('reorders lanes with their clips and membership in one batch the engine port accepts', () => {
    const p = project(lanes('A B C> D'), [newClip(60, 1, 0, 4, 'pat', 50), newClip(61, 2, 4, 4, 'pat', 50)]);
    const plan = planTrackMove(p.tracks, 1, 4)!;
    const next = applyAll(p, reorderTrackOps(p, plan.order, plan.grouped));
    expect(next.tracks.map(t => (t.grouped ? '>' : '') + t.name).join(' ')).toBe('A D B >C');
    // ids stay with their slots; clips follow their lanes
    expect(next.tracks.map(t => t.id)).toEqual([1, 2, 3, 4]);
    expect(next.clips.find(c => c.id === 60)!.track).toBe(2);
    expect(next.clips.find(c => c.id === 61)!.track).toBe(3);
  });
  it('Session columns follow their lanes, two columns swapping in one batch', () => {
    const p = project(lanes('A B C'));
    p.stin = { format: 1, session: { scenes: [{ id: 70, name: 'S', color: '#888' }], slots: [
      { scene: 70, clip: newClip(80, 0, 0, 4, 'pat', 50) }, { scene: 70, clip: newClip(81, 1, 0, 4, 'pat', 50) },
    ] } };
    const next = applyAll(p, reorderTrackOps(p, [1, 0, 2], [false, false, false]));
    expect(next.stin!.session!.slots!.map(s => [s.clip.id, s.clip.track])).toEqual([[80, 1], [81, 0]]);
    const moved = applyAll(p, insertTrackOps(p, 1, 99));
    expect(moved.stin!.session!.slots!.map(s => [s.clip.id, s.clip.track])).toEqual([[80, 0], [81, 2]]);
  });
  it('Group with above track toggles membership; leaving takes the sub-tracks below along', () => {
    const ts = lanes('A B C> D>');
    expect(toggleGroupAbove(ts, 1).map(t => [t.name, t.grouped])).toEqual([['B', true]]);
    expect(toggleGroupAbove(ts, 2).map(t => [t.name, t.grouped])).toEqual([['C', false]]);
    expect(toggleGroupAbove(ts, 0)).toEqual([]);
    const p = applyAll(project(ts), toggleGroupAbove(ts, 2).map(track => ({ op: 'putTrack', track })));
    expect(p.tracks.map(t => (t.grouped ? '>' : '') + t.name).join(' ')).toBe('A B C >D');
  });
  it('folds only a group\'s first track', () => {
    const ts = lanes('A B> C');
    expect(setFolded(ts, 0, true).map(t => t.collapsed)).toEqual([true]);
    expect(setFolded(ts, 1, true)).toEqual([]);
    expect(setFolded(ts, 2, true)).toEqual([]);
  });
  it('normalizes like the engine, without mutating the input', () => {
    const ts = lanes('A>* B C*');
    const clips = [{ ...newClip(60, 0, 0, 4, 'pat', 50), group: 7 }, { ...newClip(61, 0, 4, 4, 'pat', 50), group: 8 }, { ...newClip(62, 1, 4, 4, 'pat', 50), group: 8 }];
    const p = { tracks: ts, clips };
    normalizeGroups(p);
    expect(p.clips[0].group).toBeUndefined();
    expect(p.clips[1].group).toBe(8);
    expect(clips[0].group).toBe(7);
    expect(p.tracks.map(t => [!!t.grouped, !!t.collapsed])).toEqual([[false, false], [false, false], [false, false]]);
    expect(ts[0].grouped).toBe(true);
  });
  it('hands a removed group\'s lead to its first sub-track', () => {
    const ts = lanes('A* B> C> D');
    const [gone] = ts.splice(0, 1);
    promoteAfterRemoval(ts, 0, gone);
    expect(ts.map(t => [t.name, !!t.grouped, !!t.collapsed])).toEqual([['B', false, true], ['C', true, false], ['D', false, false]]);
  });
});
