import { describe, expect, it } from 'vitest';
import type { Clip, Project } from '../api/types';
import { applyAll } from './applyOps';
import { newClip, sliceClip } from './clipOps';
import { emptyProject } from './factory';
import { asInstrumentTrack, growClipPattern, isClipPattern, listedPatterns, newNoteClipOps, ownCopies, ownPieces, wholeBars } from './instrumentTracks';

// a song whose first track plays its first channel (what a drop from the Plugins tab makes)
function song(): Project {
  const p = emptyProject();
  const ch = p.channels![0];
  return applyAll(p, [{ op: 'putTrack', track: asInstrumentTrack(p.tracks[0], ch, p.tracks[0].insert || 1) }]);
}
let next = 9000;
const id = () => ++next;

describe('instrument tracks (Ableton style, no patterns)', () => {
  it('a track takes the instrument, its name and colour', () => {
    const p = song();
    expect(p.tracks[0].instrument).toBe(p.channels![0].id);
    expect(p.tracks[0].name).toBe(p.channels![0].name);
  });

  it('a new note clip has notes of its own that no pattern list shows', () => {
    let p = song();
    const before = listedPatterns(p).length;
    const { ops, clip } = newNoteClipOps(p, 0, 8, 4, 4, { pattern: id(), clip: id() });
    p = applyAll(p, ops);
    expect(p.clips.find(c => c.id === clip.id)?.track).toBe(0);
    expect(isClipPattern(p, clip.ref)).toBe(true);
    expect(listedPatterns(p).length).toBe(before);
    expect(p.patterns.find(x => x.id === clip.ref)?.len).toBe(4);
  });

  it('a clip dragged longer grows its notes to whole bars instead of stopping', () => {
    let p = song();
    const { ops, clip } = newNoteClipOps(p, 0, 0, 4, 4, { pattern: id(), clip: id() });
    p = applyAll(p, ops);
    const longer: Clip = { ...clip, len: 9 };
    const grow = growClipPattern(p, longer);
    expect(grow).not.toBeNull();
    p = applyAll(p, [grow!, { op: 'putClips', clips: [longer] }]);
    expect(p.patterns.find(x => x.id === clip.ref)?.len).toBe(12);
    expect(growClipPattern(p, { ...longer, len: 10 })).toBeNull();
  });

  it('an ordinary pattern clip never grows its pattern', () => {
    const p = song();
    const pat = p.patterns[0];
    if (!pat) return;
    expect(growClipPattern(p, { id: 1, track: 0, start: 0, len: 999, offset: 0, kind: 'pat', ref: pat.id, muted: false, gain: 0, fadeIn: 0, fadeOut: 0, pan: 0, norm: false, rev: false })).toBeNull();
  });

  it('a copied clip gets a copy of its notes, not a link to the same ones', () => {
    let p = song();
    const { ops, clip } = newNoteClipOps(p, 0, 0, 4, 4, { pattern: id(), clip: id() });
    p = applyAll(p, ops);
    const { clips, before } = ownCopies(p, [{ ...clip, id: id(), start: 4 }], id);
    expect(clips[0].ref).not.toBe(clip.ref);
    p = applyAll(p, [...before, { op: 'putClips', clips }]);
    expect(isClipPattern(p, clips[0].ref)).toBe(true);
    expect(p.patterns.some(x => x.id === clips[0].ref)).toBe(true);
  });

  it('a copy of an ordinary pattern clip is separate too, and the pattern list does not grow', () => {
    let p = song();
    const clip = newClip(id(), 0, 0, 4, 'pat', p.patterns[0].id), listed = listedPatterns(p).length;
    p = applyAll(p, [{ op: 'putClips', clips: [clip] }]);
    const { clips, before } = ownCopies(p, [{ ...clip, id: id(), start: 4 }, { ...clip, id: id(), start: 8 }], id);
    p = applyAll(p, [...before, { op: 'putClips', clips }]);
    expect(new Set([clip.ref, clips[0].ref, clips[1].ref]).size).toBe(3);
    expect(listedPatterns(p)).toHaveLength(listed);
    // a change to the copy leaves the first and the other copy alone
    const first = structuredClone(p.patterns.find(x => x.id === clip.ref)!.notes);
    p = applyAll(p, [{ op: 'putPattern', pattern: { ...p.patterns.find(x => x.id === clips[0].ref)!, notes: [] } }]);
    expect(p.patterns.find(x => x.id === clip.ref)!.notes).toEqual(first);
    expect(p.patterns.find(x => x.id === clips[1].ref)!.notes).toEqual(first);
  });

  it('a split clip: the left piece keeps its notes, the right one gets its own', () => {
    let p = song();
    const clip = newClip(id(), 0, 0, 8, 'pat', p.patterns[0].id);
    p = applyAll(p, [{ op: 'putClips', clips: [clip] }]);
    const { clips, before } = ownPieces(p, sliceClip(clip, 4, id())!, id);
    p = applyAll(p, [...before, { op: 'putClips', clips }]);
    expect(clips[0]).toMatchObject({ id: clip.id, ref: clip.ref, len: 4 });
    expect(clips[1]).toMatchObject({ start: 4, offset: 4, len: 4 });
    expect(clips[1].ref).not.toBe(clip.ref);
    expect(isClipPattern(p, clips[1].ref)).toBe(true);
  });

  it('removing the instrument leaves an ordinary track; removing a clip pattern unmarks it', () => {
    let p = song();
    const { ops, clip } = newNoteClipOps(p, 0, 0, 4, 4, { pattern: id(), clip: id() });
    p = applyAll(p, ops);
    p = applyAll(p, [{ op: 'removePattern', id: clip.ref }]);
    expect(p.stin?.clipPatterns ?? []).not.toContain(clip.ref);
    p = applyAll(p, [{ op: 'removeChannel', id: p.tracks[0].instrument! }]);
    expect(p.tracks[0].instrument).toBeUndefined();
  });

  it('whole bars round up and never fall under one bar', () => {
    expect(wholeBars(0.5, 4)).toBe(4);
    expect(wholeBars(4, 4)).toBe(4);
    expect(wholeBars(4.1, 4)).toBe(8);
  });
});
