import { describe, expect, it } from 'vitest';
import type { Channel, Project } from '../api/types';
import { emptyProject } from '../api/mockData';
import { sketchHarmony } from './chords';
import { projectKeyFromNotes } from './projectKey';

// The same songs as crates/engine/src/project_key_tests.rs: the preview decides like the engine.
const A_MINOR = [[57, 60, 64, 69], [50, 57, 62, 65], [52, 59, 64, 68], [57, 60, 64, 72]];
const C_MAJOR = [[48, 60, 64, 67], [53, 60, 65, 69], [55, 59, 62, 67], [48, 60, 64, 72]];
const D_MINOR = [[50, 62, 65, 69], [55, 62, 67, 70], [57, 61, 64, 69], [50, 62, 65, 74]];

function song(): Project {
  const p = structuredClone(emptyProject()) as Project;
  p.clips = []; p.patterns = []; p.key = null;
  p.channels = [{ id: 5001, name: 'Lead', color: '#c4a9ee', kind: 'synth', synth: {}, vol: 0.79, pan: 0, mute: false, solo: false, insert: null, root: 60 } as unknown as Channel];
  return p;
}
function chords(p: Project, id: number, cs: number[][]) {
  p.patterns.push({ id, name: 'Chords', color: '#e0a3da', len: cs.length * 4, minLen: 4, swing: 0, notes: cs.flatMap((c, i) => c.map(k => ({ ch: 5001, step: i * 16, len: 16, p: k }))) } as unknown as Project['patterns'][number]);
}
function place(p: Project, id: number, ref: number, start: number) {
  p.clips.push({ id, track: 0, start, len: 16, offset: 0, kind: 'pat', ref, muted: false, gain: 0, fadeIn: 0, fadeOut: 0, pan: 0, norm: false, rev: false });
}

describe('project key from notes (mock of engine project_key)', () => {
  it('offers the key of the chords when none is set', () => {
    const p = song(); chords(p, 1, A_MINOR); place(p, 10, 1, 0);
    expect(projectKeyFromNotes(p)).toMatchObject({ suggestion: { root: 9, minor: true }, current: null, notes: 16 });
  });
  it('leaves a fitting key alone, and suggests when the song moves to another', () => {
    const p = song(); chords(p, 1, C_MAJOR); place(p, 10, 1, 0); p.key = 0; p.scale = 1;
    expect(projectKeyFromNotes(p).suggestion).toBeNull();
    chords(p, 2, D_MINOR); for (const [i, at] of [16, 32, 48].entries()) place(p, 20 + i, 2, at);
    expect(projectKeyFromNotes(p)).toMatchObject({ suggestion: { root: 2, minor: true }, current: { root: 0, minor: false } });
  });
  it('too few notes say nothing', () => {
    const p = song(); chords(p, 1, [[57, 60, 64]]); place(p, 10, 1, 0);
    expect(projectKeyFromNotes(p).suggestion).toBeNull();
  });
});

describe('review: what playback does not hear does not count', () => {
  it('muted clips do not bring the Rack back; muted notes and soloed-out channels do not count', () => {
    const p = song(); chords(p, 1, A_MINOR); place(p, 10, 1, 0);
    p.clips[0].muted = true;
    expect(projectKeyFromNotes(p).notes).toBe(0);
    p.clips[0].muted = false;
    for (const n of p.patterns[0].notes) n.muted = true;
    expect(projectKeyFromNotes(p).notes).toBe(0);
    for (const n of p.patterns[0].notes) n.muted = false;
    p.channels!.push({ ...p.channels![0], id: 5003, name: 'Bass' });
    p.channels![1].solo = true;
    expect(projectKeyFromNotes(p).notes).toBe(0);
  });
  it('a trimmed clip counts only its own section', () => {
    const p = song(); chords(p, 1, [...C_MAJOR, ...D_MINOR]); p.key = 0; p.scale = 1;
    place(p, 10, 1, 0);
    expect(projectKeyFromNotes(p)).toMatchObject({ notes: 16, suggestion: null });
    p.clips[0].offset = 16;
    expect(projectKeyFromNotes(p).suggestion).toEqual({ root: 2, minor: true });
  });
});

describe('review: a mode is not nagged towards its parent major', () => {
  it('D dorian over C major notes: no update; C# dorian over them: an update', () => {
    const p = song(); chords(p, 1, C_MAJOR); place(p, 10, 1, 0);
    p.key = 2; p.scale = 7;
    expect(projectKeyFromNotes(p).suggestion).toBeNull();
    p.key = 1;
    expect(projectKeyFromNotes(p).suggestion).not.toBeNull();
  });
});

it('reads only the chords heard in the selected region, including trimmed and muted patterns', () => {
  const p = song();
  chords(p, 1, C_MAJOR);
  place(p, 10, 1, 8);
  p.clips[0].offset = 4;
  expect(sketchHarmony(p, 8, 2)).toBe('F → G');
  expect(sketchHarmony(p, 0, 2)).toBe('');
  for (const n of p.patterns[0].notes) { n.step += 2; n.len = 1; }
  expect(sketchHarmony(p, 8, 2)).toBe('F → G');
  p.clips[0].muted = true;
  expect(sketchHarmony(p, 8, 2)).toBe('');
});
