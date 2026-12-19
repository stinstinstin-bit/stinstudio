// The browser demo's Compass: the two most-used templates and an energy line read from the
// Playlist (how many tracks play in each bar), so the panel can be tried without the engine.
// The app's own analysis listens to the rendered mix (crates/engine/src/dsp/suite/compass/song.rs).
import type { CompassAnalysis, CompassCheck, CompassMove, CompassSection, CompassTemplate, SectionKind } from '../state/compass';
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

const MOCK_MOVES: Record<string, CompassMove> = {
  riser: { id: 'riser', name: 'Riser into the drop', buildPreset: 'Classic Lift', text: 'A sweep and riser that stop dead on the one.' },
  gap: { id: 'gap', name: 'Gap before the drop', buildPreset: 'Gap and Tail', text: 'A beat of near-silence before the drop.' },
  fill: { id: 'fill', name: 'Drum fill on the last bar', buildPreset: null, text: 'Use Pulse Fill on the last bar before the change.' },
  crash: { id: 'crash', name: 'Crash on the one', buildPreset: null, text: 'A crash on the first beat of the new section.' },
};

/** The demo's answers for the verbs that read the song (the engine's are in compass::api). */
export function mockCompassRead(p: Project, cmd: string, args: Record<string, unknown>): Record<string, unknown> {
  const a = mockCompassAnalysis(p, {});
  const secs = a.markedSections.length ? a.markedSections : a.sections;
  switch (cmd) {
    case 'compass_dj': {
      const checks: CompassCheck[] = [
        { id: 'intro', ok: secs[0]?.kind === 'intro' && secs[0].bars >= 16, text: 'Intro: the demo reads the first section only.', bar: 0 },
        { id: 'phrase', ok: secs.every(s => s.startBar % 8 === 0), text: 'Sections on 8-bar lines.', bar: null },
        { id: 'key', ok: true, text: 'Key A minor (8A).', bar: null },
      ];
      return { ready: checks.every(c => c.ok), checks, introBars: secs[0]?.bars ?? 0, outroBars: 0, mixOutBar: a.energy.length, keyCode: '8A', energy: a.songEnergy };
    }
    case 'compass_transitions':
      return {
        edges: secs.slice(1).map((s, i) => ({
          edge: { bar: s.startBar, from: secs[i].kind, to: s.kind, toName: s.name, fromBars: secs[i].bars },
          moves: s.kind === 'drop' ? [MOCK_MOVES.riser, MOCK_MOVES.gap, MOCK_MOVES.crash] : [MOCK_MOVES.fill, MOCK_MOVES.crash],
        })),
      };
    case 'compass_coach':
      return { tips: [{ id: 'length', problem: false, bar: null, text: `${a.energy.length} bars at ${p.bpm} BPM.`, why: 'Club mixes usually run 6 to 7 minutes.' }] };
    case 'compass_lessons':
      return { lessons: [{ id: 'arrange-club-mix', name: 'Arrange a club mix', guide: null, steps: ['Open Compass, Blueprint, and pick House club mix.', 'Press Lay out as markers.'] }] };
    case 'compass_ask':
      return { text: 'Start with 16 or 32 bars of drums alone so a DJ can mix in.', mode: 'dj', aboutSong: [String(args.q ?? '')].filter(Boolean).slice(0, 0) };
    default:
      throw new Error('the demo has no audio files to compare: open the app for Reference and Recreate');
  }
}
