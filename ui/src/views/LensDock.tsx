// A docked view of the actual master insert Lens. Attaching an analyzer is an explicit,
// undoable project action; merely opening, closing or moving the dock changes only the layout.
import { For, Show } from 'solid-js';
import type { Fx, Insert } from '../api/types';
import { type Edge, edgeTarget } from '../lib/dock';
import { newFx } from '../lib/presets';
import * as A from '../state/actions';
import { dockPane } from '../state/docking';
import { commit } from '../state/edit';
import { allocId, plain, S } from '../state/store';
import { closeLensDock, lensDock, setLensDockEdge } from '../state/lensDock';
import { curPat, selChan } from '../state/pattern';
import { U } from '../state/ui';
import { LensLive } from './fx/LensLive';

export function masterLens(insert: Insert | undefined): { fx: Fx; slot: number; total: number } | null {
  if (!insert || insert.id !== 0) return null;
  // Only direct master-chain effects, not a parallel effect rack's subgroup.
  let slot = insert.fx.length - 1;
  while (slot >= 0 && (insert.fx[slot].type !== 'lens' || insert.fx[slot].bypass)) slot--;
  if (slot < 0) return null;
  return { fx: insert.fx[slot], slot, total: insert.fx.length };
}
const edges: Edge[] = ['left','right','bottom'];
export function LensDock(props: { size: number }) {
  const master = () => S.project.inserts.find(i => i.id === 0);
  const active = () => masterLens(master());
  const bypassed = () => [...(master()?.fx ?? [])].reverse().find(f => f.type === 'lens' && f.bypass);
  const attach = () => {
    const ins = master();
    if (!S.catalog || !ins || active()) return;
    const old = bypassed();
    if (old) {
      // Explicit user action, preserving every other existing setting.
      void commit([A.fxOp({ ...plain(old), bypass: false }, 0)], 'Enable master Lens');
      return;
    }
    const f = newFx(S.catalog, allocId(), 'lens', S.project.bpm);
    void commit([A.fxOp(f, 0)], 'Add master Lens monitor');
  };
  const showNotes = () => {
    dockPane('roll', edgeTarget(U.dock, 'roll', lensDock().edge === 'bottom' ? 'right' : 'bottom', false));
  };
  const isBottom = () => lensDock().edge === 'bottom';
  return <aside class={['lens-dock', { 'lens-dock-bottom': isBottom() }]} data-lens-dock={lensDock().edge}
    style={isBottom() ? { height: props.size + 'px' } : { width: props.size + 'px' }} aria-label="Master Lens monitor">
    <header class="lens-dock-head">
      <div><strong>Lens</strong><span>Master monitor</span></div>
      <div class="lens-dock-actions">
        <label title="Keep Lens beside your arrangement or docked notes"><select class="sel" aria-label="Lens dock position" value={lensDock().edge} onChange={e => setLensDockEdge(e.currentTarget.value as Edge)}>
          <For each={edges}>{e => <option value={e} selected={lensDock().edge === e}>{e}</option>}</For>
        </select></label>
        <button class="smallbtn" disabled={!curPat() || !selChan()} title="Dock the piano roll alongside Lens and the arrangement" onClick={showNotes}>Dock notes</button>
        <button class="smallbtn" aria-label="Close Lens monitor" title="Close monitor (the Lens effect stays in the project)" onClick={closeLensDock}>×</button>
      </div>
    </header>
    <Show when={active()?.fx.id} keyed fallback={<div class="lens-dock-empty">
      <b>{bypassed() ? 'Master Lens is bypassed' : 'Monitor the master insert'}</b>
      <p>See its real stereo waveform and frequency history. Lens analyzes the audio without changing it.</p>
      <button class="smallbtn primary" title="Add or enable the analyzer on the master insert as one undoable action." disabled={!S.catalog || !master()} onClick={attach}>{bypassed() ? 'Enable master Lens' : 'Add Lens to master'}</button>
      <small>One undoable mixer action. Opening this dock by itself does not change the project.</small>
    </div>}>
      {id => <>
        <div class="lens-dock-source">
          <span title="Lens reads the audio at its own master FX position, before the insert EQ and fader">Master FX {active()!.slot + 1}/{active()!.total} · pre-EQ / pre-fader</span>
          <button class="smallbtn" title="Open full Lens analyzer and controls" onClick={() => A.openPlug(id)}>Controls</button>
        </div>
        <div class="lens-dock-body"><LensLive fx={active()!.fx} /></div>
      </>}
    </Show>
  </aside>;
}
