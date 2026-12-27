// Warp's Draw and Erase tools: one shape stamped into every grid cell a drag covers, written as
// map points (the engine reads them like any other map, dsp::warp). Pure, so tests pin them.
import type { AutoPoint } from '../api/types';
import { valueAt } from './automation';
import { clamp } from './format';
import { BAR, DEPTH } from './warp';

export type Bank = 'time' | 'vol';
/** steps: each cell holds the level drawn there (time: how far back, volume: gain).
 *  repeat: every cell replays the first cell of the drag (a stutter). reverse / half: each cell
 *  plays backwards / at half speed. gate: on for the first half of each cell. fadeIn / fadeOut. */
/** free: the line as the hand drew it, off the grid. */
export type DrawShape = 'free' | 'steps' | 'repeat' | 'reverse' | 'half' | 'gate' | 'fadeIn' | 'fadeOut';
export const DRAW_SHAPES: Record<Bank, DrawShape[]> = { time: ['free', 'steps', 'repeat', 'reverse', 'half'], vol: ['free', 'steps', 'gate', 'fadeIn', 'fadeOut'] };
/** Grid cell widths, beats (1/8T and 1/16T divide the bar into 12 and 24). */
export const GRIDS: { label: string; beats: number }[] = [
  { label: '1/4', beats: 1 }, { label: '1/8', beats: 0.5 }, { label: '1/16', beats: 0.25 }, { label: '1/32', beats: 0.125 },
  { label: '1/8T', beats: 1 / 3 }, { label: '1/16T', beats: 1 / 6 },
];
/** dsp::warp / model.rs WARP_POINTS */
export const MAX_POINTS = 256;
const EPS = 1e-9;

/** Freehand's own cell: fine enough for a hand, few enough points for a map (map units). */
export const FREE_CELL = BAR / 96;

export const cellCount = (grid: number) => Math.max(1, Math.round(BAR / grid));
export const cellAt = (t: number, grid: number) => clamp(Math.floor(t / grid + EPS), 0, cellCount(grid) - 1);

/** The points of one cell (from `c0` to `c1`, map units) of `shape`. `first` = the drag's first
 *  cell (repeat replays it), `level` = the value drawn in this cell (steps). Map units stretch with
 *  the Length, depth included, so the same points mean the same speeds at any Length. */
export function cellPoints(shape: DrawShape, c0: number, c1: number, first: number, level: number): AutoPoint[] {
  const w = c1 - c0, m = c0 + w / 2;
  switch (shape) {
    case 'free': case 'steps': return [{ t: c0, v: level }, { t: c1, v: level }];
    // the read position stays on the first cell: Y = c0 − first, constant in the cell
    case 'repeat': { const v = clamp(1 - (c0 - first) / DEPTH, 0, 1); return [{ t: c0, v }, { t: c1, v }]; }
    // Y grows 2 beats per beat (backwards at normal speed) / ½ beat per beat (half speed)
    case 'reverse': return [{ t: c0, v: 1 }, { t: c1, v: clamp(1 - 2 * w / DEPTH, 0, 1) }];
    case 'half': return [{ t: c0, v: 1 }, { t: c1, v: clamp(1 - 0.5 * w / DEPTH, 0, 1) }];
    case 'gate': return [{ t: c0, v: 1 }, { t: m, v: 1 }, { t: m, v: 0 }, { t: c1, v: 0 }];
    case 'fadeIn': return [{ t: c0, v: 0 }, { t: c1, v: 1 }];
    case 'fadeOut': return [{ t: c0, v: 1 }, { t: c1, v: 0 }];
  }
}

/** Whether cutting the segment that ends at `p` keeps its curve exactly (straight or hold). */
const cutsExactly = (p: AutoPoint) => (p.shape ?? 'curve') === 'hold' || ((p.shape ?? 'curve') === 'curve' && !p.tension);
/** Interior points following the original map between `from` and `to` (a shaped segment cut in
 *  two: its kept part is redrawn as short straight pieces, so it sounds as before the cut). */
function follow(pts: AutoPoint[], from: number, to: number, shape: AutoPoint['shape']): AutoPoint[] {
  const out: AutoPoint[] = [];
  if (shape === 'pulse' || shape === 'stairs') {
    // steps stay steps: a hold point at every change (found to 1/512 of the piece)
    // a pulse starts on its end value: jump there right at the start of the piece
    let prev = valueAt(pts, from + 1e-9) ?? 1;
    out.push({ t: from, v: prev });
    for (let i = 1; i < STEP_SAMPLES; i++) {
      const t = from + (to - from) * i / STEP_SAMPLES, v = valueAt(pts, t) ?? 1;
      if (v !== prev) { out.push({ t, v, shape: 'hold' }); prev = v; }
    }
    return out;
  }
  for (let i = 1; i < CUT_SAMPLES; i++) { const t = from + (to - from) * i / CUT_SAMPLES; out.push({ t, v: valueAt(pts, t) ?? 1 }); }
  return out;
}
const CUT_SAMPLES = 16, STEP_SAMPLES = 512;

/** `pts` with `t0..t1` replaced by `inner` (which starts at t0 and ends at t1): the map keeps its
 *  value up to t0 and from t1 on, jumping into and out of the new part; a shaped segment the edit
 *  cuts keeps its sound on the untouched side. Null when the map would hold more points than the
 *  engine takes. */
export function stamp(pts: AutoPoint[], t0: number, t1: number, inner: AutoPoint[]): AutoPoint[] | null {
  const vb = valueAt(pts, t0 - 1e-6) ?? 1, va = valueAt(pts, t1 + 1e-6) ?? 1;
  const out: AutoPoint[] = pts.filter(p => p.t < t0 - EPS);
  // the segment running across t0 (and the one across t1), if any
  const li = pts.findIndex((p, i) => i > 0 && p.t > t0 + EPS && pts[i - 1].t < t0 - EPS);
  const ri = pts.findIndex((p, i) => i > 0 && p.t > t1 + EPS && pts[i - 1].t < t1 - EPS);
  if (li > 0 && !cutsExactly(pts[li])) out.push(...follow(pts, pts[li - 1].t, t0, pts[li].shape));
  if (t0 > EPS) out.push({ t: t0, v: vb });
  out.push(...inner);
  if (t1 < BAR - EPS) out.push({ t: t1, v: va });
  const after = pts.filter(p => p.t > t1 + EPS);
  if (ri > 0 && !cutsExactly(pts[ri])) {
    const sh = pts[ri].shape, steps = sh === 'pulse' || sh === 'stairs';
    out.push(...follow(pts, t1, pts[ri].t, sh));
    // the segment's last piece: straight, or for steps a hold that lands on the end value
    after[0] = steps ? { t: pts[ri].t, v: valueAt(pts, pts[ri].t - 1e-9) ?? pts[ri].v, shape: 'hold' } : { t: pts[ri].t, v: pts[ri].v };
    if (steps && after[0].v !== pts[ri].v) after.splice(1, 0, { t: pts[ri].t, v: pts[ri].v });
  }
  out.push(...after);
  // drop repeats (a jump to the same value is no jump)
  const clean = out.filter((p, i) => i === 0 || p.t !== out[i - 1].t || p.v !== out[i - 1].v);
  return clean.length > MAX_POINTS ? null : clean;
}

/** `line` with the points left out that a straight line between its neighbors already passes within `tol` of. */
export function thin(line: AutoPoint[], tol: number): AutoPoint[] {
  if (line.length < 3) return line;
  const a = line[0], b = line[line.length - 1];
  let far = 0, at = 0;
  for (let i = 1; i < line.length - 1; i++) {
    const d = Math.abs(line[i].v - (a.v + (b.v - a.v) * (line[i].t - a.t) / (b.t - a.t)));
    if (d > far) { far = d; at = i; }
  }
  return far <= tol ? [a, b] : [...thin(line.slice(0, at + 1), tol).slice(0, -1), ...thin(line.slice(at), tol)];
}

/** The map after drawing `shape` over cells `a..b` (either order) of `grid` map units. `levels`:
 *  the value drawn per cell (steps; other shapes ignore it). */
export function drawCells(pts: AutoPoint[], shape: DrawShape, a: number, b: number, grid: number, levels: Map<number, number>): AutoPoint[] | null {
  const k0 = Math.min(a, b), k1 = Math.max(a, b), first = k0 * grid;
  if (shape === 'free') {
    const line: AutoPoint[] = [];
    for (let k = k0; k <= k1 + 1; k++) line.push({ t: Math.min(BAR, k * grid), v: levels.get(Math.min(k, k1)) ?? 1 });
    return stamp(pts, k0 * grid, Math.min(BAR, (k1 + 1) * grid), thin(line, 0.006));
  }
  const inner: AutoPoint[] = [];
  for (let k = k0; k <= k1; k++) {
    const c0 = k * grid, c1 = Math.min(BAR, (k + 1) * grid);
    inner.push(...cellPoints(shape, c0, c1, first, levels.get(k) ?? 1));
  }
  return stamp(pts, k0 * grid, Math.min(BAR, (k1 + 1) * grid), inner);
}

/** Erase: cells `a..b` back to "no change" (time: now, volume: full). */
export function eraseCells(pts: AutoPoint[], a: number, b: number, grid: number): AutoPoint[] | null {
  const t0 = Math.min(a, b) * grid, t1 = Math.min(BAR, (Math.max(a, b) + 1) * grid);
  return stamp(pts, t0, t1, [{ t: t0, v: 1 }, { t: t1, v: 1 }]);
}

/** Steps painting, one pointer move: the cell under the pointer (`kx`) takes level `lv`; cells a
 *  fast drag skipped since the last move (`last`, at `lastLv`, −1 = the first move) take a level
 *  between the two; the cell just left keeps the level it was painted with. */
export function paintLevels(levels: Map<number, number>, last: number, lastLv: number, kx: number, lv: number) {
  const n = Math.abs(kx - last);
  for (let j = 1; j < n; j++) levels.set(last + Math.sign(kx - last) * j, lastLv < 0 ? lv : lastLv + (lv - lastLv) * j / n);
  levels.set(kx, lv);
}

/** Whether a map is "no change" (empty slot): flat at 1. */
export const isNeutral = (pts: AutoPoint[]) => pts.every(p => p.v >= 0.9999);
