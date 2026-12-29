// Canvas rendering of the pattern windows: the Channel Rack step grid and graph editor, the
// velocity lane and the piano roll. Static parts (cell backgrounds, key rows, grid lines, the keyboard) are cached
// offscreen in `Layer`s keyed by geometry and theme; notes are drawn on top on change only.
import type { IndexedNote } from './roll/notes';
import type { RackRows } from '../lib/rack';
import { shadeBands, shadeUnit } from '../lib/gridShade';
import type { AutoPoint, Channel, Id, Note, Pattern } from '../api/types';
import { valueAt } from '../lib/automation';
import { t } from '../lib/i18n';
import { mix, skin } from '../lib/color';
import { BEAT_GAP, edgeX, gridW, inScale, keyOf, loop16Of, noteWidth, stepAt, stepX, panOf, velOf } from '../lib/pattern';
import { isBlack, noteName } from '../lib/pitch';
import type { Layer } from '../ui/frameLoop';
import { dprOf } from '../ui/surfaces';
import { accent, rgba, T, theme, font, gridShadeFloor } from '../ui/theme';
import { FINE_MAX, fineOf } from '../lib/rollEdit';

/** How a muted note (the Piano roll's Mute) shows in the Channel rack: there, but faint. */
const MUTED_ALPHA = 0.3;

const MONO8 = font('600 11px');
const MONO9 = font('500 11px');
const SANS10 = font('500 11px');

function rr(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  r = Math.max(0, Math.min(r, w / 2, h / 2));
  if (typeof g.roundRect === 'function') { g.roundRect(x, y, w, h, r); return; }
  g.moveTo(x + r, y); g.arcTo(x + w, y, x + w, y + h, r); g.arcTo(x + w, y + h, x, y + h, r); g.arcTo(x, y + h, x, y, r); g.arcTo(x, y, x + w, y, r); g.closePath();
}

/**
 * Step-grid geometry: cell width, scroll offsets (px), row height, rows, `end` = the pattern's
 * steps and `steps` = the steps shown (the pattern plus one greyed bar: a click there extends it).
 */
export interface RackGeo { cw: number; sx: number; sy: number; rh: number; steps: number; end: number; rows: number; /** a step button's inset in its cell (half the gap between buttons) */ pad: number }

const STEP_VPAD = 7, STEP_R = 2;
/** Unlit step colours: alternating groups of four (beats), like FL's. */
function stepOff(s: number) {
  // the two beat groups stay visibly apart, but not as stripes: the old gap read as even and odd bars
  return mix(T.fg5, Math.floor(s / 4) % 2 ? (theme.light ? 18 : 17) : (theme.light ? 27 : 28), T.bg2);
}
/** A lit step: the accent for every channel (the channel color is the row's strip); velocity = strength.
 *  A muted or solo-excluded channel dims toward mid grey, and keeps its velocity shape. `mix` takes hex
 *  tokens only (a blend of a blend was an `rgb()` string, parsed as garbage: the muted notes went black
 *  on dark and near-background on light), so both ends are blended from the tokens directly. */
export function stepOn(v: number, dim: boolean) {
  if (!dim) return mix(accent.color, Math.round(58 + 42 * v), T.bg7);
  // a muted channel is gray and fades back, but its steps stay readable (≥ 3:1, tested per theme)
  return mix(T.fg6, Math.round(82 + 6 * v), T.bg7);
}

/** Cell backgrounds, bar lines, the greyed extra bar. Cached: depends only on geometry and theme. */
function rackBg(g: CanvasRenderingContext2D, W: number, H: number, G: RackGeo) {
  const s0 = Math.max(0, stepAt(G.sx, G.cw)), s1 = Math.min(G.steps - 1, stepAt(G.sx + W, G.cw));
  const r0 = Math.max(0, Math.floor(G.sy / G.rh)), r1 = Math.min(G.rows - 1, Math.ceil((G.sy + H) / G.rh));
  for (let r = r0; r <= r1; r++) {
    const y = r * G.rh - G.sy;
    for (let s = s0; s <= s1; s++) {
      const x = stepX(s, G.cw) - G.sx;
      g.globalAlpha = s >= G.end ? 0.35 : 1;
      g.fillStyle = stepOff(s);
      g.beginPath(); rr(g, x + G.pad, y + STEP_VPAD, G.cw - 2 * G.pad, G.rh - 2 * STEP_VPAD, STEP_R); g.fill();
      g.strokeStyle = T.line3; g.lineWidth = 1; g.stroke();
    }
  }
  g.globalAlpha = 1;
  // bar lines; the pattern's end a little stronger
  const h = Math.min(H, G.rows * G.rh - G.sy);
  for (let s = Math.ceil(s0 / 16) * 16; s <= s1 + 1; s += 16) {
    if (s <= 0 || s >= G.steps) continue;
    g.fillStyle = s === G.end ? T.line3 : T.line2;
    g.fillRect(Math.round(stepX(s, G.cw) - G.sx - BEAT_GAP / 2) - 0.5, 0, 1, h);
  }
}

/** The loop end's colour: a bright yellow that reads on every channel colour and theme. */
const LOOP_LINE = () => (T.amber);

/**
 * A row's lane-length handle as the rack shows it: the row, the lane step it sits after, and
 * whether it is being dragged (or only hovered). Drawn over the row's end — the loop's end, or
 * the pattern's when the row has no loop.
 */
export interface LaneHandle { row: number; at: number; drag: boolean }

/** A lane row's own step cells (its step size is not a 16th): the shared 16th background is cleared under it. */
function laneCells(g: CanvasRenderingContext2D, W: number, G: RackGeo, y: number, u: number) {
  g.clearRect(0, y, W, G.rh);
  const k0 = Math.max(0, Math.floor(stepAt(G.sx, G.cw) / u)), k1 = Math.ceil(G.steps / u);
  for (let k = k0; k < k1; k++) {
    const s = k * u, x = stepX(s, G.cw) - G.sx;
    if (x > W) break;
    g.globalAlpha = s >= G.end - 1e-4 ? 0.35 : 1;
    g.fillStyle = stepOff(Math.floor(s + 1e-4));
    g.beginPath(); rr(g, x + G.pad, y + STEP_VPAD, Math.max(3, u * G.cw - 2 * G.pad), G.rh - 2 * STEP_VPAD, STEP_R); g.fill();
  }
  g.globalAlpha = 1;
}

export function drawRack(g: CanvasRenderingContext2D, W: number, H: number, G: RackGeo, layer: Layer, rows: RackRows, chans: Channel[], selCh: Id | null, anySolo: boolean, handle: LaneHandle | null = null, hints: Map<Id, number[]> | null = null) {
  g.clearRect(0, 0, W, H);
  const bg = layer.get(W, H, ['rack', G.cw, G.pad, G.sx, G.sy, G.rh, G.steps, G.end, G.rows].join('|'), (gg, w, h) => rackBg(gg, w, h, G), dprOf(g.canvas));
  g.drawImage(bg, 0, 0, W, H);
  const r0 = Math.max(0, Math.floor(G.sy / G.rh)), r1 = Math.min(chans.length - 1, Math.ceil((G.sy + H) / G.rh));
  for (let r = r0; r <= r1; r++) {
    const c = chans[r], y = r * G.rh - G.sy;
    const dim = c.mute || (anySolo && !c.solo);
    // a lane with its own step size (1/8T, 1/32 …): its cells are as wide as they last, so its
    // hits line up in time with every other row
    const lane = rows.get(c.id);
    if (!lane) continue;
    const { notes, unit: u, loop } = lane;
    const vpad = lane.roll ? 5 : STEP_VPAD; // Retain the full height of melodic previews.
    if (Math.abs(u - 1) > 1e-6) laneCells(g, W, G, y, u);
    if (c.id === selCh) { g.fillStyle = rgba(T.ink, 0.05); g.fillRect(0, y, W, G.rh); }
    // a muted or solo-excluded row fades back as a whole: its beat groups flatten toward the
    // background (lit steps are drawn over this, so they keep their own dim)
    if (dim) { g.fillStyle = rgba(T.bg2, 0.4); g.fillRect(0, y, W, G.rh); }
    // FL 20.1's channel looping: the tail dims and a line in the channel's colour marks the
    // loop's end, on every kind of row — steps, a mini roll, or an empty looped channel
    // the loop's end: one bright line (FL's looping channel), and the tiles past it greyed out —
    // they do not play; a step lit there stretches the loop to it
    const loopEnd = () => {
      if (!(loop > 0)) return;
      const x = edgeX(loop, G.cw) - G.sx;
      g.fillStyle = rgba(T.bg2, theme.light ? 0.72 : 0.78);
      g.fillRect(x, y, W, G.rh);
      g.fillStyle = LOOP_LINE();
      g.fillRect(x - 1, y + 1, 2, G.rh - 2);
    };
    loopEnd();
    const hx = () => handleX(handle!.at * u, G, W);
    if (handle?.row === r) drawHandle(g, G, y, c.color, hx(), handle);
    // the guided start's cells still to click: an outline in the channel's colour
    const hint = hints?.get(c.id);
    if (hint) {
      g.save();
      g.strokeStyle = skin(c.color); g.lineWidth = 1.5;
      g.fillStyle = T.fgHi; g.font = MONO9; g.textAlign = 'center'; g.textBaseline = 'middle';
      for (const st of hint) {
        const x = stepX(st, G.cw) - G.sx;
        if (x > W || x + G.cw < 0) continue;
        g.beginPath(); rr(g, x + G.pad + 1, y + vpad + 1, Math.max(3, G.cw - 2 * G.pad - 2), G.rh - 2 * vpad - 2, STEP_R); g.stroke();
        g.fillText(String(st + 1), x + G.cw / 2, y + G.rh / 2);
      }
      g.restore();
    }
    if (!notes.length) continue;
    if (lane.roll) {
      // more than steps (lengths, chords): a mini piano roll over the pattern; a click opens the Piano roll
      let lo = Infinity, hi = -Infinity;
      for (const n of notes) {
        const key = keyOf(n, c);
        lo = Math.min(lo, key);
        hi = Math.max(hi, key);
      }
      // the key range always fits the row: a wide range squeezes the keys, never spills into the next channel
      const span = hi - lo + 1, ih = G.rh - 2 * vpad, nh = Math.min(4, ih / span);
      const top = y + vpad + (ih - nh * span) / 2;
      g.fillStyle = T.bg2; g.beginPath(); rr(g, -G.sx, y + vpad - 1, gridW(G.end, G.cw), G.rh - 2 * vpad + 2, 2); g.fill();
      g.strokeStyle = rgba(T.line3, 0.62); g.lineWidth = 1;
      g.beginPath(); rr(g, .5 - G.sx, y + vpad - .5, gridW(G.end, G.cw) - 1, ih + 1, 3); g.stroke();
      // the mini roll's background painted over the row's early boundary: redraw the tail
      // dim and the loop line above it
      loopEnd();
      g.save(); g.beginPath(); g.rect(0, y + vpad, W, ih); g.clip();
      for (const n of notes) {
        const x = stepX(n.step, G.cw) - G.sx, w = Math.max(2, stepX(n.step + n.len, G.cw) - G.sx - x - 1);
        if (x > W || x + w < 0) continue;
        // a muted note (Piano roll Mute) stays visible, faint: it does not play
        g.globalAlpha = n.muted ? MUTED_ALPHA : 1;
        g.fillStyle = stepOn(velOf(n), dim);
        g.fillRect(x, top + (hi - keyOf(n, c)) * nh, w, Math.max(1.5, nh - 0.5));
        g.globalAlpha = 1;
      }
      // the loop's repeats, faint like the step rows show them
      if (loop > 0) {
        const cell = notes.filter(n => n.step < loop - 1e-4 && !n.muted);
        for (let k = 1; ; k++) {
          const s0 = k * loop;
          if (s0 >= G.end) break;
          if (stepX(s0, G.cw) - G.sx > W) break;
          for (const n of cell) {
            if (n.step + s0 >= G.end - 1e-4) continue;
            const x = stepX(n.step + s0, G.cw) - G.sx, w = Math.max(2, stepX(n.step + n.len + s0, G.cw) - G.sx - x - 1);
            if (x > W || x + w < 0) continue;
            g.globalAlpha = 0.38;
            g.fillStyle = stepOn(velOf(n), dim);
            g.fillRect(x, top + (hi - keyOf(n, c)) * nh, w, Math.max(1.5, nh - 0.5));
            g.globalAlpha = 1;
          }
        }
      }
      g.restore();
      continue;
    }
    // a trigger off the grid (a triplet) sits at its place inside the cell, as wide as the gap to the next one
    const spans = lane.spans();
    notes.forEach((n, i) => {
      const x = stepX(n.step, G.cw) - G.sx, cw = G.cw * spans[i];
      if (x > W || x + cw < 0) return;
      g.globalAlpha = n.muted ? MUTED_ALPHA : 1;
      g.fillStyle = stepOn(velOf(n), dim);
      g.beginPath(); rr(g, x + G.pad, y + vpad, Math.max(3, cw - 2 * G.pad), G.rh - 2 * vpad, Math.min(STEP_R, cw / 4)); g.fill();
      // a step with its own key (graph editor): its note name, or a tick when the cell is narrow
      if (n.p != null && n.p !== c.root) {
        g.fillStyle = T.onFill;
        if (cw >= 18) { g.font = MONO8; g.textAlign = 'center'; g.textBaseline = 'middle'; g.fillText(noteName(n.p), x + cw / 2, y + G.rh / 2 + 1); }
        else g.fillRect(x + cw / 2 - 1, y + G.rh - vpad - 4, 2, 2);
      }
      g.globalAlpha = 1;
    });
    // the tiles past a loop stay greyed out, as in FL: the yellow line says where the cell repeats
    // the hovered or dragged handle stays above the steps it sits between
    if (handle?.row === r) drawHandle(g, G, y, c.color, hx(), handle);
  }
}

/** The lane handle's x on screen (px) for a row end after `s` 16ths: kept inside the canvas when the row ends at its edge. */
export const handleX = (s: number, G: RackGeo, W: number) => Math.min(edgeX(s, G.cw) - G.sx, W - 3);
/** Whether a row end after `s` 16ths is on screen: a handle scrolled out of view is not pinned to the edge and grabbed there. */
export const handleShown = (s: number, G: RackGeo, W: number) => edgeX(s, G.cw) - G.sx <= W + BEAT_GAP;

/** The lane-length handle: a grip in the channel's colour at the row's end; dragged, with the step count beside it. */
function drawHandle(g: CanvasRenderingContext2D, G: RackGeo, y: number, _color: string, x: number, h: LaneHandle) {
  const color = LOOP_LINE();
  g.fillStyle = skin(color);
  g.beginPath(); rr(g, x - 3, y + 3, 6, G.rh - 6, 2); g.fill();
  g.fillStyle = rgba(T.onBand, 0.45);
  for (const dy of [-3, 0, 3]) g.fillRect(x - 1.5, y + G.rh / 2 + dy - 0.5, 3, 1);
  if (!h.drag) return;
  const label = String(h.at);
  g.font = MONO9;
  const w = g.measureText(label).width + 8;
  g.fillStyle = skin(color); g.beginPath(); rr(g, x + 6, y + G.rh / 2 - 7, w, 14, 3); g.fill();
  g.fillStyle = T.onBand; g.textAlign = 'left'; g.textBaseline = 'middle';
  g.fillText(label, x + 10, y + G.rh / 2 + 0.5);
}

/** A row whose playhead is not the pattern's 16th: a looped row (its cell wraps) or a lane with its own step size. */
export interface LaneRow { row: number; /** loop in 16ths, 0 = none */ loop: number; /** lane step in 16ths */ u: number }
/** The lane cell (its start in 16ths) a row plays at pattern position `pos` (16ths, fractional). */
export const laneCellAt = (pos: number, l: LaneRow) => { const p = l.loop > 0 ? pos % l.loop : pos; return Math.floor(p / l.u + 1e-6) * l.u; };

/** The playhead column of the step grid (separate overlay canvas, redrawn only when a cell changes).
 * `pos`: the pattern position in 16ths (fractional); `laneRows`: rows that show their own cell
 * (looped, or a lane step size other than 1/16). */
export function drawRackHead(g: CanvasRenderingContext2D, W: number, H: number, G: RackGeo, pos: number, laneRows: LaneRow[] = []) {
  g.clearRect(0, 0, W, H);
  if (pos < 0) return;
  const step = Math.floor(pos + 1e-6);
  const x = stepX(step, G.cw) - G.sx, h = Math.min(H, G.rows * G.rh - G.sy);
  g.fillStyle = rgba(T.playhead, theme.light ? 0.10 : 0.09);
  g.fillRect(x, 0, G.cw, h);
  g.fillStyle = rgba(T.playhead, 0.55);
  g.fillRect(x + 1, 0, G.cw - 2, 2);
  for (const l of laneRows) {
    const y = l.row * G.rh - G.sy;
    if (y + G.rh < 0 || y > H) continue;
    g.clearRect(0, y, W, G.rh);
    const cx = stepX(laneCellAt(pos, l), G.cw) - G.sx, cw = l.u * G.cw;
    g.fillStyle = rgba(T.playhead, theme.light ? 0.10 : 0.09);
    g.fillRect(cx, y + 1, cw, G.rh - 2);
    g.fillStyle = rgba(T.playhead, 0.55);
    g.fillRect(cx + 1, y + 1, cw - 2, 2);
  }
}

interface RackGraph {
  cw: number; sx: number; steps: number; notes: readonly Note[]; color: string; unit: number;
  /** Absent on mini rolls, where bars follow note positions instead of cells. */
  spans?: readonly number[];
}

export function drawLane(g: CanvasRenderingContext2D, W: number, H: number, o: RackGraph & {
  muted: boolean;
  /** What a bar shows, 0..1 (default: the velocity); `bipolar` bars grow from the centre line (pan). */
  value?: (n: Note) => number; bipolar?: boolean;
}) {
  g.clearRect(0, 0, W, H);
  const top = 6, bh = H - top - 3;
  const valueOf = o.value ?? velOf, mid = top + bh / 2;
  const endX = Math.min(W, gridW(o.steps, o.cw) - o.sx);
  g.fillStyle = T.vizPanel; g.fillRect(0, 0, W, H);
  g.fillStyle = T.viz; g.fillRect(0, 0, endX, H);
  g.fillStyle = T.vizGrid2;
  for (const f of [0.25, 0.5, 0.75]) g.fillRect(0, Math.round(top + bh * (1 - f)) + 0.5, endX, 1);
  g.fillStyle = T.vizAxis; g.fillRect(0, top, endX, 1);
  if (o.bipolar) {
    g.fillRect(0, Math.round(mid) + 0.5, endX, 1);
  }
  const { unit: u, spans } = o;
  const cap = mix(o.color, 60, T.fgHi), fill = rgba(o.color, o.muted ? 0.35 : 0.75);
  o.notes.forEach((n, k) => {
    const step = spans ? Math.floor(n.step / u + 1e-3) * u : n.step;
    const x = stepX(step, o.cw) - o.sx, cw = o.cw * (spans?.[k] ?? u);
    const w = spans ? Math.max(2, cw - 6) : Math.max(3, Math.min(8, n.len * o.cw - 2));
    const bx = spans ? x + (cw - w) / 2 : x;
    if (bx > W || bx + w < -4) return;
    const v = valueOf(n);
    const y = top + bh * (1 - v), base = o.bipolar ? mid : top + bh;
    g.fillStyle = fill;
    g.fillRect(bx, Math.min(y, base), w, Math.max(1, Math.abs(base - y)));
    g.fillStyle = cap;
    g.fillRect(bx, y - 1, w, 2);
  });
  // which way is which, over the bars (the first step's bar sits right under the labels)
  if (o.bipolar) {
    g.fillStyle = T.fgHi; g.font = MONO8; g.textAlign = 'right'; g.textBaseline = 'middle';
    g.fillText('R', endX - 4, top + 7); g.fillText('L', endX - 4, top + bh - 6);
  }
}

/** The colour of the Piano roll lane's handles: one per target, so the lane says what it edits. */
/** What the Piano roll's lane edits: the notes' velocity, their own pan, or their fine pitch. */
export type RollLaneMode = 'vel' | 'pan' | 'fine';
export const laneColor = (_mode: RollLaneMode) => T.curve;

/**
 * The Piano roll's lane (FL's event editor): one handle per note of the channel — a stem from the
 * base line to the value, a head, and a flag as long as the note. Velocity grows from the floor, pan
 * from the centre line (up = right). Notes that start together (a chord) share a stem position; their
 * flags differ by length, and with a selection the other notes fade and the selected ones are drawn
 * last, in white: those are the ones a stroke changes.
 */
export function drawRollLane(g: CanvasRenderingContext2D, W: number, H: number, o: {
  x0: number; pps: number; sx: number; steps: number; notes: { n: Note; i: number }[]; sel: Set<number>; muted: boolean; mode: RollLaneMode;
}) {
  g.clearRect(0, 0, W, H);
  // pan and fine pitch grow both ways from a centre line
  const top = 7, bh = H - top - 5, pan = o.mode !== 'vel';
  const endX = Math.min(W, o.x0 + o.steps * o.pps - o.sx);
  g.fillStyle = T.vizPanel; g.fillRect(0, 0, W, H);
  g.fillStyle = T.viz; g.fillRect(o.x0, 0, endX - o.x0, H);
  g.fillStyle = T.vizGrid2;
  for (const f of [0.25, 0.5, 0.75]) if (!(pan && f === 0.5)) g.fillRect(o.x0, Math.round(top + bh * (1 - f)) + 0.5, endX - o.x0, 1);
  g.fillStyle = T.vizAxis; g.fillRect(o.x0, top, endX - o.x0, 1);
  const base = pan ? Math.round(top + bh / 2) + 0.5 : top + bh;
  g.fillRect(o.x0, base, endX - o.x0, 1);
  if (pan) {
    g.fillStyle = T.fg6; g.font = MONO8; g.textAlign = 'left'; g.textBaseline = 'middle';
    const fine = o.mode === 'fine';
    g.fillText(fine ? '+12 st' : 'R', o.x0 + 4, top + 7); g.fillText(fine ? '−12 st' : 'L', o.x0 + 4, top + bh - 6);
  }
  const col = laneColor(o.mode), some = o.sel.size > 0;
  const one = ({ n, i }: { n: Note; i: number }) => {
    const x = Math.round(o.x0 + n.step * o.pps - o.sx), fw = Math.max(5, n.len * o.pps - 2);
    if (x > W || x + fw < o.x0 - 4) return;
    const sel = o.sel.has(i), y = pan ? base - (bh / 2) * (o.mode === 'fine' ? fineOf(n) / FINE_MAX : panOf(n)) : top + bh * (1 - velOf(n));
    const a = (o.muted || n.muted ? 0.45 : 1) * (some && !sel ? 0.5 : 1), c = sel ? T.fgHi : col;
    g.fillStyle = rgba(c, 0.3 * a); g.fillRect(x, y - 1, fw, 2); // the flag: the note's length
    g.fillStyle = rgba(c, 0.85 * a); g.fillRect(x, Math.min(y, base), 2, Math.abs(y - base)); // the stem
    g.fillStyle = rgba(c, a); g.beginPath(); g.arc(x + 1, y, 3.2, 0, Math.PI * 2); g.fill(); // the head
  };
  for (const x of o.notes) if (!o.sel.has(x.i)) one(x);
  for (const x of o.notes) if (o.sel.has(x.i)) one(x);
}

/**
 * The Piano roll's lane on a controller lane (FL's event editor CC lane, Live's clip envelope): the lane's curve over
 * the pattern (held before its first point and after its last), filled below, with a handle on each point; `hot` is the
 * point a press would take. Empty, the lane says how to draw one.
 */
export function drawCcLane(g: CanvasRenderingContext2D, W: number, H: number, o: {
  x0: number; pps: number; sx: number; steps: number; points: AutoPoint[]; muted: boolean; name: string; hot: number;
}) {
  g.clearRect(0, 0, W, H);
  const top = 7, bh = H - top - 5, base = top + bh;
  const endX = Math.min(W, o.x0 + o.steps * o.pps - o.sx);
  g.fillStyle = T.vizPanel; g.fillRect(0, 0, W, H);
  g.fillStyle = T.viz; g.fillRect(o.x0, 0, endX - o.x0, H);
  g.fillStyle = T.vizGrid2;
  for (const f of [0.25, 0.5, 0.75]) g.fillRect(o.x0, Math.round(top + bh * (1 - f)) + 0.5, endX - o.x0, 1);
  g.fillStyle = T.vizAxis; g.fillRect(o.x0, top, endX - o.x0, 1); g.fillRect(o.x0, base, endX - o.x0, 1);
  const col = T.amber, a = o.muted ? 0.45 : 1;
  const xOf = (t: number) => o.x0 + t * 4 * o.pps - o.sx, yOf = (v: number) => top + bh * (1 - v);
  g.font = SANS10; g.textBaseline = 'top'; g.textAlign = 'left';
  if (!o.points.length) {
    g.fillStyle = T.fg5; g.fillText(t('c.cc.empty', { name: o.name }), o.x0 + 6, top + 4);
    return;
  }
  // the curve, a few px per sample (curved and stepped segments drawn as they play)
  g.beginPath();
  const x1 = Math.max(o.x0, 0), x2 = endX;
  let first = true;
  for (let x = x1; x <= x2 + 0.5; x += 2) {
    const v = valueAt(o.points, Math.max(0, (x + o.sx - o.x0) / o.pps / 4)) ?? 0;
    if (first) { g.moveTo(x, yOf(v)); first = false; } else g.lineTo(x, yOf(v));
  }
  g.lineTo(x2, base); g.lineTo(x1, base); g.closePath();
  g.fillStyle = rgba(col, 0.16 * a); g.fill();
  g.beginPath(); first = true;
  for (let x = x1; x <= x2 + 0.5; x += 2) {
    const v = valueAt(o.points, Math.max(0, (x + o.sx - o.x0) / o.pps / 4)) ?? 0;
    if (first) { g.moveTo(x, yOf(v)); first = false; } else g.lineTo(x, yOf(v));
  }
  g.strokeStyle = rgba(col, 0.9 * a); g.lineWidth = 1.5; g.stroke();
  // the points (a dense recording draws every one only when they are a few px apart)
  const dense = o.points.length > 1 && (xOf(o.points[o.points.length - 1].t) - xOf(o.points[0].t)) / o.points.length < 4;
  o.points.forEach((p, i) => {
    const x = xOf(p.t);
    if (x < o.x0 - 4 || x > W + 4 || (dense && i !== o.hot)) return;
    g.fillStyle = i === o.hot ? T.fgHi : rgba(col, a);
    g.beginPath(); g.arc(x, yOf(p.v), i === o.hot ? 4 : 3, 0, Math.PI * 2); g.fill();
  });
  g.fillStyle = rgba(col, 0.8 * a); g.fillText(o.name, o.x0 + 6, top + 4);
}

/**
 * The graph editor's key lane: one bar per step of the selected channel, its height the key
 * relative to the channel's root (the middle line), ± `span` semitones. Without spans the channel is a
 * melodic line (edit it in the piano roll) — the lane says so instead.
 */
export function drawKeyGraph(g: CanvasRenderingContext2D, W: number, H: number, o: RackGraph & {
  root: number; span: number;
}) {
  g.clearRect(0, 0, W, H);
  const top = 6, bh = H - top - 3, endX = Math.min(W, gridW(o.steps, o.cw) - o.sx);
  g.fillStyle = T.vizPanel; g.fillRect(0, 0, W, H);
  g.fillStyle = T.viz; g.fillRect(0, 0, endX, H);
  const yOf = (k: number) => top + bh * (1 - (k - o.root + o.span) / (2 * o.span));
  g.fillStyle = T.vizGrid2;
  for (const d of [-12, -7, -5, 5, 7, 12]) if (Math.abs(d) <= o.span) g.fillRect(0, Math.round(yOf(o.root + d)) + 0.5, endX, 1);
  g.fillStyle = T.vizAxis; g.fillRect(0, Math.round(yOf(o.root)) + 0.5, endX, 1);
  if (!o.spans) {
    g.fillStyle = T.fg5; g.font = SANS10; g.textAlign = 'left'; g.textBaseline = 'middle';
    g.fillText(t('b.rk.keyOff'), 10, H / 2);
    return;
  }
  g.font = MONO8; g.textAlign = 'center'; g.textBaseline = 'bottom';
  for (const [j, n] of o.notes.entries()) {
    const k = n.p ?? o.root, cw = o.cw * o.spans[j];
    const x = stepX(n.step, o.cw) - o.sx, w = Math.max(2, cw - 6), bx = x + (cw - w) / 2;
    if (bx > W || bx + w < 0) continue;
    const y0 = yOf(o.root), y = yOf(Math.max(o.root - o.span, Math.min(o.root + o.span, k)));
    g.fillStyle = rgba(o.color, 0.75);
    g.fillRect(bx, Math.min(y, y0), w, Math.max(2, Math.abs(y - y0)));
    g.fillStyle = mix(o.color, 60, T.fgHi); g.fillRect(bx, y - 1, w, 2);
    if (k !== o.root && cw >= 22) { g.fillStyle = T.fg3; g.fillText(noteName(k), x + cw / 2, Math.min(y, y0) - 1); }
  }
}

/** Piano-roll geometry: px per step, scroll (px), row height, keyboard width, steps. */
export interface RollGeo { pps: number; sx: number; sy: number; rowH: number; kw: number; steps: number }
export const rollY = (G: RollGeo, key: number) => (127 - key) * G.rowH - G.sy;
export const rollX = (G: RollGeo, step: number) => G.kw + step * G.pps - G.sx;

/**
 * The note grid's colours, from the theme's tokens. Pitch is read by tone, time by lines:
 * black-key rows are a step darker than white-key rows (FL, Bitwig: a band, not a border), every
 * row has a faint seam (two white keys meet at E/F and B/C) and the octave seam under each C is
 * the strongest horizontal line. Vertically the snap grid's lines are barely there, beats are
 * clear and bars clearer, so the eye finds the bar first and the 16th only when it looks for it.
 */
// The editions' decorative grid inks do not all have the same contrast. Keep
// their hue, but normalize the actual note-grid hierarchy in perceptual L*.
// Local to the roll: the rest of an edition's artwork and playlist stays intact.
const rollRgb = (hex: string) => [1,3,5].map(i => parseInt(hex.slice(i,i+2),16));
const rollL = (hex: string) => {
  const c = rollRgb(hex).map(v => { const u = v/255; return u <= .04045 ? u/12.92 : ((u+.055)/1.055)**2.4; });
  const y = .2126*c[0]+.7152*c[1]+.0722*c[2];
  return y > .008856 ? 116*Math.cbrt(y)-16 : 903.3*y;
};
const rollMix = (base:string, ink:string, amount:number) => '#' + rollRgb(base).map((v,i)=>Math.round(v + (rollRgb(ink)[i]-v)*amount).toString(16).padStart(2,'0')).join('');
function rollTone(base:string, ink:string, step:number) {
  const from=rollL(base), distance=(c:string)=>Math.abs(rollL(c)-from);
  if(distance(ink)<=step)return ink;
  let lo=0,hi=1;
  for(let i=0;i<11;i++){const m=(lo+hi)/2;if(distance(rollMix(base,ink,m))<step)lo=m;else hi=m;}
  return rollMix(base,ink,hi);
}
let lastRollPalette: {key:string; value:ReturnType<typeof makeRollPalette>}|undefined;
function makeRollPalette() {
  const ink = T.fgHi, white = T.grid, light = theme.light, level = rollL(white);
  const darker = rollL(T.gridBlack) < level && level-rollL(T.gridBlack) >= (light?3:2.4) ? T.gridBlack : rollTone(white,gridShadeFloor,light?4.5:3.5);
  // Keep a distinctive bar ink where it is strong enough; if not, blend
  // toward the theme's own text. Time markers must outrank beat and snap lines.
  const bar = Math.abs(rollL(T.gridBar)-level) >= (light?25:27) ? T.gridBar : rollTone(white,ink,light?27:30);
  const barStep=Math.abs(rollL(bar)-level);
  const lineInk=(preferred:string)=>Math.abs(rollL(preferred)-level)>=12?preferred:ink;
  const beat=rollTone(white,lineInk(T.gridBeat),Math.min(light?11:14,barStep/2.3));
  const sub=rollTone(white,beat,Math.abs(rollL(beat)-level)*.52);
  const seam=rollTone(white,lineInk(T.gridRow),Math.min(4.5,barStep/4.5));
  return {
    white,
    black:darker,
    // the song's key: rows outside it recede, in-key rows lift gently.
    outKey: rgba(light ? ink : T.bg1, light ? 0.04 : 0.3),
    inKey: rgba(ink, 0.012),
    root: rgba(ink, 0.055),
    seam,
    octave:bar,
    sub,
    beat,
    bar,
  };
}
export function rollPalette() {
  const key=[theme.epoch,theme.light,T.grid,T.gridBlack,T.gridBar,T.gridBeat,T.gridRow,T.fgHi,T.bg1].join('|');
  if(lastRollPalette?.key!==key)lastRollPalette={key,value:makeRollPalette()};
  return lastRollPalette.value;
}

function rollBg(g: CanvasRenderingContext2D, W: number, H: number, G: RollGeo, root: number, mask: number, grid: number, spb = 16) {
  const k0 = Math.max(0, Math.floor(127 - (G.sy + H) / G.rowH)), k1 = Math.min(127, Math.ceil(127 - G.sy / G.rowH));
  // root < 0: no key to show (none is known, or the highlight is off in Settings)
  const P = rollPalette(), keyed = root >= 0, scaled = keyed && mask !== 0xfff;
  g.fillStyle = P.white; g.fillRect(0, 0, W, H);
  for (let k = k0; k <= k1; k++) {
    const y = rollY(G, k);
    if (isBlack(k)) { g.fillStyle = P.black; g.fillRect(G.kw, y, W - G.kw, G.rowH); }
    if (!keyed) continue;
    const isRoot = (((k - root) % 12) + 12) % 12 === 0;
    if (isRoot) { g.fillStyle = P.root; g.fillRect(G.kw, y, W - G.kw, G.rowH); }
    else if (scaled) { g.fillStyle = inScale(k, root, mask) ? P.inKey : P.outKey; g.fillRect(G.kw, y, W - G.kw, G.rowH); }
  }
  // vertical lines: the snap grid's own lines (16ths, triplets, ... when there is room), then
  // beats and bars over them. A grid of a beat or longer shows 16ths, like 1/16.
  const s0 = Math.max(0, Math.floor(G.sx / G.pps)), s1 = Math.ceil((G.sx + W - G.kw) / G.pps);
  // every other beat (bar when zoomed out) a shade lighter, over the key rows and under the lines (4 steps = a beat)
  // (at half strength: alternating bands read as stripes of even and odd bars)
  g.fillStyle = T.gridShade;
  g.globalAlpha = 0.5;
  for (const [b, n] of shadeBands(s0 / 4, s1 / 4, shadeUnit(G.pps * 4))) {
    const xa = Math.max(G.kw, Math.round(rollX(G, b * 4))), xb = Math.round(rollX(G, (b + n) * 4));
    if (xb > xa) g.fillRect(xa, 0, xb - xa, H);
  }
  g.globalAlpha = 1;
  // a seam under every row (the octave's is drawn last, stronger)
  for (let k = k0; k <= k1; k++) {
    if (k % 12 === 0) continue;
    g.fillStyle = P.seam; g.fillRect(G.kw, Math.round(rollY(G, k) + G.rowH) - 1, W - G.kw, 1);
  }
  const u = grid > 0 && grid < 4 ? grid : 1;
  if (u * G.pps >= 7) {
    g.fillStyle = P.sub;
    for (let i = Math.floor(s0 / u); i * u <= s1; i++) {
      const s = i * u;
      if (Math.abs(s / 4 - Math.round(s / 4)) < 1e-6) continue;
      g.fillRect(Math.round(rollX(G, s)), 0, 1, H);
    }
  }
  for (let s = Math.ceil(s0 / 4) * 4; s <= s1; s += 4) {
    g.fillStyle = s % spb === 0 ? P.bar : P.beat;
    g.fillRect(Math.round(rollX(G, s)), 0, 1, H);
  }
  // the octave seam (B under C) over the time lines, so octaves read as one block each
  g.fillStyle = P.octave;
  for (let k = Math.ceil(k0 / 12) * 12; k <= k1; k += 12) g.fillRect(G.kw, Math.round(rollY(G, k) + G.rowH) - 1, W - G.kw, 1);
  // past the pattern end: drawing there makes the pattern longer
  const endX = rollX(G, G.steps);
  if (endX < W) { g.fillStyle = T.shade; g.fillRect(Math.max(G.kw, endX), 0, W - Math.max(G.kw, endX), H); }
  // keyboard
  g.fillStyle = T.vizPanel; g.fillRect(0, 0, G.kw, H);
  for (let k = k0; k <= k1; k++) {
    const y = rollY(G, k), b = isBlack(k), kw = b ? G.kw * 0.62 : G.kw - 1;
    const inKey = keyed && inScale(k, root, mask), isRoot = keyed && (((k - root) % 12) + 12) % 12 === 0;
    // the keyboard stays a plain piano (the grid rows already show the song's key): only the root is
    // tinted and the key's notes are lettered, so it never reads as a second, busier pattern
    g.fillStyle = b ? T.keyB : T.keyW;
    g.fillRect(0, y + 0.5, kw, G.rowH - 1);
    if (isRoot) { g.fillStyle = rgba(T.keyB, b ? 0 : 0.14); g.fillRect(0, y + 0.5, kw, G.rowH - 1); }
    if (k % 12 === 0 && G.rowH >= 9) {
      g.fillStyle = T.keyWText; g.font = MONO9; g.textBaseline = 'middle'; g.textAlign = 'right';
      g.fillText(noteName(k), G.kw - 4, y + G.rowH / 2 + 0.5);
    } else if (G.rowH >= 11 && keyed && inKey) {
      // the other notes of the song's key, by letter only (the octave is on the C): where the scale is on the keyboard
      g.fillStyle = b ? rgba(T.keyBText, 0.8) : rgba(T.keyWText, 0.75); g.font = MONO8; g.textBaseline = 'middle'; g.textAlign = 'right';
      g.fillText(noteName(k).replace(/-?\d+$/, ''), (b ? G.kw * 0.62 : G.kw) - 4, y + G.rowH / 2 + 0.5);
    }
  }
  g.fillStyle = T.line2; g.fillRect(G.kw - 1, 0, 1, H);
}

export function drawRoll(g: CanvasRenderingContext2D, W: number, H: number, G: RollGeo, layer: Layer, o: {
  pt: Pattern; own: IndexedNote[]; ch: Channel; chans: Map<Id, Channel>; sel: Set<number>; root: number; mask: number;
  /** Snap grid in steps: its lines are drawn (triplet grids get triplet lines). */
  grid: number; hoverKey: number | null; lit?: number[]; marquee: { x0: number; y0: number; x1: number; y1: number } | null;
  /** Steps in one bar of the pattern's own grid (the signature where it plays, 16 in 4/4). */
  spb?: number;
  /** Ctrl+right-drag: the box the view will zoom to (dashed, no fill: it selects nothing). */
  zoomBox?: { x0: number; y0: number; x1: number; y1: number } | null;
  /** Chord-stamp tool: what a click at this cell would write (ghosted, dashed outline). */
  stampGhost?: { s: number; len: number; pitches: number[] } | null;
}) {
  g.clearRect(0, 0, W, H);
  const bg = layer.get(W, H, ['roll', G.pps, G.sx, G.sy, G.rowH, G.kw, G.steps, o.root, o.mask, o.grid, o.spb].join('|'), (gg, w, h) => rollBg(gg, w, h, G, o.root, o.mask, o.grid, o.spb), dprOf(g.canvas));
  g.drawImage(bg, 0, 0, W, H);
  g.save();
  g.beginPath(); g.rect(G.kw, 0, W - G.kw, H); g.clip();
  // ghost notes: the pattern's other channels, faint (double right-click one to edit its channel)
  const ghostColors = new Map<Id, string>();
  for (let gi = 0; gi < o.pt.notes.length; gi++) {
    const n = o.pt.notes[gi];
    if (n.ch === o.ch.id) continue;
    const c = o.chans.get(n.ch); if (!c) continue;
    const x = rollX(G, n.step), y = rollY(G, keyOf(n, c)), w = noteWidth(n, G.pps);
    if (x > W || x + w < G.kw || y > H || y + G.rowH < 0) continue;
    let col = ghostColors.get(n.ch);
    if (!col) ghostColors.set(n.ch, col = rgba(c.color, 0.16));
    g.fillStyle = col; g.fillRect(x, y + 1, w, G.rowH - 2);
  }
  // this channel's loop (FL 20.1's channel looping): its cell repeats, faint like the
  // other ghosts — what actually sounds past the step you are editing
  const loop = loop16Of(o.pt, o.ch.id);
  if (loop > 0) {
    const end = Math.round(o.pt.len * 4);
    g.fillStyle = rgba(o.ch.color, 0.16);
    g.beginPath();
    for (const { n } of o.own) {
      if (n.step >= loop - 1e-4) continue;
      const y = rollY(G, keyOf(n, o.ch)), w = noteWidth(n, G.pps);
      if (y > H || y + G.rowH < 0) continue;
      // Include a repeat starting left of the viewport when its tail is still visible.
      const first = Math.max(1, Math.floor(((G.sx - w) / G.pps - n.step) / loop));
      for (let k = first; ; k++) {
        const s = n.step + k * loop;
        if (s >= end) break;
        const x = rollX(G, s);
        if (x > W) break;
        if (x + w < G.kw) continue;
        g.rect(x, y + 1, w, G.rowH - 2);
      }
    }
    g.fill();
  }
  g.font = SANS10; g.textBaseline = 'middle'; g.textAlign = 'left';
  const selFill = mix(o.ch.color, 55, T.ink);
  const unselStroke = rgba(T.onBand, 0.2);
  const gripFill = rgba(T.onBand, 0.3);
  const textFill = T.onBand;
  // a note on another MIDI channel than 1 says which (engine `Note::mch`; Chop Multi's parts pick by it)
  const label = (n: Note, k: number, w: number) => (n.mch && w > 48 ? noteName(k) + ' · ' + t('b.pr.chShort', { n: n.mch + 1 }) : noteName(k));
  const selVis: { k: number; x: number; y: number; w: number; trig: boolean; n: Note }[] = [];
  const selRanges = new Map<number, number[]>();
  const flushSel = () => {
    if (!selVis.length) return;
    g.fillStyle = selFill;
    g.beginPath();
    for (let i = 0; i < selVis.length; i++) { const s = selVis[i]; rr(g, s.x, s.y + 0.5, s.w, G.rowH - 1, 2.5); }
    g.fill();
    g.strokeStyle = T.fgHi; g.lineWidth = 1;
    g.beginPath();
    for (let i = 0; i < selVis.length; i++) { const s = selVis[i]; rr(g, s.x + 0.5, s.y + 1, s.w - 1, G.rowH - 2, 2.5); }
    g.stroke();
    g.fillStyle = gripFill;
    g.beginPath();
    for (let i = 0; i < selVis.length; i++) { const s = selVis[i]; if (s.trig || s.w > 10) g.rect(s.x + s.w - 3, s.y + 3, 1, G.rowH - 6); }
    g.fill();
    if (G.rowH >= 11) {
      g.fillStyle = textFill;
      for (let i = 0; i < selVis.length; i++) { const s = selVis[i]; if (s.w > 26) g.fillText(label(s.n, s.k, s.w), s.x + 4, s.y + G.rowH / 2 + 0.5); }
    }
    selVis.length = 0;
    selRanges.clear();
  };
  const overlapsSel = (k: number, x0: number, x1: number) => {
    const r = selRanges.get(k);
    if (!r) return false;
    for (let i = 0; i < r.length; i += 2) if (x0 < r[i + 1] && x1 > r[i]) return true;
    return false;
  };
  for (let ni = 0; ni < o.own.length; ni++) {
    const { n, i } = o.own[ni];
    const k = keyOf(n, o.ch), x = rollX(G, n.step), y = rollY(G, k), w = noteWidth(n, G.pps);
    if (x > W || x + w < G.kw || y > H || y + G.rowH < 0) continue;
    const sel = o.sel.has(i), v = velOf(n);
    if (n.muted) {
      flushSel();
      // FL's muted note: still there, greyed out — a dark body with its channel's outline, so it
      // reads apart from the borderless ghosts of other channels
      g.fillStyle = sel ? mix(o.ch.color, 30, T.ink) : mix(o.ch.color, 14, T.viz);
      g.beginPath(); rr(g, x, y + 0.5, w, G.rowH - 1, 2.5); g.fill();
      g.strokeStyle = sel ? T.fgHi : rgba(o.ch.color, 0.7); g.lineWidth = 1;
      g.beginPath(); rr(g, x + 0.5, y + 1, w - 1, G.rowH - 2, 2.5); g.stroke();
      if (w > 26 && G.rowH >= 11) { g.fillStyle = rgba(sel ? T.onFill : T.fgHi, 0.45); g.fillText(label(n, k, w), x + 4, y + G.rowH / 2 + 0.5); }
      continue;
    }
    if (n.slide) {
      flushSel();
      // FL's slide note: a note like the others, darker (it has no sound of its own), with a ramp
      // triangle at its start (the slide icon)
      g.fillStyle = sel ? mix(o.ch.color, 40, T.ink) : mix(o.ch.color, 38, T.viz);
      g.beginPath(); rr(g, x, y + 0.5, w, G.rowH - 1, 2.5); g.fill();
      g.strokeStyle = sel ? T.fgHi : skin(o.ch.color); g.lineWidth = 1;
      g.beginPath(); rr(g, x + 0.5, y + 1, w - 1, G.rowH - 2, 2.5); g.stroke();
      const th = G.rowH - 5, tw = Math.min(w - 3, Math.max(5, th * 1.3));
      g.fillStyle = sel ? T.fgHi : T.ink;
      g.beginPath(); g.moveTo(x + 2, y + G.rowH - 2.5); g.lineTo(x + 2 + tw, y + G.rowH - 2.5); g.lineTo(x + 2 + tw, y + G.rowH - 2.5 - th); g.closePath(); g.fill();
      if (w > tw + 26 && G.rowH >= 11) { g.fillStyle = sel ? rgba(T.onFill, 0.9) : T.fgHi; g.fillText(label(n, k, w - tw), x + 5 + tw, y + G.rowH / 2 + 0.5); }
      continue;
    }
    if (sel) {
      if (overlapsSel(k, x, x + w)) flushSel();
      selVis.push({ k, x, y, w, trig: !!n.trig, n });
      let r = selRanges.get(k);
      if (!r) { r = []; selRanges.set(k, r); }
      r.push(x, x + w);
      continue;
    }
    flushSel();
    g.fillStyle = mix(o.ch.color, Math.round((45 + 55 * v) * T.noteSat), T.noteBase);
    g.beginPath(); rr(g, x, y + 0.5, w, G.rowH - 1, 2.5); g.fill();
    g.strokeStyle = unselStroke; g.lineWidth = 1;
    g.beginPath(); rr(g, x + 0.5, y + 1, w - 1, G.rowH - 2, 2.5); g.stroke();
    // resize grip
    if (n.trig || w > 10) { g.fillStyle = gripFill; g.fillRect(x + w - 3, y + 3, 1, G.rowH - 6); }
    if (w > 26 && G.rowH >= 11) { g.fillStyle = textFill; g.fillText(label(n, k, w), x + 4, y + G.rowH / 2 + 0.5); }
  }
  flushSel();
  if (o.stampGhost) {
    const gh = o.stampGhost, w = Math.max(3, gh.len * G.pps - 1), x = rollX(G, gh.s);
    for (const k of gh.pitches) {
      const y = rollY(G, k);
      g.fillStyle = rgba(o.ch.color, 0.32);
      g.beginPath(); rr(g, x, y + 0.5, w, G.rowH - 1, 2.5); g.fill();
      g.strokeStyle = rgba(o.ch.color, 0.95); g.lineWidth = 1; g.setLineDash([3, 2]);
      g.beginPath(); rr(g, x + 0.5, y + 1, w - 1, G.rowH - 2, 2.5); g.stroke();
      g.setLineDash([]);
    }
  }
  if (o.marquee) {
    const m = o.marquee, x = Math.min(m.x0, m.x1), y = Math.min(m.y0, m.y1);
    g.fillStyle = rgba(T.blue, 0.12); g.fillRect(x, y, Math.abs(m.x1 - m.x0), Math.abs(m.y1 - m.y0));
    g.strokeStyle = rgba(T.blue, 0.8); g.strokeRect(x + 0.5, y + 0.5, Math.abs(m.x1 - m.x0), Math.abs(m.y1 - m.y0));
  }
  if (o.zoomBox) {
    const m = o.zoomBox, x = Math.min(m.x0, m.x1), y = Math.min(m.y0, m.y1);
    g.strokeStyle = T.fgHi; g.lineWidth = 1; g.setLineDash([4, 3]);
    g.strokeRect(Math.round(x) + 0.5, Math.round(y) + 0.5, Math.round(Math.abs(m.x1 - m.x0)), Math.round(Math.abs(m.y1 - m.y0)));
    g.setLineDash([]);
  }
  g.restore();
  // keys sounding: clicked on the keyboard or played from the typing keyboard or MIDI
  for (const k of o.hoverKey != null ? [o.hoverKey, ...(o.lit ?? [])] : o.lit ?? []) {
    const y = rollY(G, k);
    if (y > H || y + G.rowH < 0) continue;
    g.fillStyle = rgba(T.blue, 0.45); g.fillRect(0, y + 0.5, G.kw - 1, G.rowH - 1);
  }
}

/** A note of a pattern recording that runs (telemetry `RecNoteF`): steps, MIDI key, velocity 0..1. */
export interface LiveRecNote { ch: Id; key: number; vel: number; step: number; len: number }

/**
 * The pattern recording's notes over the roll, as they are played (FL shows a take while it is
 * recorded): the shown channel's like its notes with a record-red outline, a held key's note
 * growing to the playhead with a red end; other channels' faint, like ghost notes. Drawn on
 * top of the roll (`drawRoll` drew it just before).
 */
export function drawRecNotes(g: CanvasRenderingContext2D, W: number, H: number, G: RollGeo, chId: Id, chans: Map<Id, Channel>, done: readonly (LiveRecNote | undefined)[], held: readonly LiveRecNote[]) {
  if (!done.length && !held.length) return;
  g.save();
  g.beginPath(); g.rect(G.kw, 0, W - G.kw, H); g.clip();
  g.font = SANS10; g.textBaseline = 'middle'; g.textAlign = 'left';
  const one = (n: LiveRecNote, open: boolean) => {
    const c = chans.get(n.ch); if (!c) return;
    const x = rollX(G, n.step), y = rollY(G, n.key), w = Math.max(3, n.len * G.pps - 1);
    if (x > W || x + w < G.kw || y > H || y + G.rowH < 0) return;
    if (n.ch !== chId) { g.fillStyle = rgba(c.color, 0.22); g.fillRect(x, y + 1, w, G.rowH - 2); return; }
    g.fillStyle = mix(c.color, Math.round(45 + 55 * Math.min(1, Math.max(0, n.vel))), T.viz);
    g.beginPath(); rr(g, x, y + 0.5, w, G.rowH - 1, 2.5); g.fill();
    g.strokeStyle = T.red; g.lineWidth = 1.5;
    g.beginPath(); rr(g, x + 0.75, y + 1.25, w - 1.5, G.rowH - 2.5, 2.5); g.stroke();
    if (open) { g.fillStyle = T.red; g.fillRect(x + w - 2, y + 1, 2, G.rowH - 2); }
    if (w > 26 && G.rowH >= 11) { g.fillStyle = rgba(T.onFill, 0.85); g.fillText(noteName(n.key), x + 4, y + G.rowH / 2 + 0.5); }
  };
  for (const n of done) if (n) one(n, false);
  for (const n of held) one(n, true);
  g.restore();
}
