import { octaveReturnPlan, OCTAVE_RETURN } from '../lib/octaveReturn';
import { openVocal } from '../state/vocalChain';
import { pickVocal, vocalTracks } from '../state/vocalRec';
import { FAMILY, skin } from '../lib/color';
import { channelIcon, guessIcon, InstIcon, trackIcon } from '../ui/instIcons';
import { fxListOf, rackHolding } from '../lib/fxTree';
import { chainName, groupFx, ungroupFx } from '../state/racks';
import { StyleMacroChips } from './Styles';
import { PanelIcon } from '../ui/PanelIcon';
import { editMark } from '../ui/editMotion';
import { AudibilityLight } from '../ui/AudibilityLight';
import { motionOK } from '../ui/reorderMotion';
import { createMemo, For, Show } from 'solid-js';
import { createSignal, effect, onCleanup, onMount } from '../lib/reactive';
import { PLUGIN_FORMAT_LABEL, loadErrorText, stoppedReason, unsafeReason, VOL_UNITY, type Fx, type Id, type Insert, type Op } from '../api/types';
import { clamp, panText, volText, widthText as widText } from '../lib/format';
import { stripLabel } from '../lib/mixer';
import { t as tr, tName } from '../lib/i18n';
import { masterClip, masterClipTip, resetMasterClip } from '../state/masterClip';
import { routeSelectedChannels, selectedChannels } from '../state/pattern';
import { followInsert, hideMixer, mixFront, revealed, toggleMixView } from '../state/mixView';
import { openDockMenu, paneDock, paneHeadDown } from '../state/docking';
import { findPane } from '../lib/dock';
import { PanelFrame, WinControls } from './PanelFrame';
import { presetInfo } from '../lib/presets';
import * as A from '../state/actions';
import { PanelBoundary } from '../ui/PanelBoundary';
import { commit, Gesture, wheelEdit } from '../state/edit';
import { autoDisplay, autoTweak, autoWheel, isAutomated, isOverridden, noteManualTweak, paramMenu, type Tweak } from '../state/automation';
import { locateMatches } from '../state/locate';
import { MiniKnob } from '../ui/Knob';
import { allocId, findFx, arrVersion, heardInserts, insName, projVersion, rawOf, S } from '../state/store';
import { tele } from '../state/telemetry';
import { detached, openGradient, openMenu, openRename, say, setU, U, type MenuItem } from '../state/ui';
import { elementAt, query } from '../ui/surfaces';
import { dragCursor, edgeScroller, escCancels, KNOB_TRAVEL, knobDblPress, knobDrag, lockDrag, track } from '../ui/drag';
import { addFrameTask } from '../ui/frameLoop';
import { FXMETA, Icon, ICONS } from '../ui/icons';
import { DeviceIcon, fxDevice } from '../ui/deviceIcons';
import { openFxPicker } from './FxPicker';
import { openFxChains, saveFxChain } from './FxChains';
import { useSize } from './patternShared';
import { canSend, sendsOf, toMaster } from '../lib/routing';
import { drivesKey, pct, removeSend, routeSummary, sendBlock, sendGainOp, sendTo, setToMaster } from '../state/routing';
import { listening, sidechainItems, sidechainSources, unkey } from '../state/sidechain';
import { collisionText, fixCollision, ignoreCollision, maskedBy } from '../state/mixAssist';
import { openAutoMixMenu, autoMixBusy } from '../state/autoMix';
import { AutoMixResult } from './SongGuide';
import { keyedEffects } from '../lib/mixAssist';
import { MIX_STRIPS, prefs, setPref, type MixStrip } from '../state/prefs';
import { setPaneMenuExtra } from '../state/docking';
import { EqPanel, StripEqMini } from './StripEq';

const L30 = 51.84, C30 = 69.12;

// the peak cap lines per insert, updated from the frame loop
const meterEls = new Map<Id, [HTMLDivElement, HTMLDivElement]>();
// the RMS bodies (the meter's fill)
const rmsEls = new Map<Id, [HTMLDivElement, HTMLDivElement]>();
// last written [peakL, peakR, rmsL, rmsR] and last rendered quantized [pL, pR, pRL, pRR]
const hold = new Map<Id, Float32Array>();
const drawn = new Map<Id, Int32Array>();
const meterFrac = (v: number) => {
  if (v <= 1e-5) return 0;
  return clamp((20 * Math.log10(v) + METER_SPAN - METER_TOP) / METER_SPAN, 0, 1);
};
function meterTask() {
  const ins = tele.frame.ins;
  for (const [id, els] of meterEls) {
    const e = ins.get(id);
    let h = hold.get(id);
    const fresh = !h;
    if (!h) { h = new Float32Array(4); hold.set(id, h); }
    const l0 = Math.max(e?.l ?? 0, h[0] * 0.9), r0 = Math.max(e?.r ?? 0, h[1] * 0.9);
    const l = l0 < 1e-5 ? 0 : l0, r = r0 < 1e-5 ? 0 : r0;
    const rl = e?.rl ?? 0, rr = e?.rr ?? 0;
    if (!fresh && l === h[0] && r === h[1] && rl === h[2] && rr === h[3]) continue;
    h[0] = l; h[1] = r; h[2] = rl; h[3] = rr;
    // 0..1000 quantized tenths of a percent of the strip's height (0 at −60 dB)
    const pl = Math.round(meterFrac(l) * 1000), pr = Math.round(meterFrac(r) * 1000);
    const prl = Math.round(meterFrac(rl) * 1000), prr = Math.round(meterFrac(rr) * 1000);
    let d = drawn.get(id);
    if (!d) { d = new Int32Array([-1, -1, -1, -1]); drawn.set(id, d); }
    // the RMS is the body; the peak rides above it as a bright line, held briefly (the ×0.9
    // decay above) so fast transients stay readable
    const rms = rmsEls.get(id);
    if (rms) {
      // clip the top away: the fill stays anchored at the strip's bottom and grows up
      if (prl !== d[2]) { d[2] = prl; rms[0].style.clipPath = `inset(${(1000 - prl) / 10}% 0 0 0)`; }
      if (prr !== d[3]) { d[3] = prr; rms[1].style.clipPath = `inset(${(1000 - prr) / 10}% 0 0 0)`; }
    }
    if (pl !== d[0]) {
      const wasZero = d[0] <= 0, isZero = pl <= 0;
      d[0] = pl;
      els[0].style.top = `${(1000 - pl) / 10}%`;
      if (fresh || wasZero !== isZero) els[0].style.opacity = isZero ? '0' : '1';
    }
    if (pr !== d[1]) {
      const wasZero = d[1] <= 0, isZero = pr <= 0;
      d[1] = pr;
      els[1].style.top = `${(1000 - pr) / 10}%`;
      if (fresh || wasZero !== isZero) els[1].style.opacity = isZero ? '0' : '1';
    }
  }
}

export function openFxMenu(x: number, y: number, insId: Id) {
  openFxPicker(insId, x, y);
}

/** Save / load the insert's whole effect chain as a preset in the user's library. */
function chainItems(x: number, y: number, m: Insert): MenuItem[] {
  return [
    { t: 'item', label: tr('e.fxc.mnSave'), disabled: !m.fx.length, title: m.fx.length ? undefined : tr('e.fxc.mnSaveNone'), act: () => saveFxChain(m.id, x, y) },
    { t: 'item', label: tr('e.fxc.mnLoad'), act: () => openFxChains(m.id, x, y) },
  ];
}

function openChainMenu(x: number, y: number, m: Insert) {
  openMenu(x, y, [{ t: 'title', label: tr('e.fxc.mnTitle', { ins: insName(m) }) }, ...(m.fx.some(f => !f.rack) ? [{ t: 'item' as const, label: tr('b.rack.groupAll'), title: tr('b.rack.groupTip'), act: () => { const id = groupFx(m, m.fx.map(f => f.id)); if (id != null) A.openPlug(id); } }, { t: 'sep' as const }] : []), ...chainItems(x, y, m)], 110);
}

/** Route-to-insert items (FL's "link selected channels"): disabled, saying why, until channels are selected in the Channel Rack. */
function routeItems(id: Id): MenuItem[] {
  const n = selectedChannels().length, master = id === 0;
  const none = n ? undefined : tr('c.mv.noSelTip');
  return [
    { t: 'item', label: n > 1 ? tr('c.mv.routeN', { n }) : tr('c.mv.route'), kbd: 'Ctrl+L', disabled: !n, title: none, act: () => routeSelectedChannels(id, false) },
    { t: 'item', label: tr('c.mv.spread'), kbd: 'Shift+Ctrl+L', disabled: !n || master, title: none ?? (master ? tr('c.mv.spreadMaster') : undefined), act: () => routeSelectedChannels(id, true) },
  ];
}

/**
 * Alt+← / → (FL): move insert `id` (default: the selected one) one place left / right. The strips
 * that change places slide there (FLIP: measured before the edit, eased back from their old place
 * after it), the moved one lifted above its neighbour; it is scrolled into view when it leaves it.
 */
export function moveInsertBy(d: number, id: Id = U.mixSel) {
  const strips = () => [...(query('.striprow')?.querySelectorAll<HTMLElement>(':scope > .strip[data-ins]') ?? [])];
  const before = motionOK() ? new Map(strips().map(s => [s.dataset.ins!, s.getBoundingClientRect().left])) : null;
  if (!A.moveInsert(id, d)) return;
  followInsert(id);
  if (before) queueMicrotask(() => {
    for (const s of strips()) {
      const x0 = before.get(s.dataset.ins!), dx = x0 == null ? 0 : x0 - s.getBoundingClientRect().left;
      for (const a of s.getAnimations()) if (a.id === 'insert-order') a.cancel();
      if (!dx || !s.animate) continue;
      const held = s.dataset.ins === String(id);
      const a = s.animate(held
        ? [{ translate: dx + 'px 0', zIndex: 1, boxShadow: '0 6px 18px -4px var(--shadow)' }, { translate: '0 0', zIndex: 1, boxShadow: '0 0 0 transparent' }]
        : [{ translate: dx + 'px 0' }, { translate: '0 0' }],
      { id: 'insert-order', duration: 140, easing: 'cubic-bezier(.2, .7, .3, 1)' });
      // landed: the brief edit cue the other views give a finished edit, along its colour bar
      if (held) a.onfinish = () => editMark(s, 2, 0, Math.max(1, s.clientWidth - 4), 2);
    }
  });
}

/**
 * Drag a strip by its name row to reorder the mixer — the Playlist's lane drag and the Channel
 * Rack's row drag, sideways: past a few px the strip lifts and follows the pointer, the strips it
 * passes slide aside to show where it lands, the row scrolls at its edges, Esc puts it back, and
 * the drop is one undo step (`moveInsertTo`). The Master stays first; a plain click still selects
 * and a double click still renames.
 */
/** The insert whose strip is being dragged: it stays built while auto-scroll carries it far from where it started. */
const [draggedIns, setDraggedIns] = createSignal<Id | null>(null);
function startInsertDrag(e: PointerEvent, id: Id) {
  const row = (e.currentTarget as HTMLElement).closest<HTMLElement>('.striprow'), scroller = row?.parentElement;
  const from = S.project.inserts.findIndex(m => m.id === id);
  if (!row || !scroller || from < 1) return;
  const n = S.project.inserts.length, x0 = e.clientX, scroll0 = scroller.scrollLeft;
  const name = insName(S.project.inserts[from]);
  // the strips in mixer order (a placeholder stands in for one scrolled far out of view)
  const strips = () => [...row.querySelectorAll<HTMLElement>(':scope > .strip')];
  // one strip's step along the row, measured (the Master's gap is not part of it)
  const ss = strips(), w = ss.length > 2 ? ss[2].getBoundingClientRect().left - ss[1].getBoundingClientRect().left || stripPx() : stripPx();
  let lifted = false, cancelled = false, to = from;
  const paint = (dx: number) => {
    strips().forEach((s, k) => {
      if (k === from) { s.style.translate = dx + 'px 0'; return; }
      const shift = from < k && k <= to ? -w : to <= k && k < from ? w : 0;
      s.style.translate = shift ? shift + 'px 0' : '';
    });
  };
  const clear = () => {
    row.classList.remove('reordering', 'animate');
    for (const s of strips()) { s.style.translate = ''; s.classList.remove('lifted'); }
  };
  // the Mixer closed (F9) or rebuilt its row mid-drag: the drag ends, nothing is dropped
  const gone = () => {
    if (row.isConnected || cancelled) return false;
    cancelled = true; es.stop(); setDraggedIns(null); if (lifted) dragCursor(null);
    return true;
  };
  const run = (ev: PointerEvent) => {
    if (cancelled || gone()) return;
    if (!lifted) {
      if (Math.abs(ev.clientX - x0) < 5) return;
      lifted = true; dragCursor('grabbing'); setDraggedIns(id);
      row.classList.add('reordering');
      if (motionOK()) row.classList.add('animate');
      strips()[from]?.classList.add('lifted');
    }
    const dx = clamp(ev.clientX - x0 + scroller.scrollLeft - scroll0, (1 - from) * w, (n - 1 - from) * w);
    to = clamp(Math.round(from + dx / w), 1, n - 1);
    paint(dx);
    say(to === from ? tr('c.mix.dragSame') : tr('c.mix.dragTo', { name, n: to }));
  };
  const es = edgeScroller(() => scroller.getBoundingClientRect(), dx => { const b = scroller.scrollLeft; scroller.scrollLeft += dx; return scroller.scrollLeft !== b; }, run, { x: true });
  const esc = escCancels(() => lifted && !cancelled, () => { cancelled = true; es.stop(); clear(); setDraggedIns(null); dragCursor(null); say(tr('c.mix.dragCancel')); });
  track(ev => { if (ev.pointerId !== e.pointerId) return; run(ev); if (lifted && !cancelled) es.move(ev); }, ev => {
    es.stop(); esc.off(); setDraggedIns(null);
    if (!lifted) return;
    dragCursor(null);
    const drop = ev.type === 'pointerup' && !cancelled && row.isConnected && to !== from;
    // the preview already shows the new order: clear it in the same frame the order changes
    clear();
    if (!drop) { if (!cancelled) say(tr('c.mix.dragSame')); return; }
    if (A.moveInsertTo(id, to)) {
      followInsert(id);
      const header = query<HTMLElement>(`.strip[data-ins="${id}"] .nmrow`);
      if (header) editMark(header, 2, header.clientHeight - 2, Math.max(1, header.clientWidth - 4), 2);
    }
  });
}

function openStripMenu(x: number, y: number, id: Id) {
  const m = S.project.inserts.find(v => v.id === id); if (!m) return;
  openMenu(x, y, [
    { t: 'title', label: insName(m) },
    { t: 'item', label: tr('c.mix.rename'), act: () => openRename(x, y, m.name, v => A.setInsert(id, { name: v }, tr('c.mix.undoName'))) },
    { t: 'swatches', current: m.color, pick: col => A.setInsert(id, { color: col }, tr('c.mix.undoColor')) },
    ...((() => {
      const selIds = A.selectedInserts();
      const sel = S.project.inserts.filter(v => selIds.includes(v.id));
      if (sel.length < 2 || !selIds.includes(id)) return [];
      return [{ t: 'item', label: tr('a.ui.gradient'), act: () => openGradient(x, y, sel[0].color || FAMILY.melodic, sel[sel.length - 1].color || FAMILY.vocals, sel.length, cols => A.gradientInserts(sel.map(v => v.id), cols)) } as MenuItem];
    })()),
    { t: 'sep' },
    { t: 'item', label: tr('c.mix.addFx'), act: () => openFxMenu(x, y, id) },
    { t: 'sub', label: tr('c.mix.fxChain'), items: chainItems(x, y, m) },
    { t: 'item', label: tr('c.mix.resetVolPan'), act: () => A.setInsert(id, { vol: VOL_UNITY, pan: 0 }, tr('c.mix.undoReset')) },
    { t: 'sep' },
    // only while channels are selected in the Channel Rack (the header's chip says so too)
    ...(selectedChannels().length ? routeItems(id) : []),
    ...(id === 0 ? [] : sendItems(m)),
    { t: 'sep' },
    { t: 'sub', label: tr('c.mix.layout'), items: stripSizeItems() },
    ...(id === 0 ? [] : (() => {
      const at = S.project.inserts.findIndex(v => v.id === id);
      return [
        { t: 'sep' },
        { t: 'item', label: tr('c.mix.moveLeft'), kbd: 'Alt+←', disabled: at <= 1, act: () => { A.selectInsert(id); moveInsertBy(-1, id); } },
        { t: 'item', label: tr('c.mix.moveRight'), kbd: 'Alt+→', disabled: at >= S.project.inserts.length - 1, act: () => { A.selectInsert(id); moveInsertBy(1, id); } },
        { t: 'sep' },
        { t: 'item', label: tr('c.mix.removeInsert'), danger: true, act: () => A.removeInsert(id) },
      ] as MenuItem[];
    })()),
  ], 330);
}

/** The mix assistant's dot: what this insert covers, and the two answers (make room / ignore). */
function openMaskMenu(x: number, y: number, id: Id) {
  const items: MenuItem[] = [{ t: 'title', label: tr('c.mask.title') }];
  for (const c of maskedBy(id)) {
    const other = S.project.inserts.find(m => m.id === c.protect);
    const name = other ? other.name || insName(other) : '';
    const masker = S.project.inserts.find(m => m.id === c.masker);
    const existing = [
      ...(masker ? keyedEffects(masker, c.protect).map(f => ({ f, insert: masker.id })) : []),
      ...(other ? keyedEffects(other, c.masker).map(f => ({ f, insert: other.id })) : []),
    ];
    items.push({ t: 'sec', label: collisionText(c) });
    if (existing.length) {
      for (const { f, insert } of existing) {
        items.push({ t: 'item', label: tr('c.mask.review', { fx: A.fxName(f) }), title: tr('c.mask.reviewTip'),
          act: () => { setU({ mixSel: insert, fxSel: f.id }); A.openPlug(f.id); } });
      }
    } else {
      items.push({ t: 'item', label: tr('c.mask.fix', { b: name }), title: tr('c.mask.fixTip'), act: () => void fixCollision(c) });
    }
    items.push({ t: 'item', label: tr('c.mask.ignore'), title: tr('c.mask.ignoreTip'), act: () => void ignoreCollision(c) });
  }
  openMenu(x, y, items, 160);
}

/** "Send to ▸" (the master, then every other insert: checked = sends there, click = add / remove;
 *  greyed when it would loop, with why) and "Sidechain to ▸". */
function sendItems(m: Insert): MenuItem[] {
  const sends = sendsOf(m);
  const targets = S.project.inserts.filter(x => x.id !== 0 && x.id !== m.id);
  // the master is the first target: unticking it is FL's "route to this track only"
  const master: MenuItem = { t: 'item', label: 'Master', checked: toMaster(m), title: tr('c.rt.toMasterTip'), act: () => setToMaster(m.id, !toMaster(m)) };
  return [
    { t: 'sub', label: tr('c.rt.sendTo'), items: [master, { t: 'sep' }, ...(targets.length ? targets.map(x => {
      const s = sends.find(v => v.to === x.id), why = s ? null : sendBlock(m.id, x.id);
      return { t: 'item' as const, label: insName(x), checked: !!s, kbd: s ? pct(s.gain) : undefined, disabled: !!why, title: why ?? undefined,
        act: () => (s ? removeSend(m.id, x.id) : sendTo(m.id, x.id)) };
    }) : [{ t: 'item' as const, label: tr('c.mix.addInsert'), act: A.addInsert }])] },
    { t: 'item', label: 'Add ' + OCTAVE_RETURN + ' send…', title: 'Create a wet-only +12 semitone return; the dry lead stays unchanged.',
      disabled: !S.catalog, act: async () => {
        try {
          if (!S.catalog) return;
          const plan = octaveReturnPlan(rawOf(S.project), S.catalog, m.id, allocId);
          if (!await commit(plan.ops, OCTAVE_RETURN + ' send')) return;
          setU({mixSel:plan.returnId});
          say('Octave-up reverb return added. Adjust the source send level or mute the return to audition the dry lead.');
        } catch (e) { say(String(e)); }
      } },
    sidechainItems(m),
  ];
}

/** One insert's strip. `full`: in the Mix view (with the level readout and what plays through it); docked it stays lean. */
/** The least height (px) of a docked strip's meters and fader once its effect rows show. */
const FADER_H = 150;
/** The fader's dB marks as [dB, fader position 0..1]; the gain law is 2t³ (`gainLin`), so 0 dB sits at 0.7937. */
const FADER_MARKS: [number, number][] = [6, 0, -6, -12, -24, -48].map(db => [db, Math.cbrt(Math.pow(10, db / 20) / 2)]);
/** The meters' scale: -60…+6 dB, linear in dB (`meterTask`); the marks its numbers sit at. */
const METER_TOP = 6, METER_SPAN = 66, METER_MARKS = [0, -6, -12, -24, -48];
/** Effect rows the maximized mixer always has room for (and the "+ effect" row after them). */
const FX_ROWS_FULL = 5;
/** One effect row in a strip, its 2 px gap included. */
const FX_ROW = 20;
/** How far an empty effect area pulls the strip up (`.strip .sfx:empty` in styles.css). */
const SFX_EMPTY_PULL = 6;

/**
 * The insert's effects as rows, in the room a taller mixer leaves above the knobs (the strip below
 * keeps its size): the effect's icon and name (click = open it), a dot (on / bypassed). As many as
 * fit; the last row then says how many more there are (click = the chain beside the strips), or
 * offers to add one when there is room.
 */
function StripFx(props: { m: Insert; full: boolean; rows: number }) {
  let el!: HTMLDivElement;
  const size = useSize(() => el);
  // `.sfx:empty` pulls the strip 6 px up, which makes the empty box 6 px taller: measured as is,
  // a mixer at just the wrong height fits a row, shows it, loses the 6 px, hides it… every frame
  // (#160). The room is measured without that margin, so both states agree.
  const room = () => Math.floor((size().h - (el?.firstElementChild ? 0 : SFX_EMPTY_PULL) + 2) / FX_ROW);
  const fit = () => { const r = room(), n = props.m.fx.length; return n + 1 <= r ? n : Math.max(0, r - 1); };
  const stop = (e: Event) => e.stopPropagation();
  return (
    <div ref={el} class="sfx" style={{ flex: props.full ? `0 0 ${(FX_ROWS_FULL + 1) * FX_ROW}px` : `0 1 ${props.rows * FX_ROW}px` }}>
      <Show when={room() > 0}>
        <For each={props.m.fx.slice(0, fit())}>{f => (
          <div class={['sfxr', { off: f.bypass, on: U.fxSel === f.id }]} title={A.fxName(f) + ' · ' + tr('c.mix.fxRowTip')}
            onClick={() => { setU('fxSel', f.id); A.openPlug(f.id); }}>
            <DeviceIcon d={fxDevice(f)} size={14} dim={f.bypass} />
            <span class="ell">{A.fxName(f)}</span>
            <button class="sfxled" title={f.bypass ? tr('c.fx.bypassOn') : tr('c.fx.bypassOff')} aria-label={f.bypass ? tr('c.fx.bypassOn') : tr('c.fx.bypassOff')}
              onPointerDown={stop} onClick={e => { e.stopPropagation(); A.toggleBypass(f.id); }} />
          </div>
        )}</For>
        <Show when={props.m.fx.length > fit()} fallback={
          <div class="sfxr add" title={tr('c.mix.addFxTip')} onClick={e => openFxMenu(e.clientX, e.clientY, props.m.id)}>+ {tr('c.mix.addFxShort')}</div>
        }>
          <div class="sfxr more" title={tr('c.mix.fxMoreTip')} onClick={() => A.selectInsert(props.m.id)}>{tr('c.mix.fxMore', { n: props.m.fx.length - fit() })}</div>
        </Show>
      </Show>
    </div>
  );
}

function Strip(props: { m: Insert; idx: number; full: boolean; routed?: boolean; lay: StripLayout; fxRows: number; sources: string; icon?: { id: string; name?: string }; sendsHere: boolean }) {
  const m = () => props.m;
  const lay = () => props.lay, wide = () => prefs().mixStrip === 'wide';
  let fl!: HTMLDivElement, fr!: HTMLDivElement, rl!: HTMLDivElement, rr!: HTMLDivElement;
  onMount(() => {
    meterEls.set(props.m.id, [fl, fr]);
    rmsEls.set(props.m.id, [rl, rr]);
    hold.delete(props.m.id);
    drawn.delete(props.m.id);
  });
  onCleanup(() => { meterEls.delete(props.m.id); rmsEls.delete(props.m.id); hold.delete(props.m.id); drawn.delete(props.m.id); });
  // solo follows the routing: a soloed bus keeps what feeds it (lib/routing.ts)
  const audible = () => heardInserts().has(m().id);
  // what plays into this insert: tracks, channels, samples routed to it ('' when nothing is)
  const sources = () => (m().id === 0 ? '' : props.sources);
  const route = () => m().id === 0 ? 'OUT' : sources() || '—';
  const panT = () => ({ kind: 'insertPan' as const, id: m().id }), volT = () => ({ kind: 'insertVol' as const, id: m().id });
  const shownPan = () => autoDisplay(panT()) ?? m().pan, shownVol = () => autoDisplay(volT()) ?? m().vol;
  const pan = () => { const t = (shownPan() + 1) / 2; return { dash: Math.abs(t - 0.5) * L30 + 'px ' + C30 + 'px', off: -Math.min(t, 0.5) * L30 + 'px', angle: -135 + t * 270 }; };
  const put = (patch: Partial<Insert>) => A.insertOp(m().id, patch)!;
  // stereo width: 0 = mono, 100 % = as is, 200 % = extra wide (arc grows from the 100 % centre)
  const widT = () => ({ kind: 'insertWidth' as const, id: m().id });
  const wid = () => autoDisplay(widT()) ?? m().width ?? 1;
  const widArc = () => { const t = wid() / 2; return { dash: Math.abs(t - 0.5) * L30 + 'px ' + C30 + 'px', off: -Math.min(t, 0.5) * L30 + 'px', angle: -135 + t * 270 }; };
  // the envelope's normalized value is width / 2 (`AutoTarget` insertWidth)
  const widOps = (n: number) => [put({ width: Math.round(clamp(n * 2, 0, 2) * 100) / 100 })];
  // knobs as in FL: drag ↕ (Ctrl = fine); double click, Alt+click or middle click = default; right-click = automate / MIDI learn / type in
  const widDown = (e: PointerEvent) => {
    if (e.button === 2) { e.preventDefault(); e.stopPropagation(); return paramMenu(e.clientX, e.clientY, widT(), () => A.setInsert(m().id, { width: 1 }, tr('c.mix.width')), m().color); }
    if (e.button !== 0 && e.button !== 1) return; e.preventDefault(); e.stopPropagation(); A.selectInsert(m().id);
    if (e.button === 1 || e.altKey || knobDblPress('wid' + m().id)) return A.setInsert(m().id, { width: 1 }, tr('c.mix.width'));
    const g = autoTweak(widT(), tr('c.mix.width'), widOps); let v = wid(), raw = v;
    // 100 % (as is) holds for a few px, so the drag can stop on it
    knobDrag(e, e.currentTarget as Element, dy => { raw = clamp(raw + dy / KNOB_TRAVEL * 2, 0, 2); v = Math.abs(raw - 1) < 0.03 ? 1 : raw; g.move(v / 2); say(tr('c.mix.sayWidth', { v: widText(v) })); }, () => g.end(), 'wid' + m().id);
  };
  const widWheel = (e: WheelEvent) => {
    const d = e.deltaY || e.deltaX; if (!d) return; e.preventDefault(); e.stopPropagation();
    const v = clamp(Math.round((wid() + (d < 0 ? 1 : -1) * 0.05 * (e.shiftKey ? 0.2 : 1)) * 100) / 100, 0, 2);
    autoWheel(widT(), 'wid' + m().id, tr('c.mix.width'), v / 2, widOps); say(tName(m().name) + ' · ' + tr('c.mix.widthLc') + ' ' + widText(v));
  };
  const select = (e: PointerEvent) => {
    if (e.button === 2) { e.preventDefault(); return openStripMenu(e.clientX, e.clientY, m().id); }
    // FL: Ctrl+Shift+click selects several mixer tracks; their faders and mutes then move together
    if (e.button === 0 && (e.ctrlKey || e.metaKey) && e.shiftKey) return A.toggleInsertSelected(m().id);
    A.selectInsert(m().id);
  };
  const panDown = (e: PointerEvent) => {
    if (e.button === 2) { e.preventDefault(); e.stopPropagation(); return paramMenu(e.clientX, e.clientY, panT(), () => A.setInsert(m().id, { pan: 0 }, tr('c.mix.pan')), m().color); }
    if (e.button !== 0 && e.button !== 1) return; e.preventDefault(); e.stopPropagation(); A.selectInsert(m().id);
    if (e.button === 1 || e.altKey || knobDblPress('pan' + m().id)) return A.setInsert(m().id, { pan: 0 }, tr('c.mix.pan'));
    const g = autoTweak(panT(), tr('c.mix.pan'), n => [put({ pan: n * 2 - 1 })]); let v = shownPan();
    knobDrag(e, e.currentTarget as Element, dy => { v = clamp(v + dy / KNOB_TRAVEL * 2, -1, 1); g.move((v + 1) / 2); say('Pan ' + panText(v)); }, () => g.end(), 'pan' + m().id);
  };
  const faderDown = (e: PointerEvent) => {
    if (e.button === 2) { e.preventDefault(); e.stopPropagation(); return paramMenu(e.clientX, e.clientY, volT(), () => A.setInsert(m().id, { vol: VOL_UNITY }, tr('c.mix.volume')), m().color); }
    if (e.button !== 0) return; e.preventDefault(); e.stopPropagation(); A.selectInsert(m().id);
    if (e.altKey || knobDblPress('vol' + m().id)) return A.setInsert(m().id, { vol: VOL_UNITY }, tr('c.mix.volume'));
    const el = e.currentTarget as HTMLElement, h = Math.max(40, el.getBoundingClientRect().height - 14);
    // the other selected strips move by the same fader travel, each from where it was (only
    // while writing static values: a capture records the grabbed fader's envelope)
    const v0 = shownVol(), group = A.selectedInserts().includes(m().id) ? A.selectedInserts().filter(id => id !== m().id).map(id => ({ id, vol: S.project.inserts.find(x => x.id === id)?.vol ?? VOL_UNITY })) : [];
    const g = autoTweak(volT(), tr('c.mix.volume'), n => {
      // the linked strips are manual writes too: their envelopes must yield like the grabbed one's
      for (const o of group) noteManualTweak({ kind: 'insertVol', id: o.id });
      const linked = group.map(o => A.insertOp(o.id, { vol: clamp(o.vol + (n - v0), 0, 1) })).filter((o): o is Op => !!o);
      return [put({ vol: n }), ...linked];
    });
    let v = shownVol();
    // the pointer is hidden and held for the drag (a fine drag would leave the cap behind), then put back on the cap
    lockDrag(e, el, (_dx, dy) => {
      if (!dy) return;
      v = clamp(v - dy / h, 0, 1);
      g.move(v); say(tr('c.mix.volume') + ' ' + volText(v) + (group.length ? ' · +' + group.length : ''));
    }, () => g.end(), { key: 'vol' + m().id, land: () => { const r = el.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + 7 + (1 - v) * (r.height - 14) }; } });
  };
  const wheel = (k: 'pan' | 'vol') => (e: WheelEvent) => {
    const d = e.deltaY || e.deltaX; if (!d) return;
    e.preventDefault(); e.stopPropagation();
    const n = d < 0 ? 1 : -1, f = e.shiftKey ? 0.2 : 1;
    if (k === 'pan') { const v = clamp(shownPan() + n * 0.04 * f, -1, 1); autoWheel(panT(), 'pan' + m().id, tr('c.mix.pan'), (v + 1) / 2, nv => [put({ pan: nv * 2 - 1 })]); say(tName(m().name) + ' · pan ' + panText(v)); }
    else { const v = clamp(shownVol() + n * 0.015 * f, 0, 1); autoWheel(volT(), 'vol' + m().id, tr('c.mix.volume'), v, nv => [put({ vol: nv })]); say(tName(m().name) + ' · ' + volText(v)); }
  };
  const stop = (e: Event) => e.stopPropagation();
  const label = () => stripLabel(m().name, props.idx);
  const icon = () => (!lay().foot || prefs().mixStrip === 'compact' ? undefined : props.icon);
  const rename = (e: MouseEvent) => openRename(e.clientX, e.clientY, m().name, v => A.setInsert(m().id, { name: v }, tr('c.mix.undoName')));
  // a send being dragged over this strip: would it be taken?
  const dropHere = () => { const d = routeDrag(); return d && d.over === m().id && d.from !== m().id ? (canSend(S.project, d.from, m().id) ? 'ok' : 'no') : null; };
  // the selected insert sends here (its targets are marked while its cables are lit)
  const sendsHere = () => props.full && props.sendsHere;
  const portDown = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault(); e.stopPropagation(); A.selectInsert(m().id);
    const from = m().id;
    const at = (ev: PointerEvent) => {
      const r = laneEl?.getBoundingClientRect(); if (!r) return null;
      const x = ev.clientX - r.left, y = clamp(ev.clientY - r.top, -24, LANE_H - 4);
      const over = S.project.inserts[Math.floor(x / stripW())]?.id ?? null;
      return { from, x, y, over: over === from ? null : over };
    };
    setRouteDrag(at(e)); say(tr('c.rt.dragHint'));
    track(ev => setRouteDrag(at(ev)), ev => {
      const d = at(ev); setRouteDrag(null);
      if (d?.over == null || ev.type !== 'pointerup') return;
      // onto the Master: the output into the master (a send cannot go there; FL's master route)
      if (d.over === 0) { const src = S.project.inserts.find(x => x.id === from); if (src && !toMaster(src)) setToMaster(from, true); else say(tr('c.rt.alreadyMaster', { a: tName(src?.name ?? '') || 'Insert ' + from })); }
      else sendTo(from, d.over);
    }, 'copy');
  };
  // Master needs the clip light, and short strips have no separate controls row.
  const fxByLight = () => m().id !== 0 && lay().knobs === 'full';
  const FxToggle = () => (
    <Show when={m().fx.length}>
      <button class={['fxn', { off: m().fx.every(f => f.bypass) }]} onPointerDown={stop} onDblClick={stop} onClick={() => A.toggleInsertFx(m().id)}
        title={tr('c.mix.fxCountTip', { n: m().fx.length }) + ' · ' + tr('c.mix.fxToggleTip')} aria-label={tr('c.mix.fxCountTip', { n: m().fx.length })}
        aria-pressed={m().fx.some(f => !f.bypass) ? 'true' : 'false'}>
        FX<span>{m().fx.length}</span>
      </button>
    </Show>
  );
  return (
    <div data-ins={m().id} style={{ '--c': skin(m().color) }} onPointerDown={select}
      class={['strip', { on: U.mixSel === m().id, multi: U.mixSel !== m().id && A.selectedInserts().includes(m().id), dimmed: !audible(), 'rt-ok': dropHere() === 'ok', 'rt-no': dropHere() === 'no', 'rt-to': sendsHere() }]}>
      {/* The header stays the same height with or without a warning or FX count. */}
      <div class="nmrow" title={tName(label().full) + ' — ' + tr(m().id === 0 ? 'c.mix.nameTipMaster' : 'c.mix.nameTip')} onDblClick={rename}
        onPointerDown={e => { if (e.button === 0 && !e.ctrlKey && !e.metaKey && !e.shiftKey && !e.altKey && m().id !== 0) startInsertDrag(e, m().id); }}>
        <Show when={label().num}><span class={['num', { only: !label().name && (props.full || !sources()) }]}>{label().num}</span></Show>
        {/* docked, an insert without its own name: what is routed to it, quiet, after the number */}
        <Show when={!props.full && !label().name && sources()}>
          <span class="nm src" title={sources()}>{sources()}</span>
        </Show>
        <Show when={label().name}>
          <span class="nm" style={{ color: audible() ? 'var(--fg-hi)' : 'var(--fg4)' }}>{tName(label().name)}</span>
        </Show>
        <Show when={maskedBy(m().id).length}>
          <button class="maskdot" onPointerDown={stop} onDblClick={stop}
            onClick={e => { const r = (e.currentTarget as HTMLElement).getBoundingClientRect(); openMaskMenu(r.left, r.bottom + 2, m().id); }}
            title={maskedBy(m().id).map(collisionText).join('\n') + ' — ' + tr('c.mask.dotTip')} aria-label={tr('c.mask.title')} />
        </Show>
        <Show when={!fxByLight()}><FxToggle /></Show>
      </div>
      <Show when={lay().fx}><StripFx m={m()} full={props.full} rows={props.fxRows} /></Show>
      <Show when={lay().eq !== 'none'}>
        <StripEqMini m={m()} wide={lay().eq === 'knobs'} w={stripPx() - 14} />
      </Show>
      {/* the light, pan and width. The shortest mixer leaves them out (faders and meters only). A short mixer: one row of small controls (light and pan; a wide
          strip has room for width too, the master shows its clip light instead of pan). With room:
          full knobs with their values, the light on a row of its own (beside them on a wide strip) */}
      <Show when={lay().knobs !== 'none'}>
      <div class={['sctl', 'k-' + lay().knobs]}>
        <div class="ledg">
          <AudibilityLight class="mixled" name={insName(m())} audible={audible()} muted={m().muted} solo={m().solo}
            onToggle={() => A.toggleInsertLed(m().id)} onSolo={m().id === 0 ? undefined : () => A.soloInsertLed(m().id)} />
          <Show when={fxByLight()}><FxToggle /></Show>
          {/* the master's clip LED: latched over 0 dBFS, where an export clips */}
          <Show when={m().id === 0}>
            <button class={['clipcap', { on: !!masterClip() }]} onPointerDown={stop}
              title={masterClipTip()}
              onClick={() => resetMasterClip()}>{masterClip() ? '+' + masterClip()!.overDb.toFixed(1) : 'CLIP'}</button>
          </Show>
        </div>
        <Show when={lay().knobs === 'full' || wide() || m().id !== 0}>
          <div class="kn">
            <div class={['pandial', { auto: isAutomated(panT()), 'loc-pulse': locateMatches(panT()) }]} onPointerDown={panDown} onWheel={wheel('pan')} onContextMenu={e => e.preventDefault()} title={tr('c.mix.panTip')}>
              <svg width="30" height="30" viewBox="0 0 30 30" style={{ position: 'absolute', inset: 0 }}>
                <circle cx="15" cy="15" r="11" fill="none" transform="rotate(135 15 15)" style={{ stroke: 'var(--knob-track)', 'stroke-width': '2.5px', 'stroke-linecap': 'round', 'stroke-dasharray': '51.84px 69.12px' }} />
                <circle cx="15" cy="15" r="11" fill="none" transform="rotate(135 15 15)" style={{ stroke: 'var(--pan)', 'stroke-width': '2.5px', 'stroke-linecap': 'round', 'stroke-dasharray': pan().dash, 'stroke-dashoffset': pan().off }} />
              </svg>
              <div class="pcap" />
              <div class="pptr" style={{ transform: `rotate(${pan().angle}deg)` }} />
            </div>
            <span class={['pantxt', { def: Math.abs(shownPan()) < 1e-4 }]}>{panText(shownPan())}</span>
          </div>
        </Show>
        <Show when={lay().knobs === 'full' || (wide() && m().id !== 0)}>
          <div class="kn">
            <div class={['pandial wdial', { auto: isAutomated(widT()), 'loc-pulse': locateMatches(widT()) }]} onPointerDown={widDown} onWheel={widWheel} onContextMenu={e => e.preventDefault()} title={tr('c.mix.widthTip')}>
              <svg width="30" height="30" viewBox="0 0 30 30" style={{ position: 'absolute', inset: 0 }}>
                <circle cx="15" cy="15" r="11" fill="none" transform="rotate(135 15 15)" style={{ stroke: 'var(--knob-track)', 'stroke-width': '2.5px', 'stroke-linecap': 'round', 'stroke-dasharray': '51.84px 69.12px' }} />
                <circle cx="15" cy="15" r="11" fill="none" transform="rotate(135 15 15)" style={{ stroke: 'var(--accent)', 'stroke-width': '2.5px', 'stroke-linecap': 'round', 'stroke-dasharray': widArc().dash, 'stroke-dashoffset': widArc().off }} />
              </svg>
              <div class="pcap" />
              <div class="pptr" style={{ transform: `rotate(${widArc().angle}deg)` }} />
            </div>
            <span class={['pantxt', { def: widText(wid()) === widText(1) }]}>{widText(wid())}</span>
          </div>
        </Show>
      </div>
      </Show>
      {/* the fader takes the room the rest leaves. Docked, the effect rows first get the room the
          longest chain needs (the fader keeps at least `FADER_H`), a taller mixer then lengthens
          the fader; maximized, the rows have a fixed room (five and "+ effect") */}
      <div class="fwrap" style={!props.full && lay().fx ? { flex: `1 0 ${FADER_H}px` } : { flex: '1 1 0' }}>
        {/* 0 dBFS on the meters themselves (the scale is −60…+6 dB): above it, the signal clips at the output */}
        {/* left and right in one frame; the level's dB scale beside them (numbers on the master and under the pointer) */}
        <div class="meters">
          <div class="mscale" aria-hidden="true">
            <For each={METER_MARKS}>{db => <span class={{ u: db === 0 }} style={{ top: `${(METER_TOP - db) / METER_SPAN * 100}%` }}>{db === 0 ? '0' : String(-db)}</span>}</For>
          </div>
          <div class="meter"><div class="rms" ref={rl} /><div class="peakcap" ref={fl} /><div class="m0" /></div>
          <div class="meter"><div class="rms" ref={rr} /><div class="peakcap" ref={fr} /><div class="m0" /></div>
        </div>
        <div class={['fader', { auto: isAutomated(volT()), 'loc-pulse': locateMatches(volT()) }]} onPointerDown={faderDown} onWheel={wheel('vol')} onContextMenu={e => e.preventDefault()} title={tr('c.mix.faderTip') + ' · ' + volText(shownVol())}>
          <div class="fslot" />
          {/* the fader's travel: a tick per mark (0 dB the long one); the numbers are the meters' */}
          <For each={FADER_MARKS}>{([db, t]) => (
            <div class={['tick', { u: db === 0 }]} style={{ top: `calc(${1 - t} * (100% - 14px) + 7px)` }} />
          )}</For>
          <div class="cap" style={{ top: `calc(${1 - shownVol()} * (100% - 14px))` }}><div /></div>
        </div>
      </div>
      <Show when={lay().foot}>
        <div class="strip-readout">
          <span class={['db', { unity: Math.abs(shownVol() - VOL_UNITY) < 1e-4 }]}>{volText(shownVol())}</span>
          <Show when={icon()}>
            {symbol => <span class="micon" data-icon={symbol().id} aria-hidden="true"><InstIcon id={symbol().id} name={symbol().name} size={wide() ? 18 : 16} /></span>}
          </Show>
        </div>
      </Show>
      <Show when={props.full}><span class="route" title={route()}>{route()}</span></Show>
      {/* routing (the cables below the strips): drag the dot onto another strip = a send, onto the
          Master = its output back into the master. Always maximized; docked while the cable lane
          shows (#437): the lane's hint and drags assume the dot is there. The output into the
          master is the selected insert's cable to the Master (FL), not a button per strip */}
      <Show when={props.full || props.routed}>
        <div class="rtport">
          <Show when={m().id !== 0}>
            {/* heard nowhere (no master, no send, no sidechain it drives): the dot warns, as FL's unrouted insert */}
            <span class={['rtdot', { silent: !toMaster(m()) && !sendsOf(m()).length && !drivesKey(m().id) }]}
              title={!toMaster(m()) && !sendsOf(m()).length && !drivesKey(m().id) ? tr('c.rt.unroutedTip') : tr('c.rt.portTip')} onPointerDown={portDown} />
          </Show>
        </div>
      </Show>
    </div>
  );
}

/** Where a dragged effect lands: another insert, or a chain of an open effect rack. */
interface FxDrop { m: Insert; into?: A.IntoChain }
/** The drop place under a point (not the list effect `held` is in), marked for the drop. */
let fxTarget: HTMLElement | null = null;
function fxDropAt(x: number, y: number, from: Id, held?: Id): FxDrop | null {
  const under = elementAt(x, y) as HTMLElement | null, inRack = held == null ? undefined : rackHolding(S.project.inserts, held);
  const chain = under?.closest<HTMLElement>('[data-fxchain]') ?? null;
  let el: HTMLElement | null = null, drop: FxDrop | null = null;
  if (chain) {
    const rack = findFx(Number(chain.dataset.fxrack)), id = Number(chain.dataset.fxchain);
    if (rack && inRack?.chain.id !== id && (held == null || findFx(held)?.f.type !== 'stinRack')) { el = chain; drop = { m: rack.m, into: { rack: rack.f.id, chain: id } }; }
  } else {
    // an effect in a rack can also go back to its own insert: its strip, or the list of its effects
    const strip = under?.closest<HTMLElement>('.strip[data-ins], .fxchain[data-ins]') ?? null;
    const m = strip ? S.project.inserts.find(i => i.id === Number(strip.dataset.ins)) : undefined;
    if (m && (m.id !== from || inRack)) { el = strip; drop = { m }; }
  }
  if (fxTarget !== el) { if (fxTarget) delete fxTarget.dataset.fxDrop; fxTarget = el; if (el) el.dataset.fxDrop = '1'; }
  return drop;
}
const fxDropEnd = () => { if (fxTarget) delete fxTarget.dataset.fxDrop; fxTarget = null; setU('ghost', null); };
/** The ghost label of an effect drag over a drop place ("Move to Insert 3", Ctrl: "Copy to …"). */
const fxGhost = (x: number, y: number, d: FxDrop | null, copy: boolean, color: string) =>
  setU('ghost', d ? { x: x + 12, y: y + 8, name: tr(copy ? 'c.mix.dropCopy' : 'c.mix.dropMove', { name: d.into ? tr('b.rack.theRack') : insName(d.m) }), color } : null);

async function dropFx(ids: Id[], d: FxDrop, copy: boolean) {
  if (!await A.moveFxTo(ids, d.m.id, copy, d.into) || d.into) return;
  const header = query<HTMLElement>(`.strip[data-ins="${d.m.id}"] .nmrow`);
  if (header) editMark(header, 2, header.clientHeight - 2, Math.max(1, header.clientWidth - 4), 2);
}

/** The menu of an effect row: what puts it in a rack, or takes it out. */
function fxSlotMenu(x: number, y: number, f: Fx, m: Insert) {
  const held = rackHolding(S.project.inserts, f.id), racks = m.fx.filter(r => r.rack && r.id !== held?.rack.id);
  const items: MenuItem[] = [{ t: 'title', label: A.fxName(f) }, { t: 'item', label: tr('c.mix.fxOpen'), act: () => A.openPlug(f.id) }];
  if (f.rack) items.push({ t: 'item', label: tr('b.rack.ungroup'), title: tr('b.rack.ungroupTip'), act: () => ungroupFx(f.id) });
  else if (held) items.push({ t: 'item', label: tr('b.rack.moveOut'), act: () => void A.moveFxTo([f.id], m.id, false) });
  else items.push({ t: 'item', label: tr('b.rack.group'), title: tr('b.rack.groupTip'), act: () => { const id = groupFx(m, [f.id]); if (id != null) A.openPlug(id); } });
  if (!f.rack) for (const r of racks) for (const [i, c] of r.rack!.chains.entries())
    items.push({ t: 'item', label: tr('b.rack.moveInto', { name: chainName(c, i) }), act: () => void A.moveFxTo([f.id], m.id, false, { rack: r.id, chain: c.id }) });
  items.push({ t: 'sep' }, { t: 'item', label: tr('c.mix.removeFx'), act: () => A.removeFx(f.id) });
  openMenu(x, y, items, 160);
}

export function FxSlot(props: { f: Fx; n: number; insId: Id }) {
  const f = () => props.f;
  const info = () => presetInfo(S.catalog, f(), S.project.bpm);
  const mixT = () => ({ kind: 'mix' as const, fxId: f().id });
  const mixV = () => autoDisplay(mixT()) ?? f().mix ?? 1;
  let mg: Tweak | null = null;
  const mixOp = (v: number): Op[] => [A.fxOp({ ...JSON.parse(JSON.stringify(f())), mix: Math.round(clamp(v, 0, 1) * 1000) / 1000 }, props.insId)];
  const down = (e: PointerEvent) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest('button,.miniknob')) return;
    e.preventDefault();
    const slot = e.currentTarget as HTMLElement, list = slot.parentElement!;
    const next = slot.nextElementSibling as HTMLElement | null;
    const rowH = next ? next.offsetTop - slot.offsetTop || 34 : 34;
    const animate = motionOK();
    const heldRow = () => list.querySelector<HTMLElement>(`[data-motion-fx="${fxId}"]`);
    // its insert's effects, or its chain's in a rack
    const mine = () => { const m = S.project.inserts.find(q => q.id === props.insId); return m && fxListOf(m, fxId); };
    const sy = e.clientY, fxId = f().id, i0 = mine()?.findIndex(x => x.id === fxId) ?? 0;
    let g: Gesture | null = null;
    setU('fxSel', fxId);
    const sx = e.clientX, color = FXMETA[f().type].color;
    let moved = false, onto: FxDrop | null = null, copy = false;
    track(ev => {
      const dy = ev.clientY - sy;
      if (!moved) { if (Math.hypot(ev.clientX - sx, dy) < 4) return; moved = true; setU('fxDrag', fxId); dragCursor('grabbing'); }
      // over another insert's strip: the effect goes there on release; anywhere else it reorders its own chain
      copy = ev.ctrlKey || ev.metaKey;
      onto = fxDropAt(ev.clientX, ev.clientY, props.insId, fxId);
      fxGhost(ev.clientX, ev.clientY, onto, copy, color);
      const held = animate ? heldRow() : null;
      if (onto) { held?.style.removeProperty('translate'); return; }
      const rows = mine(); if (!rows) return;
      const cur = rows.findIndex(x => x.id === fxId), to = clamp(i0 + Math.round(dy / rowH), 0, rows.length - 1);
      if (cur >= 0 && to !== cur) {
        const offsets = new Map<string, number>();
        if (animate) for (const row of list.querySelectorAll<HTMLElement>('[data-motion-fx]')) {
          offsets.set(row.dataset.motionFx!, row.getBoundingClientRect().top);
        }
        g ??= new Gesture(tr('c.mix.fxOrder')); g.update([{ op: 'moveFx', fxId, to }]);
        if (offsets.size) queueMicrotask(() => {
          for (const row of list.querySelectorAll<HTMLElement>('[data-motion-fx]')) {
            const start = offsets.get(row.dataset.motionFx!);
            if (start == null || row.dataset.motionFx === String(fxId)) continue;
            for (const animation of row.getAnimations()) if (animation.id === 'fx-order') animation.cancel();
            const dy = start - row.getBoundingClientRect().top;
            if (dy) row.animate([{ translate: '0 ' + dy + 'px' }, { translate: '0 0' }], { id: 'fx-order', duration: 100, easing: 'ease-out' });
          }
        });
      }
      if (animate) {
        const node = heldRow();
        if (node) node.style.translate = '0 ' + (dy - (to - i0) * rowH) + 'px';
      }
    }, ev => {
      heldRow()?.style.removeProperty('translate');
      fxDropEnd();
      if (!moved) return A.openPlug(fxId);
      dragCursor(null); setU('fxDrag', null);
      if (g) { g.end(); if (!onto) say(tr('c.mix.fxOrderDone')); }
      if (onto && ev.type === 'pointerup') void dropFx([fxId], onto, copy);
    });
  };
  return (
    <div data-motion-fx={f().id} class={['slot', { on: U.fxSel === f().id, drag: U.fxDrag === f().id }]} onPointerDown={down} title={tr('c.mix.slotTip')}
      onContextMenu={e => { e.preventDefault(); e.stopPropagation(); const m = S.project.inserts.find(q => q.id === props.insId); if (m) fxSlotMenu(e.clientX, e.clientY, f(), m); }}>
      {/* the row drags by its grip (and anywhere else on it): the order is the signal path */}
      <span class="grip" aria-hidden="true"><svg width="8" height="14" viewBox="0 0 8 14"><g fill="currentColor"><circle cx="2" cy="2" r="1.2" /><circle cx="6" cy="2" r="1.2" /><circle cx="2" cy="7" r="1.2" /><circle cx="6" cy="7" r="1.2" /><circle cx="2" cy="12" r="1.2" /><circle cx="6" cy="12" r="1.2" /></g></svg></span>
      <DeviceIcon d={fxDevice(f())} size={22} dim={f().bypass} />
      <div style={{ flex: 1, 'min-width': 0, display: 'flex', 'flex-direction': 'column', gap: '1px' }}>
        <span class="ell" style={{ font: '500 12px var(--sans)', color: f().bypass ? 'var(--fg4)' : 'var(--fg-hi)' }}>{A.fxName(f())}</span>
        <Show when={S.fxErrors[f().id]} fallback={
          <span class="ell mono" style={{ 'font-size': '12px', color: 'var(--fg4)' }}>{f().type === 'plugin' ? (f().plugin?.vendor || PLUGIN_FORMAT_LABEL[f().plugin?.format ?? 'vst3'] || 'Plugin') : f().rack ? tr('b.rack.chainsN', { n: f().rack!.chains.length }) : tName(info().name) + (info().mod ? ' *' : '')}</span>
        }>
          {e => <span class="ell mono" style={{ 'font-size': '12px', color: 'var(--red)' }} title={loadErrorText(e())}>{tr(stoppedReason(e()) ? 'c.mix.pluginStopped' : unsafeReason(e()) ? 'c.mix.pluginUnsafe' : 'c.mix.pluginNotLoaded')}</span>}
        </Show>
      </div>
      <Show when={f().type !== 'plugin'}>
        <div class="slotmix" title={'Mix ' + Math.round(mixV() * 100) + '%'}>
          <MiniKnob key={'smix' + f().id} title={tr('c.mix.slotMixTip', { v: Math.round(mixV() * 100) })} t={mixV} automated={() => isAutomated(mixT())} overridden={() => isOverridden(mixT())} locate={() => locateMatches(mixT())}
            onStart={() => { mg = autoTweak(mixT(), 'Mix', mixOp); }} onChange={t => { mg?.move(t); say(A.fxName(f()) + ' · Mix ' + Math.round(t * 100) + '%'); }}
            onEnd={() => { mg?.end(); mg = null; }} onReset={() => commit(mixOp(1), 'Mix')} onWheel={t => autoWheel(mixT(), 'smix' + f().id, 'Mix', t, mixOp)}
            onMenu={(x, y) => paramMenu(x, y, mixT(), () => commit(mixOp(1), 'Mix'), FXMETA[f().type].color)} />
          <span class="mono">{Math.round(mixV() * 100)}</span>
        </div>
      </Show>
      <button class="ledbtn" title={f().bypass ? tr('c.fx.bypassOn') : tr('c.fx.bypassOff')} onPointerDown={e => { e.stopPropagation(); A.toggleBypass(f().id); }}>
        <span class="led" style={{ background: f().bypass ? 'var(--line2)' : 'var(--accent)' }} />
      </button>
      <button class="ledbtn xdel" title={tr('c.mix.removeFx') + '\n' + tr('u.removeFx')} onPointerDown={e => e.stopPropagation()} onClick={() => A.removeFx(f().id)}>×</button>
    </div>
  );
}

/** A strip's pitch (its width and the 2 px between strips) per strip size; how many strips past each edge stay built. */
const STRIP_PX: Record<MixStrip, number> = { compact: 64, normal: 86, wide: 124 };
export const stripPx = () => STRIP_PX[prefs().mixStrip];
const STRIP_MARGIN = 4;

/** What of the strip EQ a strip shows: nothing, its line, or its line and knobs. */
type EqRoom = 'none' | 'line' | 'knobs';
/**
 * What a strip shows in the height it has. `knobs`: nothing (the shortest mixer is faders and
 * meters only), the light with pan (and width) as one row of small controls, or full knobs with
 * their values. `foot`: the fader's dB readout. `scale`: the
 * numbers on the fader's dB scale. `eq`: the strip EQ. `fx`: the effect rows.
 */
export interface StripLayout { knobs: 'none' | 'mini' | 'full'; foot: boolean; scale: boolean; eq: EqRoom; fx: boolean }
/** What the user keeps on the strips (the Mixer's menu, `prefs`): each one left out gives its room to the faders and meters. */
export interface StripShow { fx: boolean; eq: boolean; vals: boolean; foot: boolean; routing: boolean }
const SHOW_ALL: StripShow = { fx: true, eq: true, vals: true, foot: true, routing: true };
const stripShow = (): StripShow => { const p = prefs(); return { fx: p.mixFxRows, eq: p.mixStripEq, vals: p.mixKnobVals, foot: p.mixDbFoot, routing: p.mixRouting }; };
/** Heights (px) the layout counts with; they match styles.css (`.strip`, `.sctl`, `.seq`). `knobsBare`: full knobs without their values; `route` / `port`: the Mix view's foot (what plays into the insert; the send dot and "M"). */
const LAY = { gap: 8, head: 18, pad: 8, mini: 24, foot: 12, knobs: 42, knobsBare: 30, led: 19, eqLine: 24, eqKnobs: 32, route: 20, port: 26 };
/**
 * The strip's layout for a strip row `h` px tall (0 = not measured yet: everything). One list in
 * the order a mix needs it: the fader always; then, each only while the fader keeps a good
 * length after it, the light with pan, the dB readout, full pan and width knobs, the EQ's line,
 * the effect rows, and the EQ's knobs (Wide). A short mixer is thus a simpler one, never a
 * squeezed one. `full`: the Mix view (its effect rows have a fixed room, its strips a routing foot).
 * `routed` (docked with the cable lane, #437): the strips also carry the send port row.
 */
export function stripLayout(size: MixStrip, h: number, full = false, show: StripShow = SHOW_ALL, routed = false): StripLayout {
  const want: EqRoom = !show.eq || size === 'compact' ? 'none' : size === 'wide' ? 'knobs' : 'line';
  if (!h) return { knobs: 'full', foot: show.foot, scale: true, eq: want, fx: show.fx };
  const L = LAY;
  // the fader's length with the least a strip shows: its name (the Mix view's strips carry the
  // route row and, while routing shows, the send port; docked with the cable lane (#437), just the port)
  let f = h - L.head - L.gap - L.pad - (full ? L.route + L.port : routed && show.routing ? L.port : 0);
  /** Show a section that costs the fader `cost` px, if the fader still has `keep` px after it. */
  const take = (cost: number, keep: number) => (f - cost >= keep ? (f -= cost, true) : false);
  const mini = take(L.mini + L.gap, 96);
  const foot = show.foot && mini && take(L.foot + L.gap, 88);
  // full knobs replace the small row; a wide strip keeps the light beside them, the others give it a row of its own
  const kh = show.vals ? L.knobs : L.knobsBare;
  const knobs = mini && (foot || !show.foot) && take(size === 'wide' ? kh - L.mini : kh + L.gap + L.led - L.mini, 104);
  const line = want !== 'none' && knobs && take(L.eqLine + L.gap, 96);
  const fx = show.fx && knobs && (full ? take((FX_ROWS_FULL + 1) * FX_ROW + L.gap, 120) : take(3 * FX_ROW + L.gap, FADER_H));
  const eqKnobs = want === 'knobs' && line && fx && take(L.eqKnobs + 3, full ? 120 : FADER_H);
  return { knobs: knobs ? 'full' : mini ? 'mini' : 'none', foot, scale: f >= 112, eq: eqKnobs ? 'knobs' : line ? 'line' : 'none', fx };
}

/** The strip sizes (FL's mixer layouts): the Mixer's title-bar menu. Compact leaves the EQ out. */
export function stripSizeItems(): MenuItem[] {
  const name: Record<MixStrip, string> = { compact: tr('c.mix.stripCompact'), normal: tr('c.mix.stripNormal'), wide: tr('c.mix.stripWide') };
  return [{ t: 'sec', label: tr('c.mix.stripW') }, ...MIX_STRIPS.map(k => ({ t: 'item' as const, label: name[k], checked: prefs().mixStrip === k, act: () => setPref('mixStrip', k) })), ...stripShowItems()];
}
/** What the strips show (the Mixer's title-bar menu and a strip's): each is a switch, kept on this computer. */
export function stripShowItems(): MenuItem[] {
  const sw = (k: 'mixFxRows' | 'mixStripEq' | 'mixKnobVals' | 'mixDbFoot' | 'mixRouting', label: string, title: string, disabled = false): MenuItem =>
    ({ t: 'item', label, title, checked: prefs()[k], disabled, act: () => setPref(k, !prefs()[k]) });
  const compact = prefs().mixStrip === 'compact';
  return [
    { t: 'sec', label: tr('c.mix.show') },
    sw('mixFxRows', tr('c.mix.showFx'), tr('c.mix.showFxTip')),
    sw('mixStripEq', tr('c.mix.showEq'), tr(compact ? 'c.mix.showEqCompact' : 'c.mix.showEqTip'), compact),
    sw('mixKnobVals', tr('c.mix.showVals'), tr('c.mix.showValsTip')),
    sw('mixDbFoot', tr('c.mix.showDb'), tr('c.mix.showDbTip')),
    sw('mixRouting', tr('c.mix.showRouting'), tr('c.mix.showRoutingTip')),
  ];
}
setPaneMenuExtra('mix', () => [...stripSizeItems(), { t: 'sep' }]);
/** Where each strip row was scrolled (the docked row is built again after the Mix view, and the other way round). */
const stripScroll = { dock: 0, full: 0 };

/**
 * The mouse wheel over the strip row scrolls it sideways (FL's mixer): the row only scrolls
 * horizontally, so a plain wheel did nothing. Faders and knobs take the wheel themselves (they
 * stop it), and a list inside a strip that can scroll vertically keeps its own wheel.
 */
export function wheelStrips(row: HTMLElement, e: WheelEvent) {
  if (e.defaultPrevented || e.ctrlKey || row.scrollWidth <= row.clientWidth) return;
  const d = Math.abs(e.deltaY) >= Math.abs(e.deltaX) ? e.deltaY : 0; // a sideways wheel/trackpad already scrolls
  if (!d) return;
  for (let n = e.target as HTMLElement | null; n && n !== row; n = n.parentElement) {
    const oy = getComputedStyle(n).overflowY;
    if ((oy === 'auto' || oy === 'scroll') && n.scrollHeight > n.clientHeight) return;
  }
  e.preventDefault();
  row.scrollLeft += e.deltaMode === 1 ? d * stripPx() / 3 : e.deltaMode === 2 ? d * row.clientWidth : d;
}

/**
 * The strip row. Only strips in (or near) the visible part are built; the others are empty
 * placeholders of the same size. Out of view they look the same, and the browser no longer
 * lays every strip of a 60-insert mixer into the compositor on each frame of playback.
 * One strip row is mounted at a time (docked or Mix view): it runs the meters of its strips.
 */
function Strips(props: { full: boolean }) {
  let el!: HTMLDivElement;
  const key = props.full ? 'full' : 'dock';
  const [view, setView] = createSignal({ x: stripScroll[key], w: window.innerWidth, h: props.full ? Math.max(400, window.innerHeight - 90) : 0 });
  const updateView = (x: number, w: number, h: number) => {
    stripScroll[key] = x;
    const prev = view();
    if (x !== prev.x || w !== prev.w || h !== prev.h) setView({ x, w, h });
  };
  const sync = () => updateView(el.scrollLeft, el.clientWidth, el.clientHeight);
  // the cable lane: always in the maximized Mixer (it is where routing is done); docked and
  // floating while the Show menu's "Cables in docked Mixer" is on — the title bar's Cables chip
  // and Settings flip it too (#437). Docked it asks for room first: below the breakpoint it would
  // cost the strips their knob row, so it waits for a taller Mixer
  const routed = () => props.full || (prefs().mixRouting && (!view().h || view().h >= LANE_DOCK_FROM));
  // the strip row's own height (the Mix view's routing lane is under it; docked, its compact lane)
  const lay = createMemo(() => stripLayout(prefs().mixStrip, view().h && Math.max(1, view().h - (routed() ? (props.full ? LANE_H : LANE_DOCK) : 0)), props.full, stripShow(), routed()), { equals: (a, b) => JSON.stringify(a) === JSON.stringify(b) });
  onMount(() => {
    if (stripScroll[key]) el.scrollLeft = stripScroll[key];
    if (!props.full) sync();
    const onScroll = () => updateView(el.scrollLeft, view().w, view().h);
    el.addEventListener('scroll', onScroll, { passive: true });
    const wheel = (e: WheelEvent) => wheelStrips(el, e);
    el.addEventListener('wheel', wheel, { passive: false });
    const ro = new ResizeObserver(entries => {
      const r = entries[0]?.contentRect;
      if (r) updateView(el.scrollLeft, Math.round(r.width), Math.round(r.height));
      else sync();
    });
    ro.observe(el);
    const stop = addFrameTask(meterTask);
    onCleanup(() => { el.removeEventListener('scroll', onScroll); el.removeEventListener('wheel', wheel); ro.disconnect(); stop(); });
  });
  // docked, every strip's effect area is as tall as the longest chain needs (and "+ effect"), up to ten rows
  const fxRows = createMemo(() => Math.min(10, Math.max(3, ...S.project.inserts.map(m => m.fx.length + 1))));
  // what plays into each insert: built in one plain pass instead of scanning every clip per strip
  const sourcesByInsert = createMemo((): Map<Id, string> => {
    arrVersion();
    const p = rawOf(S.project);
    const names = new Map<Id, Set<string>>();
    const add = (id: Id | null | undefined, name: string) => {
      if (id == null || id === 0) return;
      let s = names.get(id);
      if (!s) names.set(id, s = new Set());
      s.add(name);
    };
    for (const t of p.tracks) add(t.insert, t.name);
    for (const c of p.channels ?? []) add(c.insert, c.name);
    const srcById = new Map<Id, string>();
    for (const s of p.sources) srcById.set(s.id, s.name);
    const compById = new Map<Id, string>();
    for (const cp of p.comps ?? []) compById.set(cp.id, cp.name);
    for (const c of p.clips) {
      if (c.insert == null || c.insert === 0) continue;
      if (c.kind === 'audio') { const n = srcById.get(c.ref); if (n) add(c.insert, n); }
      else if (c.kind === 'comp') { const n = compById.get(c.ref); if (n) add(c.insert, n); }
    }
    const out = new Map<Id, string>();
    for (const [id, set] of names) out.set(id, [...set].join(', '));
    return out;
  });
  // icons per insert: computed once over plain data instead of scanning tracks & channels per strip
  const iconsByInsert = createMemo((): Map<Id, { id: string; name?: string }> => {
    projVersion();
    const p = rawOf(S.project);
    const trackFor = new Map<Id, typeof p.tracks[number]>();
    for (const t of p.tracks) if (t.insert != null && !trackFor.has(t.insert)) trackFor.set(t.insert, t);
    const chanFor = new Map<Id, NonNullable<typeof p.channels>[number]>();
    for (const c of p.channels ?? []) if (c.insert != null && !chanFor.has(c.insert)) chanFor.set(c.insert, c);
    const out = new Map<Id, { id: string; name?: string }>();
    for (const insert of p.inserts) {
      if (insert.id === 0) { out.set(0, { id: 'bus' }); continue; }
      const track = trackFor.get(insert.id);
      if (track?.icon) { out.set(insert.id, { id: track.icon }); continue; }
      const named = guessIcon(insert.name);
      if (named) { out.set(insert.id, { id: named, name: insert.name }); continue; }
      const routed = track && trackIcon(track);
      if (routed) { out.set(insert.id, { id: routed, name: track.name }); continue; }
      const channel = chanFor.get(insert.id);
      if (channel) out.set(insert.id, { id: channelIcon(channel), name: channel.name });
    }
    return out;
  });
  // targets the selected insert sends to: one lookup instead of scanning all inserts per strip
  const selSendTargets = createMemo((): Set<Id> => {
    const out = new Set<Id>();
    if (!props.full) return out;
    const sel = S.project.inserts.find(x => x.id === U.mixSel);
    if (sel?.sends) for (const s of sel.sends) out.add(s.to);
    return out;
  });
  // an insert asked for elsewhere (double-click on a window's header, a track's number): scroll its strip into view
  // (a request already shown is not repeated when the row mounts again: it keeps its own scroll)
  let seen = revealed()?.n;
  effect(() => {
    const r = revealed(); if (!r || r.n === seen) return;
    seen = r.n;
    const i = S.project.inserts.findIndex(m => m.id === r.id); if (i < 0) return;
    // docked, the pinned Master covers the row's first strip width: an insert under it is hidden
    const sw = stripPx(), pin = !props.full && i > 0 ? sw : 0;
    const left = i * sw, w = el.clientWidth;
    if (left < el.scrollLeft + pin || left + sw > el.scrollLeft + w) el.scrollTo({ left: Math.max(0, left - pin - (w - pin - sw) / 2), behavior: 'smooth' });
  });
  // the Master (first) strip is always built: the docked row keeps it pinned at the left while the rest scrolls
  const near = (i: number) => { if (i === 0 || S.project.inserts[i]?.id === draggedIns()) return true; const v = view(), sw = stripPx(), m = STRIP_MARGIN * sw; return (i + 1) * sw > v.x - m && i * sw < v.x + v.w + m; };
  return (
    <div ref={el} class={['strips', 'sw-' + prefs().mixStrip, { routed: props.full || routed(), noscale: !lay().scale, bare: lay().knobs === 'none', novals: !prefs().mixKnobVals }]} style={{ '--strip-w': stripPx() + 'px' }}>
      <div class="striprow">
        <For each={S.project.inserts}>{(m, i) => <Show when={near(i())} fallback={<div class="strip" />}><Strip m={m} idx={i()} full={props.full} routed={routed()} lay={lay()} fxRows={fxRows()} sources={sourcesByInsert().get(m.id) ?? ''} icon={iconsByInsert().get(m.id)} sendsHere={selSendTargets().has(m.id)} /></Show>}</For>
        <button class="addIns" onClick={A.addInsert} title={tr('c.mix.addInsert')}>+</button>
      </div>
      <Show when={routed()}><RouteLane compact={!props.full} scrollX={view().x} /></Show>
    </div>
  );
}

// ---- routing cables (the maximized mixer, and docked while the Cables chip is on #437): one per send, from the source strip to the target's

/** Height (px) of the cable lane under the strips. */
const LANE_H = 86;
/** Height (px) of the docked cable lane: the same curves with room for their depth steps (a busy
 *  routing must not draw its cables on top of each other), shallower so the strips keep their room. */
const LANE_DOCK = 64;
/** Docked, the lane shows from this strips' height up: below it, it would cost the strips their
 *  knob row, so it waits for a taller Mixer (a docked Mixer of 305 px carries the lane and keeps
 *  the rungs it had without cables). */
const LANE_DOCK_FROM = 305;
/** A send being dragged from a strip's dot: lane coordinates, and the strip under the pointer. */
const [routeDrag, setRouteDrag] = createSignal<{ from: Id; x: number; y: number; over: Id | null } | null>(null);
/** Width (px) of one strip in the maximized mixer, as laid out (measured by the lane). */
const [stripW, setStripW] = createSignal(112);
let laneEl: HTMLDivElement | undefined;

/** The cable lane under the strips. `compact`: docked / floating (shallower curves; a send's level chip only on the selected insert's cables). */
function RouteLane(props: { compact?: boolean; scrollX?: number }) {
  const laneH = () => props.compact ? LANE_DOCK : LANE_H;
  let el!: HTMLDivElement;
  onMount(() => {
    laneEl = el;
    const measure = () => { const s = el.parentElement?.querySelector<HTMLElement>('.striprow > .strip'); if (s?.offsetWidth) setStripW(s.offsetWidth); };
    measure();
    const ro = new ResizeObserver(measure); ro.observe(el.parentElement!);
    onCleanup(() => { ro.disconnect(); if (laneEl === el) laneEl = undefined; });
  });
  const index = createMemo(() => new Map(S.project.inserts.map((m, i) => [m.id, i])));
  // keyed "from:to:k" strings: a level change keeps the cable's elements (a drag on its label goes on)
  const cables = createMemo(() => S.project.inserts.flatMap(m => sendsOf(m).filter(s => index().has(s.to)).map((s, k) => `${m.id}:${s.to}:${k}`)));
  // sidechains (a Compressor on "to" listening to "from"): dashed, they carry no sound into the mix
  const scCables = createMemo(() => S.project.inserts.flatMap(t => sidechainSources(t).filter(k => index().has(k.id)).map(k => `${k.id}:${t.id}`)));
  const cx = (i: number) => i * stripW() + stripW() / 2;
  // the selected insert's output into the master (FL shows only the selected one's, so a big
  // project's lane stays readable): docked, the Master is pinned at the left of the scrolled row
  const masterCable = createMemo(() => {
    const m = S.project.inserts.find(x => x.id === U.mixSel);
    const mi = index().get(0);
    if (!m || m.id === 0 || !toMaster(m) || mi == null) return null;
    const x2 = props.compact && mi === 0 ? Math.max(cx(0), (props.scrollX ?? 0) + stripW() / 2) : cx(mi);
    // drawn as a send is, one depth step below the strip's sends and sidechain (no shared curve)
    const sc = S.project.inserts.some(t => t.id !== m.id && sidechainSources(t).some(k => k.id === m.id)) ? 1 : 0;
    return { id: m.id, color: m.color, ...geo(index().get(m.id) ?? 0, mi, sendsOf(m).length + sc, x2) };
  });
  const masterMenu = (e: MouseEvent, id: Id) => {
    e.preventDefault(); e.stopPropagation();
    const m = S.project.inserts.find(x => x.id === id); if (!m) return;
    const sends = sendsOf(m).length > 0;
    openMenu(e.clientX, e.clientY, [
      { t: 'title', label: nameOf(id) + ' → Master' },
      { t: 'sep' },
      { t: 'item', label: tr('c.rt.masterCut'), danger: true, title: sends ? tr('c.rt.toMasterTip') : tr('c.rt.masterCutNo'), act: () => setToMaster(id, false) },
    ], 220);
  };
  // a cable dips lower the farther it goes, and one more step per send of the same strip (no stacking).
  // Compact: the dip is bounded by the room LEFT AFTER the depth step, so the step survives even
  // where the distance term would clamp — two cables of one strip never land on one curve (a busy
  // docked lane must stay readable, #444 review, then the user's "cables on top of each other")
  function geo(a: number, b: number, k: number, bx?: number) {
    const x1 = cx(a), x2 = bx ?? cx(b), dip = Math.min(44, Math.abs(x2 - x1) * 0.12);
    const depth = props.compact
      ? Math.min(laneH() - 6, 16 + k * 9 + Math.min(26, dip))
      : Math.min(laneH() - 14, 16 + dip + k * 9);
    return { d: `M${x1} 0 C${x1} ${depth} ${x2} ${depth} ${x2} 0`, mx: (x1 + x2) / 2, my: depth * 0.75, depth };
  }
  const labelDown = (e: PointerEvent, from: Id, to: Id) => {
    e.stopPropagation(); A.selectInsert(from);
    if (e.button === 2) { e.preventDefault(); return cableMenu(e.clientX, e.clientY, from, to); }
    if (e.button !== 0) return;
    e.preventDefault();
    if (e.altKey || knobDblPress('rt' + from + ':' + to)) { const op = sendGainOp(from, to, 1); if (op) commit([op], tr('c.rt.undoLevel')); return say(levelText(from, to, 1)); }
    const g = new Gesture(tr('c.rt.undoLevel'));
    let v = sendsOf(S.project.inserts.find(m => m.id === from)!).find(s => s.to === to)?.gain ?? 1, raw = v;
    // 100 % holds for a few px, so the drag can stop on it
    knobDrag(e, e.currentTarget as Element, dy => {
      raw = clamp(raw + dy / 100, 0, 2); v = Math.abs(raw - 1) < 0.03 ? 1 : raw;
      const op = sendGainOp(from, to, v); if (op) g.update([op]);
      say(levelText(from, to, v));
    }, () => g.end(), 'rt' + from + ':' + to);
  };
  const labelWheel = (e: WheelEvent, from: Id, to: Id, gain: number) => {
    const dy = e.deltaY || e.deltaX; if (!dy) return;
    e.preventDefault(); e.stopPropagation();
    const v = clamp(Math.round((gain + (dy < 0 ? 1 : -1) * 0.05 * (e.shiftKey ? 0.2 : 1)) * 100) / 100, 0, 2);
    const op = sendGainOp(from, to, v); if (op) wheelEdit('rt' + from + ':' + to, tr('c.rt.undoLevel'), [op]);
    say(levelText(from, to, v));
  };
  const lit = (from: Id, to: Id) => U.mixSel === from || U.mixSel === to;
  return (
    <div ref={el} class={['routelane', { compact: props.compact }]} style={{ height: laneH() + 'px', width: (S.project.inserts.length * stripW()) + 'px' }}>
      <svg width={S.project.inserts.length * stripW()} height={laneH()}>
        {/* a faint trace per strip, under its centre (the lane as the strips' circuit board) */}
        <For each={S.project.inserts}>{(_, i) => (
          <g class="trace">
            <line x1={cx(i()) + 0.5} y1={0} x2={cx(i()) + 0.5} y2={laneH() - 3} />
            <circle cx={cx(i()) + 0.5} cy={laneH() - 3} r="1.6" />
          </g>
        )}</For>
        <Show when={masterCable()}>{mc => (
          // the same cable as a send's (lit: it belongs to the selected insert); its chip names the
          // Master — the route has no level of its own — and a click or right-click offers Disconnect
          <g class="cable master">
            <path d={mc().d} fill="none" stroke={skin(mc().color)} stroke-width={2.5} stroke-linecap="round" pathLength="1" onContextMenu={e => masterMenu(e, mc().id)}>
              <title>{tr('c.rt.masterTip', { a: nameOf(mc().id) })}</title>
            </path>
            <g class="clabel mlabel" onPointerDown={e => { e.stopPropagation(); if (e.button === 0 || e.button === 2) masterMenu(e, mc().id); }} onContextMenu={e => e.preventDefault()}>
              <title>{tr('c.rt.masterTip', { a: nameOf(mc().id) })}</title>
              <rect x={mc().mx - 23} y={mc().my - 8} width="46" height="16" rx="3" stroke={skin(mc().color)} />
              <text x={mc().mx} y={mc().my + 3.5} text-anchor="middle">Master</text>
            </g>
          </g>
        )}</Show>
        <For each={cables()}>{key => {
          const [fromId, to, k] = key.split(':').map(Number);
          const src = () => S.project.inserts[index().get(fromId) ?? 0];
          const c = {
            get from() { return src(); }, to, k,
            get gain() { return sendsOf(src()).find(x => x.to === to)?.gain ?? 1; },
          };
          const g = () => geo(index().get(fromId) ?? 0, index().get(to) ?? 0, k);
          return (
            <g class={['cable', { dim: !lit(c.from.id, c.to) }]}>
              <path d={g().d} fill="none" stroke={skin(c.from.color)} stroke-width={lit(c.from.id, c.to) ? 2.5 : 1.5} stroke-linecap="round" pathLength="1">
                {/* the curve itself names the route (compact lane: the level chip shows only while lit) */}
                <title>{tr('c.rt.cableTip', { a: nameOf(c.from.id), b: nameOf(c.to), v: pct(c.gain) })}</title>
              </path>
              {/* compact: a level chip on the selected insert's cables only — the rest stay readable curves */}
              <Show when={!props.compact || lit(c.from.id, c.to)}>
                <g class="clabel" onPointerDown={e => labelDown(e, c.from.id, c.to)} onWheel={e => labelWheel(e, c.from.id, c.to, c.gain)} onContextMenu={e => e.preventDefault()}>
                  <title>{tr('c.rt.cableTip', { a: nameOf(c.from.id), b: nameOf(c.to), v: pct(c.gain) })}</title>
                  <rect x={g().mx - 19} y={g().my - 8} width="38" height="16" rx="3" stroke={skin(c.from.color)} />
                  <text x={g().mx} y={g().my + 3.5} text-anchor="middle">{pct(c.gain)}</text>
                </g>
              </Show>
            </g>
          );
        }}</For>
        <For each={scCables()}>{key => {
          const [fromId, to] = key.split(':').map(Number);
          const src = () => S.project.inserts[index().get(fromId) ?? 0];
          // below the source's sends, so the two never share a curve
          const g = () => geo(index().get(fromId) ?? 0, index().get(to) ?? 0, sendsOf(src()).length);
          // compact, sharing the pair with a send: the tag drops under that send's level chip
          const ly = () => props.compact && sendsOf(src()).some(s => s.to === to)
            ? Math.min(g().depth * 0.75 + 12, laneH() - 8)
            : g().my;
          return (
            <g class={['cable sc', { dim: !lit(fromId, to) }]}>
              <path d={g().d} fill="none" stroke={skin(src().color)} stroke-width={lit(fromId, to) ? 2 : 1.25} stroke-dasharray="4 3" stroke-linecap="round" />
              <g class="clabel" onPointerDown={e => scLabelDown(e, fromId, to)} onContextMenu={e => e.preventDefault()}>
                <title>{tr('c.sc.cableTip', { a: nameOf(fromId), b: nameOf(to), fx: scFx(fromId, to) })}</title>
                <rect x={g().mx - 13} y={ly() - 8} width="26" height="16" rx="3" stroke={skin(src().color)} stroke-dasharray="3 2" />
                <text x={g().mx} y={ly() + 3.5} text-anchor="middle">SC</text>
              </g>
            </g>
          );
        }}</For>
        <Show when={routeDrag()}>{d => {
          const x1 = () => cx(index().get(d().from) ?? 0);
          return <path class="rtghost" d={`M${x1()} 0 C${x1()} 36 ${d().x} 36 ${d().x} ${d().y}`} fill="none" stroke-width="2" stroke-dasharray="5 4" />;
        }}</Show>
      </svg>
      <Show when={!cables().length && !scCables().length && !masterCable() && !routeDrag()}><div class="lanehint">{tr('c.rt.laneEmpty')}</div></Show>
    </div>
  );
}

const nameOf = (id: Id) => { const m = S.project.inserts.find(x => x.id === id); return m ? tName(m.name) || 'Insert ' + id : String(id); };
/** The effects on `to` that listen to `from` (the sidechain cable's hover names them: they are what to open). */
const scFx = (from: Id, to: Id) => { const dst = S.project.inserts.find(m => m.id === to); return dst ? listening(dst, from).map(f => A.fxName(f)).join(', ') : ''; };
const levelText = (from: Id, to: Id, v: number) => tr('c.rt.level', { a: nameOf(from), b: nameOf(to), v: pct(v) });

/** A sidechain cable's tag: click opens the effect that listens; right-click offers removing it. */
function scLabelDown(e: PointerEvent, from: Id, to: Id) {
  e.stopPropagation(); e.preventDefault();
  const dst = S.project.inserts.find(m => m.id === to); if (!dst) return;
  const comps = listening(dst, from);
  A.selectInsert(to);
  if (e.button === 0 && comps.length) { setU({ fxSel: comps[0].id }); A.openPlug(comps[0].id); return; }
  if (e.button !== 2) return;
  openMenu(e.clientX, e.clientY, [
    { t: 'title', label: nameOf(from) + ' → ' + nameOf(to) + ' (SC)' },
    ...comps.map(f => ({ t: 'item' as const, label: tr('c.sc.open', { name: A.fxName(f) }), act: () => A.openPlug(f.id) })),
    { t: 'sep' },
    { t: 'item', label: tr('c.sc.remove'), danger: true, act: () => unkey(from, to) },
  ], 220);
}

/** Right-click on a cable's level: 100 %, only here (not to the master), remove. */
function cableMenu(x: number, y: number, from: Id, to: Id) {
  const m = S.project.inserts.find(v => v.id === from); if (!m) return;
  openMenu(x, y, [
    { t: 'title', label: nameOf(from) + ' → ' + nameOf(to) },
    { t: 'item', label: tr('c.rt.reset100'), act: () => { const op = sendGainOp(from, to, 1); if (op) commit([op], tr('c.rt.undoLevel')); } },
    { t: 'item', label: tr('c.rt.onlyHere'), checked: !toMaster(m), title: tr('c.rt.toMasterTip'), act: () => setToMaster(from, !toMaster(m)) },
    { t: 'sep' },
    { t: 'item', label: tr('c.rt.removeSend'), danger: true, act: () => removeSend(from, to) },
  ], 220);
}

/** Drag the effect chain's header onto a mixer strip: every effect of the insert goes there (Ctrl: copies). */
function chainDown(e: PointerEvent, ins: Insert) {
  if (e.button !== 0 || !ins.fx.length || (e.target as HTMLElement).closest('button')) return;
  e.preventDefault();
  const sx = e.clientX, sy = e.clientY, ids = ins.fx.map(f => f.id);
  let moved = false, onto: FxDrop | null = null, copy = false;
  track(ev => {
    if (!moved && Math.hypot(ev.clientX - sx, ev.clientY - sy) < 4) return;
    moved = true;
    copy = ev.ctrlKey || ev.metaKey;
    onto = fxDropAt(ev.clientX, ev.clientY, ins.id);
    fxGhost(ev.clientX, ev.clientY, onto, copy, ins.color);
  }, ev => {
    fxDropEnd();
    if (moved && onto && ev.type === 'pointerup') void dropFx(ids, onto, copy);
  }, 'grabbing');
}

/** The selected insert's effects; its small header names the insert the slots belong to. */
function FxChain() {
  const selIns = () => S.project.inserts.find(m => m.id === U.mixSel) ?? S.project.inserts[0];
  return (
    <Show when={selIns()}>
      {ins => (
        <div class="fxchain" data-ins={ins().id}>
          <div class={['hd', { grab: ins().fx.length > 0 }]} title={ins().fx.length ? tr('c.mix.chainDragTip') : ''} onPointerDown={e => chainDown(e, ins())}>
            <span style={{ width: '8px', height: '8px', 'border-radius': '2px', background: skin(ins().color) }} />
            <span class="ell" style={{ flex: 1, font: '500 12px var(--sans)', color: 'var(--fg-hi)' }}>{insName(ins())}</span>
            <span class="mono ell" style={{ 'font-size': '12px', color: 'var(--fg5)', 'max-width': '45%' }} title={routeSummary(ins().id)}>{routeSummary(ins().id)}</span>
            <button class="chainbtn" title={tr('e.fxc.btnTip')} onClick={e => { const r = e.currentTarget.getBoundingClientRect(); openChainMenu(r.left, r.bottom + 4, ins()); }}>{tr('e.fxc.btn')}</button>
          </div>
          <div style={{ flex: 1, 'min-height': 0, overflow: 'auto' }}>
            <For each={ins().fx}>{(f, i) => <FxSlot f={f} n={i() + 1} insId={ins().id} />}</For>
            <div class="slot addslot" title={tr('c.mix.addFxTip')} onPointerDown={e => { if (e.button === 0) openFxMenu(e.clientX, e.clientY, ins().id); }}>
              <span class="n">{ins().fx.length + 1}</span>
              <span class="tile addtile"><Icon d={ICONS.plus} /></span>
              <span style={{ flex: 1, font: '500 12px var(--sans)', color: 'var(--fg2)' }}>{tr('c.mix.addFxLabel')}</span>
            </div>
            <Show when={vocalTracks(S.project).find(v => v.insert.id === ins().id)} keyed>{v => (
              <button class="smallbtn restyle" title={tr('d.vrec.changeTip')} data-change-style onClick={() => { openVocal(); pickVocal(v.track.id); }}>{tr('d.vrec.change')}</button>
            )}</Show>
          </div>
          {/* the track's own EQ, after the effects above (the signal path reads top to bottom) */}
          <EqPanel m={ins()} fxCount={ins().fx.length} />
        </div>
      )}
    </Show>
  );
}


/** Height of the Mixer's title bar (px). */
const MIXHD_H = 28;

/**
 * The Mixer's title bar, the same docked, floating or maximized (FL: every window has one):
 * its name, what Ctrl+L would route, then dock / float, maximize, hide. Double-click = maximize.
 */
function MixHead() {
  const n = () => selectedChannels().length;
  return (
    <>
      <span class="tile" style={{ width: '20px', height: '20px', background: 'var(--line)', color: 'var(--fg2)' }}><PanelIcon name="mixer" size={16} /></span>
      <span class="wintitle">{tr('c.mv.mixer')}</span>
      {/* the cable lane docked and floating: the same "Cables in docked Mixer" switch as the Show menu, one click closer */}
      <Show when={!U.mixView}>
        <button class={['chip mvcables', { on: prefs().mixRouting }]} title={tr('c.mv.cablesTip')} aria-pressed={prefs().mixRouting ? 'true' : 'false'} aria-label={tr('c.mv.cablesTip')}
          onPointerDown={e => e.stopPropagation()} onClick={() => { const on = !prefs().mixRouting; setPref('mixRouting', on); say(tr(on ? 'c.mv.cablesOn' : 'c.mv.cablesOff')); }}>
          {tr('c.mv.cables')}
        </button>
      </Show>
      {/* auto mix and master: the mix assistant's fixes, low cuts and levels, then the Master assistant; its result compares and scales it */}
      <button class={['chip mvauto', { on: autoMixBusy() }]} title={tr('c.am.tip')} aria-label={tr('c.am.tip')} disabled={autoMixBusy()}
        onPointerDown={e => e.stopPropagation()} onClick={e => openAutoMixMenu(e.clientX,e.clientY)}>
        {tr(autoMixBusy() ? 'c.am.busy' : 'c.am.btn')}
      </button>
      {/* the Playlist's guide line has the result; here only while that is covered */}
      <Show when={U.mixView || U.sessionView}><AutoMixResult /></Show>
      {/* the song's Style macros (Styles): one chip each, drag to move every part they map */}
      <StyleMacroChips />
      {/* channels picked in the Channel rack can be sent to the selected insert from here (Ctrl+L); nothing picked, nothing shown */}
      <Show when={n()}>
        <button class="chip mvroute" title={tr('c.mv.selHint', { n: n() })} onPointerDown={e => e.stopPropagation()} onClick={e => routeSelectedChannels(U.mixSel, e.shiftKey)}>
          {tr('c.mv.routeBtn', { n: n() })}<kbd>Ctrl L</kbd>
        </button>
      </Show>
    </>
  );
}
function MixControls() {
  return (
    <WinControls
      dock={paneDock('mix')}
      // the Mix view fills the main window: a detached Mixer has its own window to maximize
      max={detached('mix') ? undefined : { on: U.mixView, toggle: toggleMixView }}
      close={{ tip: tr('c.mv.hideTip'), act: hideMixer }} />
  );
}
/** The title bar of the docked and the maximized Mixer (the floating one gets it from `PanelFrame`). Docked, it drags the mixer off onto the dock guides. */
function MixBar(props: { docked?: boolean }) {
  return (
    <div class="winhd mixhd" style={{ height: MIXHD_H + 'px' }}
      onPointerDown={e => { if (props.docked) paneHeadDown(e, 'mix'); }}
      onContextMenu={e => {
        if (props.docked) return openDockMenu(e, 'mix');
        if ((e.target as HTMLElement).closest('button')) return;
        e.preventDefault(); openMenu(e.clientX, e.clientY, [{ t: 'title', label: tr('c.mv.mixer') }, ...stripSizeItems()], 170);
      }}
      onDblClick={e => { if (!detached('mix') && !(e.target as HTMLElement).closest('button')) toggleMixView(); }}>
      <MixHead />
      <div style={{ flex: 1 }} />
      <MixControls />
    </div>
  );
}

/**
 * The Mixer docked (in a strip of the main window, `PatDock.tsx` sizes it): its title bar floats,
 * moves, maximizes or hides it. While maximized the pane keeps its size (so the Playlist under the
 * full view does not move) and builds no strips.
 */
export function MixDockPane() {
  return (
    <div class="mixdock">
      <MixBar docked />
      {/* on a side edge the mixer is narrow and tall: the effect chain goes under the strips */}
      <div class={['mixer docked', { side: findPane(U.dock, 'mix')?.edge !== 'bottom' }]}>
        <Show when={!U.mixView}>
          <PanelBoundary name={tr('c.mv.mixer')}>
            <Strips full={false} />
            <FxChain />
          </PanelBoundary>
        </Show>
      </div>
    </div>
  );
}

/** The floating Mixer: the same window frame as the Channel Rack and the Piano roll. */
export function MixerWindow(props: { z: number }) {
  return (
    <PanelFrame name={tr('c.mv.mixer')} geom={() => U.mixWin} setGeom={g => setU('mixWin', w => ({ ...w, ...g }))} z={props.z} class="mixwin" dockId="mix" minW={480} minH={260}
      front={mixFront} onHeadDbl={toggleMixView} head={<MixHead />} controls={<MixControls />}
      // the window frame keeps the arrows from the app behind it: Alt+← / → move the selected insert here
      onKey={e => { if (e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) { e.preventDefault(); e.stopPropagation(); moveInsertBy(e.key === 'ArrowLeft' ? -1 : 1); } }}>
      {/* PanelFrame keeps its content behind an error boundary */}
      <div class="mixer floating">
        <Show when={!U.mixView}>
          <Strips full={false} />
          <FxChain />
        </Show>
      </div>
    </PanelFrame>
  );
}

/** The Mixer maximized over the whole workspace (its title bar's maximize, or a double-click on it). */
export function MixView() {
  return (
    <div class="mixview" role="region" aria-label={tr('c.mv.title')}>
      <MixBar />
      <div class="mixer full">
        <PanelBoundary name={tr('c.mv.mixer')}>
          <Strips full />
          <FxChain />
        </PanelBoundary>
      </div>
    </div>
  );
}

