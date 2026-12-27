// The pointer-tool layer's first tests: the dispatch chain (which gesture a click starts,
// under which modifiers and hit) and the gestures' data flow, driven through a fake RollCtx —
// no DOM, no backend, exactly the seam the refactor (deep-5) was after.
import type { ScaleLock } from '../../lib/scaleLock';
import { scaleMask } from '../../lib/pitch';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Channel, Note, Op, Pattern } from '../../api/types';
import { rollNotes } from './notes';
import { noteWidth } from '../../lib/pattern';
import { MAX_STEP } from '../../lib/rollEdit';
import { chordPitches } from '../../lib/transforms';
import { rollDown, rollMove } from './grid';
import { muteNotes } from './mute';
import { noteEndNear, onNoteEdge } from './edge';
import { resetMuteArm } from '../../lib/muteArm';
import { KW, type Mods, type Pt, type RollCtx, type RollMove, type Tool } from './types';

// ---- fake geometry and the fake context ----

const CH = { id: 3, name: 'Lead', color: '#38a', root: 60, mute: false } as unknown as Channel;
const GEO = { pps: 16, sx: 0, sy: 0, rowH: 18, kw: KW, steps: 64 };
const note = (step: number, key: number, len = 4, ch = CH.id, v?: number): Note => ({ ch, step, len, p: key, ...(v != null ? { v } : {}) });

/** Grid position for (step, key) in the fake geometry (1 step = one sixteenth). */
const at = (step: number, key: number, dx = 0): Pt => ({ x: KW + step * GEO.pps + dx, y: (127 - key) * GEO.rowH, step, key });

interface RecGest {
  label: string; opss: Note[][]; ended: number;
  update(ops: Op[]): void; end(): void;
}
interface RecDrag { o: { frame?: boolean; cursor?: string }; move(m: RollMove): void; up(m: RollMove): void }

/** The last update's notes (the fake gesture's ops carry putPattern with the full notes). */
const notesOf = (g: RecGest) => g.opss.at(-1) ?? [];

function makeCtx(notes: Note[], tool: Tool = 'draw') {
  const rec: {
    says: string[]; sels: number[][]; commits: { notes: Note[]; label: string }[];
    gestures: RecGest[]; auditions: { key: number; vel: number }[]; typing: { on: boolean; key: number; vel: number }[];
    switched: number[]; props: number[]; zooms: { s0: number; s1: number; r0: number; r1: number }[];
    pushed: number; popped: number; drags: number; marq: unknown; ghost: unknown; chord: string;
    propsOpen: boolean; stampType: string; held: number | null; cursors: (string | null)[]; lock: ScaleLock | null;
  } = {
    says: [], sels: [], commits: [], gestures: [], auditions: [], typing: [],
    switched: [], props: [], zooms: [], pushed: 0, popped: 0, drags: 0, marq: null, ghost: null, chord: '', propsOpen: false,
    stampType: 'min', held: null, cursors: [], lock: null,
  };
  const pat = { id: 7, name: 'P', color: '#fff', len: 64, notes } as unknown as Pattern;
  // the tools replace the whole notes array per op; the component's store does it at once —
  // the fake does the same so hit tests see each edit, like the real roll does. The length
  // mirrors the engine's fit_len (model.rs): the last note end in beats, rounded up to a
  // whole bar, but never below the length the user kept on purpose.
  const live = notes.slice();
  const setNotes = (nts: readonly Note[]) => {
    live.splice(0, live.length, ...nts);
    const end = live.reduce((m: number, n: Note) => Math.max(m, n.step + n.len), 0);
    const content = Math.ceil(end / 16 - 1e-6) * 4;
    pat.len = Math.max(pat.minLen ?? 4, content);
  };
  let sel = new Set<number>();
  let lastLen = 2, lastTrig = false, lastVel = 1, slideMode = false;
  let drag: RecDrag | null = null;
  let dblArmed = false;
  let modCb: ((m: Mods) => void) | null = null;
  const ctx: RollCtx = {
    pt: () => pat,
    ch: () => CH,
    notes: () => live,
    chanNotes: () => rollNotes(live, CH).own,
    chans: () => new Map([[CH.id, CH]]),
    geo: () => GEO,
    snap: () => 1,
    hit: (s, k) => rollNotes(live, CH).hit(s, k, GEO.pps),
    edgeHit: (i, x) => onNoteEdge(x, GEO.kw + live[i].step * GEO.pps, noteWidth(live[i], GEO.pps)),
    edgeAfter: (k, x) => noteEndNear(rollNotes(live, CH).row(k), x, s => GEO.kw + s * GEO.pps, GEO.pps),
    ghostAt: (s, k) => {
      for (let i = live.length - 1; i >= 0; i--) {
        const n = live[i]; if (n.ch === CH.id) continue;
        if (n.p === k && s >= n.step - 1e-3 && s < n.step + noteWidth(n, GEO.pps) / GEO.pps) return i;
      }
      return -1;
    },
    tool: () => tool,
    sel: () => sel,
    setSel: s => { sel = s; rec.sels.push([...s]); },
    lastLen: () => lastLen, lastTrig: () => lastTrig, setLastLen: (l, tr = false) => { lastLen = l; lastTrig = tr; },
    lastVel: () => lastVel, setLastVel: v => { lastVel = v; },
    slideMode: () => slideMode,
    commitNotes: (nts, label) => { setNotes(nts); rec.commits.push({ notes: nts, label }); },
    notesOp: nts => {
      setNotes(nts);
      return { op: 'putPattern' as const, pattern: { ...pat, notes: [...nts] } };
    },
    gest: label => {
      const g: RecGest = {
        label, opss: [], ended: 0,
        update(ops) { g.opss.push(ops.flatMap(o => (o.op === 'putPattern' ? (o.pattern as { notes: Note[] }).notes : []))); },
        end() { g.ended++; },
      };
      rec.gestures.push(g);
      return g;
    },
    audition: (key, vel) => rec.auditions.push({ key, vel }),
    hold: (key, vel) => { rec.held = key; if (key != null) rec.auditions.push({ key, vel: vel ?? 1 }); },
    typingNote: (on, key, vel) => rec.typing.push({ on, key, vel }),
    say: msg => rec.says.push(msg),
    setMarq: m => { rec.marq = m; },
    setZoomBox: () => {},
    stampAccent: () => {},
    setStampGhost: g => { rec.ghost = g; },
    stampGhost: () => null,
    setHoverChord: s => { rec.chord = s; },
    setHoverKey: () => {},
    propsOpen: () => rec.propsOpen, closeProps: () => { rec.propsOpen = false; }, openProps: idx => { rec.props = idx; },
    stamp: () => ({ type: rec.stampType, inv: 0 }),
    keyScale: () => ({ root: 0, scale: 1 }),
    scaleLock: () => rec.lock,
    switchChannel: id => rec.switched.push(id),
    zoomTo: (s0, s1, r0, r1) => rec.zooms.push({ s0, s1, r0, r1 }),
    pushView: () => { rec.pushed++; },
    popView: () => (rec.popped < rec.pushed ? (rec.popped++, { sx: 1, sy: 1, zoom: 1, rowH: 18 }) : undefined),
    applyView: () => {},
    dbl: () => { const d = dblArmed; dblArmed = false; return d; },
    pan: () => false,
    setDragCursor: cursor => rec.cursors.push(cursor),
    setDragging: on => { if (on) rec.drags++; },
    beginDrag: (o, move, up) => { drag = { o, move, up }; },
    bindMods: cb => { modCb = cb; return () => { modCb = null; }; },
    autoScroll: () => ({ move: () => {}, stop: () => {} }),
  };
  return { ctx, rec, live, setSlide: (on: boolean) => { slideMode = on; }, drag: () => drag, armDbl: () => { dblArmed = true; }, fireMods: (m: Mods) => modCb?.(m), setLen: (n: number) => { pat.len = n; pat.minLen = n; }, patLen: () => pat.len };
}

// every test starts with no armed right-click (the quick mute's first half is module state)
beforeEach(() => resetMuteArm());

// ---- helpers over the fakes ----

const down = (c: ReturnType<typeof makeCtx>, button: 0 | 2, p: Pt, mods: Partial<Mods> = {}) =>
  rollDown(c.ctx, { button, alt: !!mods.alt, shift: !!mods.shift, ctrl: !!mods.ctrl, p });

const mv = (c: ReturnType<typeof makeCtx>, p: Pt, mods: Partial<Mods> = {}): RollMove =>
  ({ alt: !!mods.alt, shift: !!mods.shift, ctrl: !!mods.ctrl, p });

describe('scale lock', () => {
  const locked = (notes: Note[], tool: Tool = 'draw') => { const c = makeCtx(notes, tool); c.rec.lock = { root: 0, mask: scaleMask(1) }; return c; };
  it('a drawn note is written and heard on the key, and drags along the scale', () => {
    const c = locked([]);
    down(c, 0, at(4.4, 61));
    expect(notesOf(c.rec.gestures[0]).at(-1)).toMatchObject({ step: 4, p: 60 });
    expect(c.rec.auditions).toEqual([{ key: 60, vel: 1 }]);
    c.drag()?.move(mv(c, at(4.4, 64)));
    expect([62, 64]).toContain(notesOf(c.rec.gestures[0]).at(-1)!.p);
  });
  it('painting stays on the key', () => {
    const c = locked([], 'paint');
    down(c, 0, at(0.2, 66));
    c.drag()?.move(mv(c, at(3.1, 68)));
    c.drag()?.up(mv(c, at(3.1, 68)));
    expect(notesOf(c.rec.gestures[0]).map(n => n.p)).toEqual([65, 67]);
  });
  it('a stamped chord is made of the key\'s notes', () => {
    const c = locked([], 'stamp');
    c.rec.stampType = 'maj';
    down(c, 0, at(0.2, 62));
    expect(c.rec.commits[0].notes.map(n => n.p)).toEqual([62, 65, 69]);
  });
});

describe('draw tool', () => {
  it('after touching a Channel Rack step, new notes are steps (triggers) too', () => {
    const c = makeCtx([{ ch: CH.id, step: 0, len: 1, p: 60, trig: true }]);
    down(c, 0, at(0.2, 60));
    c.drag()?.up(mv(c, at(0.2, 60)));
    down(c, 0, at(6.4, 62));
    expect(notesOf(c.rec.gestures.at(-1)!).at(-1)).toEqual({ ch: CH.id, step: 6, len: 1, p: 62, trig: true });
  });
  it('in slide mode (S) new notes are slide notes, held for the last length even after a step', () => {
    const c = makeCtx([{ ch: CH.id, step: 0, len: 1, p: 60, trig: true }]);
    c.setSlide(true);
    down(c, 0, at(0.2, 60));
    c.drag()?.up(mv(c, at(0.2, 60)));
    down(c, 0, at(6.4, 67));
    expect(notesOf(c.rec.gestures.at(-1)!).at(-1)).toEqual({ ch: CH.id, step: 6, len: 1, p: 67, trig: false, slide: true });
    c.setSlide(false);
    c.drag()?.up(mv(c, at(6.4, 67)));
    down(c, 0, at(10.4, 60));
    // slide off: back to what the last touched note was (a step)
    expect(notesOf(c.rec.gestures.at(-1)!).at(-1)).toEqual({ ch: CH.id, step: 10, len: 1, p: 60, trig: true });
  });
  it('creates a snapped note on empty grid, selects it, auditions it, and drags it', () => {
    const c = makeCtx([]);
    down(c, 0, at(4.4, 60));
    const g = c.rec.gestures[0];
    expect(g.label).toBe('New note');
    expect(notesOf(g)).toEqual([{ ch: CH.id, step: 4, len: 2, p: 60, trig: false }]);
    expect(c.rec.sels.at(-1)).toEqual([0]);
    expect(c.rec.auditions).toEqual([{ key: 60, vel: 1 }]);
    expect(c.rec.held).toBe(60); // it sounds while the button is down
    // the create hands its gesture to the move drag: a real move nudges, up closes the undo step
    c.drag()?.move(mv(c, at(4.4, 60)));
    c.drag()?.move(mv(c, at(6.4, 60)));
    expect(notesOf(g).at(-1)).toEqual({ ch: CH.id, step: 6, len: 2, p: 60, trig: false });
    c.drag()?.up(mv(c, at(6.4, 60)));
    expect(g.ended).toBe(1);
    expect(c.rec.held).toBeNull(); // and stops with it
  });

  it('a new note snaps to the nearest grid line: past the middle of a cell, the next one', () => {
    const c = makeCtx([]);
    down(c, 0, at(4.6, 60));
    expect(notesOf(c.rec.gestures[0])[0]).toMatchObject({ step: 5, p: 60 });
    c.drag()?.up(mv(c, at(4.6, 60)));
    // the same click again lands just left of that note: it grabs it, no duplicate on top
    down(c, 0, at(4.6, 60));
    expect(c.live).toHaveLength(1);
    c.drag()?.up(mv(c, at(4.6, 60)));
  });

  it('a note off the grid keeps its offset when dragged to another key or along the grid (FL)', () => {
    const c = makeCtx([note(4.3, 60)]);
    down(c, 0, at(4.6, 60));
    c.drag()?.move(mv(c, at(4.6, 64)));
    expect(c.live[0]).toMatchObject({ step: 4.3, p: 64 });
    expect(c.rec.held).toBe(64); // the held audition follows the note
    c.drag()?.move(mv(c, at(6.7, 64)));
    expect(c.live[0].step).toBeCloseTo(6.3, 6);
    c.drag()?.up(mv(c, at(6.7, 64)));
    expect(c.rec.held).toBeNull();
  });

  it('Alt places the note free of the grid', () => {
    const c = makeCtx([]);
    down(c, 0, at(4.4, 60), { alt: true });
    const step = notesOf(c.rec.gestures[0])[0].step;
    expect(step).toBeGreaterThan(4.3); // not snapped to step 4
    expect(step).toBeLessThan(4.45);
  });

  it('a new note past the end grows the pattern and says so', () => {
    const c = makeCtx([]);
    c.setLen(16);
    down(c, 0, at(66.4, 60)); // past the 4-bar pattern: the note ends at step 68 = beat 17
    expect(c.patLen()).toBe(20); // → five bars
    expect(c.rec.says.at(-1)).toBe('Pattern grew to 5 bars');
  });

  it('the length handle reaches 10 px into a note and 4 px past its end', () => {
    // note(4, 60, 8) at 16 px/step: 127 px wide, its end at step 11.94
    const resizes = (p: Pt, notes = [note(4, 60, 8)]) => {
      const c = makeCtx(notes);
      down(c, 0, p);
      c.drag()?.move(mv(c, at(14, 60)));
      c.drag()?.up(mv(c, at(14, 60)));
      return c;
    };
    // 9 px inside the end: was the body (only the last 6 px resized)
    expect(resizes(at(11.4, 60)).live[0].len).toBeGreaterThan(8);
    // 2.6 px past the end, over empty grid: still that note's handle, no new note
    const past = resizes(at(12.1, 60));
    expect(past.live).toHaveLength(1);
    expect(past.live[0].len).toBeGreaterThan(8);
    expect(rollMove(makeCtx([note(4, 60, 8)]).ctx, mv(makeCtx([note(4, 60, 8)]), at(12.1, 60)))).toBe('ew-resize');
    // farther out: a click writes a new note, as before
    expect(resizes(at(12.5, 60)).live).toHaveLength(2);
    // a note starting right there wins: the click grabs it, the one before keeps its length
    const next = resizes(at(12.1, 60), [note(4, 60, 8), note(12, 60, 4)]);
    expect(next.live[0].len).toBe(8);
    // a short note keeps most of its body for moving (the handle is at most 45 % of it)
    expect(rollMove(makeCtx([note(4, 60, 1)]).ctx, mv(makeCtx([note(4, 60, 1)]), at(4.3, 60)))).toBe('grab');
  });

  it('a click on a note moves it with its drag; the right edge resizes it', () => {
    const c = makeCtx([note(4, 60)]);
    // the note's body: a move drag (the lead note is auditioned)
    down(c, 0, at(5, 60));
    c.drag()?.move(mv(c, at(5, 60)));
    expect(c.rec.cursors).toEqual([]);
    c.drag()?.move(mv(c, at(8, 60)));
    expect(c.rec.cursors).toEqual(['grabbing']);
    expect(c.live[0].step).toBe(7); // moved by whole grid units
    c.drag()?.up(mv(c, at(8, 60)));
    expect(c.rec.cursors).toEqual(['grabbing', null]);
    // the drag-right edge (the last 6 px of the note): a resize drag
    const c2 = makeCtx([note(4, 60, 8)]);
    down(c2, 0, at(11.8, 60));
    expect(c2.rec.cursors).toEqual([]);
    c2.drag()?.move(mv(c2, at(13, 60)));
    expect(c2.rec.cursors).toEqual(['ew-resize']);
    expect(c2.live[0].len).toBe(9); // the end snaps to the grid, length follows
    c2.drag()?.up(mv(c2, at(13, 60)));
    expect(c2.rec.gestures[0].label).toBe('Note length');
  });

  it('the paint tool keeps writing notes cell after cell, once per cell', () => {
    const c = makeCtx([], 'paint');
    down(c, 0, at(4.4, 60));
    expect(c.live.map(n => n.step)).toEqual([4]);
    c.drag()?.move(mv(c, at(8.4, 60))); // next cell: another note
    expect(c.live.map(n => n.step)).toEqual([4, 8]);
    c.drag()?.move(mv(c, at(8.45, 60))); // still cell 8: no duplicate
    expect(c.live).toHaveLength(2);
    c.drag()?.move(mv(c, at(8.6, 60))); // past the cell's middle: the next line, 9
    expect(c.live.map(n => n.step)).toEqual([4, 8, 9]);
    c.drag()?.up(mv(c, at(8.6, 60)));
    expect(c.rec.gestures[0].label).toBe('Paint notes');
    expect(c.rec.gestures[0].ended).toBe(1);
  });

  it('a modifier pressed mid-drag locks an axis until it changes again (FL)', () => {
    const c = makeCtx([note(4, 60)]);
    down(c, 0, at(5, 60));
    c.drag()?.move(mv(c, at(8, 62))); // free move: snaps to step 7, pitch follows
    expect(c.live[0]).toMatchObject({ step: 7, p: 62 });
    // Shift pressed after the drag started: pitch locks, time follows — applied at once
    // even without a pointer move (the key-only modifier path)
    c.fireMods({ alt: false, shift: true, ctrl: false });
    expect(c.rec.says).toContain('Moving in time only (Shift)');
    c.drag()?.move(mv(c, at(12, 70), { shift: true }));
    // locked moves recompute from the drag-start position: the pitch returns to it
    expect(c.live[0]).toMatchObject({ step: 11, p: 60 });
    // Ctrl instead: time locks to the drag-start step, pitch follows
    c.drag()?.move(mv(c, at(16, 76), { ctrl: true }));
    expect(c.live[0]).toMatchObject({ step: 4, p: 76 });
    expect(c.rec.says).toContain('Moving in pitch only (Ctrl)');
    c.drag()?.up(mv(c, at(16, 76), { ctrl: true }));
    expect(c.rec.gestures[0].ended).toBe(1);
  });
});

describe('Shift-draw on empty grid (Draw tool, FL)', () => {
  it('Shift+drag draws a note whose length follows the drag, snapped, pinned to its row', () => {
    const c = makeCtx([]);
    down(c, 0, at(4.4, 60), { shift: true });
    const g = c.rec.gestures[0];
    expect(g.label).toBe('New note');
    expect(notesOf(g)).toEqual([{ ch: CH.id, step: 4, len: 1, p: 60, trig: false }]); // starts one grid step
    c.drag()?.move(mv(c, at(9.4, 72))); // lengthening; crossing rows never changes the pitch
    expect(notesOf(g).at(-1)).toEqual({ ch: CH.id, step: 4, len: 5, p: 60, trig: false }); // end snapped to 9
    c.drag()?.up(mv(c, at(9.4, 72)));
    expect(g.ended).toBe(1); // click + drag close as one undo step
    expect(c.rec.held).toBeNull(); // the held audition ends with it
    expect(c.live).toHaveLength(1);
    // the drawn length becomes the default: the next plain click writes it (FL)
    down(c, 0, at(20.4, 64));
    c.drag()?.up(mv(c, at(20.4, 64)));
    expect(c.live[1]).toMatchObject({ step: 20, len: 5, p: 64 });
  });

  it('remembers a one-step Shift drag without writing the same note twice', () => {
    const c = makeCtx([]);
    down(c, 0, at(4.4, 60), { shift: true });
    c.drag()?.move(mv(c, at(4.8, 60)));
    c.drag()?.up(mv(c, at(4.8, 60)));
    expect(c.rec.gestures[0].opss).toHaveLength(1);
    down(c, 0, at(20.4, 64));
    c.drag()?.up(mv(c, at(20.4, 64)));
    expect(c.live[1]).toMatchObject({ len: 1, p: 64 });
  });

  it('Shift+click (no drag) leaves a one-step note and leaves the last length alone', () => {
    const c = makeCtx([]); // the fake's last length is 2
    down(c, 0, at(16.4, 62), { shift: true });
    c.drag()?.up(mv(c, at(16.4, 62)));
    expect(c.rec.gestures).toHaveLength(1);
    expect(c.rec.gestures[0].ended).toBe(1);
    expect(c.live[0]).toEqual({ ch: CH.id, step: 16, len: 1, p: 62, trig: false });
    down(c, 0, at(24.4, 64)); // a plain click still writes the last touched length
    c.drag()?.up(mv(c, at(24.4, 64)));
    expect(c.live[1]).toMatchObject({ len: 2, p: 64 });
  });

  it('dragging left of the start never shrinks the note below one grid step', () => {
    const c = makeCtx([]);
    down(c, 0, at(8.4, 60), { shift: true });
    c.drag()?.move(mv(c, at(2, 60)));
    expect(c.live[0]).toMatchObject({ step: 8, len: 1 });
    c.drag()?.up(mv(c, at(2, 60)));
    expect(c.live).toHaveLength(1);
  });

  it('Alt draws the length free of the grid, floored at a 1/64', () => {
    const c = makeCtx([]);
    down(c, 0, at(4.4, 60), { shift: true, alt: true });
    expect(c.live[0].step).toBeCloseTo(4.40625, 6); // the free start, like a plain Alt create
    c.drag()?.move(mv(c, at(6.7, 60), { alt: true }));
    expect(c.live[0].len).toBeCloseTo(2.296875, 6); // snapStep(6.7, 0) − snapStep(4.4, 0)
    c.drag()?.move(mv(c, at(4.1, 60), { alt: true }));
    expect(c.live[0].len).toBeCloseTo(0.25, 6); // never below a 1/64, the free floor
    c.drag()?.up(mv(c, at(4.1, 60), { alt: true }));
  });

  it('the gesture is decided at pointer-down: dropping Shift mid-drag keeps lengthening', () => {
    const c = makeCtx([note(4, 60)]);
    down(c, 0, at(20.4, 70), { shift: true }); // empty grid, off the existing note's row
    c.drag()?.move(mv(c, at(24.4, 70)));
    expect(c.live[1]).toMatchObject({ step: 20, len: 4 });
    c.fireMods({ alt: false, shift: false, ctrl: false }); // Shift released mid-drag
    c.drag()?.move(mv(c, at(28.4, 70)));
    expect(c.live[1]).toMatchObject({ step: 20, len: 8 }); // still the length drag — no clone, no box
    c.drag()?.up(mv(c, at(28.4, 70)));
    expect(c.rec.gestures).toHaveLength(1);
  });

  it('in slide mode (S) the Shift-draw keeps the slide flag and drags its glide length', () => {
    const c = makeCtx([]);
    c.setSlide(true);
    down(c, 0, at(4.4, 60), { shift: true });
    c.drag()?.move(mv(c, at(8.4, 60)));
    c.drag()?.up(mv(c, at(8.4, 60)));
    expect(c.live[0]).toEqual({ ch: CH.id, step: 4, len: 4, p: 60, trig: false, slide: true });
  });

  it('the drag cannot push the note past the roll\'s last step', () => {
    const c = makeCtx([]);
    down(c, 0, at(MAX_STEP - 8.6, 60), { shift: true }); // starts at MAX_STEP − 8
    c.drag()?.move(mv(c, at(MAX_STEP + 100, 60)));
    expect(c.live[0].step + c.live[0].len).toBe(MAX_STEP);
    c.drag()?.up(mv(c, at(MAX_STEP + 100, 60)));
    expect(c.live).toHaveLength(1);
  });
});

describe('erase', () => {
  it('right-click deletes the note under the pointer, one undo step, selection cleared', () => {
    const c = makeCtx([note(4, 60), note(10, 62)]);
    down(c, 2, at(5, 60));
    c.drag()?.up(mv(c, at(5, 60)));
    const g = c.rec.gestures[0];
    expect(g.label).toBe('Delete notes');
    expect(c.live.map(n => n.step)).toEqual([10]);
    expect(g.ended).toBe(1);
    expect(c.rec.says.some(s => s.startsWith('Deleted'))).toBe(true);
  });

  it('a fast right-drag deletes every note the stroke crosses, not only where the pointer was reported', () => {
    // a column of notes at step 4 (keys 60..52) and the pointer reported only above and below them
    const col = [60, 58, 56, 54, 52].map(k => note(4, k));
    const c = makeCtx([...col, note(12, 60)]);
    down(c, 2, at(4.5, 62));
    c.drag()?.move(mv(c, at(4.5, 50)));
    c.drag()?.up(mv(c, at(4.5, 50)));
    expect(c.live.map(n => [n.step, n.p])).toEqual([[12, 60]]);
    expect(c.rec.gestures).toHaveLength(1);
  });

  it('a right-drag that only clips the corner of a note on a diagonal still deletes it', () => {
    const c = makeCtx([note(4, 60)]); // x = [KW+64, KW+127), y = [1206, 1224)
    const px = (x: number, y: number): Pt => ({ x, y, step: (x - KW) / GEO.pps, key: 127 - Math.floor(y / GEO.rowH) });
    down(c, 2, px(KW + 122, 1202));
    c.drag()?.move(mv(c, px(KW + 131, 1211)));
    c.drag()?.up(mv(c, px(KW + 131, 1211)));
    expect(c.live).toEqual([]);
  });

  it('the erase tool sweeps per note and clears the selection at once', () => {
    const c = makeCtx([note(4, 60), note(8, 62)], 'erase');
    down(c, 0, at(4.5, 60));
    c.drag()?.move(mv(c, at(8.5, 62)));
    c.drag()?.up(mv(c, at(8.5, 62)));
    expect(c.live).toEqual([]);
    expect(c.rec.gestures[0].ended).toBe(1);
  });
});

describe('stamp tool', () => {
  it('a click writes the chord rooted at the key, selects it, auditions every voice', () => {
    const c = makeCtx([], 'stamp');
    down(c, 0, at(4.4, 60));
    const pitches = chordPitches(60, 'min', 0)!;
    expect(c.rec.commits).toHaveLength(1);
    expect(c.rec.commits[0].notes.filter(n => n.ch === CH.id)).toEqual(pitches.map(p => ({ ch: CH.id, step: 4, len: 2, p: p, trig: false })));
    expect(c.rec.sels.at(-1)).toEqual([0, 1, 2]);
    expect(c.rec.auditions.map(a => a.key)).toEqual(pitches);
    expect(c.rec.says.at(-1)).toBe('Stamped Cm');
  });

  it('re-stamping a step replaces that chord only; other steps and channels stay', () => {
    const ghost = note(4, 40, 2, 9); // another channel's note at the same step
    const c = makeCtx([note(4, 60), note(4, 63), note(4, 67), note(12, 64), ghost], 'stamp');
    down(c, 0, at(4.2, 64));
    const steps = c.live.map(n => `${n.ch}:${n.step}:${n.p}`);
    expect(steps.filter(s => s.startsWith('3:4'))).toEqual(['3:4:64', '3:4:67', '3:4:71']); // Dm over the old Cm
    expect(steps).toContain('9:4:40'); // the ghost untouched
    expect(steps).toContain('3:12:64'); // the other step untouched
  });

  it('right-drag erases whole chords per step, once per step', () => {
    const c = makeCtx([note(4, 60), note(4, 63), note(4, 67), note(8, 62)], 'stamp');
    down(c, 2, at(4.5, 60));
    c.drag()?.move(mv(c, at(4.9, 62))); // same step as the click: no second update
    expect(c.rec.gestures[0].opss).toHaveLength(1);
    c.drag()?.move(mv(c, at(8.5, 62))); // next step: the chord there goes too
    expect(c.rec.gestures[0].opss).toHaveLength(2);
    c.drag()?.up(mv(c, at(8.5, 62)));
    expect(c.live.map(n => n.step)).toEqual([]);
    expect(c.rec.gestures[0].ended).toBe(1);
  });

  it('stamping past the pattern end grows it and the stamp message carries the notice', () => {
    const c = makeCtx([], 'stamp');
    c.setLen(16);
    down(c, 0, at(68.4, 60)); // past the 4-bar pattern: the stamp ends at step 70 = beat 17.5
    expect(c.patLen()).toBe(20); // → five bars
    expect(c.rec.says.at(-1)).toBe('Stamped Cm · Pattern grew to 5 bars'); // one status line, both facts
  });

  it('a stamp inside the pattern says nothing about growth', () => {
    const c = makeCtx([], 'stamp');
    c.setLen(16);
    down(c, 0, at(4.4, 60));
    expect(c.rec.says.at(-1)).toBe('Stamped Cm'); // no growth, no notice
  });
});

describe('modifiers and the shared chain', () => {
  it('Ctrl+click toggles one note with any tool; Ctrl+drag on empty marquees', () => {
    const c = makeCtx([note(4, 60), note(8, 62)]);
    down(c, 0, at(5, 60), { ctrl: true });
    expect(c.rec.sels.at(-1)).toEqual([0]);
    down(c, 0, at(5, 60), { ctrl: true }); // again: toggles off
    expect(c.rec.sels.at(-1)).toEqual([]);
    down(c, 0, at(20, 60), { ctrl: true }); // empty grid: a marquee drag starts
    expect(c.drag()).toBeTruthy();
    expect(c.rec.gestures).toHaveLength(0); // a marquee is not an edit
  });

  it('Shift+click clones (copies on the first real move, originals on a click)', () => {
    const c = makeCtx([note(4, 60)]);
    down(c, 0, at(5, 60), { shift: true });
    expect(c.rec.gestures).toHaveLength(0); // nothing yet: the drag has not moved
    c.drag()?.move(mv(c, at(9, 62)));
    expect(c.rec.gestures[0].label).toBe('Clone notes');
    expect(c.live).toHaveLength(2);
    expect(c.live[1]).toEqual({ ch: CH.id, step: 8, len: 4, p: 62 }); // a copy of the original, moved
    c.drag()?.up(mv(c, at(9, 62)));
    // a second Shift+click without moving: just toggles the note in the selection
    down(c, 0, at(9.5, 62), { shift: true });
    c.drag()?.up(mv(c, at(9.5, 62)));
    expect(c.rec.sels.at(-1)).toEqual([]); // the clone had selected the copy; the click toggles it off
  });

  it('a pencil Shift+drag clone is the drawing tool pick (no stretch handle), a selection clone is not', () => {
    const c = makeCtx([note(4, 60), note(12, 64)]);
    let drawn: boolean | undefined;
    const set = c.ctx.setSel;
    c.ctx.setSel = (s, d) => { drawn = d; set(s, d); };
    down(c, 0, at(5, 60), { shift: true });
    c.drag()?.move(mv(c, at(9, 62)));
    c.drag()?.up(mv(c, at(9, 62)));
    expect(drawn).toBe(true);
    // a real selection of both notes, cloned with the pencil: the copies keep the handle
    c.ctx.setSel(new Set([0, 1]));
    down(c, 0, at(5, 60), { shift: true });
    c.drag()?.move(mv(c, at(9, 66)));
    c.drag()?.up(mv(c, at(9, 66)));
    expect(c.rec.sels.at(-1)).toHaveLength(2);
    expect(drawn).toBeFalsy();
  });

  it('Shift+drag on empty adds a marquee to the selection — every tool but Draw keeps it', () => {
    const c = makeCtx([note(4, 60), note(8, 62)], 'select');
    down(c, 0, at(1, 40), { shift: true });
    c.drag()?.move(mv(c, at(15, 70)));
    c.drag()?.up(mv(c, at(15, 70)));
    expect(c.rec.sels.at(-1)).toEqual([0, 1]); // both notes in the box, added
    for (const tool of ['erase', 'paint', 'stamp'] as Tool[]) {
      const t = makeCtx([note(4, 60), note(8, 62)], tool);
      down(t, 0, at(1, 40), { shift: true });
      expect(t.drag()).toBeTruthy();
      expect(t.rec.gestures).toHaveLength(0); // a marquee is not an edit
    }
  });

  it('Ctrl+Shift+drag on empty extends the selection with the box (FL)', () => {
    const c = makeCtx([note(4, 60), note(8, 62)]);
    down(c, 0, at(5, 60), { ctrl: true }); // Ctrl+click selects the first note
    expect(c.rec.sels.at(-1)).toEqual([0]);
    // the box covers only the second note (x 8.5..15 vs the notes' spans 4..8 and 8..12):
    // a replacing marquee would answer [1], so the additive flag is what this test pins
    down(c, 0, at(8.5, 40), { ctrl: true, shift: true });
    c.drag()?.move(mv(c, at(15, 70)));
    c.drag()?.up(mv(c, at(15, 70)));
    expect(c.rec.sels.at(-1)).toEqual([0, 1]);
  });

  it('a double-click opens the note properties with the clicked note last', () => {
    const c = makeCtx([note(4, 60), note(8, 62)]);
    c.ctx.sel(); // no selection: props for the clicked one
    c.armDbl();
    down(c, 0, at(5, 60));
    expect(c.rec.props).toEqual([0]);
    // with a selection, the clicked note moves last
    const c2 = makeCtx([note(4, 60), note(8, 62)]);
    c2.ctx.setSel(new Set([0, 1]));
    c2.armDbl();
    down(c2, 0, at(9, 62));
    expect(c2.rec.props).toEqual([0, 1]);
  });

  it('a double right-click on a ghost note switches to that channel', () => {
    const c = makeCtx([note(4, 60), note(8, 40, 4, 9)]);
    c.armDbl();
    down(c, 2, at(9, 40));
    expect(c.rec.switched).toEqual([9]);
  });

  it('the keyboard lane: a plain click plays and glides, Ctrl+click selects a pitch', () => {
    const c = makeCtx([note(4, 60), note(8, 60)]);
    down(c, 0, { x: 10, y: (127 - 60) * 18, step: -2.4, key: 60 });
    expect(c.rec.typing[0]).toEqual({ on: true, key: 60, vel: expect.any(Number) });
    expect(c.drag()).toBeTruthy(); // the glide drag is open
    c.drag()?.up(mv(c, { x: 10, y: (127 - 60) * 18, step: -2.4, key: 60 }));
    expect(c.rec.typing.at(-1)).toEqual({ on: false, key: 60, vel: 0 });
    down(c, 0, { x: 10, y: (127 - 60) * 18, step: -2.4, key: 60 }, { ctrl: true });
    expect(c.rec.sels.at(-1)).toEqual([0, 1]); // every note of that pitch
  });

  it('Ctrl+right-drag zooms to a box; a bare Ctrl+right-click goes back a view', () => {
    const c = makeCtx([]);
    down(c, 2, at(8, 60), { ctrl: true });
    c.drag()?.move(mv(c, at(24, 72)));
    c.drag()?.up(mv(c, at(24, 72)));
    expect(c.rec.pushed).toBe(1);
    expect(c.rec.zooms[0].s0).toBeCloseTo(8, 5); // content units: steps across, rows down
    expect(c.rec.zooms[0].s1).toBeCloseTo(24, 5);
    // without a drag and nothing to go back to: the status line says so
    const c2 = makeCtx([]);
    down(c2, 2, at(8, 60), { ctrl: true });
    c2.drag()?.up(mv(c2, at(8.05, 60)));
    expect(c2.rec.says).toContain('No previous view');
  });
});

describe('hover', () => {
  it('cursors: the keyboard lane points, tools speak, Ctrl crosshairs, the stamp previews', () => {
    const notes = [note(4, 60, 8)];
    expect(rollMove(makeCtx(notes).ctx, mv(makeCtx(notes), { x: 10, y: 0, step: -2, key: 60 }))).toBe('pointer');
    const overBody = mv(makeCtx(notes), at(5, 60));
    expect(rollMove(makeCtx(notes).ctx, overBody)).toBe('grab');
    const overEdge = mv(makeCtx(notes), at(11.8, 60));
    expect(rollMove(makeCtx(notes).ctx, overEdge)).toBe('ew-resize');
    expect(rollMove(makeCtx(notes, 'erase').ctx, mv(makeCtx(notes), at(5, 60)))).toBe('not-allowed');
    expect(rollMove(makeCtx(notes, 'select').ctx, mv(makeCtx(notes), at(30, 30)))).toBe('crosshair');
    expect(rollMove(makeCtx(notes, 'stamp').ctx, mv(makeCtx(notes), at(30, 30)))).toBe('copy');
    expect(rollMove(makeCtx(notes).ctx, mv(makeCtx(notes), at(5, 60), { ctrl: true }))).toBe('crosshair');
  });

  it('the stamp hover sets the ghost for the snapped cell and the status preview', () => {
    const c = makeCtx([], 'stamp');
    const cursor = rollMove(c.ctx, mv(c, at(4.4, 60)));
    expect(cursor).toBe('copy');
    expect(c.rec.ghost).toEqual({ s: 4, len: 2, pitches: chordPitches(60, 'min', 0) });
    expect(c.rec.chord).toBe('C4 → Cm · in C Major'); // root, the resulting chord, the in-scale marker
    // off the MIDI range for the chord: no ghost, no crash
    rollMove(c.ctx, mv(c, at(6.4, 127)));
    expect(c.rec.chord).toBe('');
  });

  it('a chord under the pointer names it in the status line', () => {
    const c = makeCtx([note(4, 60), note(4, 63), note(4, 67), note(12, 64)]);
    rollMove(c.ctx, mv(c, at(5, 63)));
    expect(c.rec.chord).toBe('Cm');
    rollMove(c.ctx, mv(c, at(13, 64)));
    expect(c.rec.chord).toBe(''); // a single note is no chord
  });

  it('hover previews keep updating while Ctrl is held; only the cursor is the crosshair', () => {
    const c = makeCtx([note(4, 60), note(4, 63), note(4, 67)], 'stamp');
    rollMove(c.ctx, mv(c, at(4.4, 60), { ctrl: true }));
    expect(c.rec.ghost).toEqual({ s: 4, len: 2, pitches: chordPitches(60, 'min', 0) });
    expect(c.rec.chord).toBe('C4 → Cm · in C Major');
  });

  it('the ghost follows a chord-type change even when the new pitches extend the old', () => {
    const c = makeCtx([], 'stamp');
    rollMove(c.ctx, mv(c, at(4.4, 60))); // Cm triad: [60, 63, 67]
    expect(c.rec.ghost).toEqual({ s: 4, len: 2, pitches: [60, 63, 67] });
    c.rec.stampType = 'min7'; // extends the triad: [60, 63, 67, 70]
    rollMove(c.ctx, mv(c, at(4.4, 60)));
    expect(c.rec.ghost).toEqual({ s: 4, len: 2, pitches: [60, 63, 67, 70] });
  });
});

describe('select tool', () => {
  it('a drag on a note moves it with its selection', () => {
    const c = makeCtx([note(4, 60), note(8, 62)], 'select');
    down(c, 0, at(5, 60));
    c.drag()?.move(mv(c, at(8, 60)));
    expect(c.live[0]).toMatchObject({ step: 7, p: 60 }); // moveNotes snaps the landing
    expect(c.rec.sels.at(-1)).toEqual([0]);
    c.drag()?.up(mv(c, at(8, 60)));
    expect(c.rec.gestures[0].ended).toBe(1);
  });

  it('empty grid starts the marquee and the box selects the notes it covers', () => {
    const c = makeCtx([note(4, 60)], 'select');
    down(c, 0, at(1, 40));
    expect(c.drag()).toBeTruthy();
    c.drag()?.move(mv(c, at(15, 70)));
    c.drag()?.up(mv(c, at(15, 70)));
    expect(c.rec.sels.at(-1)).toEqual([0]);
    expect(c.rec.gestures).toHaveLength(0); // a marquee is not an edit
  });
});

describe('keyboard lane glide', () => {
  it('gliding re-triggers the key under the pointer and releases on up', () => {
    const c = makeCtx([]);
    down(c, 0, { x: 10, y: (127 - 60) * 18, step: -2.4, key: 60 });
    c.drag()?.move(mv(c, { x: 20, y: (127 - 64) * 18, step: -2.4, key: 64 }));
    expect(c.rec.typing).toEqual([
      { on: true, key: 60, vel: expect.any(Number) },
      { on: false, key: 60, vel: 0 },
      { on: true, key: 64, vel: expect.any(Number) },
    ]);
    c.drag()?.up(mv(c, { x: 20, y: (127 - 64) * 18, step: -2.4, key: 64 }));
    expect(c.rec.typing.at(-1)).toEqual({ on: false, key: 64, vel: 0 });
  });
});





describe('quick mute: double right-click on empty grid, hold and sweep (FL)', () => {
  /** A right-click on empty grid: press, release in place (deletes nothing). */
  const emptyClick = (c: ReturnType<typeof makeCtx>, p: Pt) => { down(c, 2, p); c.drag()?.up(mv(c, p)); };
  afterEach(() => vi.restoreAllMocks());

  it('the second press sweeps: every note it crosses is muted, one undo step, nothing deleted', () => {
    const c = makeCtx([note(4, 60), note(8, 60), note(12, 60), note(20, 64)]);
    emptyClick(c, at(1, 60));
    expect(c.rec.gestures).toHaveLength(1); // the first click's delete gesture (empty)
    down(c, 2, at(1, 60));
    c.drag()?.move(mv(c, at(6, 60)));
    // live feedback: the first note is muted while the button is still down
    expect(c.live[0].muted).toBe(true);
    c.drag()?.move(mv(c, at(14, 60)));
    c.drag()?.up(mv(c, at(14, 60)));
    const g = c.rec.gestures.at(-1)!;
    expect(g.label).toBe('Mute notes');
    expect(g.ended).toBe(1);
    expect(c.rec.gestures).toHaveLength(2);
    expect(c.live).toHaveLength(4);
    expect(c.live.map(n => !!n.muted)).toEqual([true, true, true, false]);
    expect(c.rec.says.at(-1)).toBe('Muted 3 notes');
  });

  it('starting on a muted note unmutes everything the sweep crosses', () => {
    const c = makeCtx([{ ...note(4, 60), muted: true }, { ...note(8, 60), muted: true }, note(12, 60)]);
    emptyClick(c, at(1, 60));
    down(c, 2, at(1, 60));
    c.drag()?.move(mv(c, at(14, 60)));
    c.drag()?.up(mv(c, at(14, 60)));
    // the first crossed note was muted: the sweep unmutes, and a sounding note carries no key
    expect(c.live.map(n => 'muted' in n)).toEqual([false, false, false]);
    expect(c.rec.says.at(-1)).toBe('Unmuted 2 notes');
  });

  it('a fast sweep mutes the notes between two far-apart reported points too', () => {
    const col = [60, 58, 56, 54, 52].map(k => note(4, k));
    const c = makeCtx(col);
    emptyClick(c, at(4.5, 62));
    down(c, 2, at(4.5, 62));
    c.drag()?.move(mv(c, at(4.5, 50)));
    c.drag()?.up(mv(c, at(4.5, 50)));
    expect(c.live.every(n => n.muted)).toBe(true);
  });

  it('a second press on a note deletes it: a right press on a note never mutes', () => {
    const c = makeCtx([note(4, 60), note(12, 60)]);
    emptyClick(c, at(3.9, 60)); // just left of the note, within the double-click slop
    down(c, 2, at(4.05, 60));
    c.drag()?.up(mv(c, at(4.05, 60)));
    expect(c.live.map(n => n.step)).toEqual([12]);
    expect(c.live.some(n => n.muted)).toBe(false);
  });

  it('a right-click that deleted something does not arm: the next quick stroke deletes again', () => {
    const c = makeCtx([note(4, 60), note(12, 60), note(16, 60)]);
    down(c, 2, at(4.5, 60)); c.drag()?.up(mv(c, at(4.5, 60))); // deletes the first note
    down(c, 2, at(4.5, 60)); // same spot, at once: still the eraser
    c.drag()?.move(mv(c, at(17, 60)));
    c.drag()?.up(mv(c, at(17, 60)));
    expect(c.live).toEqual([]);
  });

  it('a right-drag over empty grid does not arm either', () => {
    const c = makeCtx([note(12, 60)]);
    down(c, 2, at(1, 60)); c.drag()?.move(mv(c, at(3, 60))); c.drag()?.up(mv(c, at(3, 60)));
    down(c, 2, at(3, 60)); c.drag()?.move(mv(c, at(13, 60))); c.drag()?.up(mv(c, at(13, 60)));
    expect(c.live).toEqual([]);
  });

  it('too slow or too far away: the second press is a plain right-click / right-drag (deletes)', () => {
    let now = 1000;
    vi.spyOn(performance, 'now').mockImplementation(() => now);
    const c = makeCtx([note(4, 60), note(8, 60)]);
    emptyClick(c, at(1, 60));
    now += 400;
    down(c, 2, at(1, 60)); c.drag()?.move(mv(c, at(6, 60))); c.drag()?.up(mv(c, at(6, 60)));
    expect(c.live.map(n => n.step)).toEqual([8]);
    emptyClick(c, at(1, 60));
    down(c, 2, at(1, 62)); c.drag()?.move(mv(c, at(10, 60))); c.drag()?.up(mv(c, at(10, 60)));
    expect(c.live).toEqual([]);
  });

  it('a third press after the sweep is a plain right-click again', () => {
    const c = makeCtx([note(4, 60), note(12, 60)]);
    emptyClick(c, at(1, 60));
    down(c, 2, at(1, 60)); c.drag()?.up(mv(c, at(1, 60))); // the sweep, released at once: nothing changes
    expect(c.live.some(n => n.muted)).toBe(false);
    expect(c.rec.says.at(-1)).toBe('Mute sweep crossed no notes');
    down(c, 2, at(1, 60)); c.drag()?.move(mv(c, at(5, 60))); c.drag()?.up(mv(c, at(5, 60)));
    expect(c.live.map(n => n.step)).toEqual([12]);
  });

  it('works with the stamp tool too (its right button erases chords)', () => {
    const c = makeCtx([note(4, 60), note(4, 64)], 'stamp');
    emptyClick(c, at(1, 70)); // an empty column: the stamp eraser deletes nothing
    down(c, 2, at(1, 70)); c.drag()?.move(mv(c, at(4.5, 70))); c.drag()?.move(mv(c, at(4.5, 58))); c.drag()?.up(mv(c, at(4.5, 58)));
    expect(c.live.filter(n => n.muted)).toHaveLength(2);
  });

  it('only the shown channel is muted; ghosts of other channels are left alone', () => {
    const c = makeCtx([note(4, 60), note(4, 60, 4, 9)]);
    emptyClick(c, at(1, 60));
    down(c, 2, at(1, 60)); c.drag()?.move(mv(c, at(10, 60))); c.drag()?.up(mv(c, at(10, 60)));
    expect(c.live.map(n => !!n.muted)).toEqual([true, false]);
  });
});

describe('Alt+M / Alt+Shift+M on notes (muteNotes)', () => {
  const ns = [note(0, 60), { ...note(4, 60), muted: true }, note(8, 60)];
  it('Alt+M mutes the notes, or unmutes them when all of them are muted already', () => {
    const a = muteNotes(ns, [0, 1]);
    expect(a).toMatchObject({ on: true, changed: 1 });
    expect(a.notes.map(n => !!n.muted)).toEqual([true, true, false]);
    const b = muteNotes(a.notes, [0, 1]);
    expect(b).toMatchObject({ on: false, changed: 2 });
    expect(b.notes.map(n => 'muted' in n)).toEqual([false, false, false]);
  });
  it('Alt+Shift+M only unmutes; untouched notes stay the same objects', () => {
    const r = muteNotes(ns, [0, 1, 2], false);
    expect(r).toMatchObject({ on: false, changed: 1 });
    expect(r.notes[0]).toBe(ns[0]);
  });
});

it('only sends note moves when the snapped time or key changes, including a return to the start', () => {
  const c = makeCtx([note(4, 60)]);
  down(c, 0, at(5, 60));
  for (const x of [6, 6.1, 6.3]) c.drag()?.move(mv(c, at(x, 60)));
  c.drag()?.move(mv(c, at(6.3, 61)));
  c.drag()?.move(mv(c, at(5, 60)));
  expect(c.rec.gestures[0].opss.map(([n]) => [n.step, n.p])).toEqual([[5, 60], [5, 61], [4, 60]]);
});
