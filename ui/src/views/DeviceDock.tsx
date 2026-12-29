// A persistent arrangement-side view of the real selected device chain. No second DSP or editor.
import { createMemo, For, Show, untrack } from 'solid-js';
import { createSignal, effect, onMount, onCleanup } from '../lib/reactive';
import { t } from '../lib/i18n';
import { volText } from '../lib/format';
import { S, insName } from '../state/store';
import { closeDeviceDock, U, setU } from '../state/ui';
import { chanById, channels, selectChannel } from '../state/pattern';
import { chanHeardInsert, DockedChannelEditor, closeChannelWindow, chanWin, toggleChannelWindow } from './ChannelWindow';
import { DockedSampleEditor } from './SampleEditor';
import { FxWindow } from './FxWindow';
import { ChannelIcon } from '../ui/ChannelIcon';
import { DeviceIcon, fxDevice } from '../ui/deviceIcons';
import { PanelBoundary } from '../ui/PanelBoundary';
import { openFxPicker } from './FxPicker';
import { addFrameTask } from '../ui/frameLoop';
import { tele } from '../state/telemetry';
import { commit } from '../state/edit';
import { openNebula } from '../state/nebula';
import { PROFILES, profileName, switchWorkspace } from '../state/workspaces';
import * as A from '../state/actions';
import { guardKeys, useSize } from './patternShared';

export function DeviceDock(props: { height: number }) {
  let body!: HTMLDivElement;
  const size = useSize(() => body);
  const ch = () => U.deviceScope === 'channel' ? chanById(U.selCh ?? -1) ?? channels()[0] : undefined;
  const insert = () => S.project.inserts.find(m => m.id === (ch() ? chanHeardInsert(ch()!) : U.mixSel));
  const fx = () => insert()?.fx ?? [];
  const selectedFx = () => U.deviceEdit === 'effect' || !ch() ? fx().find(f => f.id === U.fxSel) ?? fx()[0] : undefined;
  let left!: HTMLSpanElement, right!: HTMLSpanElement;
  const pct = (v: number) => Math.max(0, Math.min(1, (20 * Math.log10(Math.max(v, 1e-6)) + 60) / 63));
  let lastL: HTMLSpanElement | undefined, lastR: HTMLSpanElement | undefined, lastPeakL = -1, lastPeakR = -1;
  onMount(() => onCleanup(addFrameTask(() => {
    if (U.mixView || !left?.isConnected || !right?.isConnected) return;
    const m = insert(), a = m ? tele.frame.ins.get(m.id) : undefined;
    const l = a?.l ?? 0, rr = a?.r ?? 0;
    if (left !== lastL || l !== lastPeakL) { left.style.transform = 'scaleX(' + pct(l) + ')'; left.classList.toggle('clip', l >= 1); lastL = left; lastPeakL = l; }
    if (right !== lastR || rr !== lastPeakR) { right.style.transform = 'scaleX(' + pct(rr) + ')'; right.classList.toggle('clip', rr >= 1); lastR = right; lastPeakR = rr; }
  })));
  const activeChan = () => ch() && !selectedFx() ? ch() : undefined;
  const [dragged, setDragged] = createSignal<number | null>(null);
  // Eliminate duplicate active frames/knob registrations. Closing a view does not edit its device.
  effect(() => {
    const c = activeChan(), f = selectedFx();
    if (U.mixView) return;
    untrack(() => { if (c && chanWin()?.id === c.id) closeChannelWindow(); if (f && U.plugs.some(p => p.fxId === f.id)) A.closePlug(f.id); });
  });
  const selectedKey = () => activeChan() ? 'ch:' + activeChan()!.id : selectedFx() ? 'fx:' + selectedFx()!.id : '';
  const channelWidth = () => Math.max(680, Math.min(1180, size().w || 960));
  const fxWidth = () => Math.max(520, Math.min(1180, Math.max(A.PLUG_W[selectedFx()?.type ?? 'eq'] ?? 580, size().w || 760)));
  const editInstrument = () => setU('deviceEdit', 'instrument');
  const editEffect = (id: number) => setU({ deviceEdit: 'effect', fxSel: id });
  const chooseTarget = (v: string) => {
    if (v.startsWith('c:')) { const c = chanById(+v.slice(2)); if (c) { selectChannel(c.id); setU({ deviceScope: 'channel', deviceEdit: 'instrument' }); } }
    else { const id = +v.slice(2); if (S.project.inserts.some(m => m.id === id)) { A.selectInsert(id); setU({ deviceScope: 'insert', deviceEdit: 'effect' }); } }
  };
  const targetValue = () => ch() ? 'c:' + ch()!.id : 'm:' + (insert()?.id ?? U.mixSel);
  const move = (id: number, to: number) => {
    const list = fx(), from = list.findIndex(f => f.id === id); if (from < 0 || to < 0 || to >= list.length || to === from) return;
    commit([{ op: 'moveFx', fxId: id, to }], t('c.mix.fxOrder'));
  };
  const float = () => {
    const c = activeChan(), f = selectedFx();
    closeDeviceDock();
    if (c) toggleChannelWindow(c.id);
    else if (f) A.openPlug(f.id);
  };
  const add = (e: MouseEvent) => {
    const m = insert(); if (!m) return;
    const b = (e.currentTarget as HTMLElement).getBoundingClientRect();
    openFxPicker(m.id, b.left, b.top);
  };
  const route = createMemo(() => {
    const m = insert(); if (!m) return '';
    if (m.id === 0) return t('d.ws.mainOut');
    const names = (m.master !== false ? [t('d.ws.master')] : []).concat((m.sends ?? []).map(s => S.project.inserts.find(i => i.id === s.to)).filter(x => x != null).map(x => insName(x!)));
    return names.length ? names.join(' · ') : t('d.ws.noOutput');
  });
  return (
    <section class="device-dock" style={{ height: props.height + 'px', '--device-dock-h': props.height + 'px' }} data-device-dock aria-label={t('d.ws.devices')}>
      <header class="device-dock-head">
        <span class="device-title">{t('d.ws.devices')}</span>
        <select class="sel device-target" title={t('d.ws.targetTip')} aria-label={t('d.ws.target')} value={targetValue()} onChange={e => chooseTarget(e.currentTarget.value)} data-device-target>
          <optgroup label={t('d.ws.instruments')}><For each={channels()}>{c => <option value={'c:' + c.id}>{c.name}</option>}</For></optgroup>
          <optgroup label={t('d.ws.inserts')}><For each={S.project.inserts}>{m => <option value={'m:' + m.id}>{insName(m)}</option>}</For></optgroup>
        </select>
        <span class="device-route ell" title={route()}>{insert() ? insName(insert()!) : ch() ? t('b.cw.likeClipTrack') : t('d.ws.noOutput')} <Show when={route()}><span aria-hidden="true">→ </span>{route()}</Show></span>
        <Show when={insert()}>{m => <><span class="device-mini-meter" title={t('d.ws.peakTip')} aria-hidden="true"><i><span ref={left}/></i><i><span ref={right}/></i></span><span class="device-level mono" title={t('d.ws.levelTip')}>{volText(m().vol)}</span></>}</Show>
        <span class="device-gap" />
        <select class="sel device-workspace" title={t('d.ws.profileTip')} aria-label={t('d.ws.workspace')} value={U.workspaceProfile} onChange={e => switchWorkspace(e.currentTarget.value as typeof U.workspaceProfile)}>
          <For each={PROFILES}>{p => <option value={p}>{profileName(p)}</option>}</For>
        </select>
        <button class="smallbtn" disabled={!selectedKey()} title={t('d.ws.floatTip')} onClick={float}>{t('d.ws.float')}</button>
        <button class="closebtn" aria-label={t('d.ws.close')} title={t('d.ws.closeTip')} onClick={() => closeDeviceDock()}>×</button>
      </header>
      <div class="device-chain" data-device-chain aria-label={t('d.ws.chain')}>
        <Show when={ch()}>{c => <button class={['device-node inst-node', { on: !!activeChan() }]} aria-pressed={activeChan() ? 'true' : 'false'} title={t('d.ws.instrumentTip')} onClick={editInstrument} data-device-instrument>
          <ChannelIcon c={c()} size={15} deviceSize={18}/><span class="ell">{c().name}</span>
        </button>}</Show>
        <Show when={ch()}>{c => <button class="device-node device-add" data-device-swap title={t('d.neb.swapDeviceTip')} onClick={e => void openNebula(c().id, e.currentTarget)}>{t('d.neb.swapDevice')}</button>}</Show>
        <For each={fx()}>{(f, i) =>
          <div class={['device-node fx-node', { on: selectedFx()?.id === f.id, bypass: f.bypass, dragged: dragged() === f.id }]}
            data-device-fx={f.id} draggable="true" title={t('d.ws.fxDragTip')}
            onDragStart={e => { setDragged(f.id); e.dataTransfer!.effectAllowed = 'move'; e.dataTransfer!.setData('text/x-stinstudio-device', String(f.id)); }}
            onDragEnd={() => setDragged(null)} onDragOver={e => { if (dragged() != null) { e.preventDefault(); e.dataTransfer!.dropEffect = 'move'; } }}
            onDrop={e => { e.preventDefault(); const id = dragged(); if (id != null) move(id, i()); setDragged(null); }}>
            <button class={['device-power', { off: f.bypass }]} title={t(f.bypass ? 'c.fx.bypassOn' : 'c.fx.bypassOff')} aria-label={t(f.bypass ? 'c.fx.bypassOn' : 'c.fx.bypassOff')} aria-pressed={f.bypass ? 'false' : 'true'} onClick={() => A.toggleBypass(f.id)} />
            <button class="device-select" title={t('d.ws.effectTip')} aria-pressed={selectedFx()?.id === f.id ? 'true' : 'false'} onClick={() => editEffect(f.id)}><DeviceIcon d={fxDevice(f)} size={17} dim={f.bypass}/><span class="ell">{A.fxName(f)}</span></button>
          </div>
        }</For>
        <button class="device-node device-add" disabled={!insert()} title={t('d.ws.addTip')} onClick={add}>+ {t('d.ws.add')}</button>
        <Show when={selectedFx()}>{f => <div class="device-order">
          <button class="smallbtn" title={t('d.ws.leftTip')} disabled={fx()[0]?.id === f().id} onClick={() => move(f().id, fx().findIndex(x => x.id === f().id) - 1)}>‹</button>
          <button class="smallbtn" title={t('d.ws.rightTip')} disabled={fx()[fx().length - 1]?.id === f().id} onClick={() => move(f().id, fx().findIndex(x => x.id === f().id) + 1)}>›</button>
        </div>}</Show>
      </div>
      <div class="device-content" ref={body} data-device-content onKeyDown={e => { if (!(e.target as HTMLElement).closest('input,select,textarea,button')) guardKeys(e); }}>
        <PanelBoundary name={t('d.ws.devices')}>
          <Show when={selectedKey()} keyed fallback={<div class="device-empty"><b>{t('d.ws.empty')}</b><span>{t('d.ws.emptyTip')}</span><button class="smallbtn" title={t('d.neb.menuTip')} onClick={() => void openNebula()}>{t('d.neb.title')}</button></div>}>
            {_ => <Show when={activeChan()} fallback={<Show when={selectedFx()}>{f => <FxWindow embedded z={0} pw={{ fxId: f().id, x: 0, y: 0, w: fxWidth(), z: 0 }} />}</Show>}>
              {c => <Show when={c().kind === 'sample'} fallback={<DockedChannelEditor c={c()} width={channelWidth()} />}><DockedSampleEditor channel={c() as Extract<import('../api/types').Channel, {kind:'sample'}>} width={channelWidth()} /></Show>}
            </Show>}
          </Show>
        </PanelBoundary>
      </div>
    </section>
  );
}
