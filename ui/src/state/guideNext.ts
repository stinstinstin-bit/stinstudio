// The guide in the full studio: one line with the next useful step, worked out from the song on this
// computer (nothing is sent anywhere). It offers, never interrupts: a step can be skipped, the whole
// guide hidden (Settings brings it back). The guided start (state/guide.ts) has its own steps.
import { createMemo, createRoot } from 'solid-js';
import type { Collision } from '../api/telemetry';
import { newClip } from '../lib/clipOps';
import { songEnd } from '../lib/export';
import { t } from '../lib/i18n';
import { barAt, compiledSig } from '../lib/signatures';
import { createSignal } from '../lib/reactive';
import type { Project } from '../api/types';
import { autoMix, autoMixBusy } from './autoMix';
import { clashBusy, clashes, clashesHeard, clashesOld, clashText, duckers, findClashes, fixable, fixClashes, openClashMenu, spots, spotText, stopClashes } from './clashes';
import { compassOpen, setCompassMode, toggleCompass } from './compass';
import { commit, onProjectLanded } from './edit';
import { G } from './guide';
import { LOCATE_MS } from './locate';
import { collisions, fixCollision } from './mixAssist';
import { openRack, setCurPattern } from './pattern';
import { prefs, setPref } from './prefs';
import { allocId, rawOf, S } from './store';
import { say, setU, U } from './ui';

export interface GuideStep {
  id: string;
  text: string;
  act?: { label: string; run: (e: MouseEvent) => void };
  /** The real button (a CSS selector) the step is about; `reveal` brings it on screen first. */
  point?: { sel: string; reveal?: () => void };
  more?: { label: string; run: (e: MouseEvent) => void };
}

/** What the song has so far. */
export interface SongFacts { notes: boolean; clips: boolean; idle: { id: number; len: number; name: string } | null; drums: boolean; tonal: boolean; bars: number; master: boolean }
const DRUM = /kick|\bbd\b|snare|clap|rim|hat|\bhh\b|shaker|perc|ride|cymbal|crash|conga|bongo|tamb|tom\b|drum/i;
export function songFacts(p: Pick<Project, 'patterns' | 'clips' | 'channels' | 'inserts' | 'sigPoints'>): SongFacts {
  const heard = p.clips.filter(c => c.kind !== 'auto');
  const names = new Map((p.channels ?? []).map(c => [c.id, c.name]));
  const filled = p.patterns.filter(x => x.notes.length), played = new Set(filled.flatMap(x => x.notes.map(n => n.ch)));
  const drums = [...played].some(ch => DRUM.test(names.get(ch) ?? ''));
  const first = heard.length ? undefined : filled[0];
  return {
    notes: filled.length > 0, clips: heard.length > 0, idle: first ? { id: first.id, len: first.len, name: first.name } : null, drums,
    tonal: heard.some(c => c.kind !== 'pat') || [...played].some(ch => !DRUM.test(names.get(ch) ?? '')),
    bars: heard.length ? barAt(compiledSig(p.sigPoints), songEnd(p) - 1e-6) + 1 : 0,
    master: !!p.inserts.find(m => m.id === 0)?.fx.some(f => f.type === 'master' && !f.bypass),
  };
}

const [skipped, setSkipped] = createSignal<ReadonlySet<string>>(new Set());
onProjectLanded(() => setSkipped(new Set<string>()));
/** Not this step again in this song. */
export const skipStep = (id: string) => setSkipped(s => new Set([...s, id]));
export function hideGuide() { setPref('songGuide', false); say(t('c.gd.hidden')); }

/** Rings the button a step is about for a moment. */
export function pointAt(p: NonNullable<GuideStep['point']>) {
  p.reveal?.();
  requestAnimationFrame(() => {
    const el = document.querySelector<HTMLElement>(p.sel);
    if (!el) return;
    el.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    el.classList.add('loc-pulse');
    setTimeout(() => el.classList.remove('loc-pulse'), LOCATE_MS);
  });
}

const facts = createRoot(() => createMemo(() => { void S.revision; return songFacts(rawOf(S.project)); }));
/** The clash heard while playing that nothing ducks yet, worst first. */
const live = (): Collision | undefined => collisions().find(c => !duckers(c).length);

async function placePattern(p: { id: number; len: number }) {
  if (!S.project.tracks.length) return;
  if (await commit([{ op: 'putClips', clips: [newClip(allocId(), 0, 0, p.len, 'pat', p.id)] }], t('c.gd.placeOp'))) setCurPattern(p.id, true);
}

function steps(): GuideStep[] {
  const f = facts(), out: GuideStep[] = [];
  const busy = clashBusy();
  if (busy) {
    return [{ id: 'busy', text: t(busy.what === 'find' ? 'c.cl.finding' : 'c.cl.fixing', { at: busy.at, of: busy.of }), ...(busy.what === 'find' ? { act: { label: t('c.cl.stop'), run: stopClashes } } : {}) }];
  }
  if (autoMixBusy()) return [{ id: 'busy', text: t('c.am.listening') }];
  const found = clashes();
  if (found.length) {
    const all = { label: t('c.cl.list'), run: (e: MouseEvent) => openClashMenu(e.clientX, e.clientY) };
    if (clashesOld()) out.push({ id: 'again', text: t('c.cl.old'), act: { label: t('c.cl.again'), run: () => void findClashes() }, more: all });
    else if (found.some(fixable)) out.push({ id: 'fixAll', text: t('c.cl.found', { n: found.length }), act: { label: t('c.cl.fixAll'), run: () => void fixClashes(clashes()) }, more: all });
    else out.push({ id: 'left', text: t('c.cl.left', { n: found.length }), more: all });
  }
  const single = spots();
  if (single.length && !found.length) {
    out.push({ id: 'spots', text: spotText(single[0]), more: { label: t('c.cl.list'), run: e => openClashMenu(e.clientX, e.clientY) } });
  }
  const c = live();
  if (c && !found.length) {
    out.push({ id: `live:${c.masker}-${c.protect}`, text: t('c.gd.live', { line: clashText(c) }), act: { label: t('c.cl.fix'), run: () => void fixCollision(c) },
      more: { label: t('c.gd.where'), run: () => void findClashes() } });
  }
  if (!f.notes && !f.clips) out.push({ id: 'beat', text: t('c.gd.beat'), act: { label: t('c.gd.beatAct'), run: () => openRack() } });
  else if (f.idle) { const p = f.idle; out.push({ id: 'place', text: t('c.gd.place', { name: p.name }), act: { label: t('c.gd.placeAct'), run: () => void placePattern(p) } }); }
  else if (f.drums && !f.tonal) out.push({ id: 'bass', text: t('c.gd.bass'), act: { label: t('c.gd.bassAct'), run: () => setU('pickOpen', true) } });
  else {
    if (f.bars < 16 && !compassOpen()) {
      out.push({ id: 'longer', text: t('c.gd.longer', { n: f.bars }), act: { label: t('c.gd.longerAct'), run: () => { setCompassMode('blueprint'); toggleCompass(true); } }, point: { sel: '.cmp-chip' } });
    }
    if (f.bars >= 8 && !clashesHeard()) out.push({ id: 'clashes', text: t('c.gd.clashes'), act: { label: t('c.cl.find'), run: () => void findClashes() } });
    if (f.bars >= 8 && !f.master) {
      out.push({ id: 'finish', text: t('c.gd.finish'), act: { label: t('c.gd.finishAct'), run: () => void autoMix() }, point: { sel: '.mvauto', reveal: () => { if (U.mixMin) setU('mixMin', false); } } });
    }
    if (f.bars >= 16 && f.master) out.push({ id: 'export', text: t('c.gd.export'), act: { label: t('c.gd.exportAct'), run: () => setU('exportOpen', true) }, point: { sel: '.exportbtn' } });
  }
  return out;
}

/** The step on offer now; null when there is none, the guide is hidden or the guided start is on. */
export function guideStep(): GuideStep | null {
  if (G.open || S.transport.rec) return null;
  const list = steps(), busy = list.find(x => x.id === 'busy');
  if (busy) return busy;
  // the clash strip is on screen because the user asked for it: its line stays with it
  const asked = list.find(x => ['again', 'fixAll', 'left', 'spots'].includes(x.id));
  if (asked) return asked;
  if (!prefs().songGuide) return null;
  return list.find(x => !skipped().has(x.id)) ?? null;
}
