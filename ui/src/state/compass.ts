// Compass (crates/engine/src/dsp/suite/compass, app/src/compass_actions.rs): the panel docked over
// the Playlist that takes a loop to a finished, DJ-ready track. The engine renders and analyses
// the mix off the UI thread and caches it by the project's content; this module keeps what the
// panel shows: the open mode, the picked template, the last analysis, and the edits it proposes
// (each one undo step, applied only when the user presses the button that names it).
import { createSignal } from 'solid-js';
import { be } from '../api/backend';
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

const [open, setOpen] = createSignal(false);
const [mode, setMode] = createSignal<CompassMode>('blueprint');
const [templates, setTemplates] = createSignal<CompassTemplate[]>([]);
const [template, setTemplate] = createSignal('house-club');
const [contrast, setContrast] = createSignal(0.5);
const [analysis, setAnalysis] = createSignal<CompassAnalysis | null>(null);
const [busy, setBusy] = createSignal(false);
export { open as compassOpen, mode as compassMode, setMode as setCompassMode, templates as compassTemplates, template as compassTemplate };
export { contrast as compassContrast, analysis as compassAnalysis, busy as compassBusy };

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
