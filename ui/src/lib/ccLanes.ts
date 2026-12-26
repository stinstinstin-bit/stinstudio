// Controller lanes (engine `model::CcLane`): a pattern's recorded or drawn MIDI CC moves of one
// channel, edited in the Piano roll's lane (FL's event editor CC lanes, Live's clip envelopes).
import type { AutoPoint, Channel, CcLane, Id, Pattern } from '../api/types';
import { valueAt } from './automation';
import { t, type TranslationKey } from './i18n';

/** Model.rs `CC_LANE_POINTS_MAX` / `CC_LANES_MAX`. */
export const CC_LANE_POINTS_MAX = 16384;
export const CC_LANES_MAX = 256;
/** The song's length in beats (model.rs `TOTAL_BEATS`): a lane point's time stays inside it. */
const SONG_BEATS = 2048;

/** Whether CC `cc` may have a lane (model.rs `cc_lane_ok`): not the pedal (64, it is in the notes) nor 120..127. */
export const ccLaneOk = (cc: number) => Number.isInteger(cc) && cc >= 0 && cc < 120 && cc !== 64;

/** What `putPattern` refuses about a pattern's lanes (ops.rs `check_cc_lanes`), or null. */
export function ccLanesError(pt: Pattern, known: (ch: Id) => boolean): string | null {
  const lanes = pt.cc ?? [];
  if (lanes.length > CC_LANES_MAX) return `pattern ${pt.id}: at most ${CC_LANES_MAX} controller lanes`;
  for (const l of lanes) {
    if (!ccLaneOk(l.cc)) return `controller lane CC ${l.cc}: 0..119, not 64 (the pedal is in the notes)`;
    if (!known(l.ch)) return `no channel with id ${l.ch}`;
    if (l.points.length > CC_LANE_POINTS_MAX) return `controller lane: at most ${CC_LANE_POINTS_MAX} points`;
    if (l.points.some(q => !(Number.isFinite(q.t) && q.t >= 0 && q.t <= SONG_BEATS && Number.isFinite(q.v) && q.v >= 0 && q.v <= 1)))
      return 'controller lane points: t within the song (beats), v 0..1';
    if (l.points.some(q => q.tension != null && !(q.tension >= -1 && q.tension <= 1))) return 'controller lane point tension must be -1..1';
  }
  return null;
}

/** A point as the engine stores it: no default tension or shape. */
function plain(q: AutoPoint): AutoPoint {
  const o: AutoPoint = { t: Math.min(SONG_BEATS, Math.max(0, q.t)), v: Math.min(1, Math.max(0, q.v)) };
  if (q.tension) o.tension = Math.min(1, Math.max(-1, q.tension));
  if (q.shape && q.shape !== 'curve') o.shape = q.shape;
  return o;
}

/** The engine's `Pattern::tidy_cc`: sorted points (stable), one lane per channel and CC (a repeat joins the first), known
 *  channels and CCs only, no empty lane, the field gone when nothing is left. In place. */
export function tidyCcLanes(pt: Pattern, known: (ch: Id) => boolean = () => true): void {
  if (!pt.cc) return;
  const out: CcLane[] = [];
  for (const l of pt.cc) {
    if (!ccLaneOk(l.cc) || !known(l.ch)) continue;
    const pts = l.points.filter(q => Number.isFinite(q.t) && Number.isFinite(q.v) && Number.isFinite(q.tension ?? 0)).map(plain);
    const same = out.find(x => x.ch === l.ch && x.cc === l.cc);
    if (same) same.points.push(...pts);
    else out.push({ ch: l.ch, cc: l.cc, points: pts });
  }
  for (const l of out) {
    l.points = l.points.map((q, i) => [q, i] as const).sort((a, b) => a[0].t - b[0].t || a[1] - b[1]).map(([q]) => q).slice(0, CC_LANE_POINTS_MAX);
  }
  const kept = out.filter(l => l.points.length).slice(0, CC_LANES_MAX);
  if (kept.length) pt.cc = kept;
  else delete pt.cc;
}

/** The lane of channel `ch`'s CC `cc` in `pt`, if any. */
export const laneOf = (pt: Pattern, ch: Id, cc: number): CcLane | undefined => pt.cc?.find(l => l.ch === ch && l.cc === cc);

/** The CC numbers channel `ch` has lanes for in `pt`, ascending. */
export const lanesOf = (pt: Pattern, ch: Id): number[] => (pt.cc ?? []).filter(l => l.ch === ch).map(l => l.cc).sort((a, b) => a - b);

/** The lane's value at pattern beat `t` (held before its first point and after its last), or null without points. */
export const laneValue = (points: AutoPoint[], t: number): number | null => valueAt(points, t);

/** `pt` with channel `ch`'s CC `cc` lane holding `points` (none: the lane goes). A copy; `pt` is not changed. */
export function withLane(pt: Pattern, ch: Id, cc: number, points: AutoPoint[]): Pattern {
  const rest = (pt.cc ?? []).filter(l => !(l.ch === ch && l.cc === cc));
  const lanes = points.length ? [...rest, { ch, cc, points: points.map(plain) }] : rest;
  const out: Pattern = { ...pt };
  if (lanes.length) out.cc = lanes;
  else delete out.cc;
  return out;
}

/**
 * A freehand stroke from `a` to `b` (beats, 0..1): the points the stroke passes over go and the line from `a` to `b`
 * takes their place (FL's event editor pencil). A stroke drawn point by point (each move from the last) builds the shape
 * the pointer drew. `snap` > 0 puts both ends on that beat grid.
 */
export function strokeLane(points: AutoPoint[], a: { t: number; v: number }, b: { t: number; v: number }, snap = 0): AutoPoint[] {
  const at = (t: number) => Math.max(0, snap > 0 ? Math.round(t / snap) * snap : t);
  const clamp = (v: number) => Math.min(1, Math.max(0, v));
  let p = { t: at(a.t), v: clamp(a.v) }, q = { t: at(b.t), v: clamp(b.v) };
  if (q.t < p.t) [p, q] = [q, p];
  const keep = points.filter(x => x.t < p.t - 1e-9 || x.t > q.t + 1e-9);
  const add: AutoPoint[] = q.t - p.t < 1e-9 ? [{ t: p.t, v: q.v }] : [{ t: p.t, v: p.v }, { t: q.t, v: q.v }];
  return [...keep, ...add].sort((x, y) => x.t - y.t);
}

/** Point `i` moved to (`t`, `v`), kept between its neighbours. */
export function movePoint(points: AutoPoint[], i: number, t: number, v: number): AutoPoint[] {
  if (!points[i]) return points;
  const lo = i > 0 ? points[i - 1].t : 0, hi = i + 1 < points.length ? points[i + 1].t : SONG_BEATS;
  const out = points.slice();
  out[i] = { ...points[i], t: Math.min(hi, Math.max(lo, t)), v: Math.min(1, Math.max(0, v)) };
  return out;
}

/** The points between beats `t0` and `t1` gone (an eraser stroke). */
export const erasePoints = (points: AutoPoint[], t0: number, t1: number): AutoPoint[] =>
  points.filter(x => x.t < Math.min(t0, t1) - 1e-9 || x.t > Math.max(t0, t1) + 1e-9);

/** The point nearest to `t` within `reach` beats (by time), or -1. */
export function pointNear(points: AutoPoint[], t: number, reach: number): number {
  let best = -1, d = reach;
  points.forEach((x, i) => { const e = Math.abs(x.t - t); if (e <= d) { d = e; best = i; } });
  return best;
}

/** The names a sampler map gives its controllers (`label_ccN=` in a Chop Multi's maps, every part's), by CC number. */
export function ccLabels(c: Channel | null | undefined): Map<number, string> {
  const out = new Map<number, string>();
  if (!c || c.kind !== 'sample') return out;
  const m = c.chop?.multi;
  if (!m) return out;
  for (const text of [m.sfz, ...(m.parts ?? []).map(p => p.sfz)]) {
    for (const raw of text.split(/\r?\n/)) {
      const ci = raw.indexOf('//');
      const line = ci >= 0 ? raw.slice(0, ci) : raw;
      if (line.trim().startsWith('#')) continue;
      const re = /(?:^|\s)label_cc(\d+)=/gi;
      for (let x = re.exec(line); x; x = re.exec(line)) {
        const cc = Number(x[1]), rest = line.slice(re.lastIndex), end = rest.search(/\s+[A-Za-z_][\w$]*=|</);
        const name = (end < 0 ? rest : rest.slice(0, end)).trim();
        if (cc < 128 && name && !out.has(cc)) out.set(cc, name);
      }
    }
  }
  return out;
}

/** General MIDI's names of the controllers producers reach for (shown where an instrument names none). */
const GM: Record<number, TranslationKey> = {
  1: 'c.cc.gm1', 2: 'c.cc.gm2', 4: 'c.cc.gm4', 5: 'c.cc.gm5', 7: 'c.cc.gm7', 8: 'c.cc.gm8', 10: 'c.cc.gm10', 11: 'c.cc.gm11',
  71: 'c.cc.gm71', 72: 'c.cc.gm72', 73: 'c.cc.gm73', 74: 'c.cc.gm74', 91: 'c.cc.gm91', 93: 'c.cc.gm93',
};

/** A lane's name: "CC 74 · Bright" with the instrument's label, else General MIDI's, else "CC 74". */
export function ccName(cc: number, labels?: ReadonlyMap<number, string>): string {
  const n = labels?.get(cc) ?? (GM[cc] ? t(GM[cc]) : undefined);
  return n ? t('c.cc.named', { n: cc, name: n }) : t('c.cc.name', { n: cc });
}

/** The CCs the lane picker offers first: the channel's lanes, the instrument's named ones, then the common ones. */
export function ccChoices(have: number[], labels: ReadonlyMap<number, string>): number[] {
  const out: number[] = [];
  for (const cc of [...have, ...[...labels.keys()].sort((a, b) => a - b), 1, 11, 74, 71, 7, 10, 2]) if (ccLaneOk(cc) && !out.includes(cc)) out.push(cc);
  return out;
}

/** A lane value as the readout shows it: 0..127. */
export const ccText = (v: number) => String(Math.round(Math.min(1, Math.max(0, v)) * 127));
