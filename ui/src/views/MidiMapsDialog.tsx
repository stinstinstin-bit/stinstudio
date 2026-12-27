// "MIDI mappings" (Ctrl+Alt+M, File menu): every hardware link of the project in one list —
// Live's Mapping Browser, one row per binding, reading like a sentence (miskibin's sketch):
// the on/off switch, the CC number, an icon for what it drives, the target's name, the
// controller travel as two quiet numbers over a dual-handle slider, then the mapping
// formula, locate, invert and remove. min > max is the inverted map (the knob works
// backwards); every edit is one `setCcMaps` step, and the engine re-arms the edited binding
// from the hardware's current position, so a new range never jumps the mix. The formula
// (FL's presets: log, switch, steppy, halves) and the smoothing time live in the curve
// menu, so the row stays one line. Locate rings the bound control on the screen,
// so a label in this list answers "where does that live?".
import { For, Show } from 'solid-js';
import { createSignal, effect } from '../lib/reactive';
import { t } from '../lib/i18n';
import { resolveSelTarget, targetLabel } from '../lib/automation';
import { MAX_CC_SMOOTH_MS, type AutoTarget, type CcCurve, type Id, type MidiMap } from '../api/types';
import { armBinding } from '../state/ccArm';
import { enqueueGlobal, setGlobal } from '../state/ccLearn';
import { commit, projectRevision, replacedAtOf } from '../state/edit';
import { clearLocate, locateReq, pulseLocate } from '../state/locate';
import { openLocateSurface } from '../state/locateSurface';
import { findFx, S } from '../state/store';
import { be } from '../api/backend';
import { U, openMenu, say as U_setSay, setU, type MenuItem } from '../state/ui';
import { NumField } from '../ui/Knob';
import { ChannelIcon } from '../ui/ChannelIcon';
import { DeviceIcon, fxDevice } from '../ui/deviceIcons';
import { Icon, ICONS } from '../ui/icons';
import { DialogBoundary, savesOrUndoes } from '../ui/PanelBoundary';
import { modal } from '../ui/modal';
import { cancelTransportLearn } from '../state/midiTransport';
import { ControllerSetups } from './ControllerSetups';
import { KeyLinks } from './KeyLinks';
import { MidiTransportMappings } from './MidiTransportMappings';

const close = () => setU('midiMaps', false);

/** Save and undo stay the app's; Ctrl+Alt+M reaches the app's chain too — ONE owner for the
 *  toggle, so a keystroke can never both close the dialog and reopen it (the dialog does not
 *  handle the combo itself, whatever holds the focus). */
const mmPassKeys = (e: KeyboardEvent) =>
  savesOrUndoes(e) || ((e.ctrlKey || e.metaKey) && e.altKey && !e.shiftKey && e.code === 'KeyM');

/** The plain-object maps of the current project (store proxies do not survive being cloned
 *  into an op on their way to the engine). */
const plainMaps = (): MidiMap[] => (S.project.ccMaps ?? []).map(m => ({ ...m, target: { ...m.target } }));

/** The list's edits run one at a time: every op is a WHOLESALE map list, so an edit built
 *  from the list before an earlier edit landed would drop that earlier edit when its guard
 *  refused it (the revision had moved). Awaiting the chain here means each edit reads the
 *  list its predecessor left. */
let chain: Promise<unknown> = Promise.resolve();

/** Replaces one map wholesale: one `setCcMaps` op, one undo step, dropped if the project was
 *  replaced while the op sat in the queue. Both checks matter: the revision refuses an edit
 *  that raced another edit of the SAME project, and the replacedAt watermark — captured when
 *  the edit was requested, not when the queued task runs — refuses one whose project was
 *  switched, which would otherwise land on the new project's binding of the same id. The
 *  engine resets an edited binding's pickup (the timeline rebuilds), so the re-arm follows
 *  the commit: the anchor is the parameter's current position, like the learn flow sends. */
function replace(id: Id, f: (m: MidiMap) => MidiMap, label: string) {
  const proj = replacedAtOf();
  chain = chain.then(async () => {
    if (replacedAtOf() !== proj) return; // the edit was asked for the project before this one
    const maps = plainMaps();
    const at = maps.findIndex(m => m.id === id);
    if (at < 0) return;
    const next = f(maps[at]);
    // a real change only: a same-value edit must not spin an undo step (the pair of
    // numbers, the switch, the formula and the smoothing time are all row edits here)
    if (
      next.min === maps[at].min && next.max === maps[at].max && next.enabled === maps[at].enabled &&
      (next.curve ?? 'linear') === (maps[at].curve ?? 'linear') && (next.timeMs ?? 0) === (maps[at].timeMs ?? 0)
    ) return;
    maps[at] = next;
    const rev = S.revision;
    const accepted = await commit([{ op: 'setCcMaps', maps }], label, {
      guard: () => S.revision === rev,
      ifRevision: projectRevision(),
    });
    if (accepted && next.enabled) armBinding(next, rev); // off parks it — nothing to arm
  });
}

/** Removes the binding (the list's delete button — the parameter menu's own remove item is
 *  `removeCcMap`, which names the target instead of the row). Same project guard as `replace`. */
function remove(m: MidiMap, label: string) {
  const proj = replacedAtOf();
  chain = chain.then(async () => {
    if (replacedAtOf() !== proj) return; // the removal was asked for the project before this one
    const maps = plainMaps().filter(x => x.id !== m.id);
    const rev = S.revision;
    await commit([{ op: 'setCcMaps', maps }], t('a.au.ccRemoved', { label }), {
      guard: () => S.revision === rev,
      ifRevision: projectRevision(),
    });
  });
}

/** The row's scope decides where its edit lands: the project's list (an op, one undo step)
 *  or the app-level global one (the backend, no undo). */
type Scope = 'project' | 'global';
const put = (m: MidiMap, f: (x: MidiMap) => MidiMap, label: string, scope: Scope) =>
  scope === 'global' ? replaceGlobal(m.id, f, label) : replace(m.id, f, label);

const setRange = (m: MidiMap, which: 'min' | 'max', v: number, scope: Scope) => {
  const cc = Math.max(0, Math.min(127, Math.round(v)));
  // the no-op check runs against the value the queued edits left (`replace` drops an unchanged
  // map), not the store's: typing the old value back over a still-queued edit must land
  put(m, x => ({ ...x, [which]: cc / 127 }), t('a.au.ccRange', { label: labelOf(m) }), scope);
};

/** The wheel's step, queued as a DELTA against whatever the value is when the edit's turn
 *  comes: while an earlier commit is still in flight, each further event must add on top of
 *  it (three notches = three steps), not propose the same absolute twice. */
const wheelRange = (m: MidiMap, which: 'min' | 'max', v: number, scope: Scope) => {
  const delta = Math.max(0, Math.min(127, Math.round(v))) - Math.round(m[which] * 127);
  if (!delta) return;
  put(m, x => {
    const cc = Math.max(0, Math.min(127, Math.round(x[which] * 127) + delta));
    return { ...x, [which]: cc / 127 };
  }, t('a.au.ccRange', { label: labelOf(m) }), scope);
};

const invert = (m: MidiMap, scope: Scope) => {
  if (Math.round(m.min * 127) === Math.round(m.max * 127)) return;
  put(m, x => ({ ...x, min: x.max, max: x.min }), t('a.au.ccRange', { label: labelOf(m) }), scope);
};

const setOn = (m: MidiMap, on: boolean, scope: Scope) => {
  put(m, x => ({ ...x, enabled: on }), t(on ? 'a.au.ccOn' : 'a.au.ccOff', { label: labelOf(m) }), scope);
};

const curveOf = (m: MidiMap): CcCurve => m.curve ?? 'linear';

const setCurve = (m: MidiMap, curve: CcCurve, scope: Scope) => {
  if (curveOf(m) === curve) return;
  put(m, x => ({ ...x, curve }), t('a.au.ccCurve', { label: labelOf(m) }), scope);
};

const setSmooth = (m: MidiMap, ms: number, scope: Scope) => {
  const v = Math.max(0, Math.min(Math.round(ms), MAX_CC_SMOOTH_MS));
  if ((m.timeMs ?? 0) === v) return;
  put(m, x => ({ ...x, timeMs: v }), t('a.au.ccSmooth', { label: labelOf(m) }), scope);
};

function labelOf(m: MidiMap): string {
  return targetLabel(S.project, S.catalog, m.target);
}

/** The selected channel a global link's sel target names right now (`null`: dormant —
 *  the locate then says nothing rings, the rack is the closest surface). */
function locateTargetOf(target: AutoTarget): AutoTarget {
  return resolveSelTarget(S.project, target, U.selCh) ?? target;
}

/** True while the project holds an enabled binding on this CC: it wins, the global twin
 *  waits (FL's shadow rule — removing the project link restores the global one). */
const shadowed = (m: MidiMap) => (S.project.ccMaps ?? []).some(x => x.enabled && x.cc === m.cc);

/** The row's Locate: put the control's window on the screen when one owns it, then pulse
 *  the control itself. A surface mounted after the pulse still sees it, so opening and
 *  ringing need no ordering between them. */
function locateRow(target: AutoTarget): void {
  openLocateSurface({ ...target });
  pulseLocate({ ...target });
}


// ---- the keyboard edit's focus chase (see the effect in the component) ----
const chase = { cc: 0, which: 'min' as 'min' | 'max', gen: -1 };
let chaseGen = 0;
function chaseFocusNow(): void {
  setTimeout(() => {
    if (chase.gen <= 0) return;
    const ae = document.activeElement;
    if (ae && ae !== document.body) return; // the user moved on deliberately
    const row = document.querySelector(`[data-mm-row][data-mm-cc="${chase.cc}"]`);
    const field = row?.querySelectorAll('.numf')[chase.which === 'min' ? 0 : 1] as HTMLElement | undefined;
    if (field) { field.focus(); chase.gen = -1; } // done: no further revision re-chases
  }, 0);
}

/** Replaces one GLOBAL map wholesale on the backend (no undo, no revision guard: the list
 *  is app state and survives project switches by design). The same chain serializes it with
 *  the project edits, so an edit always reads the list its predecessor left. */
function replaceGlobal(id: Id, f: (m: MidiMap) => MidiMap, label: string) {
  void enqueueGlobal(async () => {
    const maps = (S.globalMaps ?? []).map(m => ({ ...m, target: { ...m.target } }));
    const at = maps.findIndex(m => m.id === id);
    if (at < 0) return;
    const next = f(maps[at]);
    if (
      next.min === maps[at].min && next.max === maps[at].max && next.enabled === maps[at].enabled &&
      (next.curve ?? 'linear') === (maps[at].curve ?? 'linear') && (next.timeMs ?? 0) === (maps[at].timeMs ?? 0)
    ) return;
    maps[at] = next;
    try {
      const out = await be().setGlobalMidiMaps(maps);
      setGlobal(out);
      if (next.enabled) armBinding(next, S.revision); // off parks it — nothing to arm
    } catch (e) {
      U_setSay(String(e).replace(/^Error:\s*/, ''));
    }
  });
}

/** Removes a GLOBAL map on the backend, mirroring the project remove. */
function removeGlobal(m: MidiMap, label: string) {
  void enqueueGlobal(async () => {
    const maps = (S.globalMaps ?? []).map(x => ({ ...x, target: { ...x.target } })).filter(x => x.id !== m.id);
    try {
      const out = await be().setGlobalMidiMaps(maps);
      setGlobal(out);
    } catch (e) {
      U_setSay(String(e).replace(/^Error:\s*/, ''));
    }
  });
}

// ---- the row's parts ----

/** One glyph per formula preset: the shape of the travel→value curve (16×12, value up). */
const CURVE_PATHS: Record<CcCurve, string> = {
  linear: 'M1 11 L15 1',
  inverted: 'M1 1 L15 11',
  logScale: 'M1 11 Q1.5 2 15 1',
  invertedLog: 'M1 11 Q14.5 10 15 1',
  switch: 'M1 11 L8 11 L8 1 L15 1',
  steppy: 'M1 11 L5 11 L5 8 L9 8 L9 5 L13 5 L13 1 L15 1',
  firstHalf: 'M1 11 L15 6',
  lastHalf: 'M1 6 L15 1',
};

/** The menu's presets in FL's menu order, each with its one-line description. */
const CURVES: { k: CcCurve; label: () => string; tip: () => string }[] = [
  { k: 'linear', label: () => t('d.mm.curve.linear'), tip: () => t('d.mm.curveTip.linear') },
  { k: 'inverted', label: () => t('d.mm.curve.inverted'), tip: () => t('d.mm.curveTip.inverted') },
  { k: 'logScale', label: () => t('d.mm.curve.logScale'), tip: () => t('d.mm.curveTip.logScale') },
  { k: 'invertedLog', label: () => t('d.mm.curve.invertedLog'), tip: () => t('d.mm.curveTip.invertedLog') },
  { k: 'switch', label: () => t('d.mm.curve.switch'), tip: () => t('d.mm.curveTip.switch') },
  { k: 'steppy', label: () => t('d.mm.curve.steppy'), tip: () => t('d.mm.curveTip.steppy') },
  { k: 'firstHalf', label: () => t('d.mm.curve.firstHalf'), tip: () => t('d.mm.curveTip.firstHalf') },
  { k: 'lastHalf', label: () => t('d.mm.curve.lastHalf'), tip: () => t('d.mm.curveTip.lastHalf') },
];

/** The row's formula button: the current curve's glyph; the menu holds the eight presets
 *  (FL's mapping-formula menu) and, under a section of their own, the smoothing time
 *  (FL's Time field) as a type-in. */
function CurveBtn(props: { m: MidiMap; scope: Scope }) {
  const open = (e: MouseEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const items: MenuItem[] = [
      { t: 'title', label: t('d.mm.curve') },
      ...CURVES.map(c => ({
        t: 'item' as const, label: c.label(), title: c.tip(), checked: curveOf(props.m) === c.k,
        act: () => setCurve(props.m, c.k, props.scope),
      })),
      { t: 'sec', label: t('d.mm.smooth') },
      { t: 'rename', value: String(props.m.timeMs ?? 0), done: v => {
        // out of range refuses whole, like the row's CC numbers (the op's cap stays for
        // hand-crafted ops, where the engine clamps)
        const s = v.trim();
        if (!/^\d{1,4}$/.test(s)) return;
        const ms = Number(s);
        if (ms > MAX_CC_SMOOTH_MS) return;
        setSmooth(props.m, ms, props.scope);
      } },
    ];
    openMenu(r.left, r.bottom + 4, items, 420);
  };
  const curve = () => curveOf(props.m);
  return (
    <button class="mm-btn mm-curve" title={t('d.mm.curveTipRow')} aria-label={t('d.mm.curveTipRow')}
      onClick={open}>
      <svg width="16" height="12" viewBox="0 0 16 12" aria-hidden="true">
        <path d={CURVE_PATHS[curve()]} fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
      </svg>
    </button>
  );
}

/** A small glyph for what the link drives: the effect's own device icon, the channel's
 *  instrument icon, a speaker for the volume kinds, the two-way arrows for pan and width. */
const VOL = 'M4 9h4l5-4v14l-5-4H4z M16.5 8.5a5 5 0 0 1 0 7';
const PAN = 'M3 12h18 M7 8l-4 4 4 4 M17 8l4 4-4 4';
function Glyph(props: { target: AutoTarget }) {
  const t = props.target;
  // a macro of an effect rack counts as its effect; one of a rack channel is drawn below
  const fxId = t.kind === 'fx' || t.kind === 'plugin' || t.kind === 'mix' ? t.fxId : t.kind === 'stinMacro' && findFx(t.owner) ? t.owner : null;
  if (fxId != null) {
    const fx = findFx(fxId);
    return fx ? <DeviceIcon d={fxDevice(fx.f)} size={15} /> : <Icon d={ICONS.vst} />;
  }
  // the selected-channel targets follow whatever the rack selects: a generic glyph, not a
  // channel icon that would go stale with the selection
  if (t.kind === 'selChanVol' || t.kind === 'selChanPan') return <Icon d={t.kind === 'selChanPan' ? PAN : VOL} />;
  const chanId = 'chanId' in t ? t.chanId : 'owner' in t ? t.owner : 'id' in t ? t.id : null;
  const ch = t.kind === 'chanVol' || t.kind === 'chanPan' || t.kind === 'synth' || t.kind === 'keys' || t.kind === 'musicBox' || t.kind === 'resonator' || t.kind === 'pluginInst' || t.kind === 'stinMacro'
    ? S.project.channels?.find(c => c.id === chanId) : undefined;
  if (ch) return <ChannelIcon c={ch} size={13} deviceSize={13} />;
  const pan = t.kind === 'insertPan' || t.kind === 'clipPan' || t.kind === 'insertWidth';
  return <Icon d={pan ? PAN : VOL} />;
}

/** The dual-handle travel (miskibin's sketch): one visual for the pair of numbers beside it.
 *  An inverted map renders with sorted handles — each end edits the map's field that end
 *  stands for, so the slider never silently un-inverts a row. Handles are keyboard-operable
 *  (arrows, Shift = a fifth) like the numbers next to them. */
function RangeSlider(props: { m: MidiMap; scope: Scope }) {
  const inverted = () => props.m.min > props.m.max;
  const [at, setAt] = createSignal<[number, number] | null>(null); // the live pair while an end drags
  let trackEl!: HTMLDivElement;
  const live = (): [number, number] => at() ?? [Math.round(Math.min(props.m.min, props.m.max) * 127), Math.round(Math.max(props.m.min, props.m.max) * 127)];
  const whichOf = (end: 'lo' | 'hi'): 'min' | 'max' => ((end === 'lo') === !inverted() ? 'min' : 'max');
  const ccAt = (clientX: number) => {
    const r = trackEl.getBoundingClientRect();
    return Math.max(0, Math.min(127, Math.round((clientX - r.left) / Math.max(1, r.width) * 127)));
  };
  const write = (end: 'lo' | 'hi', cc: number) => {
    const cur = live();
    setAt(end === 'lo' ? [Math.min(cc, cur[1]), cur[1]] : [cur[0], Math.max(cc, cur[0])]);
  };
  const commit = () => {
    const next = at();
    setAt(null);
    if (!next) return;
    // each end keeps the field it stands for: an inverted map stays inverted
    put(props.m, x => (x.min > x.max
      ? { ...x, min: next[1] / 127, max: next[0] / 127 }
      : { ...x, min: next[0] / 127, max: next[1] / 127 }), t('a.au.ccRange', { label: labelOf(props.m) }), props.scope);
  };
  const start = (end: 'lo' | 'hi') => (e: PointerEvent) => {
    if (e.button !== 0) return; // only the primary button drags (a right-click is not an edit)
    e.preventDefault(); e.stopPropagation();
    write(end, ccAt(e.clientX));
    const move = (ev: PointerEvent) => write(end, ccAt(ev.clientX));
    const off = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('pointercancel', cancel);
    };
    const up = () => { off(); commit(); };
    const cancel = () => { off(); setAt(null); }; // a cancelled pointer leaves nothing behind
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', cancel);
  };
  /** The keyboard's step, queued as a delta like the wheel's: arrows while an edit flies
   *  accumulate instead of repeating the same absolute. */
  const nudge = (end: 'lo' | 'hi', d: number) => {
    const which = whichOf(end);
    put(props.m, x => {
      const cc = Math.max(0, Math.min(127, Math.round(x[which] * 127) + d));
      return { ...x, [which]: cc / 127 };
    }, t('a.au.ccRange', { label: labelOf(props.m) }), props.scope);
  };
  const handle = (end: 'lo' | 'hi') => {
    const cc = live()[end === 'lo' ? 0 : 1];
    return (
      <div title={t('u.rangeEnd')} class="mm-hdl" role="slider" tabindex={0} data-mm-hdl={end}
        aria-label={t(whichOf(end) === 'min' ? 'd.mm.min' : 'd.mm.max')} aria-valuemin={0} aria-valuemax={127} aria-valuenow={cc}
        style={{ left: (cc / 127) * 100 + '%' }}
        onPointerDown={start(end)}
        onKeyDown={e => {
          const step = e.shiftKey ? 5 : 1;
          if (e.key === 'ArrowLeft') { e.preventDefault(); nudge(end, -step); }
          if (e.key === 'ArrowRight') { e.preventDefault(); nudge(end, step); }
        }} />
    );
  };
  return (
    <div class="mm-slider" data-mm-slider ref={trackEl}
      onPointerDown={e => { // a click on the track moves the nearest end
        const cc = ccAt(e.clientX);
        const [lo, hi] = live();
        start(Math.abs(cc - lo) <= Math.abs(cc - hi) ? 'lo' : 'hi')(e);
      }}>
      <div class="mm-track" />
      <div class="mm-fill" style={{ left: (live()[0] / 127) * 100 + '%', width: ((live()[1] - live()[0]) / 127) * 100 + '%' }} />
      {handle('lo')}
      {handle('hi')}
    </div>
  );
}

const ccField = (m: MidiMap, which: 'min' | 'max', scope: Scope) => {
  const [pending, setPending] = createSignal<number | null>(null);
  return (
  <NumField label={t(which === 'min' ? 'd.mm.min' : 'd.mm.max')} width={30} title={t('d.mm.rangeTip')}
    value={() => pending() ?? Math.round(m[which] * 127)}
    text={v => String(Math.round(v))}
    parse={s => { const t = s.trim(); return /^\d{1,3}$/.test(t) && Number(t) <= 127 ? Number(t) : null; }}
    drag={(v, d) => Math.max(0, Math.min(127, Math.round(v + d / 2)))}
    apply={(v, mode) => {
      const cc = Math.max(0, Math.min(127, Math.round(v)));
      if (mode === 'begin' || mode === 'move') { setPending(cc); return; }
      setPending(null);
      if (mode === 'wheel') { wheelRange(m, which, cc, scope); return; }
      setRange(m, which, cc, scope);
    }}
    onKeyboardEnd={() => {
      chase.cc = m.cc;
      chase.which = which;
      chase.gen = ++chaseGen;
      chaseFocusNow();
    }} />
  );
};

/** One row, either scope: the switch, the CC, the glyph, the target's name, the travel as
 *  two quiet numbers over the dual-handle slider, the formula, locate, invert and remove.
 *  A global row can wear the shadowed mark: the project binds its CC right now, so the
 *  project's link wins and this one waits (FL's rule — removing the project link restores it). */
function row(m: MidiMap, scope: Scope) {
  const label = () => labelOf(m);
  return (
    <div class={['mm-row', { off: !m.enabled }]} data-mm-row data-mm-cc={m.cc} data-mm-scope={scope}>
      <button class={['mm-switch', { on: m.enabled }]} role="switch" aria-checked={m.enabled ? 'true' : 'false'}
        aria-label={m.enabled ? t('d.mm.on') : t('d.mm.off')} title={t('d.mm.onTip')}
        onClick={() => setOn(m, !m.enabled, scope)}><span class="mm-knob" /></button>
      <span class="mm-cc" title={t('d.mm.ccTip')}>CC {m.cc}</span>
      <span class="mm-ico"><Glyph target={m.target} /></span>
      <span class={['mm-name', 'ell']} title={shadowed(m) ? t('d.mm.shadowed') : label()}>
        {shadowed(m) ? <span class="mm-shad" title={t('d.mm.shadowed')}>{t('d.mm.shadowedShort')}</span> : null}
        {label()}
      </span>
      <span class="mm-range">{ccField(m, 'min', scope)}<span class="mm-dots">–</span>{ccField(m, 'max', scope)}</span>
      <RangeSlider m={m} scope={scope} />
      <CurveBtn m={m} scope={scope} />
      <button class="mm-btn" data-mm-locate title={t('d.mm.locateTip')} aria-label={t('d.mm.locateTip')}
        onClick={() => locateRow(locateTargetOf(m.target))}>◎</button>
      <button class="mm-btn" title={t('d.mm.invertTip')} aria-label={t('d.mm.invertTip')} onClick={() => invert(m, scope)}>⇄</button>
      <button class="mm-btn mm-del" title={t('d.mm.removeTip')} aria-label={t('d.mm.removeTip')}
        onClick={() => (scope === 'global' ? removeGlobal(m, label()) : remove(m, label()))}>×</button>
    </div>
  );
}

export function MidiMapsDialog() {
  const maps = () => [...(S.project.ccMaps ?? [])].sort((a, b) => a.cc - b.cc);
  const globals = () => [...(S.globalMaps ?? [])].sort((a, b) => a.cc - b.cc);
  // the pulse dies with the dialog, by any close route (Esc, ×, the overlay, Ctrl+Alt+M from
  // the app's chain) — a pulse outliving it would keep ringing a control with no list behind it
  effect(() => { if (!U.midiMaps) clearLocate(); });
  // a keyboard edit's commit rebuilds this very row twice — the optimistic copy, then the
  // engine's reply — and each rebuild kills the field the focus was handed back to. The
  // chase puts it back: right after the flush and again on the reply's revision, but only
  // while the focus fell to the body (a user who moved on deliberately is not dragged back).
  effect(() => {
    const rev = S.revision;
    if (chase.gen > 0) chaseFocusNow();
    return rev;
  });
  return (
    <Show when={U.midiMaps}>
      <DialogBoundary name={t('d.mm.title')} close={close}>
        {/* while a Locate pulse is live the overlay steps aside: undimmed and click-through, the
            list faded, so the ringing control is seen and can be grabbed right away */}
        <div class={['overlay', { 'mm-locating': !!locateReq() }]} onPointerDown={close}>
          <div class="dialog mmdlg" role="dialog" aria-labelledby="mm-title"
            ref={el => modal(el, { close: () => { if (!cancelTransportLearn()) close(); }, passKeys: mmPassKeys })} onPointerDown={e => e.stopPropagation()} data-mm-dialog>
            <div class="stems-hd">
              <div class="stems-hd-txt">
                <span id="mm-title" class="stems-title">{t('d.mm.title')}</span>
                <span class="stems-sub">{t('d.mm.sub')}</span>
              </div>
              <button class="stems-x" onClick={close} title={t('d.mm.close') + '\n' + t('u.close')} aria-label={t('d.mm.close')}>×</button>
            </div>
            <div class="mt-scroll">
              <ControllerSetups />
              <MidiTransportMappings />
              <KeyLinks />
              <Show when={maps().length || globals().length} fallback={
                <div class="mm-empty" data-mm-empty>{t('d.mm.empty')}</div>
              }>
                <div class="mm-list" data-mm-list>
                  <div class="mm-row mm-headrow" aria-hidden="true">
                    <span class="mm-switch" />
                    <span class="mm-cc">{t('d.mm.cc')}</span>
                    <span class="mm-ico" />
                    <span class="mm-name">{t('d.mm.target')}</span>
                    <span class="mm-range" />
                    <span class="mm-slider" />
                    <span class="mm-btn" />
                    <span class="mm-btn" />
                    <span class="mm-btn" />
                    <span class="mm-btn" />
                  </div>
                  <For each={maps()}>{m => row(m, 'project')}</For>
                  <Show when={globals().length}>
                    <div class="mm-glob-hd" title={t('d.mm.globalTip')}>{t('d.mm.globalHd')}</div>
                    <For each={globals()}>{m => row(m, 'global')}</For>
                  </Show>
                </div>
              </Show>
            </div>
            <div class="mm-foot">
              <span class="mm-count" title={t('d.mm.countTip')}>{maps().length + globals().length}</span>
              <button title={t('u.close')} class="mm-done" onClick={close}>{t('d.mm.done')}</button>
            </div>
          </div>
        </div>
      </DialogBoundary>
    </Show>
  );
}
