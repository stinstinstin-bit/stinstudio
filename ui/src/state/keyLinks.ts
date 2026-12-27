// Links from the computer's own keys: any command of the menus, or any knob, on any key. The same
// "Link" that waits for a MIDI knob takes a key press too. Commands belong to this computer; knobs
// to the song they are in (kept here by the song's file, so a song sent to someone brings none).
import type { AutoTarget } from '../api/types';
import { targetKey, targetLabel } from '../lib/automation';
import { t, textKey } from '../lib/i18n';
import { comboOf, comboText, refusal, takenBy } from '../lib/keyCombo';
import { createSignal } from '../lib/reactive';
import { ccLearning, setCcLearning } from './ccArm';
import { positionOf, turnTo } from './controllers';
import { replacedAtOf } from './edit';
import { notify } from './notice';
import { S } from './store';
import { say } from './ui';

/** What a key does to a knob: a step up or down, on and off, or on only while it is held. */
export type KeyMode = 'toggle' | 'hold' | 'up' | 'down';
export const KEY_MODES: readonly KeyMode[] = ['toggle', 'hold', 'up', 'down'];
/** A command by its text's names in the dictionary, so it survives a change of language. */
export interface CommandRef { label: string; sub: string }
export type KeyLink = { combo: string } & ({ cmd: CommandRef } | { target: AutoTarget; mode: KeyMode; song: string });

const KEY = 'wave.keyLinks';
const load = (): KeyLink[] => { try { const v = JSON.parse(localStorage.getItem(KEY) ?? '[]'); return Array.isArray(v) ? v.filter(l => typeof l?.combo === 'string' && !String(l.song ?? '').startsWith('new:')) : []; } catch { return []; } };
const [links, setLinks] = createSignal<readonly KeyLink[]>(load());
function store(next: readonly KeyLink[]) { setLinks(next); try { localStorage.setItem(KEY, JSON.stringify(next)); } catch { /* private window */ } }

/** The song the knob links belong to: its file, or this one unsaved song. */
const songNow = () => S.path || 'new:' + replacedAtOf();
let song = { id: songNow(), at: replacedAtOf() };
/** Call when the song's file changed: one saved (again, elsewhere) keeps its links there too. */
export function followSong() {
  const id = songNow(), at = replacedAtOf(), was = song;
  song = { id, at };
  if (id === was.id || at !== was.at) return;
  const mine = links().filter(l => 'target' in l && l.song === was.id);
  if (mine.length) store([...links().filter(l => !('target' in l) || (l.song !== id && !l.song.startsWith('new:'))), ...mine.map(l => ({ ...l, song: id }) as KeyLink)]);
}
/** The links that work now: this computer's commands and this song's knobs. */
export const keyLinks = (): KeyLink[] => { const p = songNow(); return links().filter(l => !('target' in l) || l.song === p); };
const has = (combo: string) => keyLinks().find(l => l.combo === combo);

/** The menus' commands (views/Palette.tsx hands them over; a state module may not read a view). */
interface Command { label: string; sub: string; disabled?: boolean; act: () => void }
let commands: () => Command[] = () => [];
export const setCommands = (f: () => Command[]) => { commands = f; };
/** How a command is remembered, or null for one named after something in the song. */
export function refOf(c: { label: string; sub: string }): CommandRef | null {
  const label = textKey(c.label), sub = c.sub ? c.sub.split(' › ').map(x => textKey(x) ?? '').join(' › ') : '';
  return label && !sub.split(' › ').includes('') || (label && !c.sub) ? { label: label!, sub } : null;
}
const textOf = (r: CommandRef) => ({ label: t(r.label as never), sub: r.sub ? r.sub.split(' › ').map(x => t(x as never)).join(' › ') : '' });
const findCommand = (r: CommandRef) => { const x = textOf(r); return commands().find(c => c.label === x.label && c.sub === x.sub); };
export const nameOfLink = (l: KeyLink) => ('cmd' in l ? textOf(l.cmd).label.replace(/…$/, '') : targetLabel(S.project, S.catalog, l.target));
/** The key a command is on, as the menus write it. */
export const keyOfCommand = (c: { label: string; sub: string }) => {
  const mine = links().filter(l => 'cmd' in l); if (!mine.length) return undefined;
  const r = refOf(c), l = r && mine.find(x => 'cmd' in x && x.cmd.label === r.label && x.cmd.sub === r.sub);
  return l ? comboText(l.combo) : undefined;
};

// ---- linking

const [arming, setArming] = createSignal<{ cmd: CommandRef } | null>(null);
/** The command waiting for its key. */
export { arming as keyArming };
export function linkCommand(c: { label: string; sub: string }) { const cmd = refOf(c); if (cmd) { setCcLearning(null); setArming({ cmd }); } }
export const armingName = () => { const a = arming(); return a ? textOf(a.cmd).label.replace(/…$/, '') : ''; };
export const cancelKeyLink = () => setArming(null);

function put(l: KeyLink) {
  const p = songNow();
  store([...links().filter(x => x.combo !== l.combo || ('target' in x && x.song !== p)), l]);
  const name = nameOfLink(l), key = comboText(l.combo);
  if ('cmd' in l) return say(t('d.key.done', { key, name }));
  notify(t('d.key.doneKnob', { key, name }), KEY_MODES.map(mode => ({ label: t(`d.key.mode.${mode}`), act: () => setMode(l.combo, mode) })), 15000);
}
export function setMode(combo: string, mode: KeyMode) {
  const p = songNow();
  store(links().map(l => ('target' in l && l.combo === combo && l.song === p ? { ...l, mode } : l)));
}
export function unlinkKey(l: KeyLink) { store(links().filter(x => x !== l)); }
export const resetKeys = () => store([]);

/** A key pressed while something waits to be linked. True: it was taken. */
function finish(e: KeyboardEvent): boolean {
  const cmd = arming(), knob = ccLearning();
  if (!cmd && (!knob || knob.scope === 'global')) return false;
  if (e.key === 'Escape') { if (!cmd) return false; cancelKeyLink(); return true; }
  const combo = comboOf(e);
  if (!combo) return true;
  const no = refusal(combo);
  if (no) { say(no); return true; }
  setArming(null); if (knob) setCcLearning(null);
  const l: KeyLink = cmd ? { combo, cmd: cmd.cmd } : { combo, target: { ...knob!.target }, mode: 'toggle', song: songNow() };
  const other = has(combo), taken = other ? nameOfLink(other) : takenBy(combo);
  if (taken) notify(t('d.key.taken', { key: comboText(combo), name: taken }), [{ label: t('d.key.use'), act: () => put(l) }, { label: t('d.key.other'), act: () => (cmd ? setArming(cmd) : setCcLearning(knob)) }], 20000);
  else put(l);
  return true;
}

// ---- playing them

const STEP = 0.05;
const held = new Map<string, { target: AutoTarget; back: number }>();
/** Where a knob stood before a key switched it, to switch it back to. */
const before = new Map<string, number>();
function press(l: Extract<KeyLink, { target: AutoTarget }>, code: string, repeat: boolean) {
  const now = positionOf(l.target); if (now == null) return;
  const k = targetKey(l.target);
  switch (l.mode) {
    case 'up': return turnTo(l.target, Math.min(1, now + STEP));
    case 'down': return turnTo(l.target, Math.max(0, now - STEP));
    case 'toggle': {
      if (repeat) return;
      if (now > 0.001) { before.set(k, now); return turnTo(l.target, 0); }
      return turnTo(l.target, before.get(k) ?? 1);
    }
    case 'hold': if (!held.has(code)) { held.set(code, { target: l.target, back: now }); turnTo(l.target, 1); }
  }
}
/** A key went down. True: a link (or a link being made) took it. */
export function linkKeyDown(e: KeyboardEvent): boolean {
  if (finish(e)) { e.preventDefault(); return true; }
  if (!links().length) return false;
  const combo = comboOf(e), l = combo && has(combo);
  if (!l) return false;
  e.preventDefault();
  if ('target' in l) press(l, e.code, e.repeat);
  else if (!e.repeat) { const c = findCommand(l.cmd); if (c && !c.disabled) c.act(); }
  return true;
}
export function linkKeyUp(e: Pick<KeyboardEvent, 'code'>) {
  const h = held.get(e.code); if (!h) return;
  held.delete(e.code); turnTo(h.target, h.back);
}
/** The window lost the keyboard: nothing stays held. */
export const releaseLinks = () => { for (const code of [...held.keys()]) linkKeyUp({ code }); };
