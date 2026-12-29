import { createMemo, For, Show, untrack } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { createSignal, effect, onCleanup, onMount } from '../lib/reactive';
import { be } from '../api/backend';
import { PLUGIN_FORMAT_LABEL, stoppedReason, unsafeReason, type AutoTarget, type Id, type PluginParam, type PluginRef } from '../api/types';
import { clamp } from '../lib/format';
import { t } from '../lib/i18n';
import { groupPluginParams, isParamModified, paramZero, pluginControlKind, snapNormalized, type GroupedParam } from '../lib/pluginGroups';
import { sliderStep } from '../lib/pluginParam';
import { autoTweak, captureArmed, isAutomated, isOverridden, noteManualTweak, paramMenu, type Tweak } from '../state/automation';
import { locateMatches } from '../state/locate';
import { closeEditor, editorOpen, isNoEditor, isolationChanged, knownWithoutEditor, openEditor, setPluginIsolation } from '../state/pluginWindows';
import { S } from '../state/store';
import { say } from '../state/ui';
import { DemoMessage } from '../ui/DownloadSynkopa';
import { knobDblPress, lockDrag } from '../ui/drag';
import { resetAccent } from '../ui/editMotion';
import { Knob, Segmented } from '../ui/Knob';

type FilterMode = 'all' | 'auto' | 'mod';
type ViewMode = 'knobs' | 'list';

/** The option of an enumeration parameter its normalized value selects. */
const nearestOption = (p: PluginParam) =>
  (p.options ?? []).reduce((best, o, i, all) => (Math.abs(o.value - p.value) < Math.abs(all[best].value - p.value) ? i : best), 0);

/** A parameter's tooltip: its name, and for an LV2 port its range and unit. */
const paramTitle = (p: PluginParam) =>
  p.min != null && p.max != null && !p.toggle && !p.options?.length
    ? `${p.name} (${+p.min.toPrecision(6)} … ${+p.max.toPrecision(6)}${p.unit ? ' ' + p.unit : ''})`
    : p.name;

/** Keyboard step for a continuous or linearly stepped parameter (Shift = fine). */
function keyStep(p: PluginParam, shift: boolean): number {
  if (!p.log && p.steps && p.steps > 1) return 1 / (p.steps - 1);
  return shift ? 0.005 : 0.02;
}

/**
 * A hosted plugin's controls in StinStudio's window: the button for its own window and the grouped
 * parameter surface (every format: VST3, CLAP, LV2). `id` is the effect's id, or with `instrument`
 * a plugin-instrument channel's (its parameters are automated as `pluginInst` targets, and a plugin
 * that did not load leaves the channel silent rather than passing audio through).
 */
export function PluginBody(props: { id: Id; plugin?: PluginRef; instrument?: boolean; sidechain?: JSX.Element }) {
  const [params, setParams] = createSignal<PluginParam[]>([]);
  const [err, setErr] = createSignal<string | null>(null);
  const [guiErr, setGuiErr] = createSignal<string | null>(null);
  const [noEd, setNoEd] = createSignal(untrack(() => knownWithoutEditor(props.plugin)));
  const [editors, setEditors] = createSignal(true);
  const [editorsWhy, setEditorsWhy] = createSignal<string | null>(null);
  const [q, setQ] = createSignal('');
  const [filter, setFilter] = createSignal<FilterMode>('all');
  const [view, setView] = createSignal<ViewMode>('knobs');
  let refresh = 0;

  /** Parameters a capture drag is recording (id → the dragged value): the engine is not sent the
   *  value, so a refresh would put the control back under the pointer; the drag's value is kept. */
  const held = new Map<number, number>();
  const load = () =>
    be()
      .pluginParams(props.id)
      .then(p => {
        setParams(held.size ? p.map(x => (held.has(x.id) ? { ...x, value: held.get(x.id)! } : x)) : p);
        setErr(null);
      })
      .catch(e => setErr(String(e)));

  const loadErr = () => S.fxErrors[props.id];
  const [trusting, setTrusting] = createSignal(false);
  const [isolated, setIsolated] = createSignal<boolean | null>(null);
  const [switching, setSwitching] = createSignal(false);

  const label = () => PLUGIN_FORMAT_LABEL[props.plugin?.format ?? 'vst3'];
  const reloading = (act: () => Promise<unknown>) => {
    setSwitching(true);
    act()
      .then(() => load(), e => say(label() + ': ' + String(e)))
      .finally(() => setSwitching(false));
  };
  const isolate = (on: boolean) => {
    if (on && editorOpen(props.id)) closeEditor(props.id);
    reloading(() => setPluginIsolation({ fxId: props.id }, on).then(setIsolated));
  };
  const toggleGui = () => {
    setGuiErr(null);
    if (editorOpen(props.id)) return void closeEditor(props.id);
    openEditor(props.id).catch(e => {
      if (isNoEditor(e)) return setNoEd(true);
      setGuiErr(t('c.fx.guiFail', { e: String(e).replace(/^Error:\s*/, '') }));
    });
  };

  effect(() => {
    void isolationChanged();
    void S.fxErrors[props.id];
    void be().pluginIsolation({ fxId: props.id }).then(setIsolated, () => {});
  });
  onMount(() => {
    load();
    be()
      .appInfo()
      .then(i => {
        setEditors(i.pluginEditors);
        setEditorsWhy(i.pluginEditorsWhy ?? null);
      })
      .catch(() => {});
  });
  effect(() => {
    void S.revision;
    if (err() && !loadErr()) load();
  });
  effect(() => {
    if (!editorOpen(props.id)) return;
    const iv = window.setInterval(load, 1000);
    onCleanup(() => clearInterval(iv));
  });
  onCleanup(() => clearTimeout(refresh));

  const targetOf = (id: number): AutoTarget =>
    props.instrument ? { kind: 'pluginInst', chanId: props.id, paramId: id } : { kind: 'plugin', fxId: props.id, paramId: id };

  const set = (id: number, raw: number, exact = false) => {
    const cur = params().find(p => p.id === id);
    const v = exact || !cur ? clamp(raw, 0, 1) : snapNormalized(cur, raw);
    setParams(ps => ps.map(p => (p.id === id ? { ...p, value: v } : p)));
    void be().pluginSetParam(props.id, id, v).catch(e => say(label() + ': ' + String(e)));
    clearTimeout(refresh);
    refresh = window.setTimeout(load, 200);
  };

  const holdValue = (id: number, raw: number) => {
    const cur = params().find(p => p.id === id);
    const v = cur ? snapNormalized(cur, raw) : clamp(raw, 0, 1);
    held.set(id, v);
    setParams(ps => ps.map(p => (p.id === id ? { ...p, value: v } : p)));
    return v;
  };

  const autoCount = () => params().filter(p => isAutomated(targetOf(p.id))).length;
  const modCount = () => params().filter(isParamModified).length;

  const shown = createMemo(() => {
    const s = q().trim().toLowerCase();
    const f = filter();
    return params().filter(p => {
      if (f === 'auto' && !isAutomated(targetOf(p.id))) return false;
      if (f === 'mod' && !isParamModified(p)) return false;
      if (!s) return true;
      return (
        p.name.toLowerCase().includes(s) ||
        (p.symbol ?? '').toLowerCase().includes(s) ||
        (p.group ?? '').toLowerCase().includes(s)
      );
    });
  });

  // one grouping per change, not one per reader (every section reads it): a plugin with
  // thousands of parameters regrouped several times on each knob move
  const groups = createMemo(() => groupPluginParams(shown(), t('c.fx.pParams')));
  const hasFilters = () => q().trim().length > 0 || filter() !== 'all';

  return (
    <div class="pbody">
      <div class="pbody-head">
        <Show
          when={editors() && !loadErr()}
          fallback={
            <Show when={!loadErr()}>
              <span class="note" style={{ flex: 'none' }} title={editorsWhy() ?? t('c.fx.guiNone')}>
                {t('c.fx.guiNoneShort')}
              </span>
            </Show>
          }
        >
          <Show
            when={!noEd()}
            fallback={
              <span class="note" style={{ flex: 'none' }} title={t('c.fx.guiNoWindowTip')}>
                {t('c.fx.guiNoWindow')}
              </span>
            }
          >
            <button title={t('u.pluginWindow')} class="smallbtn primary pbody-guibtn" onClick={toggleGui}>
              {editorOpen(props.id) ? t('c.fx.guiClose') : t('c.fx.guiOpen')}
            </button>
          </Show>
        </Show>
        <span class="fxp-badge" style={{ flex: 'none' }}>{label()}</span>
        <span class="note ell pbody-meta" title={props.plugin?.cid}>
          {[props.plugin?.vendor, props.plugin?.path || props.plugin?.cid].filter(Boolean).join(' · ')}
        </span>
        <button
          class={['smallbtn', 'isoproc', { on: !!isolated() }]}
          style={{ flex: 'none' }}
          aria-pressed={isolated() ? 'true' : 'false'}
          disabled={isolated() == null || switching()}
          title={t(isolated() ? 'c.fx.isolateOffTip' : 'c.fx.isolateTip')}
          onClick={() => isolate(!isolated())}
        >
          {t('c.fx.isolate')}
        </button>
      </div>

      <Show when={!props.instrument && !loadErr() && props.sidechain}>{props.sidechain}</Show>
      <Show when={guiErr()}>{e => <span class="note err"><DemoMessage text={e()} /></span>}</Show>
      <Show
        when={unsafeReason(loadErr())}
        fallback={
          <Show
            when={stoppedReason(loadErr())}
            fallback={
              <Show when={loadErr() ?? err()}>
                {e => (
                  <span class="note err">
                    <DemoMessage text={loadErr() ? t(props.instrument ? 'c.fx.instNotLoaded' : 'c.fx.pluginNotLoaded', { e: e() }) : e()} />
                  </span>
                )}
              </Show>
            }
          >
            {why => (
              <div class="unsafe">
                <span class="note err" role="alert">{why()}</span>
                <button class="smallbtn primary" disabled={switching()} title={t('c.fx.reloadTip')} onClick={() => reloading(() => be().pluginReload(props.id))}>
                  {t('c.fx.reload')}
                </button>
              </div>
            )}
          </Show>
        }
      >
        {why => (
          <div class="unsafe">
            <span class="note err">{t(props.instrument ? 'c.fx.unsafeInst' : 'c.fx.unsafeFx', { e: why() })}</span>
            <button class="smallbtn primary" disabled={switching() || trusting()} title={t('c.fx.isolateInsteadTip')} onClick={() => isolate(true)}>
              {t('c.fx.isolateInstead')}
            </button>
            <button
              class="smallbtn"
              disabled={trusting() || switching()}
              title={t('c.fx.loadAnywayTip')}
              onClick={() => {
                setTrusting(true);
                be()
                  .pluginLoadAnyway(props.id)
                  .then(() => load(), e => say(String(e)))
                  .finally(() => setTrusting(false));
              }}
            >
              {t('c.fx.loadAnyway')}
            </button>
          </div>
        )}
      </Show>

      <Show when={params().length > 0}>
        <div class="pbody-bar">
          <div class="pbody-search">
            <svg class="pbody-sico" width="12" height="12" viewBox="0 0 16 16" aria-hidden="true">
              <circle cx="7" cy="7" r="4.8" fill="none" stroke="currentColor" stroke-width="1.6" />
              <path d="M10.7 10.7L14 14" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" />
            </svg>
            <input title={t('u.search')}
              class="pbody-q"
              placeholder={t('c.fx.searchParam')}
              value={q()}
              onInput={e => setQ(e.currentTarget.value)}
              onKeyDown={e => {
                e.stopPropagation();
                if (e.key === 'Escape' && q()) setQ('');
              }}
            />
            <Show when={q()}>
              <button class="pbody-clr" type="button" aria-label={t('c.fx.pClear')} title={t('c.fx.pClear') + '\n' + t('u.clear')} onClick={() => setQ('')}>
                ×
              </button>
            </Show>
            <span class="pbody-cnt mono">
              {hasFilters() ? `${shown().length}/${params().length}` : params().length}
            </span>
          </div>

          <div class="seg2 small pbody-filt" role="group" aria-label="Filter">
            <button title={t('u.pluginFilter')} type="button" class={{ on: filter() === 'all' }} onClick={() => setFilter('all')}>
              {t('c.fx.pAll')}
            </button>
            <button title={t('u.pluginFilter')} type="button" class={{ on: filter() === 'auto', dim: autoCount() === 0 && filter() !== 'auto' }} onClick={() => setFilter('auto')}>
              <Show when={autoCount() > 0}><span class="pbody-adot" /></Show>
              {t('c.fx.pAuto')}
              <Show when={autoCount() > 0}><span class="pbody-pillcnt">{autoCount()}</span></Show>
            </button>
            <button title={t('u.pluginFilter')} type="button" class={{ on: filter() === 'mod', dim: modCount() === 0 && filter() !== 'mod' }} onClick={() => setFilter('mod')}>
              {t('c.fx.pMod')}
              <Show when={modCount() > 0}><span class="pbody-pillcnt">{modCount()}</span></Show>
            </button>
          </div>

          <div class="seg2 small pbody-view" role="group" aria-label="View">
            <button type="button" class={{ on: view() === 'knobs' }} onClick={() => setView('knobs')} title={t('c.fx.pKnobs') + '\n' + t('u.pluginView')}>
              {t('c.fx.pKnobs')}
            </button>
            <button type="button" class={{ on: view() === 'list' }} onClick={() => setView('list')} title={t('c.fx.pList') + '\n' + t('u.pluginView')}>
              {t('c.fx.pList')}
            </button>
          </div>
        </div>
      </Show>

      <div class="pbody-scroll">
        <Show
          when={groups().length > 0}
          fallback={
            <div class="pbody-empty">
              <span class="note">{params().length > 0 ? t('c.fx.pNoMatch') : t('c.fx.noParams')}</span>
              <Show when={hasFilters()}>
                <button title={t('u.pluginFilter')} type="button" class="smallbtn" onClick={() => { setQ(''); setFilter('all'); }}>
                  {t('c.fx.pAll')}
                </button>
              </Show>
            </div>
          }
        >
          <Show
            when={view() === 'knobs'}
            fallback={
              <div class="pbody-list">
                <For each={groups()} keyed={g => g.id}>
                  {g => (
                    <div class="pbody-lgrp" style={{ '--fxc': g().accent }}>
                      <Show when={groups().length > 1}>
                        <div class="pbody-lh">
                          <span class="fxsec-h">{g().title}</span>
                          <span class="pbody-lcnt mono">{g().items.length}</span>
                        </div>
                      </Show>
                      <For each={g().items} keyed={item => item.param.id}>
                        {item => (
                          <PluginListRow
                            item={item}
                            accent={g().accent}
                            target={targetOf(untrack(() => item().param.id))}
                            set={set}
                            holdValue={holdValue}
                            releaseHold={id => held.delete(id)}
                          />
                        )}
                      </For>
                    </div>
                  )}
                </For>
              </div>
            }
          >
            <div class="pbody-grid">
              <For each={groups()} keyed={g => g.id}>
                {g => (
                  <section class="fxsec pbody-sec" style={{ '--fxc': g().accent }}>
                    <div class="pbody-sech">
                      <span class="fxsec-h">{g().title}</span>
                      <Show when={groups().length > 1}>
                        <span class="pbody-lcnt mono">{g().items.length}</span>
                      </Show>
                    </div>
                    <div class="pbody-secb">
                      <For each={g().items} keyed={item => item.param.id}>
                        {item => (
                          <PluginParamControl
                            item={item}
                            accent={g().accent}
                            target={targetOf(untrack(() => item().param.id))}
                            set={set}
                            holdValue={holdValue}
                            releaseHold={id => held.delete(id)}
                          />
                        )}
                      </For>
                    </div>
                  </section>
                )}
              </For>
            </div>
          </Show>
        </Show>
      </div>
    </div>
  );
}

interface ControlProps {
  item: () => GroupedParam;
  accent: string;
  target: AutoTarget;
  set: (id: number, v: number, exact?: boolean) => void;
  holdValue: (id: number, v: number) => number;
  releaseHold: (id: number) => void;
}

/** One parameter rendered in Knobs view: rotary Knob, Segmented pills, LED Toggle, or compact Select. */
function PluginParamControl(props: ControlProps) {
  const id = untrack(() => props.item().param.id);
  const p = () => props.item().param;
  const shortLabel = () => props.item().label;
  const kind = () => pluginControlKind(p());
  const openCtx = (x: number, y: number) =>
    paramMenu(x, y, props.target, () => props.set(id, p().def, true), undefined, { current: p().value, paramLabel: p().name });

  let cap: Tweak | null = null;
  const endDrag = () => {
    cap?.end();
    cap = null;
    props.releaseHold(id);
  };
  onCleanup(endDrag);

  const onStart = () => {
    if (captureArmed()) {
      cap = autoTweak(props.target, p().name, () => null, { current: p().value, paramLabel: p().name });
    } else {
      noteManualTweak(props.target);
    }
  };
  const onMove = (v: number) => {
    if (!cap) return props.set(id, v);
    const snapped = props.holdValue(id, v);
    cap.move(snapped);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const step = keyStep(p(), e.shiftKey);
    if (e.key === 'ArrowUp' || e.key === 'ArrowRight') {
      e.preventDefault(); e.stopPropagation();
      noteManualTweak(props.target);
      props.set(id, clamp(p().value + step, 0, 1));
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowLeft') {
      e.preventDefault(); e.stopPropagation();
      noteManualTweak(props.target);
      props.set(id, clamp(p().value - step, 0, 1));
    } else if (e.key === 'Home') {
      e.preventDefault(); e.stopPropagation();
      props.set(id, 0);
    } else if (e.key === 'End') {
      e.preventDefault(); e.stopPropagation();
      props.set(id, 1);
    } else if (e.key === 'Backspace' || e.key === 'Delete') {
      e.preventDefault(); e.stopPropagation();
      props.set(id, p().def, true);
    }
  };

  return (
    <Show
      when={kind() === 'knob'}
      fallback={
        <Show
          when={kind() === 'segmented'}
          fallback={
            <Show
              when={kind() === 'toggle'}
              fallback={
                <div
                  class={['pbody-cell', 'pbody-selcell', { 'loc-pulse': locateMatches(props.target), auto: isAutomated(props.target) }]}
                  onContextMenu={e => { e.preventDefault(); e.stopPropagation(); openCtx(e.clientX, e.clientY); }}
                >
                  <span class="pbody-clab ell" title={paramTitle(p())}>
                    <Show when={isAutomated(props.target)}><span class="pbody-adot" title={t('d.ui.knob.auto')} /></Show>
                    {shortLabel()}
                  </span>
                  <select
                    class="sel pbody-sel"
                    title={paramTitle(p())}
                    aria-label={p().name}
                    value={String(nearestOption(p()))}
                    onChange={e => props.set(id, p().options![+e.currentTarget.value].value, true)}
                    onKeyDown={e => e.stopPropagation()}
                  >
                    <For each={p().options} keyed={false}>
                      {(o, oi) => <option value={String(oi)}>{o().label}</option>}
                    </For>
                  </select>
                </div>
              }
            >
              <div
                class={['pbody-cell', 'pbody-togcell', { 'loc-pulse': locateMatches(props.target), auto: isAutomated(props.target) }]}
                onContextMenu={e => { e.preventDefault(); e.stopPropagation(); openCtx(e.clientX, e.clientY); }}
              >
                <span class="pbody-clab ell" title={paramTitle(p())}>
                  <Show when={isAutomated(props.target)}><span class="pbody-adot" title={t('d.ui.knob.auto')} /></Show>
                  {shortLabel()}
                </span>
                <button
                  type="button"
                  role="switch"
                  aria-checked={p().value >= 0.5 ? 'true' : 'false'}
                  aria-label={p().name}
                  class={['pbody-tog', { on: p().value >= 0.5 }]}
                  style={{ '--tog-c': props.accent }}
                  title={paramTitle(p())}
                  onClick={() => { noteManualTweak(props.target); props.set(id, p().value >= 0.5 ? 0 : 1); }}
                >
                  <span class="pbody-led" />
                  <span>{p().value >= 0.5 ? t('c.fx.pOn') : t('c.fx.pOff')}</span>
                </button>
              </div>
            </Show>
          }
        >
          <div class={['pbody-cell', 'pbody-segcell', { auto: isAutomated(props.target) }]}>
            <Segmented
              label={shortLabel()}
              options={(p().options ?? []).map(o => o.label)}
              value={() => nearestOption(p())}
              pick={i => { noteManualTweak(props.target); props.set(id, p().options![i].value, true); }}
              small
              color={props.accent}
              title={paramTitle(p())}
              locate={() => locateMatches(props.target)}
              onMenu={openCtx}
            />
          </div>
        </Show>
      }
    >
      <div
        class={['pbody-cell', 'pbody-knobcell', { mod: isParamModified(p()) }]}
        role="slider"
        tabindex={0}
        title={paramTitle(p())}
        aria-label={p().name}
        aria-valuemin={0}
        aria-valuemax={1}
        aria-valuenow={Number(p().value.toFixed(4))}
        aria-valuetext={p().display}
        onKeyDown={onKeyDown}
        onContextMenu={e => { e.preventDefault(); e.stopPropagation(); openCtx(e.clientX, e.clientY); }}
      >
        <Knob
          key={`plg:${id}`}
          label={shortLabel()}
          title={paramTitle(p())}
          t={() => p().value}
          zero={() => paramZero(p())}
          text={() => p().display}
          color={props.accent}
          size="md"
          automated={() => isAutomated(props.target)}
          overridden={() => isOverridden(props.target)}
          locate={() => locateMatches(props.target)}
          onStart={onStart}
          onChange={onMove}
          onEnd={endDrag}
          onReset={() => props.set(id, p().def, true)}
          onWheel={v => {
            if (v === p().value) return;
            noteManualTweak(props.target);
            const step = !p().log && p().steps && p().steps! > 1 ? 1 / (p().steps! - 1) : 0;
            if (step > 0) {
              const dir = v > p().value ? 1 : -1;
              props.set(id, clamp(p().value + dir * step, 0, 1));
            } else {
              props.set(id, v);
            }
          }}
          onMenu={openCtx}
        />
      </div>
    </Show>
  );
}

/** One parameter rendered in List view: compact horizontal DAW bar fader (no native browser slider). */
function PluginListRow(props: ControlProps) {
  const id = untrack(() => props.item().param.id);
  const p = () => props.item().param;
  const shortLabel = () => props.item().label;
  const kind = () => pluginControlKind(p());
  const openCtx = (x: number, y: number) =>
    paramMenu(x, y, props.target, () => props.set(id, p().def, true), undefined, { current: p().value, paramLabel: p().name });

  let cap: Tweak | null = null;
  const endDrag = () => {
    cap?.end();
    cap = null;
    props.releaseHold(id);
  };
  onCleanup(endDrag);

  const onMove = (v: number) => {
    if (!cap) return props.set(id, v);
    const snapped = props.holdValue(id, v);
    cap.move(snapped);
  };

  const barDown = (e: PointerEvent) => {
    e.stopPropagation();
    if (e.button === 2) { e.preventDefault(); openCtx(e.clientX, e.clientY); return; }
    const el = e.currentTarget as HTMLElement;
    const reset = () => { props.set(id, p().def, true); resetAccent(el); };
    if (e.button === 1 || (e.button === 0 && e.altKey)) { e.preventDefault(); reset(); return; }
    if (e.button !== 0) return;
    e.preventDefault();
    if (knobDblPress('pbar:' + id)) { reset(); return; }
    if (captureArmed()) cap = autoTweak(props.target, p().name, () => null, { current: p().value, paramLabel: p().name });
    else noteManualTweak(props.target);

    const rect = el.getBoundingClientRect();
    let value = rect.width > 0 ? clamp((e.clientX - rect.left) / rect.width, 0, 1) : p().value;
    onMove(value);
    lockDrag(
      e,
      el,
      dx => {
        const travel = Math.max(rect.width, 160);
        const next = clamp(value + dx / travel, 0, 1);
        if (next === value) return;
        value = next;
        onMove(value);
      },
      endDrag,
      { key: 'pbar:' + id },
    );
  };

  const barWheel = (e: WheelEvent) => {
    const d = e.deltaY || e.deltaX;
    if (!d) return;
    e.preventDefault(); e.stopPropagation();
    noteManualTweak(props.target);
    const step = !p().log && p().steps && p().steps! > 1 ? 1 / (p().steps! - 1) : (e.shiftKey ? 0.004 : 0.02);
    props.set(id, clamp(p().value + (d < 0 ? 1 : -1) * step, 0, 1));
  };

  const barKey = (e: KeyboardEvent) => {
    const step = keyStep(p(), e.shiftKey);
    if (e.key === 'ArrowRight' || e.key === 'ArrowUp') { e.preventDefault(); e.stopPropagation(); props.set(id, clamp(p().value + step, 0, 1)); }
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') { e.preventDefault(); e.stopPropagation(); props.set(id, clamp(p().value - step, 0, 1)); }
    else if (e.key === 'Home') { e.preventDefault(); e.stopPropagation(); props.set(id, 0); }
    else if (e.key === 'End') { e.preventDefault(); e.stopPropagation(); props.set(id, 1); }
    else if (e.key === 'Backspace' || e.key === 'Delete') { e.preventDefault(); e.stopPropagation(); props.set(id, p().def, true); }
  };

  const fillStyle = () => {
    const v = clamp(p().value, 0, 1);
    const z = paramZero(p());
    const lo = Math.min(v, z) * 100;
    const w = Math.abs(v - z) * 100;
    return { left: `${lo}%`, width: `${w}%`, background: props.accent };
  };

  return (
    <div
      class={['vparam', 'pbody-row', { 'loc-pulse': locateMatches(props.target), mod: isParamModified(p()) }]}
      onContextMenu={e => { e.preventDefault(); e.stopPropagation(); openCtx(e.clientX, e.clientY); }}
    >
      <span class="pbody-rname ell" title={paramTitle(p())}>
        <Show when={isAutomated(props.target)}><span class="pbody-adot" title={t('d.ui.knob.auto')} /></Show>
        {shortLabel()}
      </span>

      <Show
        when={kind() === 'knob'}
        fallback={
          <Show
            when={kind() === 'toggle'}
            fallback={
              <Show
                when={kind() === 'segmented'}
                fallback={
                  <select
                    class="sel pbody-sel"
                    title={paramTitle(p())}
                    aria-label={p().name}
                    value={String(nearestOption(p()))}
                    onChange={e => props.set(id, p().options![+e.currentTarget.value].value)}
                    onKeyDown={e => e.stopPropagation()}
                  >
                    <For each={p().options} keyed={false}>
                      {(o, oi) => <option value={String(oi)}>{o().label}</option>}
                    </For>
                  </select>
                }
              >
                <Segmented
                  options={(p().options ?? []).map(o => o.label)}
                  value={() => nearestOption(p())}
                  pick={i => { noteManualTweak(props.target); props.set(id, p().options![i].value); }}
                  small
                  color={props.accent}
                  title={paramTitle(p())}
                  onMenu={openCtx}
                />
              </Show>
            }
          >
            <button
              type="button"
              role="switch"
              aria-checked={p().value >= 0.5 ? 'true' : 'false'}
              title={paramTitle(p())}
              aria-label={p().name}
              class={['pbody-tog', 'compact', { on: p().value >= 0.5 }]}
              style={{ '--tog-c': props.accent }}
              onClick={() => { noteManualTweak(props.target); props.set(id, p().value >= 0.5 ? 0 : 1); }}
            >
              <span class="pbody-led" />
              <span>{p().value >= 0.5 ? t('c.fx.pOn') : t('c.fx.pOff')}</span>
            </button>
          </Show>
        }
      >
        <div
          class="pbody-barctrl"
          role="slider"
          tabindex={0}
          aria-label={p().name}
          aria-valuemin={0}
          aria-valuemax={1}
          aria-valuenow={Number(p().value.toFixed(4))}
          aria-valuetext={p().display}
          data-step={sliderStep(p())}
          title={paramTitle(p())}
          onPointerDown={barDown}
          onWheel={barWheel}
          onKeyDown={barKey}
        >
          <div class="pbody-barfill" style={fillStyle()} />
          <div class="pbody-barthumb" style={{ left: `${clamp(p().value, 0, 1) * 100}%`, background: props.accent }} />
        </div>
      </Show>

      <span
        class={['mono', 'ell', 'pbody-rval', { auto: isAutomated(props.target), ovr: !isAutomated(props.target) && isOverridden(props.target) }]}
        title={isAutomated(props.target) ? t('d.ui.knob.auto') : p().display}
      >
        {p().display}
      </span>
    </div>
  );
}
