// The live screen: the Session's scenes and clips, large, for a stage. While it is open nothing else
// takes a press: the keys below are its own, the rest do nothing, and leaving takes a held button.
// Pads linked here launch and do not play a note (`app/src/live.rs`).
import { be } from '../api/backend';
import type { Id } from '../api/types';
import { TapTracker } from '../lib/format';
import { t } from '../lib/i18n';
import { createSignal } from '../lib/reactive';
import * as A from './actions';
import { replacedAtOf, wheelEdit } from './edit';
import { isFullscreen, setFullscreen } from './fullscreen';
import { launch, launchScene, scenes, slots, stopAll } from './session';
import { S } from './store';
import { say } from './ui';

/** What a press does: a scene, a clip, everything off on the beat, or silence at once. */
export type LiveAct = `s:${Id}` | `c:${Id}` | 'stop' | 'silence';
export interface PadLink { channel: number; key: number; act: LiveAct }

const [live, setLive] = createSignal(false);
const [linking, setLinking] = createSignal<{ act: LiveAct | null } | null>(null);
const [links, setLinks] = createSignal<readonly PadLink[]>([]);
export { live, linking, links as padLinks };

const KEY = 'wave.livePads';
const all = (): Record<string, PadLink[]> => { try { return JSON.parse(localStorage.getItem(KEY) ?? '{}') ?? {}; } catch { return {}; } };
/** The links of the song that is open, so an unsaved one keeps them when it gets its file. */
let here: { at: number | undefined; links: PadLink[] } = { at: -1, links: [] };
function store(next: PadLink[]) {
  setLinks(next);
  here = { at: replacedAtOf(), links: next };
  if (!S.path) return;
  try { localStorage.setItem(KEY, JSON.stringify({ ...all(), [S.path!]: next })); } catch { /* private window */ }
}
const tell = () => void be().livePads(live() ? links().map((l): [number, number] => [l.channel, l.key]) : null, linking()?.act != null).catch(() => {});

let wasFull = false, off: (() => void) | null = null;
export function openLive() {
  if (live()) return;
  const saved = S.path ? all()[S.path] : undefined;
  if (saved) setLinks(saved); else store(here.at === replacedAtOf() ? here.links : []);
  wasFull = isFullscreen();
  setLive(true); setLinking(null); tell();
  void setFullscreen(true);
  void be().liveAwake(true).catch(() => {});
  void be().on('live-pad', p => { if (p.on) pad(p.channel, p.key); }).then(f => { if (live()) off = f; else f(); });
}
export function closeLive() {
  if (!live()) return;
  setLive(false); setLinking(null); tell();
  off?.(); off = null;
  void be().liveAwake(false).catch(() => {});
  if (!wasFull) void setFullscreen(false);
}

export function doAct(a: LiveAct) {
  if (linking()) { setLinking({ act: a }); tell(); return; }
  if (a === 'stop') return stopAll();
  if (a === 'silence') return void silenceNow();
  const id = Number(a.slice(2));
  if (a[0] === 's' ? scenes().some(x => x.id === id) : slots().some(x => x.clip.id === id)) (a[0] === 's' ? launchScene : launch)(id);
}
/** A pad went down: linked if something waits for one, else it does what it is linked to. */
export function pad(channel: number, key: number) {
  const act = linking()?.act;
  if (act) {
    store([...links().filter(l => (l.channel !== channel || l.key !== key) && l.act !== act), { channel, key, act }]);
    setLinking({ act: null }); tell();
    return;
  }
  const l = links().find(x => x.channel === channel && x.key === key);
  if (l && !linking()) doAct(l.act);
}
export function toggleLinking() { setLinking(linking() ? null : { act: null }); tell(); }
export function forgetPads() { store([]); setLinking(null); tell(); }

/** Every sound off at once: the clips, the clock, then whatever still rings. */
async function silenceNow() {
  stopAll();
  await A.stop();
  await A.silence();
}

const tapper = new TapTracker();
export function liveTap() {
  const r = tapper.tap(performance.now());
  if (r.bpm != null) wheelEdit('tap-bpm', 'Tap tempo', [{ op: 'setBpm', bpm: r.bpm }], 2000); else say(t('a.tb.tapKeep'));
}

/** The scene a number key launches: 1 to 9. */
const DIGIT = /^(?:Digit|Numpad)([1-9])$/;
/** Every key while the live screen is open; only full screen (F11) passes. */
export function liveKey(e: KeyboardEvent): boolean {
  if (!live()) return false;
  if (e.key === 'F11') return false;
  e.preventDefault(); e.stopImmediatePropagation();
  if (e.repeat || e.metaKey || e.ctrlKey || e.altKey) return true;
  const n = DIGIT.exec(e.code);
  if (n) { const s = scenes()[+n[1] - 1]; if (s) doAct(`s:${s.id}`); }
  else if (e.code === 'Digit0' || e.code === 'Numpad0') doAct('stop');
  else if (e.key === 'Escape') { if (linking()) toggleLinking(); else doAct('silence'); }
  // Space only starts: a leaning elbow cannot end the show
  else if (e.code === 'Space') { if (!S.transport.playing) void A.play(); }
  else if (e.code === 'KeyT') liveTap();
  return true;
}
window.addEventListener('keydown', e => { liveKey(e); }, true);
