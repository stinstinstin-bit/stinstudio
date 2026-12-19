// The browser demo's Compass: the two most-used templates and an energy line read from the
// Playlist (how many tracks play in each bar), so the panel can be tried without the engine.
// The app's own analysis listens to the rendered mix (crates/engine/src/dsp/suite/compass/song.rs).
import type { CompassAnalysis, CompassSection, CompassTemplate, SectionKind } from '../state/compass';
import { beatAtBar, compiledSig } from '../lib/signatures';
import type { Op, Project } from './types';

const part = (name: string, kind: SectionKind, bars: number, beatOnly = 0) => ({ name, kind, bars, beatOnly });

export const MOCK_TEMPLATES: CompassTemplate[] = [
  {
    id: 'house-club', name: 'House club mix', style: 'House', bpm: [120, 128], note: 'Two drops; 16 beat-only bars at each end so a DJ can mix in and out on the phrase.',
    parts: [part('Intro', 'intro', 32, 16), part('Groove', 'groove', 16), part('Break', 'break', 16), part('Build', 'build', 8), part('Drop', 'drop', 32),
      part('Break 2', 'break', 16), part('Build 2', 'build', 8), part('Drop 2', 'drop', 32), part('Outro', 'outro', 32, 16)],
  },
  {
    id: 'ukg', name: 'UKG / speed garage', style: 'UKG', bpm: [130, 136], note: 'Verse and hook trade every 16 bars; the hooks are the peaks.',
    parts: [part('Intro', 'intro', 16, 8), part('Verse', 'groove', 16), part('Hook', 'drop', 16), part('Verse 2', 'groove', 16), part('Break', 'break', 8),
      part('Build', 'build', 8), part('Hook 2', 'drop', 16), part('Outro', 'outro', 16, 8)],
  },
];

const KINDS: Record<string, SectionKind> = {
  intro: 'intro', groove: 'groove', verse: 'groove', break: 'break', build: 'build', drop: 'drop', hook: 'drop', bridge: 'bridge', switch: 'bridge', outro: 'outro',
};
const kindOf = (name: string): SectionKind | null => KINDS[name.trim().split(/\s+/)[0]?.toLowerCase() ?? ''] ?? null;

function songBars(p: Project): number {
  const end = p.clips.reduce((m, c) => Math.max(m, c.start + c.len), 4);
  return Math.max(1, Math.ceil(end / 4));
}

export function mockCompassAnalysis(p: Project, args: Record<string, unknown>): CompassAnalysis {
  const n = songBars(p);
  const sig = compiledSig(p.sigPoints);
  const beats = Array.from({ length: n + 1 }, (_, i) => beatAtBar(sig, i));
  const layers = Array.from({ length: n }, (_, i) => new Set(p.clips.filter(c => !c.muted && c.start < beats[i + 1] && c.start + c.len > beats[i]).map(c => c.track)).size);
  const top = Math.max(1, ...layers);
  const energy = layers.map(l => (l ? 1 + 8 * (l / top) : 1));
  const marked: CompassSection[] = [...(p.markers ?? [])].sort((a, b) => a.at - b.at).flatMap((m, i, all) => {
    const kind = kindOf(m.name);
    const start = Math.floor(m.at / 4 + 1e-6), next = all.slice(i + 1).find(x => kindOf(x.name));
    return kind ? [{ startBar: start, bars: Math.max(1, (next ? Math.floor(next.at / 4 + 1e-6) : n) - start), kind, name: m.name }] : [];
  });
  const tpl = MOCK_TEMPLATES.find(x => x.id === args.template);
  const contrast = typeof args.contrast === 'number' ? args.contrast : 0.5;
  const level: Record<SectionKind, number> = { intro: 4.5, groove: 6.5, break: 4, build: 6, drop: 9, bridge: 7, outro: 5 };
  const target = tpl ? tpl.parts.flatMap(pt => Array.from({ length: pt.bars }, () => 6 + (level[pt.kind] - 6) * (0.4 + 1.2 * contrast))).slice(0, n) : null;
  return {
    energy, target, songEnergy: Math.round(Math.max(...energy)), sections: [{ startBar: 0, bars: n, kind: 'groove', name: 'Groove', energy: 6 }], markedSections: marked,
    notes: [], keyName: 'A minor', camelot: '8A', grid: { bpm: p.bpm, beats, secs: beats.map(b => (b * 60) / p.bpm) }, chords: [],
    loudness: { integrated: -9, range: 5, truePeak: -1, shortMax: -7 }, tonal: [],
  };
}

/** The markers a template writes from bar 0 (with `replace`, markers that name a section go first). */
export function compassBlueprintOps(p: Project, id: string, replace: boolean): Op[] {
  const tpl = MOCK_TEMPLATES.find(x => x.id === id);
  if (!tpl) throw new Error(`no template \`${id}\``);
  const sig = compiledSig(p.sigPoints);
  const ops: Op[] = replace ? (p.markers ?? []).filter(m => kindOf(m.name)).map(m => ({ op: 'removeMarker' as const, id: m.id })) : [];
  let bar = 0, next = p.nextId;
  for (const pt of tpl.parts) {
    ops.push({ op: 'putMarker', marker: { id: next++, at: beatAtBar(sig, bar), name: pt.name } });
    bar += pt.bars;
  }
  return ops;
}
