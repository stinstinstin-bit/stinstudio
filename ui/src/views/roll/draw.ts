// The draw and paint tools (P/B): moving and resizing notes (with Shift-clone and the axis
// locks), painting many notes in one sweep, and the empty-grid create that starts every note.
import { t } from '../../lib/i18n';
import { cloneNotes } from '../../lib/noteClone';
import { keyOf, notesText, resizeNotes, snapStep } from '../../lib/pattern';
import { MAX_STEP } from '../../lib/rollEdit';
import { lockKey, moveLocked } from '../../lib/scaleLock';
import type { Note } from '../../api/types';
import { noteShape, velProp, unitOf, grewSay, type Mods, type Pt, type RollCtx, type RollGesture, type RollPtr, type RollMove, type RollTool } from './types';

/** Drags notes `idx` (the last one leads). `clone`: Shift+drag — once the pointer really
 * moves, copies of the notes are made and moved instead (originals stay), one undo step;
 * released without moving, `clone` (the click) runs instead. `drawn`: the copies are the
 * drawing tool's pick (no stretch handle), like the pencil's own note. */
export function moveDrag(ctx: RollCtx, e: RollPtr, idx0: number[], mode: 'move' | 'resize', g?: RollGesture, clone?: () => void, drawn = false) {
  let idx = idx0;
  let orig = ctx.notes().slice();
  const p0 = e.p, lead = orig[idx[idx.length - 1]] ?? orig[idx[0]];
  let gest = clone ? null : g ?? ctx.gest(mode === 'move' ? t('b.pe.gestMove') : t('b.pe.gestLen'));
  let lastKey = keyOf(lead, ctx.ch()), moved = false;
  let lastStep = 0, lastPitch = 0;
  let lastResize = orig;
  // Axis lock (FL): Shift pressed after the drag started = time only, Ctrl = pitch only. Held
  // at pointer-down they keep their meaning (clone / select) and lock nothing.
  const shift0 = e.shift, ctrl0 = e.ctrl;
  let mods = { shift: shift0, ctrl: ctrl0 }, lastMove: RollMove | null = null, lockSaid = '';
  const run = (m: RollMove) => {
    lastMove = m;
    const q = m.p;
    if (!moved && Math.hypot(q.x - p0.x, q.y - p0.y) < 3) return;
    if (!moved && clone) {
      const r = cloneNotes(orig, idx);
      orig = lastResize = r.notes; idx = r.idx;
      gest = ctx.gest(t('b.pe.gestClone'));
      gest.update([ctx.notesOp(orig)]);
      ctx.setSel(new Set(idx), drawn); // after the copies exist: the selection drops indices that do not
      ctx.say(t('b.pe.cloning', { x: notesText(idx.length) }));
    }
    if (!moved) ctx.setDragCursor(mode === 'move' ? 'grabbing' : 'ew-resize');
    moved = true;
    if (!gest) return;
    const lockPitch = mode === 'move' && mods.shift && !shift0, lockTime = mode === 'move' && mods.ctrl && !ctrl0;
    const lock = lockTime ? 'time' : lockPitch ? 'pitch' : '';
    if (lock && lock !== lockSaid) ctx.say(t(lockTime ? 'b.pr.lockTime' : 'b.pr.lockPitch'));
    lockSaid = lock;
    const dKey = lockPitch ? 0 : q.key - p0.key;
    const unit = unitOf(ctx, m), delta = lockTime ? 0 : q.step - p0.step;
    let notes: Note[];
    if (mode === 'move') {
      // Pointer events and auto-scroll ticks inside a snap cell need no new pattern.
      const step = snapStep(delta, unit);
      if (step === lastStep && dKey === lastPitch) return;
      lastStep = step;
      lastPitch = dKey;
      notes = moveLocked(orig, idx, delta, dKey, unit, ctx.ch(), ctx.scaleLock());
    } else {
      // Ends snap independently. An off-grid chord can change even if the lead didn't.
      notes = resizeNotes(orig, idx, delta, unit);
      if (idx.every(i => notes[i].len === lastResize[i].len && notes[i].trig === lastResize[i].trig)) return;
      lastResize = notes;
    }
    gest.update([ctx.notesOp(notes)]);
    const ln = notes[idx[idx.length - 1]];
    if (ln) ctx.setLastLen(ln.len, !!ln.trig);
    if (mode === 'move' && ln && keyOf(ln, ctx.ch()) !== lastKey) { lastKey = keyOf(ln, ctx.ch()); ctx.hold(lastKey, ln.v ?? 1); }
  };
  const es = ctx.autoScroll(run, mode === 'resize' ? { x: true } : undefined);
  // a modifier pressed or released without moving the mouse applies at once
  const unmods = ctx.bindMods(m => {
    if (m.shift === mods.shift && m.ctrl === mods.ctrl) return;
    mods = m;
    if (lastMove) run(lastMove);
  });
  ctx.beginDrag({ frame: true }, m => { mods = { shift: m.shift, ctrl: m.ctrl }; run(m); if (moved) es.move(m); }, () => {
    if (moved) ctx.setDragCursor(null);
    unmods();
    es.stop();
    ctx.hold(null); // the held audition ends with the button
    gest?.end(); if (!moved) clone?.();
  });
}

/** Paint (B): further cells keep writing notes of the last touched length while held. */
export function paintDrag(ctx: RollCtx, e: RollPtr, g: RollGesture, startNotes: Note[]) {
  let notes = startNotes;
  const p0 = e.p;
  let lastCell = Math.round(p0.step / (unitOf(ctx, e) || 1)), moved = false;
  const run = (m: RollMove) => {
    const q = m.p, u = unitOf(ctx, m) || 1, cell = Math.round(q.step / u);
    if (Math.hypot(q.x - p0.x, q.y - p0.y) >= 3) moved = true;
    const shape = noteShape(ctx);
    if (cell === lastCell || q.step < 0 || q.step + shape.len > MAX_STEP) return;
    lastCell = cell;
    const s = cell * u;
    if (notes.some(n => n.ch === ctx.ch().id && Math.abs(n.step - s) < 1e-3)) return;
    notes = [...notes, { ch: ctx.ch().id, step: s, ...shape, p: lockKey(q.key, ctx.scaleLock()), ...velProp(ctx) }];
    g.update([ctx.notesOp(notes)]);
  };
  const es = ctx.autoScroll(run);
  ctx.beginDrag({ cursor: 'copy' }, m => { run(m); if (moved) es.move(m); }, () => { es.stop(); g.end(); });
}

/** A note under the pointer: the selection with it last. */
const dragIdx = (ctx: RollCtx, i: number, ownChannelToo: boolean) =>
  ctx.sel().has(i)
    ? [...ctx.sel()].filter(k => k !== i && (!ownChannelToo || ctx.notes()[k]?.ch === ctx.ch().id)).concat(i)
    : [i];

const noteToolDown = (ctx: RollCtx, e: RollPtr, i: number, paint: boolean, lenDraw = false) => {
  // just past a note's end (empty grid): its length handle, not a new note — unless Shift
  // asked for the length-draw, which FL answers with a new note on any empty grid
  if (i < 0 && !lenDraw) i = ctx.edgeAfter(e.p.key, e.p.x);
  if (i >= 0) {
    const n = ctx.notes()[i];
    ctx.setLastLen(n.len, !!n.trig);
    ctx.setLastVel(n.v ?? 1);
    const idx = dragIdx(ctx, i, false);
    if (!ctx.sel().has(i)) ctx.setSel(new Set([i]), true);
    if (ctx.edgeHit(i, e.p.x)) return moveDrag(ctx, e, idx, 'resize');
    ctx.hold(keyOf(n, ctx.ch()), n.v ?? 1);
    return moveDrag(ctx, e, idx, 'move');
  }
  // a new note: the grid line nearest the pointer (past a cell's middle, the next one), the
  // row's key. The length is the last touched one's — or one grid step for the Shift-draw,
  // where the drag sets it (FL); slide mode still draws slide notes.
  const s = snapStep(e.p.step, unitOf(ctx, e)), key = lockKey(e.p.key, ctx.scaleLock());
  // rounding up can land the start just right of the pointer, on a note already there: a
  // second click grabs that note instead of stacking a duplicate on it
  const same = ctx.notes().findIndex(n => n.ch === ctx.ch().id && keyOf(n, ctx.ch()) === key && Math.abs(n.step - s) < 1e-6);
  if (same >= 0 && !lenDraw) return noteToolDown(ctx, e, same, paint);
  const u = ctx.snap() || 1;
  const shape = lenDraw
    ? (ctx.slideMode() ? { len: u, trig: false, slide: true as const } : { len: u, trig: false })
    : noteShape(ctx);
  if (s < 0 || s + shape.len > MAX_STEP) return;
  const n: Note = { ch: ctx.ch().id, step: s, ...shape, p: key, ...velProp(ctx) };
  const notes = [...ctx.notes(), n];
  const lenBefore = ctx.pt().len;
  const g = ctx.gest(paint ? t('b.pe.gestPaint') : t('b.pe.gestNew'));
  g.update([ctx.notesOp(notes)]);
  grewSay(ctx, lenBefore);
  ctx.setSel(new Set([notes.length - 1]), true);
  // heard at the velocity it is written with, for as long as the button is held
  if (paint) ctx.audition(key, ctx.lastVel()); else ctx.hold(key, ctx.lastVel());
  if (lenDraw) return lenFollowDrag(ctx, e, g, notes.length - 1, notes);
  if (paint) return paintDrag(ctx, e, g, notes);
  moveDrag(ctx, e, [notes.length - 1], 'move', g);
};

/** The length drag of a note drawn with Shift+drag (FL): its end follows the pointer, snapped
 * to the grid (Alt = free), never shorter than one grid unit — a 1/64 with Alt, like every
 * resize (`resizeNotes`). The start and the row stay put. It shares the create's gesture, so
 * click and drag close as one undo step, and the drawn length becomes the last touched one
 * (a Shift+click without a drag leaves the previous default, as any create does). */
function lenFollowDrag(ctx: RollCtx, e: RollPtr, g: RollGesture, i: number, startNotes: Note[]) {
  let notes = startNotes;
  const p0 = e.p, start = notes[i].step;
  let moved = false;
  const run = (m: RollMove) => {
    const q = m.p;
    if (!moved && Math.hypot(q.x - p0.x, q.y - p0.y) < 3) return;
    if (!moved) { moved = true; ctx.setDragCursor('ew-resize'); }
    const u = unitOf(ctx, m), min = u || 0.25;
    const end = Math.max(snapStep(q.step, u), start + min);
    const len = Math.min(end - start, MAX_STEP - start);
    ctx.setLastLen(len, false);
    if (len === notes[i].len) return;
    notes = notes.slice();
    notes[i] = { ...notes[i], len };
    g.update([ctx.notesOp(notes)]);
  };
  const es = ctx.autoScroll(run, { x: true });
  ctx.beginDrag({ frame: true }, m => { run(m); if (moved) es.move(m); }, () => {
    if (moved) ctx.setDragCursor(null);
    es.stop();
    ctx.hold(null); // the held audition ends with the button
    g.end();
  });
}

/** Over a note: grab, on its right edge resize; empty grid: the copy cursor (a click writes). */
const noteToolCursor = (ctx: RollCtx, p: Pt, _m: Mods, i: number) =>
  i >= 0 ? (ctx.edgeHit(i, p.x) ? 'ew-resize' : 'grab') : ctx.edgeAfter(p.key, p.x) >= 0 ? 'ew-resize' : 'copy';

/** Draw (P): place and shape notes. */
export const drawTool: RollTool = {
  id: 'draw',
  cursor: noteToolCursor,
  down(ctx, e, i) { noteToolDown(ctx, e, i, false); },
};

/** Paint (B): draw that keeps note-ing as it sweeps. */
export const paintTool: RollTool = {
  id: 'paint',
  cursor: noteToolCursor,
  down(ctx, e, i) { noteToolDown(ctx, e, i, true); },
};

/** FL Draw: Shift+drag on empty grid draws a new note whose length follows the drag
 * (Shift+click leaves one grid step). The dispatch sends only the draw tool here. */
export const lenDrawDown = (ctx: RollCtx, e: RollPtr) => noteToolDown(ctx, e, -1, false, true);
