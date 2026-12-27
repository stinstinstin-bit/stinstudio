// The Session view (Tab): an Ableton-style clip launcher in the Playlist's place. One column per
// playlist track, one row per scene (docs/stinstudio/specs/session-view.md). Every edit of the grid
// is an op (`commit`, one undo step); launching and stopping are not edits (like Play).
import { be } from '../api/backend';
import { SESSION_TRACKS_MAX, type Clip, type Id, type LaunchQuantize, type Op, type Scene, type SessionSlot } from '../api/types';
import { createSignal } from '../lib/reactive';
import { t } from '../lib/i18n';
import { newClip, sharedSound } from '../lib/clipOps';
import { SWATCHES } from '../lib/color';
import { commit, endWheelGestures, enqueue, resync } from './edit';
import { leaveMixView } from './mixView';
import { allocId, plain, rawOf, S, srcLenBeats, srcOf } from './store';
import { say, setU, U } from './ui';

/** The launch quantize choices, in the selector's order (engine `LaunchQuantize`). */
export const QUANTIZE: readonly LaunchQuantize[] = ['none', 'sixteenth', 'eighth', 'quarter', 'half', 'bar', 'twoBars', 'fourBars'];

export const scenes = (): readonly Scene[] => S.project.stin?.session?.scenes ?? [];
export const slots = (): readonly SessionSlot[] => S.project.stin?.session?.slots ?? [];
export const quantize = (): LaunchQuantize => S.project.stin?.session?.quantize ?? 'bar';
/** The slot of track `track` in scene `scene`, if filled. */
export const slotAt = (track: number, scene: Id) => slots().find(s => s.scene === scene && s.clip.track === track);

import { trackState } from './sessionPlay';
export { noteSession, trackState, anyOverridden, overridden } from './sessionPlay';

// ---- the view

/** Tab (Ableton): the Session view in the Playlist's place, or back. From the Mix view it goes to the Session view. */
export function toggleSessionView() {
  const fromMix = leaveMixView();
  setU('sessionView', fromMix || !U.sessionView);
}

/**
 * While a clip is dragged: the pointer held on a Playlist / Session switch (`data-view-spring`)
 * flips the view after a moment, so the clip can be dropped on the other one (Tab does the same).
 */
let spring: { el: HTMLElement; timer: number } | null = null;
export function springAt(x: number, y: number) {
  const el = typeof document.elementFromPoint === 'function' ? document.elementFromPoint(x, y)?.closest<HTMLElement>('[data-view-spring]') ?? null : null;
  if (el && spring?.el === el) return;
  springStop();
  if (!el) return;
  const want = el.dataset.viewSpring === 'session';
  spring = { el, timer: window.setTimeout(() => { spring = null; if (U.sessionView !== want) toggleSessionView(); }, 450) };
}
export function springStop() {
  if (spring) clearTimeout(spring.timer);
  spring = null;
}

/** A Playlist clip dropped on an empty Session slot at a client point: a copy of it, with its
 *  region and sound, fills the slot (one undo step). False when the point is no empty slot. */
export function clipToSlot(clip: Clip, x: number, y: number): boolean {
  if (clip.kind !== 'pat' && clip.kind !== 'audio') return false;
  const cell = cellAt(x, y);
  if (!cell || slotAt(cell.track, cell.scene) || !S.project.tracks[cell.track]) return false;
  const copy: Clip = { ...plain(clip), id: allocId(), track: cell.track, start: 0 };
  delete copy.group;
  void commit([{ op: 'putSessionSlots', slots: [{ scene: cell.scene, clip: copy }] }], t('d.ses.putSlot'));
  setPicked(copy.id);
  return true;
}

/** The slot picked with a click (Delete removes it); a clip id. */
const [picked, setPicked] = createSignal<Id | null>(null);
export { picked, setPicked };

/** The Session view's keys, from the app's key handler: Delete / Backspace remove the picked slot. True when handled. */
export function sessionKey(e: KeyboardEvent): boolean {
  if (!U.sessionView || e.ctrlKey || e.metaKey || e.altKey) return false;
  if (e.key !== 'Delete' && e.key !== 'Backspace') return false;
  e.preventDefault();
  const id = picked();
  if (id != null && slots().some(s => s.clip.id === id)) removeSlot(id);
  return true;
}

// ---- launching (not edits)

const fail = (e: unknown) => say(String(e instanceof Error ? e.message : e));
/** What the user last asked each track to do (a clip id, −1 = stop): drawn as queued while the engine says a change waits. */
const [pending, setPending] = createSignal<ReadonlyMap<number, Id>>(new Map());
export { pending };
const asked = (entries: [number, Id][]) => setPending(m => new Map([...m, ...entries]));
const askedAll = (of: (track: number) => Id) =>
  asked(S.project.tracks.slice(0, SESSION_TRACKS_MAX).map((_, i): [number, Id] => [i, of(i)]));
/** The slot's clip is asked for and waits for its launch point. */
export const isQueued = (track: number, clipId: Id) => {
  const st = trackState(track);
  return st.queued && st.clip !== clipId && pending().get(track) === clipId;
};

export function launch(clipId: Id) {
  const s = slots().find(x => x.clip.id === clipId);
  if (s) asked([[s.clip.track, clipId]]);
  void be().sessionLaunch(clipId).catch(fail);
}
export function launchScene(sceneId: Id) {
  askedAll(i => slotAt(i, sceneId)?.clip.id ?? -1);
  void be().sessionLaunchScene(sceneId).catch(fail);
}
export function stopTrack(track: number) {
  asked([[track, -1]]);
  void be().sessionStop(track).catch(fail);
}
export function stopAll() {
  askedAll(() => -1);
  void be().sessionStopAll().catch(fail);
}
export function backToArrangement() {
  askedAll(() => -1);
  void be().sessionBackToArrangement().catch(fail);
}

// ---- editing (ops)

export function setQuantize(q: LaunchQuantize) {
  if (q !== quantize()) void commit([{ op: 'setLaunchQuantize', quantize: q }], t('d.ses.quantize'));
}
/** A new scene at the end (or at `index`), named by its number, coloured in turn. */
export function addSceneOps(index?: number): Op[] {
  const n = scenes().length;
  const scene: Scene = { id: allocId(), name: t('d.ses.sceneN', { n: n + 1 }), color: SWATCHES[n % SWATCHES.length] };
  return [{ op: 'putScene', scene, ...(index != null ? { index } : {}) }];
}
export function addScene(index?: number) { void commit(addSceneOps(index), t('d.ses.addScene')); }
export function setScene(id: Id, patch: Partial<Pick<Scene, 'name' | 'color'>>) {
  const sc = scenes().find(x => x.id === id); if (!sc) return;
  void commit([{ op: 'putScene', scene: { ...plain(sc), ...patch } }], t('d.ses.editScene'));
}
export function removeScene(id: Id) { void commit([{ op: 'removeScene', id }], t('d.ses.removeScene')); }
export function moveScene(id: Id, to: number) {
  const n = scenes().length, from = scenes().findIndex(x => x.id === id);
  if (from < 0 || to < 0 || to >= n || to === from) return;
  void commit([{ op: 'moveScene', id, to }], t('d.ses.moveScene'));
}
export function removeSlot(id: Id) {
  if (picked() === id) setPicked(null);
  void commit([{ op: 'removeSessionSlots', ids: [id] }], t('d.ses.removeSlot'));
}

/** *Bounce to audio*: the slot's loop rendered into the first empty slot below it (one undo step, made by the engine). */
export async function bounceSlot(id: Id) {
  const s = slots().find(x => x.clip.id === id); if (!s) return;
  const name = srcOf(s.clip)?.name ?? '';
  endWheelGestures();
  say(t('d.ses.bounceBusy', { name }));
  try {
    const r = await enqueue(() => be().bounceSlot(id));
    if ('cancelled' in r) { say(t('d.ses.bounceCancelled')); return; }
    await resync();
    setPicked(r.clipId);
    say(t('d.ses.bounceDone', { name, scene: scenes().find(x => x.id === r.sceneId)?.name ?? '' }));
  } catch (e) {
    say(t('d.ses.bounceFail', { err: String(e instanceof Error ? e.message : e) }));
    void resync();
  }
}

/** The slot a pattern or a project sound fills: the whole of it, from 0 (a sound's clips share its edits). */
export function slotClip(track: number, kind: 'pat' | 'audio', ref: Id): Clip {
  const len = Math.max(srcLenBeats(kind, ref), 1 / 4);
  return { ...newClip(allocId(), track, 0, len, kind, ref), ...(kind === 'audio' ? sharedSound(rawOf(S.project).clips, ref) : {}) };
}
/** Fill an empty slot with a pattern or a project sound (a drag from the Project tab). */
export function putSlot(track: number, scene: Id, kind: 'pat' | 'audio', ref: Id): boolean {
  if (slotAt(track, scene) || !S.project.tracks[track]) return false;
  const clip = slotClip(track, kind, ref);
  void commit([{ op: 'putSessionSlots', slots: [{ scene, clip }] }], t('d.ses.putSlot'));
  setPicked(clip.id);
  return true;
}
/** A slot dragged onto an empty one: moved there, or (Ctrl / Cmd) copied with a new clip id. */
export function moveSlot(id: Id, track: number, scene: Id, copy: boolean): boolean {
  const s = slots().find(x => x.clip.id === id);
  if (!s || slotAt(track, scene) || !S.project.tracks[track]) return false;
  const clip = { ...plain(s.clip), track, ...(copy ? { id: allocId() } : {}) };
  void commit([{ op: 'putSessionSlots', slots: [{ scene, clip }] }], t(copy ? 'd.ses.copySlot' : 'd.ses.moveSlot'));
  setPicked(clip.id);
  return true;
}

/** The empty slot under a client point (the Session grid's cells carry `data-track` / `data-scene`). */
export function cellAt(x: number, y: number): { track: number; scene: Id } | null {
  if (!U.sessionView || typeof document.elementFromPoint !== 'function') return null;
  const el = document.elementFromPoint(x, y)?.closest<HTMLElement>('.sesgrid [data-scene][data-track]');
  if (!el) return null;
  return { track: Number(el.dataset.track), scene: Number(el.dataset.scene) };
}
/**
 * Patterns or project sounds dropped at a client point (the Project tab's drags): over an empty slot
 * they fill it and the slots to its right in that scene, one each (filled slots are skipped), in one
 * undo step. True when the point is over the Session grid's empty slot.
 */
export function dropOnSession(x: number, y: number, kind: Clip['kind'], refs: readonly Id[]): boolean {
  if (kind !== 'pat' && kind !== 'audio') return false;
  const c = cellAt(x, y);
  if (!c) return false;
  const put: SessionSlot[] = [];
  for (let tr = c.track, k = 0; k < refs.length && tr < Math.min(S.project.tracks.length, SESSION_TRACKS_MAX); tr++) {
    if (!slotAt(tr, c.scene)) put.push({ scene: c.scene, clip: slotClip(tr, kind, refs[k++]) });
  }
  if (!put.length) return true;
  void commit([{ op: 'putSessionSlots', slots: put }], t('d.ses.putSlot'));
  setPicked(put[0].clip.id);
  return true;
}
