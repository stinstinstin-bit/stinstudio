// A rack's eight macros and what the chosen one controls: the same for racks of channels and of effects.
import { skin } from '../lib/color';
import { For, Show } from 'solid-js';
import { CC_CURVES, type MacroMap, type Op } from '../api/types';
import { targetKey, targetLabel } from '../lib/automation';
import { clamp } from '../lib/format';
import { t, type TranslationKey } from '../lib/i18n';
import { createSignal } from '../lib/reactive';
import { MACRO_NAME_MAX } from '../lib/stinRack';
import { autoDisplay, autoTweak, autoWheel, isAutomated, isOverridden, paramMenu, type Tweak } from '../state/automation';
import { commit, Gesture, wheelEdit } from '../state/edit';
import { locateMatches } from '../state/locate';
import { macroName, macroOps, macroPatch, setMacro, unmap, type MacroHost } from '../state/racks';
import { S } from '../state/store';
import { openRename, say } from '../state/ui';
import { Knob, NumField, parseNum } from '../ui/Knob';

export const pctText = (v: number) => Math.round(v * 100) + '%';
export const pctParse = (s: string) => { const n = parseNum(s); return n == null ? null : n / 100; };

/** A number of a rack, edited as one undo step per drag. */
export function RackNum(p: { label: TranslationKey; value: () => number; text: (v: number) => string; parse: (s: string) => number | null; step: number; lo: () => number; hi: () => number; write: (v: number) => Op | void; width?: number; k: string }) {
  let g: Gesture | null = null;
  const op = (v: number) => p.write(clamp(v, p.lo(), p.hi()));
  return <NumField title={t('u.rackNum')} label={t(p.label)} value={p.value} text={p.text} width={p.width ?? 74} parse={p.parse}
    drag={(v0, d) => clamp(v0 + d * p.step, p.lo(), p.hi())}
    apply={(v, mode) => {
      if (mode === 'begin') { g = new Gesture(t(p.label)); return; }
      if (mode === 'end') { g?.end(); g = null; return; }
      const o = op(v); if (!o) return;
      if (mode === 'move') g?.update([o]); else if (mode === 'wheel') wheelEdit(p.k, t(p.label), [o]); else commit([o], t(p.label));
    }} />;
}

export function MacroSection(props: { host: MacroHost }) {
  const host = () => props.host;
  const [sel, setSel] = createSignal(0);
  const macros = () => host().macros;

  const MacroKnob = (p: { i: number }) => {
    let g: Tweak | null = null;
    const target = () => ({ kind: 'stinMacro' as const, owner: host().id, index: p.i });
    const m = () => macros()[p.i];
    const at = () => autoDisplay(target()) ?? m().value;
    const name = () => macroName({ name: m().name, index: p.i });
    const ops = (v: number) => macroOps(host().id, p.i, v);
    const gest = () => t('b.rack.turn', { name: name() });
    const reset = () => commit(ops(0), gest());
    const rename = (e: MouseEvent) => openRename(e.clientX, e.clientY, m().name ?? '', v => setMacro(host(), p.i, { name: [...v.trim()].slice(0, MACRO_NAME_MAX).join('') }, t('b.rack.rename')), t('b.rack.rename'));
    return (
      <div class={['rkm', { on: sel() === p.i }]} data-macro={p.i} onPointerDown={() => setSel(p.i)}>
        <Knob key={'mc' + host().id + ':' + p.i} label="" size="lg" t={at} text={() => Math.round(at() * 100) + '%'} title={name()} color={skin(host().color)}
          automated={() => isAutomated(target())} overridden={() => isOverridden(target())} locate={() => locateMatches(target())}
          onMenu={(x, y) => paramMenu(x, y, target(), reset, host().color)}
          onStart={() => { g = autoTweak(target(), gest(), ops); }} onChange={v => { g?.move(v); say(name() + ' · ' + Math.round(v * 100) + '%'); }}
          onEnd={() => { g?.end(); g = null; }} onReset={reset}
          onWheel={v => autoWheel(target(), 'mc' + host().id + ':' + p.i, gest(), v, ops)} />
        <button class="rkm-n" title={t('b.rack.renameTip')} onClick={() => setSel(p.i)} onDblClick={rename}>{name()}</button>
        <span class="rkm-c">{m().maps?.length ? t('b.rack.mapsN', { n: m().maps!.length }) : t('b.rack.mapsNone')}</span>
      </div>
    );
  };

  const setMap = (key: string, patch: Partial<MacroMap>) =>
    macroPatch(host(), sel(), { maps: (macros()[sel()].maps ?? []).map(x => (targetKey(x.target) === key ? { ...x, ...patch } : x)) });

  const MapRow = (p: { m: MacroMap }) => {
    const key = () => targetKey(p.m.target);
    const end = (lab: TranslationKey, f: 'min' | 'max') => <RackNum k={'rkmap' + key() + f} label={lab} width={78} value={() => p.m[f]} text={pctText} parse={pctParse} step={0.005}
      lo={() => 0} hi={() => 1} write={v => setMap(key(), { [f]: Math.round(v * 1000) / 1000 })} />;
    return (
      <div class="rkmap" data-map={key()}>
        <span class="ell" title={targetLabel(S.project, S.catalog, p.m.target)}>{targetLabel(S.project, S.catalog, p.m.target)}</span>
        {end('b.rack.min', 'min')}{end('b.rack.max', 'max')}
        <select class="chip" aria-label={t('b.rack.curve')} title={t('b.rack.curve') + '\n' + t('u.rackCurve')} value={p.m.curve ?? 'linear'} onChange={e => { commit([setMap(key(), { curve: e.currentTarget.value as MacroMap['curve'] })], t('b.rack.curve')); }}>
          <For each={CC_CURVES}>{c => <option value={c}>{t(('d.mm.curve.' + c) as TranslationKey)}</option>}</For>
        </select>
        <button class="iconbtn" aria-label={t('b.rack.unmap')} title={t('b.rack.unmap')} onClick={() => unmap(p.m.target)}>×</button>
      </div>
    );
  };

  return (
    <section class="fsec">
      <header class="fsec-hd"><span class="fsec-t">{t('b.rack.macros')}</span><span class="fsec-s">{t('b.rack.macrosSub')}</span></header>
      <div class="rkms"><For each={macros().map((_, i) => i)}>{i => <MacroKnob i={i} />}</For></div>
      <div class="rkmaps">
        <Show when={macros()[sel()].maps?.length} fallback={<p class="rk-hint">{t('b.rack.mapHint', { macro: macroName({ name: macros()[sel()].name, index: sel() }) })}</p>}>
          <For each={macros()[sel()].maps ?? []} keyed={m => targetKey(m.target)}>{m => <MapRow m={m()} />}</For>
        </Show>
      </div>
    </section>
  );
}
