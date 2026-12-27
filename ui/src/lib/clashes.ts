// Where in the song sounds clash: the stretches to listen to, what the engine's listen over each one
// (`masking` with `from`/`to`, crates/engine/src/masking.rs) says as one clash per pair and place, and
// the EQ that fixes a pair. Pure; state/clashes.ts asks the engine.
import type { Catalog, Fx, Id, Project } from '../api/types';
import type { Collision, Spot } from '../api/telemetry';
import { exportSeconds, songEnd } from './export';
import { fixBand, fixFx } from './mixAssist';
import { keyError } from './routing';
import { barAt, beatAtBar, compiledSig } from './signatures';

export interface Span { a: number; b: number }
/** One pair clashing over neighboring stretches; `c` is its worst place, `spans` the stretches' indexes. */
export interface Clash extends Span { key: string; c: Collision; spans: number[] }

/** The engine reports a pair after 3 s together plus 3 s of clash: a shorter stretch would hear nothing. */
const MIN_S = 10;
/** Bars per stretch where no marker says where a part starts. */
const STEP_BARS = 8;
/** How deep a fix ducks, gentlest first; the next is tried only while the clash is still there. */
export const FIX_DEPTHS = [-6, -9, -12] as const;
/** Bands in one fix: more would be the whole sound. */
const MAX_FIX_BANDS = 4;

export const pairKey = (c: Pick<Collision, 'masker' | 'protect'>) => (c.masker < c.protect ? `${c.masker}-${c.protect}` : `${c.protect}-${c.masker}`);

/** The song cut at its markers and every 8 bars, silent stretches left out, short ones joined to a neighbor. */
export function clashSpans(p: Pick<Project, 'clips' | 'markers' | 'sigPoints' | 'bpm' | 'tempoPoints'>): Span[] {
  if (!p.clips.length) return [];
  const end = songEnd(p), sig = compiledSig(p.sigPoints);
  const starts = [0, ...(p.markers ?? []).map(m => m.at).filter(x => x > 0 && x < end)].sort((x, y) => x - y);
  const cuts = new Set<number>();
  starts.forEach((s, i) => {
    const stop = starts[i + 1] ?? end;
    cuts.add(s);
    for (let bar = barAt(sig, s) + STEP_BARS; ; bar += STEP_BARS) {
      const at = beatAtBar(sig, bar);
      if (at >= stop - 1e-6) break;
      cuts.add(at);
    }
  });
  const at = [...cuts].sort((x, y) => x - y);
  const raw = at.map((a, i) => ({ a, b: at[i + 1] ?? end })).filter(s => s.b - s.a > 1e-6);
  const sounds = (s: Span) => p.clips.some(c => !c.muted && c.kind !== 'auto' && c.start < s.b - 1e-6 && c.start + c.len > s.a + 1e-6);
  const secs = (s: Span) => exportSeconds(s.a, s.b, p.bpm, 0, p.tempoPoints);
  const out: Span[] = [];
  for (const s of raw) {
    if (!sounds(s)) continue;
    const last = out.at(-1);
    if (last && Math.abs(last.b - s.a) < 1e-6 && (secs(last) < MIN_S || secs(s) < MIN_S)) last.b = s.b;
    else out.push({ ...s });
  }
  return out;
}

/** What each stretch's listen found, as clashes in song order. One direction per pair: the one heard most. */
export function groupClashes(spans: readonly Span[], hits: readonly (readonly Collision[])[]): Clash[] {
  const by = new Map<string, { i: number; c: Collision }[]>();
  hits.forEach((list, i) => { for (const c of list) by.set(pairKey(c), [...(by.get(pairKey(c)) ?? []), { i, c }]); });
  const out: Clash[] = [];
  for (const [pair, list] of by) {
    let run: typeof list = [];
    const flush = () => {
      if (!run.length) return;
      const worst = run.reduce((m, x) => (x.c.overlap > m.c.overlap ? x : m));
      const a = spans[run[0].i].a;
      out.push({ key: `${pair}@${a}`, a, b: spans[run.at(-1)!.i].b, c: worst.c, spans: run.map(x => x.i) });
      run = [];
    };
    for (const x of list) {
      const prev = run.at(-1);
      if (prev && (x.i !== prev.i + 1 || Math.abs(spans[prev.i].b - spans[x.i].a) > 1e-6)) flush();
      run.push(x);
    }
    flush();
  }
  return out.sort((x, y) => x.a - y.a || y.c.overlap - x.c.overlap);
}

/** The single sounds that stick out, each once per place in the sound (its loudest reading), worst first. */
export function worstSpots(heard: readonly (readonly Spot[])[]): Spot[] {
  const by = new Map<string, Spot>();
  for (const s of heard.flat()) {
    const key = `${s.insert}-${muddy(s)}`, was = by.get(key);
    if (!was || s.excessDb > was.excessDb) by.set(key, s);
  }
  return [...by.values()].sort((x, y) => y.excessDb - x.excessDb);
}
export const muddy = (s: Pick<Spot, 'lo' | 'hi'>) => Math.sqrt(s.lo * s.hi) < 1000;

/** The direction most of a pair's hits agree on, and only those hits. */
export function pairHits(hits: readonly Collision[]): Collision[] {
  const weight = new Map<Id, number>();
  for (const c of hits) weight.set(c.masker, (weight.get(c.masker) ?? 0) + c.overlap);
  const masker = [...weight].sort((x, y) => y[1] - x[1])[0]?.[0];
  return hits.filter(c => c.masker === masker);
}

/** One EQ for a pair's clashes everywhere in the song: a ducking band per separate range (`fixFx`'s band). */
export function clashFx(cat: Catalog, id: Id, hits: readonly Collision[], depth: number): Fx {
  const ranges: Collision[] = [];
  for (const c of [...hits].sort((x, y) => x.lo - y.lo)) {
    const last = ranges.at(-1);
    if (last && (c.lo <= last.hi || ranges.length >= MAX_FIX_BANDS)) {
      ranges[ranges.length - 1] = { ...last, hi: Math.max(last.hi, c.hi), keyDb: Math.min(last.keyDb, c.keyDb) };
    } else ranges.push({ ...c });
  }
  const fx = fixFx(cat, id, ranges[0]);
  fx.bands = ranges.map(c => {
    const b = fixBand(c);
    return { on: true, type: 'peak' as const, f: b.freq, g: 0, q: b.q, slope: 12, place: 'stereo' as const, dynamic: { range: depth, thr: b.thr } };
  });
  return fx;
}

export interface Planned { pair: string; insert: Id; fx: Fx }
/** The fixes the engine will take together: each is checked against the inserts with the ones before it added. */
export function acceptable(p: Pick<Project, 'inserts'>, list: readonly Planned[]): Planned[] {
  const inserts = p.inserts.map(m => ({ ...m, fx: [...m.fx] }));
  return list.filter(x => {
    if (keyError({ inserts }, x.insert, x.fx)) return false;
    inserts.find(m => m.id === x.insert)!.fx.push(x.fx);
    return true;
  });
}

export type Region = 'low' | 'lowMid' | 'mid' | 'upper' | 'high';
export function regionOf(hz: number): Region {
  return hz < 150 ? 'low' : hz < 500 ? 'lowMid' : hz < 2000 ? 'mid' : hz < 6000 ? 'upper' : 'high';
}

/** Tracks (indexes) with something on insert `ins` between two beats. */
export function clashTracks(p: Pick<Project, 'clips' | 'tracks' | 'patterns' | 'channels'>, ins: Id, s: Span): number[] {
  const to = new Map((p.channels ?? []).map(c => [c.id, c.insert]));
  const out = new Set<number>();
  for (const c of p.clips) {
    if (c.muted || c.kind === 'auto' || c.start >= s.b || c.start + c.len <= s.a) continue;
    const own = p.tracks[c.track]?.insert;
    const hit = c.kind === 'pat'
      ? p.patterns.find(x => x.id === c.ref)?.notes.some(n => !n.muted && (to.get(n.ch) ?? own) === ins)
      : own === ins;
    if (hit) out.add(c.track);
  }
  return [...out].sort((x, y) => x - y);
}

/** Each clash's row in the strip, so two never lie on each other; `rows` of them at most (null = no room). */
export function clashRows(list: readonly Clash[], rows: number): (number | null)[] {
  const ends: number[] = [];
  return list.map(c => {
    let r = ends.findIndex(e => e <= c.a + 1e-6);
    if (r < 0) r = ends.length;
    if (r >= rows) return null;
    ends[r] = c.b;
    return r;
  });
}
