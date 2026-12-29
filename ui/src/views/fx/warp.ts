import { editionCursorStyle } from '../../ui/editionCursor';
// Warp: the map editor. On top a strip of the edited bank's 16 slots, each drawn as its own
// shape (tinted = playing, dashed = queued, white frame = edited, a flat line = no change);
// below, the edited slot's map over one bar. Time maps: up = now, down = up to 8 beats back; the
// slope is the speed (the dashed safety line is "stopped", the grey guides are "reverse at
// normal speed"). Volume maps: gain. Behind the map: the other bank's playing map (faint) and
// the input's level over the bar as it plays, to aim at the hits. The toolbar (WarpToolbar)
// picks the bank, the tool (Point / Draw a shape per grid cell / Erase) and the grid.
import { createSignal } from 'solid-js';
import type { AutoPoint, CurveShape, Fx, WarpMaps } from '../../api/types';
import type { FxFrame } from '../../api/telemetry';
import { clamp } from '../../lib/format';
import { t as tr, tName } from '../../lib/i18n';
import { valueAt } from '../../lib/automation';
import { BAR, BUFFER_S, DEPTH, mapScale, SLOT_NAME_MAX, slotKey, speedAt, speedText } from '../../lib/warp';
import { cellAt, drawCells, eraseCells, FREE_CELL, isNeutral, paintLevels, type Bank, type DrawShape } from '../../lib/warpDraw';
import { addPoint, deletePoints, dragTension, handleAt, hitEnv, movePoints, setShape, type EnvGeom } from '../../lib/envEdit';
import * as A from '../../state/actions';
import { commit, Gesture } from '../../state/edit';
import { findFx, plain, S } from '../../state/store';
import { openMenu, openRename, say, type MenuItem } from '../../state/ui';
import { paramMenu } from '../../state/automation';
import { dblCheck, track } from '../../ui/drag';
import { FXMETA } from '../../ui/icons';
import { MONO10, MONO9, rgba, SANS10, T, type Viz } from './common';

export type { Bank };
export type Tool = 'point' | 'draw' | 'erase';
const SLOTS = 16;
/** Bins of the input level drawn over the bar. */
const WAVE_BINS = 128;

/** Geometry shared by drawing and hit-testing. */
export function warpGeom(W: number, H: number) {
  // the ready shapes in two rows of eight, each with room for its name
  const cols = SLOTS / 2, rowH = 46, stripY = 6, stripH = 2 * rowH, slotsX = 8, slotW = (W - 16) / cols;
  const x0 = 46, y0 = stripY + stripH + 24, x1 = W - 12, y1 = H - 20;
  return { cols, rowH, stripY, stripH, slotsX, slotW, x0, y0, x1, y1, w: x1 - x0, h: y1 - y0 };
}

function envGeom(W: number, H: number): EnvGeom {
  const g = warpGeom(W, H);
  return {
    X: t => g.x0 + t / BAR * g.w, T: x => (x - g.x0) / g.w * BAR,
    Y: v => g.y1 - v * g.h, V: y => clamp((g.y1 - y) / g.h, 0, 1),
  };
}

type Hit = { kind: 'slot'; k: number } | { kind: 'name' } | { kind: 'point'; i: number } | { kind: 'handle'; i: number } | { kind: 'plot' } | null;
export const bankColor = (b: Bank) => (b === 'time' ? FXMETA.warp.color : T.ink);

export class WarpViz implements Viz {
  cursor = 'default';
  bank: Bank = 'time';
  edit: Record<Bank, number> = { time: 0, vol: 0 };
  tool: Tool = 'point';
  shape: Record<Bank, DrawShape> = { time: 'free', vol: 'free' };
  /** grid cell, real beats (cellOf turns it into map units for the effect's Length) */
  grid = 0.25;
  hover: Hit = null;
  hoverX: number | null = null;
  dirty = true;
  /** Bumped on every editor-state change, so the toolbar re-renders. */
  readonly rev: () => number;
  private setRev: (f: (n: number) => number) => void;
  private m = new Float32Array(12);
  private seen = -1;
  private wave = new Float32Array(WAVE_BINS);
  private lastBin = -1;
  constructor() {
    const [rev, setRev] = createSignal(0);
    this.rev = rev; this.setRev = setRev;
  }
  /** Change editor state (bank, tool, shape, grid, edited slot): redraw and tell the toolbar. */
  set(ch: { bank?: Bank; tool?: Tool; grid?: number; shape?: DrawShape; slot?: number }) {
    if (ch.bank) this.bank = ch.bank;
    if (ch.tool) this.tool = ch.tool;
    if (ch.grid) this.grid = ch.grid;
    if (ch.shape) this.shape = { ...this.shape, [this.bank]: ch.shape };
    if (ch.slot != null) this.edit = { ...this.edit, [this.bank]: ch.slot };
    this.dirty = true;
    this.setRev(n => n + 1);
  }
  ingest(a: FxFrame) {
    const x = a.meters[0];
    if (!(x >= 0)) { this.lastBin = -1; return; }
    const b = Math.min(WAVE_BINS - 1, Math.floor(x / BAR * WAVE_BINS));
    // every bin the playhead crossed since the last frame takes this frame's level
    let k = this.lastBin < 0 || this.lastBin === b ? b : (this.lastBin + 1) % WAVE_BINS;
    for (let n = 0; n < WAVE_BINS; n++) {
      this.wave[k] = a.inPeak;
      if (k === b) break;
      k = (k + 1) % WAVE_BINS;
    }
    this.lastBin = b;
  }
  update(_fx: Fx, a: FxFrame | null) {
    let changed = this.dirty;
    this.dirty = false;
    if (a && a.seq !== this.seen) {
      this.seen = a.seq;
      for (let i = 0; i < 12; i++) if (this.m[i] !== a.meters[i]) { this.m[i] = a.meters[i]; changed = true; }
    } else if (!a && this.m[0] !== -1) { this.m.fill(0); this.m[0] = -1; changed = true; }
    return changed;
  }
  /** Slot of `bank` the engine plays / has queued (−1 none); falls back to the parameter. */
  playing(fx: Fx, bank: Bank): number { return this.seen >= 0 && this.m[0] >= 0 ? Math.round(this.m[bank === 'time' ? 1 : 2]) : Math.round(fx.params[bank === 'time' ? 'tslot' : 'vslot'] ?? 0); }
  queued(bank: Bank): number { return this.seen >= 0 ? Math.round(this.m[bank === 'time' ? 3 : 4]) : -1; }

  /** The grid cell in map units for `fx`'s Length. */
  cellOf(fx: Fx): number { return Math.min(BAR, this.grid / mapScale(fx.params.len)); }
  points(fx: Fx): AutoPoint[] { return fx.maps?.[this.bank][this.edit[this.bank]]?.points ?? []; }

  hit(fx: Fx, x: number, y: number, W: number, H: number): Hit {
    const g = warpGeom(W, H);
    if (y >= g.stripY && y <= g.stripY + g.stripH) {
      const c = Math.floor((x - g.slotsX) / g.slotW), k = c + g.cols * Math.min(1, Math.floor((y - g.stripY) / g.rowH));
      return c >= 0 && c < g.cols ? { kind: 'slot', k } : null;
    }
    // the edited slot's name over the map
    if (y > g.stripY + g.stripH && y < g.y0 - 8 && x >= g.x0 && x < g.x0 + g.w / 2) return { kind: 'name' };
    if (x < g.x0 - 8 || x > g.x1 + 8 || y < g.y0 - 8 || y > g.y1 + 8) return null;
    if (this.tool !== 'point') return { kind: 'plot' };
    const h = hitEnv(this.points(fx), envGeom(W, H), x, y);
    return h ?? { kind: 'plot' };
  }

  draw(gc: CanvasRenderingContext2D, W: number, H: number, fx: Fx) {
    const g = warpGeom(W, H), G = envGeom(W, H), bank = this.bank, col = bankColor(bank);
    const pts = this.points(fx), slot = fx.maps?.[bank][this.edit[bank]], scale = mapScale(fx.params.len), cell = this.cellOf(fx);
    gc.fillStyle = T.viz; gc.fillRect(0, 0, W, H);
    // ---- slot strip: each slot drawn as its shape
    const play = this.playing(fx, bank), queued = this.queued(bank);
    // time maps mostly live in the top half (0–4 beats back): the thumbnails show that half, so they tell apart
    const thumb = (v: number) => clamp(bank === 'time' ? (v - 0.5) * 2 : v, 0, 1);
    for (let k = 0; k < SLOTS; k++) {
      const x = g.slotsX + (k % g.cols) * g.slotW, w = g.slotW - 4, y = g.stripY + Math.floor(k / g.cols) * g.rowH, h = g.rowH - 4;
      const sp = fx.maps?.[bank][k]?.points ?? [], empty = !sp.length || isNeutral(sp), on = k === play;
      gc.fillStyle = on ? rgba(col, fx.bypass ? 0.12 : 0.22) : T.vizPanel; gc.fillRect(x, y, w, h);
      if (this.hover?.kind === 'slot' && this.hover.k === k) { gc.fillStyle = rgba(T.ink, 0.07); gc.fillRect(x, y, w, h); }
      if (!empty) {
        gc.beginPath();
        for (let i = 0; i <= 24; i++) { const t = i / 24 * BAR, px = x + 3 + i / 24 * (w - 6), py = y + h - 17 - thumb(valueAt(sp, t) ?? 1) * (h - 22); i ? gc.lineTo(px, py) : gc.moveTo(px, py); }
        gc.strokeStyle = on && !fx.bypass ? col : rgba(col, 0.55); gc.lineWidth = 1.25; gc.stroke(); gc.lineWidth = 1;
      } else {
        gc.strokeStyle = T.vizGrid2; gc.beginPath(); gc.moveTo(x + 4, y + h / 2 - 6.5); gc.lineTo(x + w - 4, y + h / 2 - 6.5); gc.stroke();
      }
      const name = fx.maps?.[bank][k]?.name;
      if (name) {
        gc.save(); gc.beginPath(); gc.rect(x + 3, y, w - 6, h); gc.clip();
        gc.font = SANS10; gc.textAlign = 'left'; gc.fillStyle = on ? T.ink : T.vizLabel; gc.fillText(tName(name), x + 5, y + h - 5); gc.restore();
      }
      if (k === queued) { gc.strokeStyle = col; gc.setLineDash([3, 2]); gc.strokeRect(x + 0.5, y + 0.5, w - 1, h - 1); gc.setLineDash([]); }
      if (k === this.edit[bank]) { gc.strokeStyle = col; gc.lineWidth = 1.5; gc.strokeRect(x + 0.75, y + 0.75, w - 1.5, h - 1.5); gc.lineWidth = 1; }
    }
    // ---- header: slot number and name, state; speed under the pointer
    gc.font = SANS10; gc.fillStyle = T.ink; gc.textAlign = 'left';
    const running = this.seen >= 0 && this.m[0] >= 0;
    const state = this.edit[bank] === play ? tr(running ? 'c.fx.warp.playing' : 'c.fx.warp.active') : this.edit[bank] === queued ? tr('c.fx.warp.queued') : tr('c.fx.warp.editing');
    // "*": a factory slot that was edited (the slot menu restores it)
    const fac = S.catalog?.warp?.[bank][this.edit[bank]];
    const edited = !!slot && !!fac && fac.name === slot.name && JSON.stringify(fac.points) !== JSON.stringify(slot.points);
    const key = slotKey(fx.params, bank, this.edit[bank]);
    gc.fillText((this.edit[bank] + 1) + ' · ' + (slot ? tName(slot.name) : '') + (edited ? ' *' : '') + ' · ' + (key ? key + ' · ' : '') + state, g.x0, g.y0 - 9);
    if (bank === 'time' && this.hoverX != null && pts.length) {
      gc.textAlign = 'right'; gc.fillStyle = col; gc.font = MONO10;
      gc.fillText(speedText(speedAt(pts, this.hoverX)), g.x1, g.y0 - 9); gc.textAlign = 'left';
    }
    // ---- the input's level over the bar (behind everything)
    const mid = (g.y0 + g.y1) / 2, bw = g.w / WAVE_BINS;
    gc.fillStyle = rgba(T.vizLabel, 0.13);
    for (let k = 0; k < WAVE_BINS; k++) { const a = Math.min(1, this.wave[k]) * g.h * 0.45; if (a > 0.5) gc.fillRect(g.x0 + k * bw, mid - a, Math.max(1, bw - 1), 2 * a); }
    // ---- grid (follows the chosen cell; beats stronger, bars labelled when the Length spans several)
    gc.lineWidth = 1; gc.font = MONO9;
    const cells = Math.round(BAR / cell), beats = BAR * scale;
    if (cells <= 256) for (let k = 0; k <= cells; k++) {
      const x = Math.round(G.X(k * cell)) + 0.5, rb = k * cell * scale, beat = Math.abs(rb - Math.round(rb)) < 1e-6;
      gc.strokeStyle = beat ? T.vizGrid2 : T.vizGrid; gc.beginPath(); gc.moveTo(x, g.y0); gc.lineTo(x, g.y1); gc.stroke();
    }
    for (let b = 0; b < beats - 1e-6; b++) {
      // beat numbers; past one bar, "bar.beat" on the bars only
      const x = G.X(b / scale);
      if (beats > 4 && b % 4) continue;
      gc.fillStyle = T.vizLabel; gc.fillText(beats > 4 ? String(b / 4 + 1) : String(b + 1), x + 3, H - 6);
    }
    if (bank === 'time') {
      for (let b = 0; b <= DEPTH; b++) {
        const y = Math.round(G.Y(1 - b / DEPTH)) + 0.5;
        gc.strokeStyle = b === 4 ? T.vizGrid2 : T.vizGrid; gc.beginPath(); gc.moveTo(g.x0, y); gc.lineTo(g.x1, y); gc.stroke();
        gc.fillStyle = T.vizLabel; gc.textAlign = 'right'; gc.fillText(b === 0 ? tr('c.fx.warp.now') : '−' + +(b * scale).toFixed(2), g.x0 - 5, y + 3); gc.textAlign = 'left';
      }
      // reverse guides (slope −2 beats per beat) and the safety line (slope −1: stopped)
      gc.save(); gc.beginPath(); gc.rect(g.x0, g.y0, g.w, g.h); gc.clip();
      gc.strokeStyle = rgba(T.vizLabel, 0.25);
      for (let k = 0; k < BAR; k++) { gc.beginPath(); gc.moveTo(G.X(k), G.Y(1)); gc.lineTo(G.X(k + 4), G.Y(1 - 8 / DEPTH)); gc.stroke(); }
      gc.strokeStyle = rgba(T.ink, 0.45); gc.setLineDash([4, 3]);
      gc.beginPath(); gc.moveTo(G.X(0), G.Y(1)); gc.lineTo(G.X(BAR), G.Y(1 - BAR / DEPTH)); gc.stroke(); gc.setLineDash([]);
      // what the buffer does not hold (yet, after a start or a playhead jump; or ever, past its
      // 16 s at a long Length and a slow tempo), in the map's depth units
      const sec = Math.min(this.m[10], BUFFER_S), have = sec * S.project.bpm / 60 / scale;
      if (this.m[0] >= 0 && have < DEPTH) {
        const y = G.Y(1 - Math.max(0, have) / DEPTH);
        gc.fillStyle = rgba(T.vizLabel, 0.12); gc.fillRect(g.x0, y, g.w, g.y1 - y);
        gc.fillStyle = T.vizLabel; gc.fillText(tr('c.fx.warp.notBuffered'), g.x0 + 4, Math.min(g.y1 - 4, y + 12));
      }
      gc.restore();
    } else {
      for (const v of [0, 0.25, 0.5, 0.75, 1]) {
        const y = Math.round(G.Y(v)) + 0.5;
        gc.strokeStyle = v === 0.5 ? T.vizGrid2 : T.vizGrid; gc.beginPath(); gc.moveTo(g.x0, y); gc.lineTo(g.x1, y); gc.stroke();
        gc.fillStyle = T.vizLabel; gc.textAlign = 'right'; gc.fillText(Math.round(v * 100) + '%', g.x0 - 5, y + 3); gc.textAlign = 'left';
      }
    }
    gc.strokeStyle = T.vizAxis; gc.strokeRect(g.x0 + 0.5, g.y0 + 0.5, g.w - 1, g.h - 1);
    // ---- the cell under a Draw / Erase pointer
    if (this.hoverX != null && (this.tool === 'erase' || (this.tool === 'draw' && this.shape[bank] !== 'free'))) {
      const k = cellAt(this.hoverX, cell), x = G.X(k * cell), x2 = G.X(Math.min(BAR, (k + 1) * cell));
      gc.fillStyle = rgba(this.tool === 'erase' ? T.vizLabel : col, 0.1); gc.fillRect(x, g.y0, x2 - x, g.h);
    }
    // ---- the other bank's playing map, faint: stutter and gate read together
    const other: Bank = bank === 'time' ? 'vol' : 'time', op = fx.maps?.[other][this.playing(fx, other)]?.points ?? [];
    if (op.length && !isNeutral(op)) this.curve(gc, G, g, op, rgba(bankColor(other), 0.3), 1.25, null);
    // ---- the map
    if (pts.length) {
      // the filled side says how far: back in time hangs from "now", volume stands on zero
      const base = bank === 'time' ? g.y0 : g.y1, q = gc.createLinearGradient(0, base, 0, bank === 'time' ? g.y1 : g.y0);
      q.addColorStop(0, rgba(T.curve, fx.bypass ? 0.03 : 0.06)); q.addColorStop(1, rgba(T.curve, fx.bypass ? 0.12 : 0.5));
      gc.beginPath(); gc.moveTo(g.x0, base);
      for (let i = 0; i <= 512; i++) { const t = i / 512 * BAR; gc.lineTo(G.X(t), G.Y(clamp(valueAt(pts, Math.min(BAR - 1e-6, t)) ?? 1, 0, 1))); }
      gc.lineTo(g.x1, base); gc.closePath(); gc.fillStyle = q; gc.fill();
      this.curve(gc, G, g, pts, fx.bypass ? T.vizLabel : T.curve, 2.25, null);
      if (this.tool === 'point') {
        // handles, then points
        for (let i = 1; i < pts.length; i++) {
          if (G.X(pts[i].t) - G.X(pts[i - 1].t) < 18) continue;
          const h = handleAt(pts, i); if (!h) continue;
          const hx = G.X(h.t), hy = G.Y(h.v), on = this.hover?.kind === 'handle' && this.hover.i === i;
          gc.fillStyle = on ? col : T.viz; gc.strokeStyle = col;
          gc.beginPath(); gc.arc(hx, hy, on ? 4.5 : 3.5, 0, Math.PI * 2); gc.fill(); gc.stroke();
        }
        pts.forEach((q, i) => {
          const on = this.hover?.kind === 'point' && this.hover.i === i;
          gc.fillStyle = on ? T.ink : col; gc.beginPath(); gc.arc(G.X(q.t), G.Y(clamp(q.v, 0, 1)), on ? 5.5 : 4.5, 0, Math.PI * 2); gc.fill();
        });
      }
    }
    // ---- playing position (when the edited slot is the one playing)
    const x = this.m[0];
    if (x >= 0 && this.seen >= 0) {
      const px = Math.round(G.X(clamp(x, 0, BAR))) + 0.5, mine = this.edit[bank] === play;
      gc.strokeStyle = mine ? T.playhead : rgba(T.playhead, 0.35); gc.lineWidth = mine ? 1.5 : 1;
      gc.beginPath(); gc.moveTo(px, g.y0); gc.lineTo(px, g.y1); gc.stroke(); gc.lineWidth = 1;
      if (mine && pts.length) {
        const v = clamp(valueAt(pts, x) ?? 1, 0, 1);
        gc.fillStyle = T.playhead; gc.beginPath(); gc.arc(px, G.Y(v), 3.5, 0, Math.PI * 2); gc.fill();
      }
      const hold = Math.round(this.m[9]);
      if (hold) {
        gc.font = SANS10; gc.fillStyle = T.amber; gc.textAlign = 'right';
        gc.fillText(tr(hold === 2 ? 'c.fx.warp.holdLooping' : 'c.fx.warp.holdRecording'), g.x1 - 4, g.y0 + 14); gc.textAlign = 'left';
      }
    }
  }

  /** A map over the bar; `fill` shades under it (volume maps). */
  private curve(gc: CanvasRenderingContext2D, G: EnvGeom, g: ReturnType<typeof warpGeom>, pts: AutoPoint[], stroke: string, width: number, fill: string | null) {
    const n = Math.max(64, Math.round(g.w));
    const path = () => {
      gc.beginPath();
      for (let i = 0; i <= n; i++) {
        const t = i / n * BAR, x = G.X(t), y = G.Y(clamp(valueAt(pts, t) ?? 1, 0, 1));
        if (i) gc.lineTo(x, y); else gc.moveTo(x, y);
      }
    };
    if (fill) { path(); gc.lineTo(G.X(BAR), g.y1); gc.lineTo(G.X(0), g.y1); gc.closePath(); gc.fillStyle = fill; gc.fill(); }
    path();
    gc.strokeStyle = stroke; gc.lineWidth = width; gc.stroke(); gc.lineWidth = 1;
  }
}

// ---------------------------------------------------------------- editing

const SHAPES: [CurveShape, string][] = [['curve', 'a.pl.shape.curve'], ['double', 'a.pl.shape.double'], ['hold', 'a.pl.shape.hold'], ['stairs', 'a.pl.shape.stairs'],
  ['pulse', 'a.pl.shape.pulse'], ['wave', 'a.pl.shape.wave'], ['halfSine', 'a.pl.shape.halfSine']];

function curMaps(fxId: number): { f: Fx; maps: WarpMaps } | null {
  const f = findFx(fxId)?.f; if (!f || !f.maps) return null;
  return { f, maps: structuredClone(plain(f.maps)) as WarpMaps };
}
/** The op that writes `points` into slot `k` of `bank`. */
function slotOp(fxId: number, bank: Bank, k: number, points: AutoPoint[], name?: string) {
  const c = curMaps(fxId); if (!c || !c.maps[bank][k]) return null;
  c.maps[bank][k] = { name: name ?? c.maps[bank][k].name, points };
  return A.fxOp({ ...plain(c.f), maps: c.maps });
}
/** Time values snap to 1/16 beat of depth. */
const SNAP_Y = 0.25 / DEPTH;
const snapT = (t: number, cell: number, free: boolean) => clamp(free ? t : Math.round(t / cell) * cell, 0, BAR);
const snapV = (v: number, bank: Bank, free: boolean) => clamp(free || bank === 'vol' ? v : Math.round(v / SNAP_Y) * SNAP_Y, 0, 1);
/** A map value as said in the status line: time maps in real beats back (`scale`: the Length). */
function valText(bank: Bank, v: number, scale = 1) { return bank === 'time' ? (v >= 0.9999 ? tr('c.fx.warp.now') : '−' + ((1 - v) * DEPTH * scale).toFixed(2) + ' ' + tr('c.fx.warp.beatsShort')) : Math.round(v * 100) + '%'; }

/** Type a new name for slot `k` (one undo step); an empty one brings the factory name back. */
export function renameSlot(cx: number, cy: number, fxId: number, viz: WarpViz, k: number) {
  const bank = viz.bank, s = findFx(fxId)?.f.maps?.[bank][k]; if (!s) return;
  openRename(cx, cy, tName(s.name), v => {
    const typed = [...v.trim()].slice(0, SLOT_NAME_MAX).join('');
    const cur = findFx(fxId)?.f.maps?.[bank][k]; if (!cur || typed === tName(cur.name)) return;
    const name = typed || (S.catalog?.warp?.[bank][k]?.name ?? '');
    if (name === cur.name) return;
    const op = slotOp(fxId, bank, k, structuredClone(plain(cur.points)), name); if (!op) return;
    commit([op], tr('c.fx.warp.renameSlot'));
    viz.set({ slot: k });
    say((k + 1) + ' · ' + tName(name));
  }, tr('c.fx.warp.renameSlot'));
}

/** Click a slot: edit it and play it (one undo step), like picking a pattern. */
export function pickSlot(fxId: number, viz: WarpViz, k: number) {
  const f = findFx(fxId)?.f; if (!f) return;
  const bank = viz.bank, name = tName(f.maps?.[bank][k]?.name ?? '');
  viz.set({ slot: k });
  const pid = bank === 'time' ? 'tslot' : 'vslot';
  if (Math.round(f.params[pid] ?? 0) !== k) commit([A.fxOp({ ...plain(f), params: { ...plain(f.params), [pid]: k } })], tr(bank === 'time' ? 'c.fx.warp.timeSlot' : 'c.fx.warp.volSlot'));
  say(tr(bank === 'time' ? 'c.fx.warp.timeSlot' : 'c.fx.warp.volSlot') + ' ' + (k + 1) + ' · ' + name);
}

/** Pointer down on the Warp canvas. `bump` asks for a redraw. */
export function warpDown(e: PointerEvent, cv: HTMLCanvasElement, fxId: number, viz: WarpViz, bump: () => void) {
  const f = findFx(fxId)?.f; if (!f) return;
  const r = cv.getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top, W = r.width, H = r.height;
  const G = envGeom(W, H), bank = viz.bank, k = viz.edit[bank], h = viz.hit(f, x, y, W, H);
  if (!h) return;
  e.preventDefault();
  if (h.kind === 'slot') {
    if (e.button === 2) { slotMenu(e.clientX, e.clientY, fxId, viz, h.k, bump); return; }
    if (e.button === 0) pickSlot(fxId, viz, h.k);
    return;
  }
  if (h.kind === 'name') {
    if (e.button === 2) slotMenu(e.clientX, e.clientY, fxId, viz, k, bump);
    else if (e.button === 0 && dblCheck('warp' + fxId + bank + k + 'name')) renameSlot(e.clientX, e.clientY, fxId, viz, k);
    return;
  }
  const pts = viz.points(f); if (!pts.length) return;
  if (h.kind === 'point' && e.button === 2) { pointMenu(e.clientX, e.clientY, fxId, viz, h.i); return; }
  if (e.button !== 0) return;
  if (viz.tool !== 'point') { drawDrag(e, cv, fxId, viz, pts, G); return; }
  if (h.kind === 'point') {
    if (e.altKey || dblCheck('warp' + fxId + bank + k + 'p' + h.i)) {
      const left = deletePoints(pts, new Set([h.i]));
      if (left) { const op = slotOp(fxId, bank, k, left); if (op) commit([op], tr('c.fx.warp.deletePoint')); }
      return;
    }
    dragPoints(e, fxId, viz, pts, h.i, G);
    return;
  }
  if (h.kind === 'handle') {
    if (dblCheck('warp' + fxId + bank + k + 'h' + h.i)) {
      const op = slotOp(fxId, bank, k, pts.map((q, j) => (j === h.i ? { ...q, tension: undefined } : q)).map(stripZero)); if (op) commit([op], tr('a.pl.bend'));
      return;
    }
    const A0 = pts[h.i - 1], B0 = pts[h.i], k0 = B0.tension ?? 0, sy = e.clientY;
    const g = new Gesture(tr('a.pl.bend'));
    track(ev => {
      const kk = dragTension(k0, ev.clientY - sy, A0, B0, ev.ctrlKey || ev.metaKey);
      const op = slotOp(fxId, bank, k, pts.map((q, j) => (j === h.i ? stripZero({ ...q, tension: kk }) : q))); if (op) g.update([op]);
    }, () => g.end(), 'ns-resize');
    return;
  }
  // empty plot: a new point that follows the pointer until release
  const t = snapT(G.T(x), viz.cellOf(f), e.altKey), v = snapV(G.V(y), bank, e.altKey);
  const add = addPoint(pts, t, v);
  dragPoints(e, fxId, viz, add.points, add.i, G, true);
}

/** Draw / Erase: every grid cell the drag covers gets the shape (Draw) or "no change" (Erase);
 *  Steps paints each cell at the height the pointer passes it. One undo step per drag. */
function drawDrag(e: PointerEvent, cv: HTMLCanvasElement, fxId: number, viz: WarpViz, pts0: AutoPoint[], G: EnvGeom) {
  const r = cv.getBoundingClientRect();
  const f = findFx(fxId)!.f, scale = mapScale(f.params.len), free = viz.tool === 'draw' && viz.shape[viz.bank] === 'free', grid = free ? FREE_CELL : viz.cellOf(f);
  pts0 = structuredClone(plain(pts0));
  const bank = viz.bank, slot = viz.edit[bank], shape = viz.shape[bank], erase = viz.tool === 'erase', paint = (shape === 'steps' || free) && !erase;
  const g = new Gesture(tr(erase ? 'c.fx.warp.tool.erase' : 'c.fx.warp.tool.draw'));
  const start = cellAt(G.T(e.clientX - r.left), grid), levels = new Map<number, number>();
  let last = start, lastLv = -1, full = false;
  const at = (ev: PointerEvent) => {
    const kx = cellAt(G.T(ev.clientX - r.left), grid), lv = snapV(G.V(ev.clientY - r.top), bank, free || ev.altKey);
    // steps: the cell under the pointer takes its level; cells a fast drag skipped take a level
    // between the two samples; the cell just left keeps the level it was painted with
    paintLevels(levels, last, lastLv, kx, lv);
    last = kx; lastLv = lv;
    const lo = paint ? Math.min(...levels.keys()) : start, hi = paint ? Math.max(...levels.keys()) : kx;
    const np = erase ? eraseCells(pts0, lo, hi, grid) : drawCells(pts0, shape, lo, hi, grid, levels);
    if (!np) { if (!full) say(tr('c.fx.warp.full')); full = true; return; }
    const op = slotOp(fxId, bank, slot, np); if (op) g.update([op]);
    if (paint) say(valText(bank, lv, scale));
    viz.hoverX = G.T(ev.clientX - r.left); viz.dirty = true;
  };
  at(e);
  track(at, () => g.end(), erase ? 'cell' : 'crosshair');
}

const stripZero = (q: AutoPoint): AutoPoint => { const o = { ...q }; if (!o.tension) delete o.tension; return o; };

function dragPoints(e: PointerEvent, fxId: number, viz: WarpViz, pts0: AutoPoint[], i: number, G: EnvGeom, added = false) {
  const bank = viz.bank, k = viz.edit[bank], q0 = pts0[i], sx = e.clientX, sy = e.clientY, cell = viz.cellOf(findFx(fxId)!.f);
  const g = new Gesture(tr(added ? 'c.fx.warp.addPoint' : 'c.fx.warp.movePoint'));
  const at = (ev: PointerEvent) => {
    const free = ev.altKey;
    let t = snapT(G.T(G.X(q0.t) + ev.clientX - sx), cell, free), v = snapV(G.V(G.Y(q0.v) + ev.clientY - sy), bank, free);
    if (ev.shiftKey) v = q0.v; // Shift: keep the value
    if (ev.ctrlKey || ev.metaKey) t = q0.t; // Ctrl: keep the time
    const m = movePoints(pts0, new Set([i]), t - q0.t, v - q0.v);
    const op = slotOp(fxId, bank, k, m.points); if (op) g.update([op]);
    const p = m.points[i];
    say(valText(bank, p.v, mapScale(findFx(fxId)?.f.params.len)) + ' · ' + tr('c.fx.warp.atBeat', { b: (p.t + 1).toFixed(2) }));
  };
  at(e);
  track(at, () => g.end(), 'grabbing');
  viz.dirty = true;
}

function pointMenu(cx: number, cy: number, fxId: number, viz: WarpViz, i: number) {
  const f = findFx(fxId)?.f; if (!f) return;
  const bank = viz.bank, k = viz.edit[bank], pts = viz.points(f), q = pts[i];
  const put = (np: AutoPoint[], lab: string) => { const op = slotOp(fxId, bank, k, np); if (op) commit([op], lab); };
  const items: Parameters<typeof openMenu>[2] = [{ t: 'title', label: valText(bank, q.v, mapScale(f.params.len)) + ' · ' + tr('c.fx.warp.atBeat', { b: (q.t + 1).toFixed(2) }) }];
  if (i > 0) {
    items.push({ t: 'sec', label: tr('a.pl.curveType') });
    for (const [s, key] of SHAPES) items.push({ t: 'item', label: tr(key as Parameters<typeof tr>[0]), checked: (q.shape ?? 'curve') === s, act: () => put(setShape(pts, [i], s), tr('a.pl.curveType')) });
    if (bank === 'time') {
      // the segment ending here at a musical speed: slope = 2^(n/12) − 1 beats per beat
      const a = pts[i - 1], dt = q.t - a.t, rdt = dt;
      const at = (n: number) => () => { const v = clamp(a.v + (Math.pow(2, n / 12) - 1) * rdt / DEPTH, 0, 1); put(pts.map((p, j) => (j === i ? { ...p, v, shape: undefined, tension: undefined } : p)).map(stripZero).map(clean), tr('c.fx.warp.speed')); };
      if (dt > 0) {
        items.push({ t: 'sec', label: tr('c.fx.warp.segSpeed') });
        for (const [n, lab] of [[0, '×1'], [-12, '×0.5 (−12 st)'], [-7, '−7 st'], [-1, '−1 st'], [1, '+1 st']] as [number, string][]) items.push({ t: 'item', label: lab, act: at(n) });
        items.push({ t: 'item', label: tr('c.fx.warp.stopHere'), act: () => put(pts.map((p, j) => (j === i ? clean({ ...p, v: clamp(a.v - rdt / DEPTH, 0, 1), shape: undefined, tension: undefined }) : p)), tr('c.fx.warp.speed')) });
        items.push({ t: 'item', label: tr('c.fx.warp.reverseHere'), act: () => put(pts.map((p, j) => (j === i ? clean({ ...p, v: clamp(a.v - 2 * rdt / DEPTH, 0, 1), shape: undefined, tension: undefined }) : p)), tr('c.fx.warp.speed')) });
      }
    }
  }
  items.push({ t: 'sep' }, { t: 'item', label: tr('c.fx.warp.deletePoint'), danger: true, disabled: pts.length < 2, act: () => { const left = deletePoints(pts, new Set([i])); if (left) put(left, tr('c.fx.warp.deletePoint')); } });
  openMenu(cx, cy, items, 60 + items.length * 26);
}
const clean = (q: AutoPoint): AutoPoint => { const o = { ...q } as AutoPoint; if (!o.shape) delete o.shape; if (!o.tension) delete o.tension; return o; };

let clip: { bank: Bank; slot: { name: string; points: AutoPoint[] } } | null = null;
function slotMenu(cx: number, cy: number, fxId: number, viz: WarpViz, k: number, bump: () => void) {
  const f = findFx(fxId)?.f; if (!f || !f.maps) return;
  const bank = viz.bank, s = f.maps[bank][k], fac = S.catalog?.warp?.[bank][k];
  const put = (slot: { name: string; points: AutoPoint[] }, lab: string) => { const op = slotOp(fxId, bank, k, structuredClone(plain(slot.points)), slot.name); if (op) commit([op], lab); viz.set({ slot: k }); bump(); };
  // the library: ready-made maps of this bank, one submenu per category
  const lib = S.catalog?.warpLibrary?.[bank] ?? [];
  const cats = [...new Set(lib.map(m => m.cat))];
  const libItems: MenuItem[] = cats.map(c => ({ t: 'sub', label: tName(c), items: lib.filter(m => m.cat === c).map(m => ({ t: 'item', label: tName(m.name), act: () => {
    put({ name: m.name, points: m.points }, tr('c.fx.warp.loadMap'));
    say(tr(bank === 'time' ? 'c.fx.warp.timeSlot' : 'c.fx.warp.volSlot') + ' ' + (k + 1) + ' · ' + tName(m.name));
  } }) as MenuItem) }));
  openMenu(cx, cy, [
    { t: 'title', label: (k + 1) + ' · ' + tName(s?.name ?? '') },
    ...(libItems.length ? [{ t: 'sec', label: tr('c.fx.warp.library') } as MenuItem, ...libItems, { t: 'sep' } as MenuItem] : []),
    { t: 'item', label: tr('c.fx.warp.renameSlot') + '…', act: () => queueMicrotask(() => renameSlot(cx, cy, fxId, viz, k)) },
    { t: 'item', label: tr('c.fx.warp.copySlot'), act: () => { clip = { bank, slot: structuredClone(plain(s)) }; } },
    { t: 'item', label: tr('c.fx.warp.pasteSlot'), disabled: !clip, act: () => { if (clip) put(clip.slot, tr('c.fx.warp.pasteSlot')); } },
    { t: 'item', label: tr('c.fx.warp.clearSlot'), act: () => put({ name: s?.name ?? '', points: [{ t: 0, v: 1 }, { t: BAR, v: 1 }] }, tr('c.fx.warp.clearSlot')) },
    { t: 'item', label: tr('c.fx.warp.restoreSlot'), disabled: !fac, act: () => { if (fac) put(fac, tr('c.fx.warp.restoreSlot')); } },
    { t: 'sep' },
    // switching slots over the song: an automation clip of the slot parameter (hold points)
    { t: 'item', label: tr('c.fx.warp.automateSlots'), act: () => queueMicrotask(() => paramMenu(cx, cy, { kind: 'fx', fxId, param: bank === 'time' ? 'tslot' : 'vslot' }, null, FXMETA.warp.color)) },
  ], 256 + (libItems.length + 2) * 26);
}

/** Pointer move without buttons: hover state and cursor. */
export function warpHover(e: PointerEvent, cv: HTMLCanvasElement, fxId: number, viz: WarpViz) {
  const f = findFx(fxId)?.f; if (!f) return false;
  const r = cv.getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top;
  const h = viz.hit(f, x, y, r.width, r.height), g = warpGeom(r.width, r.height);
  const hx = h && (h.kind === 'plot' || h.kind === 'point' || h.kind === 'handle') ? clamp((x - g.x0) / g.w * BAR, 0, BAR) : null;
  const same = JSON.stringify(h) === JSON.stringify(viz.hover) && hx === viz.hoverX;
  viz.hover = h; viz.hoverX = hx;
  cv.style.cursor = editionCursorStyle(!h ? 'default' : h.kind === 'point' ? 'grab' : h.kind === 'handle' ? 'ns-resize' : h.kind === 'plot' ? (viz.tool === 'erase' ? 'cell' : 'crosshair') : 'pointer');
  if (h?.kind === 'slot' && !same) {
    const key = slotKey(f.params, viz.bank, h.k);
    say((h.k + 1) + ' · ' + tName(f.maps?.[viz.bank][h.k]?.name ?? '') + (key ? ' · ' + key : ''));
  }
  if (h?.kind === 'name' && !same) say(tr('c.fx.warp.nameTip'));
  return !same;
}
