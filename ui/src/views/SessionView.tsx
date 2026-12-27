// The Session view (Tab): the clip launcher in the Playlist's place. One column per playlist track
// (its order, name and colour), one row per scene with its launch button, a stop button under each
// column. Launching follows the engine's telemetry: a playing slot is lit, a launch waiting for its
// quantize point blinks. Every edit is an op (state/session.ts), so it undoes.
import { For, Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { createSignal } from '../lib/reactive';
import { SESSION_TRACKS_MAX, type Id, type LaunchQuantize, type Scene } from '../api/types';
import { t } from '../lib/i18n';
import * as SV from '../state/session';
import { openMenu, openRename, setU, U } from '../state/ui';
import { dropSlotClipAt } from './Playlist';
import { S, srcOf } from '../state/store';
import { openPattern } from '../state/pattern';
import { openSampleEditor } from '../state/actions';
import { track as trackPointer } from '../ui/drag';

const QUANTIZE_LABEL = (q: LaunchQuantize): string => ({
  none: t('d.ses.q.none'), sixteenth: '1/16', eighth: '1/8', quarter: '1/4', half: '1/2',
  bar: t('d.ses.q.bar'), twoBars: t('d.ses.q.bars', { n: 2 }), fourBars: t('d.ses.q.bars', { n: 4 }),
})[q];

/** What the user last asked each track to do (a clip id, −1 = stop): drawn as queued while the engine says a change waits. */
const [pending, setPending] = createSignal<ReadonlyMap<number, Id>>(new Map());
const asked = (entries: [number, Id][]) => setPending(m => { const n = new Map(m); for (const [k, v] of entries) n.set(k, v); return n; });

const tracks = () => S.project.tracks.slice(0, SESSION_TRACKS_MAX);
const Triangle = () => <svg viewBox="0 0 10 10" width="9" height="9" aria-hidden="true"><path d="M2 1l7 4-7 4z" fill="currentColor" /></svg>;
const Square = () => <svg viewBox="0 0 10 10" width="8" height="8" aria-hidden="true"><rect x="1.5" y="1.5" width="7" height="7" fill="currentColor" /></svg>;

function launchSlot(clipId: Id, track: number) { asked([[track, clipId]]); SV.launch(clipId); }
function launchScene(id: Id) {
  asked(tracks().map((_, i): [number, Id] => [i, SV.slotAt(i, id)?.clip.id ?? -1]));
  SV.launchScene(id);
}
function stopTrack(i: number) { asked([[i, -1]]); SV.stopTrack(i); }
function stopAll() { asked(tracks().map((_, i): [number, Id] => [i, -1])); SV.stopAll(); }
function backToArrangement() { asked(tracks().map((_, i): [number, Id] => [i, -1])); SV.backToArrangement(); }

function sceneMenu(e: MouseEvent, sc: Scene, i: number) {
  e.preventDefault();
  const n = SV.scenes().length;
  openMenu(e.clientX, e.clientY, [
    { t: 'title', label: sc.name },
    { t: 'item', label: t('d.ses.rename'), act: () => openRename(e.clientX, e.clientY, sc.name, v => SV.setScene(sc.id, { name: v })) },
    { t: 'swatches', current: sc.color, pick: c => SV.setScene(sc.id, { color: c }) },
    { t: 'sep' },
    { t: 'item', label: t('d.ses.insertAbove'), act: () => SV.addScene(i) },
    { t: 'item', label: t('d.ses.moveUp'), disabled: i === 0, act: () => SV.moveScene(sc.id, i - 1) },
    { t: 'item', label: t('d.ses.moveDown'), disabled: i >= n - 1, act: () => SV.moveScene(sc.id, i + 1) },
    { t: 'sep' },
    { t: 'item', label: t('d.ses.removeScene'), danger: true, act: () => SV.removeScene(sc.id) },
  ]);
}

function slotMenu(e: MouseEvent, clipId: Id, name: string) {
  e.preventDefault();
  SV.setPicked(clipId);
  openMenu(e.clientX, e.clientY, [
    { t: 'title', label: name },
    { t: 'item', label: t('d.ses.bounce'), title: t('d.ses.bounceTip'), act: () => void SV.bounceSlot(clipId) },
    { t: 'sep' },
    { t: 'item', label: t('d.ses.removeSlot'), kbd: 'Del', danger: true, act: () => SV.removeSlot(clipId) },
  ]);
}

/**
 * A filled slot: a press picks it, a drag moves it to an empty slot (Ctrl / Cmd: copies it). Held
 * on the Playlist switch (or with Tab) the Playlist comes back, and the drop puts a copy of the
 * clip there.
 */
function slotDown(e: PointerEvent, clipId: Id, name: string, color: string) {
  if (e.button !== 0) return;
  SV.setPicked(clipId);
  const sx = e.clientX, sy = e.clientY; let drag = false;
  trackPointer(ev => {
    if (!drag && Math.hypot(ev.clientX - sx, ev.clientY - sy) > 4) drag = true;
    if (!drag) return;
    SV.springAt(ev.clientX, ev.clientY);
    setU('ghost', { x: ev.clientX + 12, y: ev.clientY + 8, name, color });
  }, ev => {
    SV.springStop();
    setU('ghost', null);
    if (!drag || ev.type !== 'pointerup') return;
    if (!U.sessionView) {
      const slot = SV.slots().find(s => s.clip.id === clipId);
      if (slot) dropSlotClipAt(slot.clip, ev.clientX, ev.clientY, ev.altKey);
      return;
    }
    const c = SV.cellAt(ev.clientX, ev.clientY);
    if (c) SV.moveSlot(clipId, c.track, c.scene, ev.ctrlKey || ev.metaKey);
  }, 'grabbing');
}

function Slot(props: { track: number; scene: Scene }): JSX.Element {
  const slot = () => SV.slotAt(props.track, props.scene.id);
  return (
    <Show when={slot()} fallback={<div class="sesslot" data-track={props.track} data-scene={props.scene.id} />}>{s => {
      const src = () => srcOf(s().clip);
      const name = () => src()?.name ?? '';
      const color = () => (src() as { color?: string } | undefined)?.color ?? S.project.tracks[props.track]?.color ?? 'var(--fg5)';
      const st = () => SV.trackState(props.track);
      const playing = () => st().clip === s().clip.id;
      const queued = () => st().queued && pending().get(props.track) === s().clip.id && !playing();
      // a pattern opens in the Piano roll, audio in the sample editor (its edits stay this slot's)
      const open = () => {
        const c = s().clip;
        setU('cur', { kind: c.kind, ref: c.ref, clipId: null });
        if (c.kind === 'pat') openPattern(c.ref, true);
        else if (c.kind === 'audio') openSampleEditor({ kind: 'clip', id: c.id });
      };
      return (
        <div class={['sesslot filled', { playing: playing(), queued: queued(), picked: SV.picked() === s().clip.id }]} style={{ '--c': color() }}
          data-clip={s().clip.id} title={name()} onPointerDown={e => slotDown(e, s().clip.id, name(), color())} onDblClick={open}
          onContextMenu={e => slotMenu(e, s().clip.id, name())}>
          <button class="seslaunch" title={t('d.ses.launchTip')} aria-label={t('d.ses.launchTip')}
            onPointerDown={e => e.stopPropagation()} onClick={() => launchSlot(s().clip.id, props.track)}><Triangle /></button>
          <span class="sesname">{name()}</span>
        </div>
      );
    }}</Show>
  );
}

export function SessionView(): JSX.Element {
  const cols = () => `repeat(${tracks().length}, minmax(96px, 1fr)) 132px`;
  return (
    <div class="sesview" onPointerDown={e => { if (!(e.target as HTMLElement).closest?.('.sesslot.filled')) SV.setPicked(null); }}>
      <div class="sestools">
        <span class="seslabel">{t('d.ses.quantize')}</span>
        <select class="sel" title={t('d.ses.quantizeTip')} value={SV.quantize()} data-ses-quantize
          onChange={e => SV.setQuantize(e.currentTarget.value as LaunchQuantize)}>
          <For each={SV.QUANTIZE}>{q => <option value={q}>{QUANTIZE_LABEL(q)}</option>}</For>
        </select>
        <button class="smallbtn" data-ses-stopall title={t('d.ses.stopAllTip')} onClick={stopAll}>{t('d.ses.stopAll')}</button>
        <button class={['smallbtn', { primary: SV.anyOverridden() }]} data-ses-back aria-pressed={SV.anyOverridden() ? 'true' : 'false'}
          title={t('d.ses.backTip')} onClick={backToArrangement}>{t('d.ses.back')}</button>
        <div style={{ flex: 1 }} />
        <button class="smallbtn" data-ses-addscene onClick={() => SV.addScene()}>{t('d.ses.addScene')}</button>
        <button class="smallbtn" data-view-spring="playlist" title={t('d.ses.toPlaylistTip')} onClick={() => SV.toggleSessionView()}>{t('d.ses.toPlaylist')}</button>
      </div>
      <div class="sesscroll">
        <div class="sesgrid" style={{ 'grid-template-columns': cols() }}>
          <For each={tracks()}>{(tr, i) => (
            <div class={['seshead', { dim: SV.overridden(i()) }]} style={{ '--c': tr.color }} title={tr.name}>{tr.name}</div>
          )}</For>
          <div class="seshead scenes">{t('d.ses.scenes')}</div>
          <For each={SV.scenes()}>{(sc, si) => <>
            <For each={tracks()}>{(_, i) => <Slot track={i()} scene={sc} />}</For>
            <div class="sesscene" style={{ '--c': sc.color }} data-scene-row={sc.id} onContextMenu={e => sceneMenu(e, sc, si())}
              onDblClick={e => openRename(e.clientX, e.clientY, sc.name, v => SV.setScene(sc.id, { name: v }))}>
              <button class="seslaunch" title={t('d.ses.launchSceneTip')} aria-label={t('d.ses.launchSceneTip')} onClick={() => launchScene(sc.id)}><Triangle /></button>
              <span class="sesname">{sc.name}</span>
            </div>
          </>}</For>
          <For each={tracks()}>{(_, i) => (
            <div class="sesstop">
              <button class={['sesstopbtn', { on: SV.trackState(i()).clip >= 0, queued: SV.trackState(i()).queued && pending().get(i()) === -1 }]}
                title={t('d.ses.stopTip')} aria-label={t('d.ses.stopTip')} onClick={() => stopTrack(i())}><Square /></button>
            </div>
          )}</For>
          <div class="sesstop" />
        </div>
        <Show when={!SV.scenes().length}>
          <div class="dockempty sesempty">
            <span>{t('d.ses.noScenes')}</span>
            <button class="smallbtn" onClick={() => SV.addScene()}>{t('d.ses.addScene')}</button>
          </div>
        </Show>
      </div>
    </div>
  );
}
