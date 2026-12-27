import { describe, expect, it } from 'vitest';
import { VOL_UNITY, type Channel, type Clip, type Note, type Pattern, type Project, type Track } from '../api/types';
import { applyAll } from './applyOps';
import { planMergePatternClips, type MergePlan } from './mergePatterns';

const mkTrack = (id: number): Track => ({ id, name: `Track ${id}`, color: '#cfc4cc', muted: false, solo: false, arm: false, vol: VOL_UNITY, h: 56, insert: 0 });
const mkChan = (id: number, name: string, swing = 0): Channel => ({
  id, name, color: '#e0a3da', kind: 'synth', synth: { preset: null, params: {} }, vol: VOL_UNITY, pan: 0, mute: false, solo: false, insert: null, root: 60,
  ...(swing ? { func: { keyLo: 0, keyHi: 127, mono: false, glide: 0, arp: { mode: 0, rate: 6, range: 1, gate: 0.5 }, echo: { on: false, times: 3, rate: 5, fade: 0.5 }, swing } } : {}),
} as Channel);
const mkClip = (id: number, track: number, ref: number, start: number, len: number, extra: Partial<Clip> = {}): Clip => ({
  id, track, start, len, offset: 0, kind: 'pat', ref, muted: false, gain: 0, fadeIn: 0, fadeOut: 0, pan: 0, norm: false, rev: false, ...extra,
});
const pat = (id: number, name: string, len: number, notes: Note[], extra: Partial<Pattern> = {}): Pattern => ({ id, name, color: `#00000${id}`, len, notes, ...extra });

function project(patterns: Pattern[], clips: Clip[], channels = [mkChan(10, 'Kick'), mkChan(11, 'Bass')]): Project {
  return {
    version: 9, bpm: 120, nextId: 500, loop: null,
    tracks: [mkTrack(1), mkTrack(2), mkTrack(3)],
    inserts: [{ id: 0, name: 'Master', color: '#cfc4cc', vol: VOL_UNITY, pan: 0, muted: false, solo: false, fx: [] }],
    patterns, sources: [], clips, channels,
  };
}
const ids = () => { let n = 900; return () => n++; };
const name = (p: Pattern) => `${p.name} merged`;
const plan = (p: Project, sel: number[]) => planMergePatternClips(p, sel, name, ids()) as MergePlan;
/** Steps of the notes of channel `ch`, as [step, len, key]. */
const of = (ns: Note[], ch = 10) => ns.filter(n => n.ch === ch).map(n => [n.step, n.len, n.p ?? null]);

describe('planMergePatternClips', () => {
  it('needs two pattern clips (an audio clip or a single pattern clip is not enough)', () => {
    const p = project([pat(1, 'A', 4, [{ ch: 10, step: 0, len: 1 }])], [mkClip(1, 0, 1, 0, 4), { ...mkClip(2, 1, 90, 0, 4), kind: 'audio' }]);
    expect(planMergePatternClips(p, [1], name, ids())).toBe('fewClips');
    expect(planMergePatternClips(p, [1, 2], name, ids())).toBe('fewClips');
  });

  it('places notes by each clip start across tracks; the result sits at the earliest start on the topmost track', () => {
    const a = pat(1, 'Drums', 4, [{ ch: 10, step: 0, len: 1 }, { ch: 10, step: 8, len: 1, v: 0.5 }]);
    const b = pat(2, 'Bass', 4, [{ ch: 11, step: 2, len: 4, p: 36, pan: -0.5, fine: 20, slide: true }]);
    const p = project([a, b], [mkClip(5, 2, 1, 8, 4), mkClip(6, 1, 2, 4, 4, { gain: -3 })]);
    const before = structuredClone(p);
    const r = plan(p, [5, 6]);
    expect(p).toEqual(before); // the planner never mutates its input
    expect(r.clip).toMatchObject({ track: 1, start: 4, len: 8, offset: 0, ref: r.pattern.id, muted: false, gain: -3 });
    expect(r.pattern.name).toBe('Bass merged'); // the topmost clip's pattern leads
    expect(r.pattern.color).toBe(b.color);
    expect(of(r.pattern.notes)).toEqual([[16, 1, null], [24, 1, null]]);
    expect(r.pattern.notes.find(n => n.step === 24)!.v).toBe(0.5);
    expect(r.pattern.notes.filter(n => n.ch === 11)).toEqual([{ ch: 11, step: 2, len: 4, p: 36, pan: -0.5, fine: 20, slide: true }]);

    const after = applyAll(p, r.ops);
    expect(after.clips.map(c => c.id)).toEqual([r.clip.id]);
    expect(after.patterns.map(x => x.id)).toEqual([1, 2, r.pattern.id]); // FL: the original patterns stay
    expect(after.patterns.find(x => x.id === r.pattern.id)!.len).toBe(8);
  });

  it('honours clip offset, drops notes outside the visible window and cuts notes at the clip end', () => {
    const a = pat(1, 'A', 4, [{ ch: 10, step: 0, len: 2 }, { ch: 10, step: 4, len: 8 }, { ch: 10, step: 12, len: 1 }]);
    // shows beats 1..2.5 of the pattern: step 4 (cut to 6 steps → 2 steps), not 0 or 12
    const p = project([a], [mkClip(1, 0, 1, 0, 1.5, { offset: 1 }), mkClip(2, 0, 1, 8, 4)]);
    const r = plan(p, [1, 2]);
    expect(of(r.pattern.notes)).toEqual([[0, 6, null], [32, 2, null], [36, 8, null], [44, 1, null]]);
    expect(r.clip).toMatchObject({ start: 0, len: 12 });
  });

  it('repeats the pattern where a clip is longer than it (the clip loops its pattern)', () => {
    const a = pat(1, 'A', 4, [{ ch: 10, step: 0, len: 1 }, { ch: 10, step: 15, len: 4 }]);
    const p = project([a], [mkClip(1, 0, 1, 0, 10), mkClip(2, 1, 1, 12, 4)]);
    const r = plan(p, [1, 2]);
    // beats 0, 3.75 (len 4 steps), 4, 7.75, 8 — then the second clip's 12 and 15.75 (cut at its end: 1 step)
    expect(of(r.pattern.notes)).toEqual([[0, 1, null], [15, 4, null], [16, 1, null], [31, 4, null], [32, 1, null], [48, 1, null], [63, 1, null]]);
  });

  it('skips notes at or past the pattern end, expands channel loops and keeps lane rates the sources agree on', () => {
    const a = pat(1, 'A', 4, [
      { ch: 10, step: 0, len: 1 }, { ch: 10, step: 6, len: 1 }, // 6 is past the 4-step loop: silent
      { ch: 11, step: 20, len: 1 }, // past the pattern's 16 steps: silent
    ], { channelLoops: { 10: 4 }, channelRates: { 11: 8 } });
    const b = pat(2, 'B', 4, [{ ch: 11, step: 0, len: 1 }], { channelRates: { 11: 8 } });
    const p = project([a, b], [mkClip(1, 0, 1, 0, 4), mkClip(2, 1, 2, 4, 4)]);
    const r = plan(p, [1, 2]);
    expect(of(r.pattern.notes)).toEqual([[0, 1, null], [4, 1, null], [8, 1, null], [12, 1, null]]);
    expect(of(r.pattern.notes, 11)).toEqual([[16, 1, null]]);
    expect(r.pattern.channelLoops).toBeUndefined();
    expect(r.pattern.channelRates).toEqual({ 11: 8 });
  });

  it('keeps one copy of a note two overlapping clips of one pattern both play', () => {
    const a = pat(1, 'A', 4, [{ ch: 10, step: 0, len: 2 }, { ch: 10, step: 0, len: 1, p: 64 }]);
    const p = project([a], [mkClip(1, 0, 1, 0, 4), mkClip(2, 1, 1, 0, 4)]);
    const r = plan(p, [1, 2]);
    expect(of(r.pattern.notes)).toEqual([[0, 2, null], [0, 1, 64]]);
  });

  it('carries a muted clip’s notes over muted; all-muted clips make a muted clip', () => {
    const a = pat(1, 'A', 4, [{ ch: 10, step: 0, len: 1 }]);
    const p = project([a], [mkClip(1, 0, 1, 0, 4), mkClip(2, 0, 1, 4, 4, { muted: true })]);
    const r = plan(p, [1, 2]);
    expect(r.pattern.notes.map(n => [n.step, !!n.muted])).toEqual([[0, false], [16, true]]);
    expect(r.clip.muted).toBe(false);
    const q = project([a], [mkClip(1, 0, 1, 0, 4, { muted: true }), mkClip(2, 0, 1, 4, 4, { muted: true })]);
    const s = plan(q, [1, 2]);
    expect(s.pattern.notes.some(n => n.muted)).toBe(false);
    expect(s.clip.muted).toBe(true);
  });

  it('keeps a common swing; with different swings it writes each note’s swing into its position', () => {
    const a = pat(1, 'A', 4, [{ ch: 10, step: 1, len: 1 }], { swing: 0.5 });
    const b = pat(2, 'B', 4, [{ ch: 10, step: 1, len: 1 }], { swing: 0.5 });
    const same = plan(project([a, b], [mkClip(1, 0, 1, 0, 4), mkClip(2, 0, 2, 4, 4)]), [1, 2]);
    expect(same.pattern.swing).toBe(0.5);
    expect(of(same.pattern.notes)).toEqual([[1, 1, null], [17, 1, null]]);

    const c = pat(3, 'C', 4, [{ ch: 10, step: 1, len: 1 }]);
    const mixed = plan(project([a, c], [mkClip(1, 0, 1, 0, 4), mkClip(2, 0, 3, 4, 4)]), [1, 2]);
    expect(mixed.pattern.swing).toBeUndefined();
    expect(of(mixed.pattern.notes)).toEqual([[1.25, 1, null], [17, 1, null]]);
  });

  it('keeps each note where it played when a shared swing would swing it at its new step', () => {
    // a clip a sixteenth later: source step 0 (unswung) lands on odd merged step 1, which the shared swing delays
    const a = pat(1, 'A', 4, [{ ch: 10, step: 0, len: 1 }], { swing: 0.5 });
    const b = pat(2, 'B', 4, [{ ch: 10, step: 0, len: 1 }], { swing: 0.5 });
    const r = plan(project([a, b], [mkClip(1, 0, 1, 0, 4), mkClip(2, 0, 2, 0.25, 3.75)]), [1, 2]);
    expect(r.pattern.swing).toBe(0.5);
    // played at merged step 1 before; now step 0.75, off the grid, so no swing moves it again
    expect(of(r.pattern.notes)).toEqual([[0, 1, null], [0.75, 1, null]]);
  });

  it('keeps the same pitch layered from two different patterns', () => {
    const a = pat(1, 'A', 4, [{ ch: 10, step: 0, len: 1, v: 0.9 }]);
    const b = pat(2, 'B', 4, [{ ch: 10, step: 0, len: 1, v: 0.3 }]);
    const r = plan(project([a, b], [mkClip(1, 0, 1, 0, 4), mkClip(2, 1, 2, 0, 4)]), [1, 2]);
    expect(r.pattern.notes.map(n => n.v).sort()).toEqual([0.3, 0.9]);
  });

  it('refuses clips on tracks that would sound them differently', () => {
    const a = pat(1, 'A', 4, [{ ch: 10, step: 0, len: 1 }]);
    const b = pat(2, 'B', 4, [{ ch: 10, step: 4, len: 1 }]);
    const base = project([a, b], [mkClip(1, 0, 1, 0, 4), mkClip(2, 1, 2, 0, 4)]);
    const louder = structuredClone(base); louder.tracks[1].vol = 0.5;
    expect(planMergePatternClips(louder, [1, 2], name, ids())).toBe('tracksDiffer');
    const muted = structuredClone(base); muted.tracks[1].muted = true;
    expect(planMergePatternClips(muted, [1, 2], name, ids())).toBe('tracksDiffer');
    // the channel follows its track's insert: another insert would change its effects
    const routed = structuredClone(base); routed.tracks[1].insert = 3;
    expect(planMergePatternClips(routed, [1, 2], name, ids())).toBe('tracksDiffer');
    // with its own insert, the track's insert does not matter
    routed.channels = [{ ...mkChan(10, 'Kick'), insert: 2 } as Channel];
    expect(typeof planMergePatternClips(routed, [1, 2], name, ids())).toBe('object');
  });

  it('names the pattern freshly and refuses when nothing plays', () => {
    const a = pat(1, 'A', 4, [{ ch: 10, step: 0, len: 1 }]);
    const p = project([a, pat(2, 'A merged', 4, [])], [mkClip(1, 0, 1, 0, 4), mkClip(2, 0, 1, 4, 4)]);
    expect(plan(p, [1, 2]).pattern.name).toBe('A merged 2');
    const e = project([pat(1, 'E', 4, []), pat(2, 'F', 4, [])], [mkClip(1, 0, 1, 0, 4), mkClip(2, 0, 2, 4, 4)]);
    expect(planMergePatternClips(e, [1, 2], name, ids())).toBe('empty');
  });

  it('handles a large selection and refuses more notes than one pattern holds', () => {
    const notes: Note[] = Array.from({ length: 64 }, (_, i) => ({ ch: 10, step: i, len: 0.25 }));
    const a = pat(1, 'A', 16, notes);
    const many = Array.from({ length: 100 }, (_, i) => mkClip(i + 1, i % 3, 1, i * 16, 16));
    const r = plan(project([a], many), many.map(c => c.id));
    expect(r.pattern.notes).toHaveLength(6400);
    expect(r.clip.len).toBe(1600);
    const huge = Array.from({ length: 1100 }, (_, i) => mkClip(i + 1, 0, 1, i, 1)); // 1100 clips × 4 notes fits
    expect(planMergePatternClips(project([a], huge), huge.map(c => c.id), name, ids())).not.toBe('tooMany');
    const dense = pat(1, 'D', 16, Array.from({ length: 4096 }, (_, i) => ({ ch: 10, step: i / 64, len: 0.01, p: i % 128 })));
    const lots = Array.from({ length: 17 }, (_, i) => mkClip(i + 1, 0, 1, i * 16, 16));
    expect(planMergePatternClips(project([dense], lots), lots.map(c => c.id), name, ids())).toBe('tooMany');
  });
});
