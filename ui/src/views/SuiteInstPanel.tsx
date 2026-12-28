// A suite instrument's face on its channel (Chop on a sampler, Pulse on a Synth channel; the
// engine sides are dsp/suite/cstudio.rs and pstudio.rs): the shared suite face's layout, as Vertex
// has it. The mode switch, the mode's eight big controls, the presets with their "Start here" set,
// "All controls" in the table's groups, and "Restore original sound" or "Off". `compact` shows
// only the first line and the mode switch (Chop's Classic, where the sampler below plays).
import { skin } from '../lib/color';
import { createMemo, For, Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import type { AutoTarget, Channel, ParamDef, SuiteInstCatalog } from '../api/types';
import { stateValue } from '../lib/chop';
import { createSignal } from '../lib/reactive';
import { t, tName } from '../lib/i18n';
import { paramTip } from '../lib/paramHelp';
import { pFmt, pNorm, pVal } from '../lib/presets';
import { faceIds, presetPicks, presetTags, rowGroups } from '../lib/suite';
import { autoTweak, autoWheel, paramMenu, type Tweak } from '../state/automation';
import { commit } from '../state/edit';
import { chanById, chanOp } from '../state/pattern';
import { openMenu, say } from '../state/ui';
import type { Op } from '../api/types';
import { DropdownArrow } from '../ui/icons';
import { Knob, Segmented } from '../ui/Knob';

type State = { params: Record<string, number>; preset?: number };

/** What the panel needs from one instrument. */
export interface SuiteInst {
  name: string;
  /** Which instrument's help its rows show (lib/paramHelp.ts). */
  help: string;
  color: string;
  cat: SuiteInstCatalog;
  /** The channel's state for this instrument. */
  state: (c: Channel) => State | null;
  /** The channel with one row set. */
  withParam: (c: Channel, id: string, x: number) => Channel;
  /** The ops that load preset `i`. */
  preset: (c: Channel, i: number) => Op[];
  /** A preset that loads in the background (Chop's factory instruments): its job, or null for an ordinary preset. */
  presetAsync?: (c: Channel, i: number) => Promise<boolean> | null;
  /** Preset `i` is loading now. */
  presetBusy?: (i: number) => boolean;
  /** The ops that take the instrument off, and the button's words. */
  off: (c: Channel) => Op[];
  offLabel: string;
  offTip: string;
  /** The first line beside the name. */
  note: (c: Channel) => string;
  /** Only the first line and the mode switch. */
  compact?: (c: Channel) => boolean;
  /** More on the face, under the mode switch (Pulse's genre browser). */
  extra?: (c: Channel) => JSX.Element;
  /** The mode's own pages under the face, shown even when it is compact (Chop Multi's parts and zones). */
  pages?: (c: Channel) => JSX.Element;
}

/** A row's automation target: the channel's instrument parameter, by row index. */
const target = (chanId: number, cat: SuiteInstCatalog, id: string): AutoTarget | null => {
  const i = cat.params.findIndex(d => d.id === id);
  return i < 0 ? null : { kind: 'pluginInst', chanId, paramId: i };
};

export function SuiteInstPanel(props: { c: Channel; inst: SuiteInst }) {
  const I = () => props.inst;
  const ch = () => chanById(props.c.id) ?? props.c;
  const v = (): State => I().state(ch()) ?? { params: {} };
  const def = (id: string) => I().cat.params.find(d => d.id === id);
  const set = (id: string, x: number, label: string) => commit([chanOp(I().withParam(ch(), id, x))], label);
  const [filter, setFilter] = createSignal<string>('Start here');
  const picks = () => presetPicks(I().cat.face, filter() === 'Start here' ? { startHere: true } : filter() ? { tag: filter() } : {})
    .filter(i => I().cat.presets[i]).map(i => ({ i, name: I().cat.presets[i].name }));
  const tagMenu = (e: MouseEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect(), tags = presetTags(I().cat.face);
    openMenu(r.left, r.bottom + 4, [{ t: 'title', label: t('c.suite.presets') },
      { t: 'item', label: t('c.suite.startHere'), act: () => setFilter('Start here') },
      { t: 'item', label: t('c.suite.allPresets'), act: () => setFilter('') }, { t: 'sep' },
      ...tags.map(tag => ({ t: 'item' as const, label: tag, kbd: tag === filter() ? '●' : '', act: () => setFilter(tag) }))], 120 + tags.length * 26);
  };
  const loadPreset = (i: number) => {
    if (I().presetAsync?.(ch(), i)) return;
    const name = tName(I().cat.presets[i].name);
    commit(I().preset(ch(), i), t('c.inst.preset', { inst: I().name, name }));
    say(t('c.inst.preset', { inst: I().name, name }));
  };
  const off = () => { commit(I().off(ch()), I().offLabel); say(I().offLabel); };
  const [all, setAll] = createSignal(false);
  const [open, setOpen] = createSignal<Record<string, boolean>>({});
  // rows the engine sets itself (a song's key and scale) are left out
  const shown = (id: string) => !I().cat.face.hidden?.includes(id);
  const groups = createMemo(() => rowGroups(I().cat.params.filter(d => shown(d.id))).filter(g => g.rows.length));
  const modeDef = () => (I().cat.face.mode ? def(I().cat.face.mode!) : undefined);
  const ids = () => faceIds(I().cat.face, { id: 0, type: 'eq', bypass: false, params: Object.fromEntries(I().cat.params.map(d => [d.id, stateValue(v(), d)])) });
  const compact = () => !!I().compact?.(ch());
  return (
    <div class="suiteface instface" style={{ '--fxc': skin(I().color) }}>
      <div class="suite-up" role="note">
        <span><b>{I().name}</b> · {I().note(ch())}</span>
        <button class="smallbtn" title={I().offTip} onClick={off}>{I().offLabel}</button>
      </div>
      <Show when={modeDef()}>
        {d => (
          <div class="ctlrow suite-mode">
            <Segmented options={(d().options ?? []).map(o => tName(o))} value={() => stateValue(v(), d())} color={skin(I().color)} title={paramTip(I().help, d().id, tName(d().label))}
              pick={i => { set(d().id, i, tName(d().label)); say(tName(d().options?.[i] ?? '')); }} />
          </div>
        )}
      </Show>
      <Show when={!compact()}>
        {I().extra?.(ch())}
        <div class="suite-big">
          <For each={ids().filter(shown)}>
            {id => <Show when={def(id)}>{d => (
              <div class="suite-ctl" title={paramTip(I().help, id, tName(d().label))}><Row ch={ch} inst={I()} d={d()} set={set} big /></div>
            )}</Show>}
          </For>
        </div>
        <div class="suite-presets">
          <button class="smallbtn suite-filter" title={t('c.suite.filterTip')} onClick={tagMenu}>
            {filter() === 'Start here' ? t('c.suite.startHere') : filter() || t('c.suite.allPresets')}<DropdownArrow />
          </button>
          <div class="suite-chips">
            <For each={picks()}>
              {pr => (
                <button title={t('u.presetPick')} class={['chip', { on: pr.i === v().preset, busy: !!I().presetBusy?.(pr.i) }]} aria-busy={I().presetBusy?.(pr.i) ? "true" : "false"}
                  onClick={() => loadPreset(pr.i)}>{tName(pr.name)}{I().presetBusy?.(pr.i) ? '…' : ''}</button>
              )}
            </For>
          </div>
        </div>
        <button class={['smallbtn advbtn', { on: all() }]} title={t('c.suite.allTip')} onClick={() => setAll(a => !a)}>
          {all() ? t('c.suite.lessControls') : t('c.suite.allControls')}
        </button>
        <Show when={all()}>
          <div class="suite-all">
            <For each={groups()}>
              {g => (
                <div class="fxsec adv">
                  <button title={t('u.group')} class={['fxsec-h suite-group', { on: !!open()[g.group] }]} aria-expanded={open()[g.group] ? "true" : "false"}
                    onClick={() => setOpen(m => ({ ...m, [g.group]: !m[g.group] }))}>{g.group || t('c.suite.main')} · {g.rows.length}</button>
                  <Show when={open()[g.group]}>
                    <div class="fxsec-b"><For each={g.rows}>{d => <Row ch={ch} inst={I()} d={d} set={set} />}</For></div>
                  </Show>
                </div>
              )}
            </For>
          </div>
        </Show>
      </Show>
      {I().pages?.(ch())}
    </div>
  );
}

type Ctl = { ch: () => Channel; inst: SuiteInst; d: ParamDef; set: (id: string, x: number, label: string) => void; big?: boolean };

/** A row: a choice as buttons or a dropdown, anything else as a knob. */
function Row(props: Ctl) {
  const v = () => stateValue(props.inst.state(props.ch()) ?? { params: {} }, props.d);
  return (
    <Show when={props.d.options} fallback={<IKnob {...props} />}>
      {opts => (
        <Show when={opts().length <= 4} fallback={
          <label class="ctlrow vertex-dd"><span class="lab">{tName(props.d.label)}</span>
            <select class="sel" title={paramTip(props.inst.help, props.d.id, tName(props.d.label))} value={String(v())} onChange={e => props.set(props.d.id, +e.currentTarget.value, tName(props.d.label))}>
              <For each={opts()}>{(o, i) => <option value={String(i())}>{tName(o)}</option>}</For>
            </select>
          </label>}>
          <Segmented small title={paramTip(props.inst.help, props.d.id, tName(props.d.label))} label={tName(props.d.label)} options={opts().map(o => tName(o))} value={v} color={skin(props.inst.color)}
            pick={i => props.set(props.d.id, i, tName(props.d.label))} />
        </Show>
      )}
    </Show>
  );
}

/** A knob: drag, wheel and reset edit the channel's value (one undo step per gesture); the menu
 *  automates it as the channel's instrument parameter. */
function IKnob(props: Ctl) {
  const label = () => tName(props.d.label);
  const v = () => stateValue(props.inst.state(props.ch()) ?? { params: {} }, props.d);
  const tg = () => target(props.ch().id, props.inst.cat, props.d.id);
  const ops = (n: number) => [chanOp(props.inst.withParam(props.ch(), props.d.id, pVal(props.d, n)))];
  const key = () => props.inst.name + props.ch().id + props.d.id;
  let g: Tweak | null = null;
  return (
    <Knob key={key()} label={label()} size={props.big ? 'lg' : 'sm'} color={skin(props.inst.color)} title={paramTip(props.inst.help, props.d.id, label(), t('d.ui.knob.tip'))}
      t={() => pNorm(props.d, v())} text={() => pFmt(props.d, v())}
      zero={() => (props.d.min < 0 && props.d.max > 0 && !props.d.log ? pNorm(props.d, 0) : 0)}
      onStart={() => { g = autoTweak(tg(), label(), ops, { color: props.inst.color, paramLabel: label() }); }}
      onChange={n => { g?.move(n); say(label() + ' ' + pFmt(props.d, pVal(props.d, n))); }}
      onEnd={() => { g?.end(); g = null; }}
      onReset={() => props.set(props.d.id, props.d.def, label())}
      onMenu={(x, y) => { const a = tg(); if (a) paramMenu(x, y, a, () => props.set(props.d.id, props.d.def, label()), props.inst.color, { paramLabel: label() }); }}
      onWheel={n => autoWheel(tg(), key(), label(), n, ops, { color: props.inst.color, paramLabel: label() })} />
  );
}
