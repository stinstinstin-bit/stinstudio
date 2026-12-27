// A pattern's feel: its groove (from the project's groove pool) and its channels' non-destructive
// quantize, applied while playing. The engine's crates/engine/src/feel.rs, mirrored: where a note
// plays, what the ops accept, and taking a groove from a list of hits. Pure logic.
import type { Feel, Groove, GrooveBase, GroovePoint, GrooveUse, Id, Op, Pattern, Project, Quantize } from '../api/types';
import FACTORY from './grooves.json';

export const GROOVE_POINTS_MAX = 64;
export const GROOVES_MAX = 64;
export const GROOVE_NAME_MAX = 80;
/** The largest global groove amount (130 %). */
export const GROOVE_AMOUNT_MAX = 1.3;
/** The quantize grid in 16th steps. */
export const QUANTIZE_GRID = { min: 0.25, max: 16 } as const;

/** Grid step of a groove in 16ths. */
export const GROOVE_STEPS: Record<GrooveBase, number> = { sixteenth: 1, eighth: 2, sixteenthTriplet: 2 / 3, eighthTriplet: 4 / 3 };

export interface FactoryGroove { id: string; name: string; base: GrooveBase; points: GroovePoint[] }
export const FACTORY_GROOVES = FACTORY as FactoryGroove[];

export const groovesOf = (p: Pick<Project, 'stin'>): Groove[] => p.stin?.grooves ?? [];
export const grooveAmountOf = (p: Pick<Project, 'stin'>): number => p.stin?.grooveAmount ?? 1;

const within = (v: unknown, lo: number, hi: number) => typeof v === 'number' && Number.isFinite(v) && v >= lo && v <= hi;

/** Why a groove cannot go into the pool, or null (`Groove::check`). */
export function grooveError(g: Groove): string | null {
  if (!g.points.length || g.points.length > GROOVE_POINTS_MAX) return `a groove has 1..=${GROOVE_POINTS_MAX} points`;
  if (g.points.some(x => !within(x.shift ?? 0, -0.5, 0.5) || !within(x.vel ?? 1, 0, 2))) return "a groove point's shift is -0.5..0.5 and its vel 0..2";
  if ([...g.name].length > GROOVE_NAME_MAX) return `a groove name has at most ${GROOVE_NAME_MAX} characters`;
  return null;
}
export const quantizeError = (q: Quantize): string | null =>
  within(q.grid, QUANTIZE_GRID.min, QUANTIZE_GRID.max) && within(q.amount, 0, 1) ? null : 'quantize: the grid is 0.25..16 steps and the amount 0..1';

/** Why a pattern's feel cannot be used, or null (`Feel::check`). */
export function feelError(p: Project, f: Feel | undefined): string | null {
  if (f?.groove) {
    const g = f.groove;
    if (!groovesOf(p).some(x => x.id === g.groove)) return `no groove with id ${g.groove}`;
    if (!within(g.timing ?? 1, 0, 1) || !within(g.velocity ?? 0, -1, 1) || !within(g.random ?? 0, 0, 1)) return 'groove timing and random are 0..1, velocity -1..1';
  }
  for (const [ch, q] of Object.entries(f?.quantize ?? {})) {
    if (!p.channels?.some(c => c.id === Number(ch))) return `no channel with id ${ch}`;
    const e = quantizeError(q); if (e) return e;
  }
  return null;
}

/** The feel as the engine writes it (a copy): absent when empty, `ends` only when on. */
export function tidyFeel(f: Feel | null | undefined): Feel | undefined {
  if (!f) return undefined;
  const out: Feel = {};
  if (f.groove) out.groove = { groove: f.groove.groove, timing: f.groove.timing ?? 1, velocity: f.groove.velocity ?? 0, random: f.groove.random ?? 0 };
  const q = Object.entries(f.quantize ?? {});
  if (q.length) out.quantize = Object.fromEntries(q.map(([k, v]) => [k, { grid: v.grid, amount: v.amount, ...(v.ends ? { ends: true } : {}) }]));
  return out.groove || out.quantize ? out : undefined;
}

/** The feel with the groove set (or taken off with null). */
export const withGroove = (f: Feel | undefined, g: GrooveUse | null): Feel | undefined => tidyFeel({ ...f, groove: g ?? undefined });
/** The feel with the quantize of `chans` set (or taken off with null). */
export function withQuantize(f: Feel | undefined, chans: Iterable<Id>, q: Quantize | null): Feel | undefined {
  const quantize = { ...f?.quantize };
  for (const ch of chans) if (q) quantize[String(ch)] = q; else delete quantize[String(ch)];
  return tidyFeel({ ...f, quantize });
}
/** The feel a copy of some channels' notes keeps: the groove, and those channels' quantize (`from` → `to`). */
export function feelFor(f: Feel | undefined, chans: Iterable<readonly [from: Id, to: Id]>): Feel | undefined {
  const quantize: Record<string, Quantize> = {};
  for (const [from, to] of chans) { const q = f?.quantize?.[String(from)]; if (q) quantize[String(to)] = q; }
  return tidyFeel({ groove: f?.groove, quantize });
}
export const quantizeOf = (pt: Pattern, ch: Id): Quantize | null => pt.stinFeel?.quantize?.[String(ch)] ?? null;

const fr = Math.fround;
const M64 = (1n << 64n) - 1n;
/** SplitMix64's finalizer (chanfunc.rs `splitmix`). */
function splitmix(x: bigint): bigint {
  let z = (x + 0x9E3779B97F4A7C15n) & M64;
  z = ((z ^ (z >> 30n)) * 0xBF58476D1CE4E5B9n) & M64;
  z = ((z ^ (z >> 27n)) * 0x94D049BB133111EBn) & M64;
  return z ^ (z >> 31n);
}
const f64 = new DataView(new ArrayBuffer(8));
const bitsOf = (x: number) => { f64.setFloat64(0, x); return f64.getBigUint64(0); };

/** Swing in steps added to a note on an odd 16th (crates/engine/src/model.rs `swing_offset`). */
export function swingOffset(step: number, swing: number): number {
  const r = Math.round(step);
  if (swing <= 0 || Math.abs(step - r) > 1e-3 || ((r % 2) + 2) % 2 !== 1) return 0;
  return 0.5 * Math.min(1, swing);
}

/** A note's place as written: steps in 16ths, velocity 0..1. */
export interface Placed { step: number; len: number; vel: number }

/**
 * Where the notes of `pt` play (`Placer::place`): quantized, then moved by the groove, or swung
 * when the pattern has none. `chanSwing` is the channel's own swing (a groove replaces it too).
 */
export function placer(p: Pick<Project, 'stin'>, pt: Pattern): (ch: Id, key: number, chanSwing: number, n: Placed) => Placed {
  const quantize = pt.stinFeel?.quantize, use = pt.stinFeel?.groove;
  const g = use && groovesOf(p).find(x => x.id === use.groove && x.points.length > 0), amount = grooveAmountOf(p);
  return (ch, key, chanSwing, n) => {
    let { step, len, vel } = n;
    const q = quantize?.[String(ch)];
    if (q) {
      const grid = fr(q.grid), by = fr(q.amount);
      const to = (x: number) => { const s = fr(x); return fr(s + fr(fr(fr(Math.round(fr(s / grid))) * grid - s) * by)); };
      const start = to(step);
      // a note shorter than the grid keeps its length instead of vanishing
      if (q.ends) { const end = to(step + len); if (end - start > 1e-3) len = end - start; }
      step = start;
    }
    if (!g || !use) return { step: step + swingOffset(step, Math.min(1, (pt.swing ?? 0) + chanSwing)), len, vel };
    const grid = GROOVE_STEPS[g.base], count = g.points.length;
    if ((use.random ?? 0) > 0 && !q) step = fr(step); // the engine's own number: the jitter is hashed from it
    const at = step / grid, i = Math.floor(at), f = at - i;
    const a = g.points[i % count], b = g.points[(i + 1) % count], hit = g.points[Math.round(at) % count];
    const shift = (a.shift ?? 0) * (1 - f) + (b.shift ?? 0) * f;
    let jitter = 0;
    if ((use.random ?? 0) > 0) {
      const c = BigInt(ch), rot = ((c << 24n) | (c >> 40n)) & M64;
      const h = splitmix(splitmix(BigInt(pt.id) ^ rot) ^ bitsOf(step) ^ (BigInt(key) << 1n));
      jitter = (Number(h >> 11n) / 2 ** 53 - 0.5) * use.random!;
    }
    return {
      step: Math.max(0, step + grid * (shift * (use.timing ?? 1) + jitter) * amount),
      len,
      vel: Math.min(1, Math.max(0, vel * (1 + ((hit.vel ?? 1) - 1) * (use.velocity ?? 0) * amount))),
    };
  };
}

/** One hit a groove is read from: 16th steps from the cycle's start, strength 0..1. */
export interface Hit { step: number; strength: number }

/** The groove of `hits` over `bars` bars of `barSteps` 16ths (feel.rs `extract`); id 0. Throws when there is too little. */
export function extractGroove(hits: readonly Hit[], base: GrooveBase, bars: number, barSteps: number, name: string): Groove {
  const grid = GROOVE_STEPS[base], cycle = bars * barSteps / grid, n = Math.round(cycle);
  if (!bars || Math.abs(cycle - n) > 1e-6 || n < 1) throw new Error("this grid doesn't fit whole bars of the song's signature: pick another grid");
  if (n > GROOVE_POINTS_MAX) throw new Error(`a groove has at most ${GROOVE_POINTS_MAX} steps: take fewer bars or a coarser grid`);
  const slots = Array.from({ length: n }, () => ({ w: 0, d: 0, c: 0 }));
  for (const h of hits) {
    if (!Number.isFinite(h.step) || !(h.strength > 0)) continue;
    const u = h.step / grid, k = Math.round(u), s = slots[((k % n) + n) % n];
    s.w += h.strength; s.d += h.strength * (u - k); s.c++;
  }
  const filled = slots.filter(s => s.c > 0);
  if (!filled.length || filled.length * 4 < n) throw new Error('too few hits to read a groove: try a busier loop or a lower threshold');
  const mean = filled.reduce((m, s) => m + s.w / s.c, 0) / filled.length;
  const points = slots.map((s): GroovePoint => {
    if (!s.c) return {};
    const shift = fr(Math.min(0.5, Math.max(-0.5, s.d / s.w))), vel = fr(Math.min(2, Math.max(0, s.w / s.c / mean)));
    return { ...(shift ? { shift } : {}), ...(vel !== 1 ? { vel } : {}) };
  });
  return { id: 0, name: [...name].slice(0, GROOVE_NAME_MAX).join(''), base, points };
}
/** The cycle taken when none is asked for (feel.rs `default_bars`). */
export const defaultGrooveBars = (whole: number, base: GrooveBase, barSteps: number) =>
  Math.floor(Math.min(4, Math.max(1, Math.min(whole, Math.floor(GROOVE_POINTS_MAX * GROOVE_STEPS[base] / barSteps + 1e-6)))));

/** The groove a pattern's notes are written with, of one channel when given (feel.rs `from_pattern`). */
export function grooveFromPattern(p: Project, pattern: Id, ch: Id | null, base: GrooveBase, bars?: number): Groove {
  const pt = p.patterns.find(x => x.id === pattern);
  if (!pt) throw new Error(`no pattern with id ${pattern}`);
  const barSteps = (pt.bar != null && pt.bar >= 0.25 ? pt.bar : 4) * 4, end = pt.len * 4;
  const hits = pt.notes.filter(n => !n.muted && !n.slide && (ch == null || n.ch === ch) && n.step < end - 1e-4).map(n => ({ step: n.step, strength: n.v ?? 1 }));
  return extractGroove(hits, base, bars ?? defaultGrooveBars(Math.floor(end / barSteps), base, barSteps), barSteps, `${pt.name} groove`);
}

export type GrooveOp = Extract<Op, { op: 'putGroove' | 'removeGroove' | 'setGrooveAmount' }>;

/** The pool's ops (ops.rs `PutGroove` …). Throws, leaving `p` as it was, when the engine would refuse. */
export function applyGrooveOp(p: Project, op: GrooveOp): void {
  const st = { ...(p.stin ?? {}), format: 1 };
  if (op.op === 'putGroove') {
    const e = grooveError(op.groove); if (e) throw new Error(e);
    const g: Groove = { ...op.groove, points: op.groove.points.map(x => ({ ...(x.shift ? { shift: x.shift } : {}), ...((x.vel ?? 1) !== 1 ? { vel: x.vel } : {}) })) };
    const pool = [...groovesOf(p)], i = pool.findIndex(x => x.id === g.id);
    if (i >= 0) pool[i] = g;
    else if (pool.length >= GROOVES_MAX) throw new Error(`the groove pool has at most ${GROOVES_MAX} grooves`);
    else pool.push(g);
    st.grooves = pool;
    if (g.id >= p.nextId) p.nextId = g.id + 1;
  } else if (op.op === 'removeGroove') {
    const pool = groovesOf(p);
    if (!pool.some(x => x.id === op.id)) throw new Error(`no groove with id ${op.id}`);
    st.grooves = pool.filter(x => x.id !== op.id);
    if (!st.grooves.length) delete st.grooves;
    for (const pt of p.patterns) if (pt.stinFeel?.groove?.groove === op.id) {
      const f = withGroove(pt.stinFeel, null);
      if (f) pt.stinFeel = f; else delete pt.stinFeel;
    }
  } else {
    if (!within(op.amount, 0, GROOVE_AMOUNT_MAX)) throw new Error('the groove amount is 0..1.3');
    if (op.amount === 1) delete st.grooveAmount; else st.grooveAmount = op.amount;
  }
  p.stin = st;
}
