import { describe, expect, it } from 'vitest';
import { samplerDefault, type Channel, type Note, type Project } from '../api/types';
import { applyAll } from './applyOps';
import { copyChannelNotes, gridW, pasteChannelNotes } from './pattern';
import { rackRows, fitOnScreen, moveIndex, RACK_DOCK_FIT_STEPS, RACK_FIT_STEPS, rackDockFitWidth, rackFitWidth, rackSnapWidth, rackMoveIndex, rackSampleDrop } from './rack';

const geo = { left: 212, cw: 22, pad: 8, min: 480, room: 5000 };
const ch = (id: number, name: string): Channel => ({ id, name, color: '#e0a3da', kind: 'sample', source: 1, sampler: samplerDefault(), vol: 0.7937, pan: 0, mute: false, solo: false, insert: null, root: 60 });
const project = (notes: Note[]): Project => ({
  version: 2, bpm: 120, nextId: 100, loop: null, tracks: [], inserts: [{ id: 0, name: 'Master', color: '#fff', vol: 0.7937, pan: 0, muted: false, solo: false, fx: [] }],
  channels: [ch(10, 'Kick'), ch(11, 'Clap'), ch(12, 'Hat')],
  patterns: [{ id: 1, name: 'A', color: '#fff', len: 4, minLen: 4, notes }],
  sources: [{ id: 1, name: 's', color: '#fff', path: 'x.wav', dur: 1, sr: 44100, ch: 1 }], clips: [],
} as unknown as Project);

describe('Channel Rack window width', () => {
  it('shows exactly the pattern (2 bars = 2 bars, no greyed extra bar) at the comfortable step width', () => {
    expect(rackFitWidth(16, geo)).toBe(Math.max(480, 212 + gridW(16, 22) + 8));
    expect(rackFitWidth(32, geo)).toBe(212 + gridW(32, 22) + 8);
  });
  it('grows with the pattern up to 16 bars, then to the room it has; never below the minimum', () => {
    const wide = { ...geo, room: 50000 };
    expect(rackFitWidth(64, wide)).toBe(212 + gridW(64, 22) + 8);
    expect(rackFitWidth(240, wide)).toBe(212 + gridW(240, 22) + 8);
    expect(rackFitWidth(300, wide)).toBe(212 + gridW(RACK_FIT_STEPS, 22) + 8);
    expect(rackFitWidth(512, wide)).toBe(rackFitWidth(300, wide));
    expect(rackFitWidth(32, { ...geo, room: 700 })).toBe(700);
    expect(rackFitWidth(1, { ...geo, cw: 1 })).toBe(480);
    expect(rackFitWidth(32, { ...geo, room: 300 })).toBe(480);
  });
});

describe('window kept on screen while it grows', () => {
  it('stays put while it fits, slides left when it would pass the right edge, never wider than the screen', () => {
    expect(fitOnScreen(300, 600, 1920)).toEqual({ x: 300, w: 600 });
    expect(fitOnScreen(900, 1400, 1920)).toEqual({ x: 510, w: 1400 });
    expect(fitOnScreen(900, 4000, 1920)).toEqual({ x: 10, w: 1900 });
  });
});

describe('Channel Rack: move a channel', () => {
  it('moves up and down, not past the ends', () => {
    expect(moveIndex(1, 3, -1)).toBe(0);
    expect(moveIndex(1, 3, 1)).toBe(2);
    expect(moveIndex(0, 3, -1)).toBeNull();
    expect(moveIndex(2, 3, 1)).toBeNull();
    expect(moveIndex(-1, 3, 1)).toBeNull();
  });
  it('accounts for removing the dragged channel before inserting at a gap', () => {
    expect(rackMoveIndex(0, 3)).toBe(2);
    expect(rackMoveIndex(2, 0)).toBe(0);
    expect(rackMoveIndex(1, 1)).toBeNull();
    expect(rackMoveIndex(1, 2)).toBeNull();
    expect(rackMoveIndex(-1, 2)).toBeNull();
  });
  it('is one putChannel op with an index (the engine reorders, nothing else changes)', () => {
    const p = project([]);
    const out = applyAll(p, [{ op: 'putChannel', channel: p.channels![2], index: 1 }]);
    expect(out.channels!.map(c => c.name)).toEqual(['Kick', 'Hat', 'Clap']);
    const back = applyAll(out, [{ op: 'putChannel', channel: out.channels![1], index: 2 }]);
    expect(back.channels!.map(c => c.name)).toEqual(['Kick', 'Clap', 'Hat']);
  });
});

describe('Channel Rack sample drop', () => {
  it('inserts on either edge and replaces in the center of a row', () => {
    expect(rackSampleDrop(2, 30)).toBe('before');
    expect(rackSampleDrop(15, 30)).toBe('replace');
    expect(rackSampleDrop(28, 30)).toBe('after');
  });
});

describe('Channel Rack clipboard', () => {
  const notes: Note[] = [
    { ch: 10, step: 4, len: 1 }, { ch: 10, step: 0, len: 1, v: 0.5 }, { ch: 11, step: 4, len: 1, p: 62 },
  ];
  it('copies one channel’s notes without the channel, in order', () => {
    expect(copyChannelNotes(notes, 10)).toEqual([{ step: 0, len: 1, v: 0.5 }, { step: 4, len: 1 }]);
    expect(copyChannelNotes(notes, 12)).toEqual([]);
  });
  it('the copy does not change when the pattern is edited later', () => {
    const src = notes.map(n => ({ ...n }));
    const clip = copyChannelNotes(src, 10);
    src[1].step = 8;
    expect(clip[0].step).toBe(0);
  });
  it('paste replaces the target channel’s notes and keeps the others', () => {
    const out = pasteChannelNotes(notes, 11, copyChannelNotes(notes, 10));
    expect(out.filter(n => n.ch === 11)).toEqual([{ ch: 11, step: 0, len: 1, v: 0.5 }, { ch: 11, step: 4, len: 1 }]);
    expect(out.filter(n => n.ch === 10)).toEqual(notes.filter(n => n.ch === 10));
  });
  it('an empty clipboard clears the channel; notes past the song are dropped', () => {
    expect(pasteChannelNotes(notes, 10, []).some(n => n.ch === 10)).toBe(false);
    expect(pasteChannelNotes([], 10, [{ step: 1e9, len: 1 }])).toEqual([]);
  });
  it('a longer copy makes the target pattern grow (one putPattern)', () => {
    const p = project([{ ch: 11, step: 0, len: 1 }]);
    const long = copyChannelNotes([{ ch: 10, step: 0, len: 1 }, { ch: 10, step: 40, len: 1 }], 10);
    const pt = p.patterns[0];
    const out = applyAll(p, [{ op: 'putPattern', pattern: { ...pt, notes: pasteChannelNotes(pt.notes, 12, long) } }]);
    expect(out.patterns[0].len).toBe(12);
    expect(out.patterns[0].notes.filter(n => n.ch === 12).map(n => n.step)).toEqual([0, 40]);
    expect(out.patterns[0].notes.filter(n => n.ch === 11).length).toBe(1);
  });
});

describe('rackDockFitWidth', () => {
  const g = { left: 212, cw: 16, pad: 22, min: 480 };
  it('fits the pattern steps only (no greyed extra bar), at the compact step width', () => {
    expect(rackDockFitWidth(16, g)).toBe(Math.max(480, 212 + gridW(16, 16) + 22));
    expect(rackDockFitWidth(16, g)).toBeLessThanOrEqual(rackFitWidth(16, { ...g, room: 5000 }));
  });
  it('grows with the pattern, never below the minimum, and is bounded', () => {
    expect(rackDockFitWidth(1, g)).toBe(480);
    expect(rackDockFitWidth(12, g)).toBeGreaterThanOrEqual(rackDockFitWidth(8, g));
    expect(rackDockFitWidth(100000, g)).toBe(rackDockFitWidth(RACK_DOCK_FIT_STEPS, g));
  });
  it('stops at one bar, so a long pattern scrolls instead of squeezing the Playlist', () => {
    expect(rackDockFitWidth(64, g)).toBe(rackDockFitWidth(RACK_DOCK_FIT_STEPS, g));
    expect(rackDockFitWidth(64, g)).toBeLessThan(rackFitWidth(64, { ...g, room: 5000 }));
  });
});

describe('Channel Rack resize snaps to the grid', () => {
  const o = { left: 212, cw: 22, pad: 8, min: 480, max: 1400 };
  const at = (beats: number) => 212 + gridW(beats * 4, 22) + 8;
  it('snaps a dragged width to the nearest whole beat', () => {
    expect(rackSnapWidth(at(8) + 10, o)).toBe(at(8));
    expect(rackSnapWidth(at(8) + 60, o)).toBe(at(9));
    expect(rackSnapWidth(at(12) - 5, o)).toBe(at(12));
  });
  it('never goes below the minimum or past the screen', () => {
    expect(rackSnapWidth(100, o)).toBe(at(3));
    expect(at(3)).toBeGreaterThanOrEqual(480);
    expect(rackSnapWidth(9999, o)).toBeLessThanOrEqual(1400);
    expect([...Array(40).keys()].map(at)).toContain(rackSnapWidth(9999, o));
    expect(rackSnapWidth(9999, o) + (at(2) - at(1))).toBeGreaterThan(1400); // the widest whole-beat width that fits
  });
  it('stays inside a screen too narrow for whole beats', () => {
    const w = rackSnapWidth(600, { ...o, min: 480, max: 490 });
    expect(w).toBeGreaterThanOrEqual(480);
    expect(w).toBeLessThanOrEqual(490);
  });
});

describe('rack row snapshots', () => {
  it('keeps unsorted triggers, empty channels and independent lane timing across edits', () => {
    const p = project([
      { ch: 10, step: 1, len: 1, trig: true },
      { ch: 11, step: 0, len: 2 },
      { ch: 10, step: 0.75, len: 1, trig: true },
    ]);
    const pat = p.patterns[0], channels = p.channels!;
    pat.channelRates = { 10: 8 };
    pat.channelLoops = { 10: 4 };
    const rows = rackRows(pat, channels);
    const kick = rows.get(10)!;
    expect(kick).toMatchObject({ unit: 0.5, loop: 2, roll: false });
    expect(kick.notes).toEqual([pat.notes[0], pat.notes[2]]);
    expect(kick.spans()).toEqual([0.5, 0.25]);
    expect(kick.spans()).toBe(kick.spans());
    expect(rows.get(11)?.roll).toBe(true);
    expect(rows.get(12)?.notes).toEqual([]);
    pat.channelRates = {};
    pat.notes = pat.notes.slice(0, 2);
    const edited = rackRows(pat, channels).get(10)!;
    expect(edited.loop).toBe(4);
    expect(edited.spans()).toEqual([1]);
  });
});

describe('rack playback activity', () => {
  it('keeps held notes lit through overlaps and skips slides, muted notes and rests', () => {
    const p = project([
      { ch: 10, step: 2, len: 1 }, { ch: 10, step: 0, len: 4 },
      { ch: 10, step: 4, len: 1, muted: true }, { ch: 10, step: 5, len: 1, slide: true },
      { ch: 10, step: 6, len: 1, v: 0 },
    ]);
    const lanes = rackRows(p.patterns[0], p.channels!);
    const active = lanes.get(10)!.activeAt;
    expect([-1, 0, 3.5, 4, 5, 6].map(active)).toEqual([false, true, true, false, false, false]);
    expect(lanes.get(11)!.activeAt(0)).toBe(false);
  });

  it('repeats short trigger pulses on the channel loop, respecting swing', () => {
    const p = project([{ ch: 10, step: 1, len: 1, trig: true }]);
    const pat = { ...p.patterns[0], swing: 0.5, channelLoops: { 10: 4 } };
    const active = rackRows(pat, p.channels!).get(10)!.activeAt;
    expect([1, 1.25, 1.95, 5, 5.25].map(active)).toEqual([false, true, false, false, true]);
  });
});
