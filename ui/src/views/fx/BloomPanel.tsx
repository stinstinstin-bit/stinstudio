import { skin } from '../../lib/color';
import { openChoice } from '../../ui/SelectPopup';
// Bloom's controls: not a grid of knobs. The four macros live on a pad (Motion × Density) and two
// ribbons (Pitch, Space); each stage is one row — its name switches it, a bar sets how much of it
// you hear, scrub fields set its details (drag up/down or sideways, wheel, arrows, double-click
// = default) and chips pick its modes. The Pulse row draws the shape it plays.
import { Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import type { Fx, Id, ParamDef } from '../../api/types';
import { clamp } from '../../lib/format';
import { t, tName, type TranslationKey } from '../../lib/i18n';
import { paramTip } from '../../lib/paramHelp';
import { NOTE_NAMES } from '../../lib/pitch';
import { knobVal, paramDefs, pFmt, pNorm } from '../../lib/presets';
import { bloomEff, bloomKey } from '../../lib/bloom';
import * as A from '../../state/actions';
import { autoDisplay, autoTweak, autoWheel, captureArmed, isAutomated, noteManualTweak, paramMenu, type Tweak } from '../../state/automation';
import { commit, Gesture } from '../../state/edit';
import { findFx, plain, S } from '../../state/store';
import { openMenu, say } from '../../state/ui';
import { dblCheck, track } from '../../ui/drag';
import { DropdownArrow, FXMETA } from '../../ui/icons';
import { Knob } from '../../ui/Knob';
import { BLOOM_COLORS } from './bloom';

const defOf = (fx: Fx, id: string) => paramDefs(S.catalog, fx.type).find(p => p.id === id);
const cur = (fxId: Id) => findFx(fxId)?.f;
function put(fxId: Id, kv: Record<string, number>) {
  const f = cur(fxId); if (!f) return null;
  return A.fxOp({ ...plain(f), params: { ...plain(f.params), ...kv } });
}
const target = (fxId: Id, id: string) => ({ kind: 'fx' as const, fxId, param: id });
const valOf = (fxId: Id, p: ParamDef) => autoDisplay(target(fxId, p.id)) ?? cur(fxId)?.params[p.id] ?? p.def;
const L = (s: string) => (s.startsWith('c.') ? t(s as TranslationKey) : s);

/** Drag a normalised value: vertical and sideways both count, Shift is fine. */
function dragNorm(e: PointerEvent, fxId: Id, p: ParamDef, label: string) {
  const start = pNorm(p, valOf(fxId, p)), x0 = e.clientX, y0 = e.clientY;
  const mk = (n: number) => { const op = put(fxId, { [p.id]: knobVal(p, n) }); return op ? [op] : null; };
  const g = autoTweak(target(fxId, p.id), label, mk);
  track(ev => {
    const n = clamp(start + ((ev.clientX - x0) - (ev.clientY - y0)) / (ev.shiftKey ? 900 : 180), 0, 1);
    g.move(n);
    say(label + ' ' + pFmt(p, knobVal(p, n)));
  }, () => g.end(), 'ns-resize');
}

function wheelNorm(e: WheelEvent, fxId: Id, p: ParamDef, label: string) {
  e.preventDefault();
  const n = clamp(pNorm(p, valOf(fxId, p)) - Math.sign(e.deltaY) * (e.shiftKey ? 0.005 : 0.025), 0, 1);
  autoWheel(target(fxId, p.id), 'bl' + fxId + p.id, label, n, m => { const op = put(fxId, { [p.id]: knobVal(p, m) }); return op ? [op] : null; });
  say(label + ' ' + pFmt(p, knobVal(p, n)));
}

/** Arrow keys step a value (Shift: bigger steps), through the same automation-aware path as the
 *  wheel: they record while automation recording is armed and take over from a playing envelope. */
function stepNorm(fxId: Id, p: ParamDef, label: string, d: number, big: boolean) {
  const n = clamp(pNorm(p, valOf(fxId, p)) + d * (big ? 0.1 : 0.01), 0, 1);
  autoWheel(target(fxId, p.id), 'blk' + fxId + p.id, label, n, m => { const op = put(fxId, { [p.id]: knobVal(p, m) }); return op ? [op] : null; });
  say(label + ' ' + pFmt(p, knobVal(p, n)));
}

function keyNorm(e: KeyboardEvent, fxId: Id, p: ParamDef, label: string) {
  const d = e.key === 'ArrowUp' || e.key === 'ArrowRight' ? 1 : e.key === 'ArrowDown' || e.key === 'ArrowLeft' ? -1 : 0;
  if (!d) return;
  e.preventDefault();
  stepNorm(fxId, p, label, d, e.shiftKey);
}

const reset = (fxId: Id, p: ParamDef, label: string) => { const op = put(fxId, { [p.id]: p.def }); if (op) commit([op], label); };

/** A value you scrub: label, value, and a hairline showing where it sits in its range. */
function Field(props: { fx: Fx; id: string; label?: string }) {
  const p = () => defOf(props.fx, props.id);
  return (
    <Show when={p()}>{pd => {
      const label = () => props.label ? L(props.label) : tName(pd().label);
      const v = () => valOf(props.fx.id, pd());
      const n = () => clamp(pNorm(pd(), v()), 0, 1);
      const bip = () => pd().min < 0 && pd().max > 0 && !pd().log;
      return (
        <div class={['bl-field', { auto: isAutomated(target(props.fx.id, pd().id)) }]} tabindex={0} role="slider" aria-label={label()} title={paramTip('bloom', pd().id, label())}
          aria-valuemin={pd().min} aria-valuemax={pd().max} aria-valuenow={v()} aria-valuetext={pFmt(pd(), v())} data-param={pd().id}
          onPointerDown={e => { if (e.button !== 0) return; e.preventDefault(); (e.currentTarget as HTMLElement).focus(); if (dblCheck('blf' + props.fx.id + pd().id)) { reset(props.fx.id, pd(), label()); return; } dragNorm(e, props.fx.id, pd(), label()); }}
          onWheel={e => wheelNorm(e, props.fx.id, pd(), label())}
          onKeyDown={e => keyNorm(e, props.fx.id, pd(), label())}
          onContextMenu={e => { e.preventDefault(); paramMenu(e.clientX, e.clientY, target(props.fx.id, pd().id), () => reset(props.fx.id, pd(), label()), FXMETA.bloom.color); }}>
          <span class="bl-flab">{label()}</span>
          <span class="bl-fval">{pFmt(pd(), v())}</span>
          <span class="bl-fline"><i style={bip() ? { left: Math.min(50, n() * 100) + '%', width: Math.abs(n() - 0.5) * 100 + '%' } : { width: n() * 100 + '%' }} /></span>
        </div>
      );
    }}</Show>
  );
}

/** The one control that matters most in a group, as a knob. */
function PKnob(props: { fx: Fx; id: string; label: string; color: string }) {
  const p = () => defOf(props.fx, props.id);
  return (
    <Show when={p()}>{pd => {
      const label = () => L(props.label);
      const v = () => valOf(props.fx.id, pd());
      let g: ReturnType<typeof autoTweak> | null = null;
      const mk = (n: number) => { const op = put(props.fx.id, { [pd().id]: knobVal(pd(), n) }); return op ? [op] : null; };
      return (
        <div class="bl-knob" data-param={pd().id}>
          <Knob key={'bl' + props.fx.id + pd().id} label={label()} size="md" color={skin(props.color)} title={paramTip('bloom', pd().id, label(), t('d.ui.knob.tip'))}
            t={() => clamp(pNorm(pd(), v()), 0, 1)} text={() => pFmt(pd(), v())}
            automated={() => isAutomated(target(props.fx.id, pd().id))}
            onStart={() => { g = autoTweak(target(props.fx.id, pd().id), label(), mk); }}
            onChange={n => { g?.move(n); say(label() + ' ' + pFmt(pd(), knobVal(pd(), n))); }}
            onEnd={() => { g?.end(); g = null; }}
            onReset={() => reset(props.fx.id, pd(), label())}
            onWheel={n => { autoWheel(target(props.fx.id, pd().id), 'blk' + props.fx.id + pd().id, label(), n, mk); say(label() + ' ' + pFmt(pd(), knobVal(pd(), n))); }}
            onMenu={(x, y) => paramMenu(x, y, target(props.fx.id, pd().id), () => reset(props.fx.id, pd(), label()), props.color)} />
        </div>
      );
    }}</Show>
  );
}

/** A choice as a chip: shows the current option, opens the list. */
function Chip(props: { fx: Fx; id: string; labels?: string[]; title?: string; tag?: string }) {
  const p = () => defOf(props.fx, props.id);
  return (
    <Show when={p()}>{pd => {
      const labels = () => (props.labels ?? pd().options!).map(s => (s.startsWith('c.') ? L(s) : tName(s)));
      const i = () => clamp(Math.round(valOf(props.fx.id, pd())), 0, labels().length - 1);
      return (
        <button aria-haspopup="listbox" class="bl-chip" data-param={pd().id} title={props.title ?? paramTip('bloom', pd().id, tName(pd().label))}
          onClick={e => {
            openChoice(e, [{ t: 'title', label: tName(pd().label) }, ...labels().map((label, k) => ({ t: 'item' as const, label, checked: k === i(),
              act: () => { const op = put(props.fx.id, { [pd().id]: k }); if (op) commit([op], tName(pd().label)); say(tName(pd().label) + ': ' + label); } }))]);
          }}
          onContextMenu={e => { e.preventDefault(); paramMenu(e.clientX, e.clientY, target(props.fx.id, pd().id), () => reset(props.fx.id, pd(), tName(pd().label)), FXMETA.bloom.color); }}>
          <Show when={props.tag}><span class="bl-ctag">{props.tag}</span></Show>{labels()[i()]}<DropdownArrow />
        </button>
      );
    }}</Show>
  );
}

/** How much of a stage you hear: a bar you click or drag to; its name beside it switches it. */
const lastMix = new Map<string, number>();
function StageHead(props: { fx: Fx; id: string; name: TranslationKey; color: string }) {
  const p = () => defOf(props.fx, props.id)!;
  const v = () => valOf(props.fx.id, p());
  const on = () => v() > 0;
  let bar!: HTMLDivElement;
  const toggle = () => {
    const key = props.fx.id + props.id;
    if (on()) lastMix.set(key, v());
    const nv = on() ? 0 : lastMix.get(key) ?? 100;
    const op = put(props.fx.id, { [props.id]: nv }); if (op) commit([op], t(props.name));
    say(t(props.name) + ': ' + (nv ? Math.round(nv) + ' %' : t('c.fx.pt.off')));
  };
  const at = (e: PointerEvent) => { const r = bar.getBoundingClientRect(); return clamp((e.clientX - r.left) / r.width, 0, 1); };
  return (
    <div class="bl-head" style={{ '--blc': skin(props.color) }}>
      <button class={['bl-name', { on: on() }]} onClick={toggle} title={t('c.fx.bl.stageTip')} data-stage={props.id}>{t(props.name)}</button>
      <div class="bl-bar" ref={bar} title={paramTip('bloom', props.id, t(props.name))} role="slider" tabindex={0} aria-label={t(props.name)} aria-valuemin={0} aria-valuemax={100} aria-valuenow={v()} data-param={props.id}
        onPointerDown={e => {
          if (e.button !== 0) return; e.preventDefault();
          if (dblCheck('blb' + props.fx.id + props.id)) { reset(props.fx.id, p(), t(props.name)); return; }
          const g = autoTweak(target(props.fx.id, props.id), t(props.name), n => { const op = put(props.fx.id, { [props.id]: knobVal(p(), n) }); return op ? [op] : null; });
          g.move(at(e)); track(ev => g.move(at(ev)), () => g.end(), 'ew-resize');
        }}
        onWheel={e => wheelNorm(e, props.fx.id, p(), t(props.name))}
        onKeyDown={e => keyNorm(e, props.fx.id, p(), t(props.name))}
        onContextMenu={e => { e.preventDefault(); paramMenu(e.clientX, e.clientY, target(props.fx.id, props.id), () => reset(props.fx.id, p(), t(props.name)), props.color); }}>
        <i style={{ width: clamp(v(), 0, 100) + '%' }} /><span>{Math.round(v())}%</span>
      </div>
    </div>
  );
}

/** Motion × Density on a pad (one gesture moves both, double-click centres), Pitch and Space on
 *  ribbons beside it. All four are bipolar: the centre is the preset as designed. */
function Macros(props: { fx: Fx }) {
  let pad!: HTMLDivElement;
  // what plays: an automation envelope's value while one drives the macro
  const val = (id: string) => autoDisplay(target(props.fx.id, id)) ?? cur(props.fx.id)?.params[id] ?? 0;
  const padDown = (e: PointerEvent) => {
    if (e.button !== 0) return; e.preventDefault();
    pad.focus();
    if (dblCheck('blpad' + props.fx.id)) { const op = put(props.fx.id, { motion: 0, density: 0 }); if (op) commit([op], t('c.fx.bl.pad')); return; }
    const r = pad.getBoundingClientRect(), label = t('c.fx.bl.pad');
    // armed: each axis records its own envelope; otherwise one undo step moves both, and both
    // take over from any automation playing on them
    let caps: [Tweak, Tweak] | null = null, g: Gesture | null = null;
    if (captureArmed()) caps = [autoTweak(target(props.fx.id, 'motion'), t('c.fx.bl.mMotion'), () => null), autoTweak(target(props.fx.id, 'density'), t('c.fx.bl.mDensity'), () => null)];
    else {
      noteManualTweak(target(props.fx.id, 'motion'));
      noteManualTweak(target(props.fx.id, 'density'));
      g = new Gesture(label);
    }
    const at = (ev: PointerEvent) => {
      const m = Math.round(clamp(((ev.clientX - r.left) / r.width) * 200 - 100, -100, 100));
      const d = Math.round(clamp((1 - (ev.clientY - r.top) / r.height) * 200 - 100, -100, 100));
      if (caps) { caps[0].move((m + 100) / 200); caps[1].move((d + 100) / 200); }
      else { const op = put(props.fx.id, { motion: m, density: d }); if (op) g!.update([op]); }
      say(t('c.fx.bl.padSay', { m, d }));
    };
    at(e); track(at, () => { caps?.forEach(c => c.end()); g?.end(); }, 'grabbing');
  };
  // ←/→ Motion, ↑/↓ Density (Shift: bigger steps)
  const padKey = (e: KeyboardEvent) => {
    const id = e.key === 'ArrowLeft' || e.key === 'ArrowRight' ? 'motion' : e.key === 'ArrowUp' || e.key === 'ArrowDown' ? 'density' : null;
    if (!id) return;
    e.preventDefault();
    const p = defOf(props.fx, id); if (!p) return;
    stepNorm(props.fx.id, p, t(id === 'motion' ? 'c.fx.bl.mMotion' : 'c.fx.bl.mDensity'), e.key === 'ArrowRight' || e.key === 'ArrowUp' ? 1 : -1, e.shiftKey);
  };
  const sgn = (v: number) => (v > 0 ? '+' : '') + Math.round(v);
  const Ribbon = (rp: { id: string; label: TranslationKey; lo: TranslationKey; hi: TranslationKey }) => {
    let el!: HTMLDivElement;
    const p = () => defOf(props.fx, rp.id)!;
    const down = (e: PointerEvent) => {
      if (e.button !== 0) return; e.preventDefault();
      if (dblCheck('blr' + props.fx.id + rp.id)) { reset(props.fx.id, p(), t(rp.label)); return; }
      const r = el.getBoundingClientRect();
      const n = (ev: PointerEvent) => clamp(1 - (ev.clientY - r.top) / r.height, 0, 1);
      const g = autoTweak(target(props.fx.id, rp.id), t(rp.label), m => { const op = put(props.fx.id, { [rp.id]: Math.round(knobVal(p(), m)) }); return op ? [op] : null; });
      g.move(n(e)); track(ev => { g.move(n(ev)); say(t(rp.label) + ' ' + Math.round(val(rp.id)) + ' %'); }, () => g.end(), 'ns-resize');
    };
    const v = () => val(rp.id);
    return (
      <div class="bl-rib-wrap">
        <span class="bl-end">{t(rp.hi)}</span>
        <div class="bl-rib" ref={el} title={paramTip('bloom', rp.id, t(rp.label))} role="slider" tabindex={0} aria-label={t(rp.label)} aria-valuemin={-100} aria-valuemax={100} aria-valuenow={v()} data-param={rp.id}
          onPointerDown={down} onWheel={e => wheelNorm(e, props.fx.id, p(), t(rp.label))} onKeyDown={e => keyNorm(e, props.fx.id, p(), t(rp.label))}
          onContextMenu={e => { e.preventDefault(); paramMenu(e.clientX, e.clientY, target(props.fx.id, rp.id), () => reset(props.fx.id, p(), t(rp.label)), FXMETA.bloom.color); }}>
          <i style={v() >= 0 ? { bottom: '50%', height: v() / 2 + '%' } : { top: '50%', height: -v() / 2 + '%' }} />
        </div>
        <span class="bl-end">{t(rp.lo)}</span>
        <span class="bl-rlab">{t(rp.label)} <b>{(v() > 0 ? '+' : '') + Math.round(v())}</b></span>
      </div>
    );
  };
  return (
    <div class="bl-macros">
      <div class="bl-padwrap">
        <span class="bl-rlab">{t('c.fx.bl.mMotion')} · {t('c.fx.bl.mDensity')}</span>
        <div class="bl-pad" ref={pad} onPointerDown={padDown} onKeyDown={padKey} data-bloom-pad tabindex={0} role="slider" aria-label={t('c.fx.bl.pad')}
          aria-valuemin={-100} aria-valuemax={100} aria-valuenow={Math.round(val('motion'))} aria-valuetext={t('c.fx.bl.padSay', { m: sgn(val('motion')), d: sgn(val('density')) })} title={t('c.fx.bl.padTip')}
          onContextMenu={e => {
            e.preventDefault();
            const { clientX: x, clientY: y } = e;
            // two macros on one surface: pick which one to automate or reset
            const item = (id: 'motion' | 'density', key: TranslationKey) => ({ t: 'item' as const, label: t(key) + '…',
              act: () => queueMicrotask(() => paramMenu(x, y, target(props.fx.id, id), () => { const p = defOf(props.fx, id); if (p) reset(props.fx.id, p, t(key)); }, FXMETA.bloom.color)) });
            openMenu(x, y, [{ t: 'title', label: t('c.fx.bl.pad') }, item('motion', 'c.fx.bl.mMotion'), item('density', 'c.fx.bl.mDensity')], 180);
          }}>
          <i class="bl-puck" style={{ left: (val('motion') + 100) / 2 + '%', top: (100 - val('density')) / 2 + '%' }} />
          <span class="bl-pc tl">{t('c.fx.end.dense')}</span><span class="bl-pc bl">{t('c.fx.end.sparse')}</span>
          <span class="bl-pc br">{t('c.fx.end.moving')} →</span>
          <span class="bl-padval">{sgn(val('motion'))} · {sgn(val('density'))}</span>
        </div>
      </div>
      <Ribbon id="pitch" label="c.fx.bl.mPitch" lo="c.fx.end.plain" hi="c.fx.end.harmonic" />
      <Ribbon id="space" label="c.fx.bl.mSpace" lo="c.fx.end.close" hi="c.fx.end.vast" />
    </div>
  );
}

/** The Pulse's shape, one cycle, as it will move its target. */
function PulseShape(props: { fx: Fx }) {
  const path = () => {
    const sh = Math.round(props.fx.params.lshape ?? 0), depth = (props.fx.params.ldepth ?? 50) / 100;
    const pts: string[] = [];
    for (let i = 0; i <= 40; i++) {
      const ph = i / 40;
      const u = sh === 0 ? 0.5 - 0.5 * Math.cos(2 * Math.PI * ph) : sh === 1 ? 1 - Math.abs(2 * ph - 1) : sh === 2 ? 1 - ph : sh === 3 ? (ph < 0.5 ? 1 : 0) : [0.7, 0.2, 0.9, 0.4][Math.min(3, Math.floor(ph * 4))];
      pts.push((i * 1.5).toFixed(1) + ',' + (17 - (1 - depth + depth * u) * 15).toFixed(1));
    }
    return 'M' + pts.join(' L');
  };
  return <svg class="bl-wave" width="60" height="18" viewBox="0 0 60 18" aria-hidden="true"><path d={path()} /></svg>;
}

export function BloomPanel(props: { fx: Fx }): JSX.Element {
  const fx = () => props.fx;
  const e = () => bloomEff(props.fx.params);
  const synced = () => (props.fx.params.gsync ?? 0) >= 0.5;
  const ssynced = () => (props.fx.params.ssync ?? 0) >= 0.5;
  const pulsing = () => (props.fx.params.lrate ?? 0) >= 0.5;
  const tuned = () => {
    const k = bloomKey(e(), S.project.key, S.project.scale ?? 1);
    return k.none ? t('c.fx.bl.noKey') : NOTE_NAMES[k.key] + ' ' + t((['c.fx.bl.sc0', 'c.fx.bl.sc1', 'c.fx.bl.sc2', 'c.fx.bl.sc3', 'c.fx.bl.sc4'] as const)[k.scale]);
  };
  const on = (id: string) => (props.fx.params[id] ?? 0) > 0;
  return (
    <div class="bl-panel" style={{ '--fxc': skin(FXMETA.bloom.color) }}>
      <Macros fx={fx()} />
      <div class="bl-main">
        <div class="bl-cards">
          <section class={['bl-card', { off: !on('gmix') }]} style={{ '--blc': BLOOM_COLORS[0] }}>
            <StageHead fx={fx()} id="gmix" name="c.fx.sec.grains" color={BLOOM_COLORS[0]} />
            <div class="bl-chips">
              <Chip fx={fx()} id="gsync" tag={t('c.fx.bl.tSync')} labels={['c.fx.bl.free', '1/32', '1/16', '1/8', '1/4', '1/2', 'c.fx.bl.bar']} />
              <Chip fx={fx()} id="gpmode" labels={['c.fx.bl.pm0', 'c.fx.bl.pm1', 'c.fx.bl.pm2', 'c.fx.bl.pm3', 'c.fx.bl.pm4']} />
              <button class={['bl-chip', 'bl-hold', { on: (props.fx.params.ghold ?? 0) >= 0.5 }]} data-param="ghold" title={t('c.fx.bl.holdTip')}
                onClick={() => { const v = (props.fx.params.ghold ?? 0) >= 0.5 ? 0 : 1; const op = put(props.fx.id, { ghold: v }); if (op) commit([op], t('c.fx.bl.hold')); }}>{t('c.fx.bl.hold')}</button>
            </div>
            <div class="bl-body">
              <PKnob fx={fx()} id="gsize" label="c.fx.bl.fSize" color={BLOOM_COLORS[0]} />
              <div class="bl-grid">
                <Show when={!synced()} fallback={<Field fx={fx()} id="gpitch" label="c.fx.bl.fPitch" />}><Field fx={fx()} id="gdens" label="c.fx.bl.fRate" /></Show>
                <Field fx={fx()} id="gspray" label="c.fx.bl.fSpray" />
                <Field fx={fx()} id="gpspray" label="c.fx.bl.fPspray" />
                <Field fx={fx()} id="grev" label="c.fx.bl.fRev" />
                <Field fx={fx()} id="gfb" label="c.fx.bl.fFb" />
                <Field fx={fx()} id="gpan" label="c.fx.bl.fPan" />
              </div>
            </div>
          </section>
          <section class={['bl-card', { off: !on('rmix') }]} style={{ '--blc': BLOOM_COLORS[1] }}>
            <StageHead fx={fx()} id="rmix" name="c.fx.sec.resonate" color={BLOOM_COLORS[1]} />
            <div class="bl-chips">
              <Chip fx={fx()} id="rkey" tag={t('c.fx.bl.tKey')} labels={['c.fx.bl.song', ...NOTE_NAMES]} title={t('c.fx.bl.keyTip')} />
              <Chip fx={fx()} id="rscale" labels={['c.fx.bl.song', 'c.fx.bl.sc0', 'c.fx.bl.sc1', 'c.fx.bl.sc2', 'c.fx.bl.sc3', 'c.fx.bl.sc4']} title={t('c.fx.bl.keyTip')} />
              <Chip fx={fx()} id="rvoice" labels={['c.fx.bl.v0', 'c.fx.bl.v1', 'c.fx.bl.v2']} />
            </div>
            <div class="bl-tuned" data-bloom-tuned title={t('c.fx.bl.keyTip')}>{t('c.fx.bl.tunedTo', { k: tuned() })}</div>
            <div class="bl-body">
              <PKnob fx={fx()} id="rdecay" label="c.fx.bl.fDecay" color={BLOOM_COLORS[1]} />
              <div class="bl-grid">
                <Field fx={fx()} id="rbright" label="c.fx.bl.fBright" />
                <Field fx={fx()} id="rinharm" label="c.fx.bl.fInharm" />
              </div>
            </div>
          </section>
          <section class={['bl-card', { off: !on('smix') }]} style={{ '--blc': BLOOM_COLORS[2] }}>
            <StageHead fx={fx()} id="smix" name="c.fx.sec.shimmer" color={BLOOM_COLORS[2]} />
            <div class="bl-chips">
              <Chip fx={fx()} id="spitch" labels={['+12', '+7', '−12', '+24', '±12', 'c.fx.bl.det', 'c.fx.bl.rev']} />
              <Chip fx={fx()} id="ssync" tag={t('c.fx.bl.tSync')} labels={['c.fx.bl.free', '1/16', '1/8', '1/8.', '1/4', '1/4.', '1/2']} />
            </div>
            <div class="bl-body">
              <PKnob fx={fx()} id="sfb" label="c.fx.bl.fFb" color={BLOOM_COLORS[2]} />
              <div class="bl-grid">
                <Field fx={fx()} id="samt" label="c.fx.bl.fShift" />
                <Show when={!ssynced()}><Field fx={fx()} id="stime" label="c.fx.bl.fTime" /></Show>
                <Field fx={fx()} id="sdiff" label="c.fx.bl.fDiff" />
                <Field fx={fx()} id="sdamp" label="c.fx.bl.fDamp" />
              </div>
            </div>
          </section>
        </div>
        <div class="bl-strip">
          <div class="bl-group">
            <span class="bl-sub">{t('c.fx.sec.pulse')}</span>
            <Chip fx={fx()} id="lrate" labels={['c.fx.bl.off', '1/16', '1/8', '1/4', '1/2', 'c.fx.bl.bar', 'c.fx.bl.bars2']} />
            <Show when={pulsing()}>
              <Chip fx={fx()} id="ltarget" tag="→" labels={['c.fx.bl.lt0', 'c.fx.bl.lt1', 'c.fx.bl.lt2', 'c.fx.bl.lt3']} />
              <Chip fx={fx()} id="lshape" labels={['c.fx.bl.ls0', 'c.fx.bl.ls1', 'c.fx.bl.ls2', 'c.fx.bl.ls3', 'c.fx.bl.ls4']} />
              <PulseShape fx={fx()} />
              <Field fx={fx()} id="ldepth" label="c.fx.bl.fDepth" />
            </Show>
          </div>
          <div class="bl-group">
            <span class="bl-sub">{t('c.fx.sec.color')}</span>
            <PKnob fx={fx()} id="fcut" label="c.fx.bl.fFilter" color={skin(FXMETA.bloom.color)} />
            <Field fx={fx()} id="fres" label="c.fx.bl.fRes" />
            <Field fx={fx()} id="drive" label="c.fx.bl.fDrive" />
          </div>
          <div class="bl-group">
            <span class="bl-sub">{t('c.fx.bl.out')}</span>
            <Field fx={fx()} id="lowcut" label="c.fx.bl.fLow" />
            <Field fx={fx()} id="highcut" label="c.fx.bl.fHigh" />
            <Field fx={fx()} id="duck" label="c.fx.bl.fDuck" />
            <Chip fx={fx()} id="route" labels={['c.fx.bl.r0', 'c.fx.bl.r1', 'c.fx.bl.r2']} title={t('c.fx.bl.routeTip')} />
          </div>
        </div>
      </div>
    </div>
  );
}
