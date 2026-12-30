// Compass (crates/engine/src/dsp/suite/compass, app/src/compass_actions.rs): the panel docked over
// the Playlist that takes a loop to a finished, DJ-ready track. The engine renders and analyses
// the mix off the UI thread and caches it by the project's content; this module keeps what the
// panel shows: the open mode, the picked template, the last analysis, and the edits it proposes
// (each one undo step, applied only when the user presses the button that names it).
import { createSignal } from 'solid-js';
import { be, type CompassCmd } from '../api/backend';
import { t } from '../lib/i18n';
import { enqueue, resync } from './edit';
import { say } from './ui';

export type CompassMode = 'blueprint' | 'energy' | 'dj' | 'transitions' | 'reference' | 'recreate' | 'coach' | 'learn' | 'ask';
export const COMPASS_MODES: readonly CompassMode[] = ['blueprint', 'energy', 'dj', 'transitions', 'reference', 'recreate', 'coach', 'learn', 'ask'];

export type SectionKind = 'intro' | 'groove' | 'break' | 'build' | 'drop' | 'bridge' | 'outro';
export interface CompassSection { startBar: number; bars: number; kind: SectionKind; name: string; energy?: number }
export interface CompassPart { name: string; kind: SectionKind; bars: number; beatOnly: number }
export interface CompassTemplate { id: string; name: string; style: string; bpm: [number, number]; parts: CompassPart[]; note: string }
export interface CompassNote { bar: number; bars: number; kind: string; text: string }
export interface CompassAnalysis {
  energy: number[];
  target: (number | null)[] | null;
  songEnergy: number;
  sections: CompassSection[];
  markedSections: CompassSection[];
  notes: CompassNote[];
  keyName?: string;
  camelot?: string;
  grid: { bpm: number; beats: number[]; secs: number[] };
  chords: ({ name: string } | null)[];
  loudness: { integrated: number; range: number; truePeak: number; shortMax: number };
  tonal: number[];
}

export interface CompassCheck { id: string; ok: boolean; text: string; bar: number | null }
export interface CompassDj { ready: boolean; checks: CompassCheck[]; introBars: number; outroBars: number; mixOutBar: number; keyCode: string | null; energy: number }
export interface CompassMove { id: string; name: string; buildPreset: string | null; text: string }
export interface CompassEdge { edge: { bar: number; from: SectionKind; to: SectionKind; toName: string; fromBars: number }; moves: CompassMove[] }
export interface CompassChain { part: string; chain: string[]; why: string }
export interface CompassComparison {
  sections: CompassSection[]; energy: number[]; bpm: number; keyName: string | null; loudnessDb: number; rangeDb: number; truePeakDb: number;
  tonal: { band: string; lo: number; hi: number; db: number }[]; notes: string[];
}
export interface CompassTip { id: string; problem: boolean; bar: number | null; text: string; why: string }
export interface CompassLesson { id: string; name: string; guide: string | null; steps: string[] }
export interface CompassAnswer { text: string; mode: CompassMode | null; aboutSong: string[] }
export type CoachLevel = 'quiet' | 'normal' | 'teach';

const [open, setOpen] = createSignal(false);
const [mode, setMode] = createSignal<CompassMode>('blueprint');
const [templates, setTemplates] = createSignal<CompassTemplate[]>([]);
const [template, setTemplate] = createSignal('house-club');
const [contrast, setContrast] = createSignal(0.5);
const [analysis, setAnalysis] = createSignal<CompassAnalysis | null>(null);
const [busy, setBusy] = createSignal(false);
export { open as compassOpen, mode as compassMode, setMode as setCompassMode, templates as compassTemplates, template as compassTemplate };
export { contrast as compassContrast, analysis as compassAnalysis, busy as compassBusy };

const [dj, setDj] = createSignal<CompassDj | null>(null);
const [edges, setEdges] = createSignal<CompassEdge[]>([]);
const [refPath, setRefPath] = createSignal<string | null>(null);
const [comparison, setComparison] = createSignal<CompassComparison | null>(null);
const [chains, setChains] = createSignal<CompassChain[]>([]);
const [tips, setTips] = createSignal<CompassTip[]>([]);
const [level, setLevel] = createSignal<CoachLevel>('normal');
const [lessons, setLessons] = createSignal<CompassLesson[]>([]);
const [answer, setAnswer] = createSignal<CompassAnswer | null>(null);
const [tempoKey, setTempoKey] = createSignal(false);
export { dj as compassDj, edges as compassEdges, refPath as compassRefPath, comparison as compassComparison, chains as compassChains };
export { tips as compassTips, level as compassLevel, lessons as compassLessons, answer as compassAnswer, tempoKey as compassTempoKey, setTempoKey as setCompassTempoKey };

/** One read verb into a signal; failures are said, not thrown. */
async function read<T>(cmd: CompassCmd, args: Record<string, unknown>, set: (v: T) => void, pick: (r: Record<string, unknown>) => T) {
  setBusy(true);
  try {
    set(pick(await be().compass(cmd, args)));
  } catch (e) {
    say(t('c.compass.failed', { why: why(e) }));
  } finally {
    setBusy(false);
  }
}

export const checkDj = () => read<CompassDj>('compass_dj', {}, setDj, r => r as unknown as CompassDj);
export const loadEdges = () => read<CompassEdge[]>('compass_transitions', {}, setEdges, r => (r.edges as CompassEdge[]) ?? []);
export const loadTips = (lv: CoachLevel = level()) => { setLevel(lv); return read<CompassTip[]>('compass_coach', { level: lv }, setTips, r => (r.tips as CompassTip[]) ?? []); };
export const loadLessons = () => read<CompassLesson[]>('compass_lessons', {}, setLessons, r => (r.lessons as CompassLesson[]) ?? []);
export const askCompass = (q: string) => read<CompassAnswer>('compass_ask', { q }, setAnswer, r => r as unknown as CompassAnswer);

/** An edit verb: one undo step under `label`, then the views that read the song refresh. */
async function edit(cmd: CompassCmd, args: Record<string, unknown>, label: string): Promise<Record<string, unknown> | null> {
  try {
    const r = await enqueue(() => be().compass(cmd, { ...args, label }));
    await resync();
    say(label);
    return r;
  } catch (e) {
    say(t('c.compass.failed', { why: why(e) }));
    return null;
  }
}

/** Places a move at an edge (a Build preset ending on the edge's drop marker). */
export async function placeMove(e: CompassEdge, m: CompassMove) {
  const bars = e.edge.from === 'build' ? e.edge.fromBars : 8;
  if (await edit('compass_place', { move: m.id, bar: e.edge.bar, bars }, t('c.compass.tr.placed', { name: m.name, bar: e.edge.bar + 1 }))) void loadEdges();
}

/** Picks a reference file and compares it with the mix. */
export async function loadReference() {
  const path = await be().pickAudioFile();
  if (!path) return;
  await be().compass('compass_monitor_clear', {}).catch(() => {});
  setRefPath(path);
  setComparison(null);
  await read<CompassComparison | null>('compass_reference', { path }, setComparison, r => {
    setChains((r.chains as CompassChain[]) ?? []);
    return (r.comparison as CompassComparison) ?? null;
  });
}

export async function copyReferenceLayout() {
  const path = refPath();
  if (path) await edit('compass_reference_layout', { path, chords: false }, t('c.compass.ref.copied'));
}

export async function recreateReference() {
  const path = refPath();
  if (!path) return;
  const r = await edit('compass_recreate', { path, tempoKey: tempoKey() }, t('c.compass.rc.done'));
  if (r) setChains((r.chains as CompassChain[]) ?? []);
}

const why = (e: unknown) => String(e).replace(/^Error: /, '');

export function toggleCompass(on = !open()) {
  setOpen(on);
  if (on && !templates().length) void loadTemplates();
}

export async function loadTemplates() {
  try {
    const r = await be().compass('compass_templates', {});
    setTemplates((r.templates as CompassTemplate[]) ?? []);
  } catch (e) {
    console.warn('[wave] compass templates', e);
  }
}

/** Renders and reads the mix (cached by the engine while the project is unchanged). */
export async function analyzeSong() {
  if (busy()) return;
  setBusy(true);
  try {
    const r = await be().compass('compass_analyze', { template: template(), contrast: contrast() });
    setAnalysis(r as unknown as CompassAnalysis);
  } catch (e) {
    say(t('c.compass.failed', { why: why(e) }));
  } finally {
    setBusy(false);
  }
}

export function pickTemplate(id: string) {
  setTemplate(id);
  if (analysis()) void analyzeSong();
}

export function pickContrast(v: number) {
  setContrast(Math.min(1, Math.max(0, v)));
  if (analysis()) void analyzeSong();
}

/** Writes the template's sections as markers (markers that name a section give way). One undo step. */
export async function layOutTemplate() {
  const tp = templates().find(x => x.id === template());
  if (!tp) return;
  try {
    const label = t('c.compass.layLabel', { name: tp.name });
    await enqueue(() => be().compass('compass_blueprint', { template: tp.id, replace: true, label }));
    await resync();
    say(label);
    if (analysis()) void analyzeSong();
  } catch (e) {
    say(t('c.compass.failed', { why: why(e) }));
  }
}

/** 1..10 → 0..1 for drawing. */
export const energyY = (v: number) => Math.min(1, Math.max(0, (v - 1) / 9));

/** The colour family a section kind draws in. */
export const KIND_TONE: Record<SectionKind, string> = {
  intro: 'var(--fg5)', groove: 'var(--blue)', break: 'var(--pan)', build: 'var(--amber)', drop: 'var(--accent)', bridge: 'var(--green)', outro: 'var(--fg5)',
};
