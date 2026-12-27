// Drawing on an automation clip with the pencil: the stroke, thinned to the points that carry its
// shape, takes the place of the points it passes over.
import type { AutoPoint } from '../api/types';

/** The points of `path` that keep it within `tol` (0..1) of what was drawn (Ramer-Douglas-Peucker on the value). */
export function thin(path: AutoPoint[], tol: number): AutoPoint[] {
  if (path.length < 3) return path;
  const a = path[0], b = path[path.length - 1];
  let worst = 0, at = 0;
  for (let i = 1; i < path.length - 1; i++) {
    const f = b.t > a.t ? (path[i].t - a.t) / (b.t - a.t) : 0, d = Math.abs(path[i].v - (a.v + (b.v - a.v) * f));
    if (d > worst) { worst = d; at = i; }
  }
  return worst <= tol ? [a, b] : [...thin(path.slice(0, at + 1), tol).slice(0, -1), ...thin(path.slice(at), tol)];
}

/** One stroke's samples in time order: going back over a stretch redraws it. */
export class Stroke {
  private pts: AutoPoint[] = [];
  add(t: number, v: number) {
    const last = this.pts[this.pts.length - 1];
    if (!last) { this.pts = [{ t, v }]; return; }
    // drop what lies between the last sample and this one: it was drawn over
    const lo = Math.min(this.at, t), hi = Math.max(this.at, t);
    this.pts = this.pts.filter(p => p.t < lo - 1e-9 || p.t > hi + 1e-9 || Math.abs(p.t - this.at) < 1e-9 && p.t !== t);
    this.pts.push({ t, v });
    this.pts.sort((x, y) => x.t - y.t);
    this.at = t;
  }
  private at = 0;
  start(t: number, v: number) { this.at = t; this.pts = [{ t, v }]; }
  get path() { return this.pts; }
}

/** `points` with the stroke `path` in place of what lay under it. */
export function drawInto(points: readonly AutoPoint[], path: AutoPoint[], tol = 0.012): AutoPoint[] {
  if (!path.length) return [...points];
  const a = path[0].t, b = path[path.length - 1].t;
  return [...points.filter(p => p.t < a - 1e-6), ...thin(path, tol), ...points.filter(p => p.t > b + 1e-6)];
}
