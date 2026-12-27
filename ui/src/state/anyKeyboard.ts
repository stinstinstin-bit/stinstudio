// Any MIDI keyboard, with nothing to set up: its first eight knobs move the main controls of what is
// selected, the next eight (its faders) the mixer's volumes, and a button asks once what it should
// do. The numbers a keyboard sends differ, so each control takes its place the first time it is
// touched, and keeps it for that keyboard on this computer. Known controllers have setups of their
// own (state/controllers.ts) and learned links win: neither comes here.
import { be } from '../api/backend';
import type { MidiTransportAction } from '../api/types';
import { t } from '../lib/i18n';
import { modalOpen } from '../ui/modal';
import { ccLearning } from './ccArm';
import { knobsNow, moveTo, setController, strip } from './controllers';
import { midiStatus } from './midi';
import { bindTransportButton, transportArmed } from './midiTransport';
import { notify } from './notice';

const KEY = 'wave.anyKeyboard', SEEN = 'wave.controllersSeen';
const KNOBS = 8, FADERS = 8;
/** Where a keyboard's controls went, in the order they were first touched; `skip`: its buttons. */
interface Places { at: number[]; skip: number[] }
type Saved = Record<string, Places>;
const read = <T>(key: string, none: T): T => { try { return JSON.parse(localStorage.getItem(key) ?? 'null') ?? none; } catch { return none; } };
const write = (key: string, v: unknown) => { try { localStorage.setItem(key, JSON.stringify(v)); } catch { /* private window */ } };

/** A press sends all the way up or down at once; a knob gets there step by step. */
const BUTTON_MS = 220;
let waiting: { cc: number; timer: ReturnType<typeof setTimeout> } | null = null;

function place(device: string, cc: number, value: number) {
  const all = read<Saved>(KEY, {}), p = all[device] ?? { at: [], skip: [] };
  const known = p.at.indexOf(cc);
  if (known >= 0) return turn(device, known, value);
  if (p.skip.includes(cc)) return;
  const settle = (button: boolean) => {
    const now = read<Saved>(KEY, {}), q = now[device] ?? { at: [], skip: [] };
    if (button || q.at.length >= KNOBS + FADERS) q.skip.push(cc); else q.at.push(cc);
    now[device] = q; write(KEY, now);
    if (button) askButton(cc);
  };
  if (waiting?.cc === cc) {
    clearTimeout(waiting.timer); waiting = null;
    if (value === 0) return settle(true); // pressed and let go
    settle(false);
    return place(device, cc, value);
  }
  if (value === 127) { // a button, unless it goes on moving
    if (waiting) clearTimeout(waiting.timer);
    waiting = { cc, timer: setTimeout(() => { waiting = null; settle(true); }, BUTTON_MS) };
    return;
  }
  if (value === 0) return; // the release of a press before StinStudio listened
  settle(false);
  place(device, cc, value);
}
function turn(device: string, at: number, value: number) {
  moveTo(`${device} ${at}`, at < KNOBS ? knobsNow()[at] : strip(at - KNOBS, 0), value / 127);
}
function askButton(cc: number) {
  const bind = (action: MidiTransportAction) => () => void bindTransportButton(action, { kind: 'cc', channel: lastChannel, number: cc });
  notify(t('d.any.button'), [
    { label: t('d.any.play'), act: bind('playPause') }, { label: t('d.any.rec'), act: bind('record') },
    { label: t('d.any.stop'), act: bind('stop') }, { label: t('d.any.loop'), act: bind('loop') },
  ], 15000);
}
/** Forgets where a keyboard's knobs went: the next one touched is the first again. */
export function forgetPlaces(device: string) { const all = read<Saved>(KEY, {}); delete all[device]; write(KEY, all); }
export const hasPlaces = (device: string) => !!read<Saved>(KEY, {})[device];

/** Call once at app start. */
export function startAnyKeyboard(): () => void {
  const b = be();
  let shown: string | null | undefined;
  const offs = [
    b.on('midi-move', ({ cc, value, channel }) => {
      const d = midiStatus()?.connected;
      if (!d || ccLearning() || transportArmed() || modalOpen()) return;
      lastChannel = channel;
      place(d.name, cc, value);
    }),
    b.on('midi-status', st => {
      const now = st.connected?.name ?? null;
      if (now && now !== shown && shown !== undefined) notify(t('d.any.here', { name: now }));
      shown = now;
    }),
    // a controller StinStudio knows is set up the first time it is plugged in; switched off, it stays off
    b.on('controllers', list => {
      const seen = read<string[]>(SEEN, []), fresh = list.filter(c => !seen.includes(c.model));
      if (!fresh.length) return;
      write(SEEN, [...seen, ...fresh.map(c => c.model)]);
      for (const c of fresh) if (!c.on) void setController(c, true);
    }),
  ];
  void b.midiStatus().then(st => { shown ??= st.connected?.name ?? null; }, () => {});
  return () => { for (const off of offs) void off.then(f => f()); };
}
/** The MIDI channel of the last control touched (a button is bound with it). */
export let lastChannel = 0;
