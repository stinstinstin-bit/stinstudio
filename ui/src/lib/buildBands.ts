// Build's bands on the Playlist (design.md, "On the Playlist"): for every Build in Bars mode, a
// band over the bars its build covers, ending at each drop. The drops are what the engine reads
// (catalog::param_block_for): markers whose name starts with "Drop", or, with none, the end of
// the loop range. A bar is 4 beats, as the engine counts it.
import { allFx } from './fxTree';
import type { Id, Project } from '../api/types';

/** The Length choices, in bars (dsp::build::params::LENGTHS). */
export const BUILD_LENGTHS = [1, 2, 4, 8, 16, 32] as const;
/** The engine reads at most this many Drop markers. */
export const DROPS_MAX = 20;
const BAR = 4;

/** Whether a marker's name marks a drop for Build ("Drop", "drop 2", "DROP!"). */
export const isDropName = (name: string) => /^\s*drop/i.test(name);

/** The drops Build sees, in beats, earliest first. */
export function dropBeats(p: Pick<Project, 'markers' | 'loop'>): number[] {
  const ds = (p.markers ?? []).filter(m => isDropName(m.name) && Number.isFinite(m.at) && m.at >= 0).map(m => m.at).sort((a, b) => a - b).slice(0, DROPS_MAX);
  if (ds.length) return ds;
  return p.loop && p.loop.b > 0 ? [p.loop.b] : [];
}

export interface BuildBand {
  fxId: Id; insId: Id;
  /** stacking row: one per Build instance */
  row: number;
  /** start and drop, beats */
  a: number; drop: number;
  bars: number; curve: number; down: boolean;
  /** the gap before the drop, beats */
  gap: number;
  /** the BUILD knob 0..1 (Bars mode rises over the band whatever it says) */
  build: number;
}

const GAP_BARS = [0, 0.25, 0.5, 1];
const pick = (v: number | undefined, n: number, def: number) => Math.min(n - 1, Math.max(0, Math.round(v ?? def)));

/** Every band to draw: each Build in Bars mode (bypassed ones too: the band is only a picture) × each drop. */
export function buildBands(p: Pick<Project, 'markers' | 'loop' | 'inserts'>): BuildBand[] {
  const drops = dropBeats(p); if (!drops.length) return [];
  const out: BuildBand[] = [];
  let row = 0;
  for (const ins of p.inserts) {
    for (const f of allFx(ins)) {
      if (f.type !== 'build' || pick(f.params.mode, 4, 0) !== 0) continue;
      const bars = BUILD_LENGTHS[pick(f.params.length, 6, 3)], down = pick(f.params.dir, 2, 0) === 1;
      const gap = down ? 0 : GAP_BARS[pick(f.params.gap, 4, 2)] * BAR;
      for (const d of drops) {
        out.push({ fxId: f.id, insId: ins.id, row, a: Math.max(0, d - bars * BAR), drop: d, bars, curve: pick(f.params.curve, 4, 1), down, gap, build: Math.min(1, Math.max(0, (f.params.build ?? 0) / 100)) });
      }
      row++;
    }
  }
  return out;
}

/** The Length choice nearest a band that now starts at `a` (dragged left edge) and drops at `drop`. */
export function lengthFor(a: number, drop: number): number {
  const bars = Math.max(0, drop - a) / BAR;
  let best = 0;
  BUILD_LENGTHS.forEach((b, i) => { if (Math.abs(Math.log2(b) - Math.log2(Math.max(0.5, bars))) < Math.abs(Math.log2(BUILD_LENGTHS[best]) - Math.log2(Math.max(0.5, bars)))) best = i; });
  return best;
}
