// A rack's page in the channel window: its eight macros, what the chosen macro controls, and the
// channels it plays (key and velocity zones for layers, one pad each for a drum rack).
import { For, Show } from 'solid-js';
import { CC_CURVES, type Channel, type Id, type MacroMap, type Op, type RackChain } from '../api/types';
import { targetKey, targetLabel } from '../lib/automation';
import { clamp } from '../lib/format';
import { t, type TranslationKey } from '../lib/i18n';
import { noteName } from '../lib/pitch';
import { createSignal } from '../lib/reactive';
import { macrosOf, MACRO_NAME_MAX, type RackChannel } from '../lib/stinRack';
import { autoDisplay, autoTweak, autoWheel, isAutomated, isOverridden, paramMenu, type Tweak } from '../state/automation';
import { commit, Gesture, wheelEdit } from '../state/edit';
import { locateMatches } from '../state/locate';
import { chanById, channels } from '../state/pattern';
import { addChain, chainChoices, explodeRack, macroName, macroOps, macroPatch, setChain, setMacro, setRack, setRackMode, unmap } from '../state/racks';
import { S } from '../state/store';
import { openMenu, openRename, say } from '../state/ui';
import { ChannelIcon } from '../ui/ChannelIcon';
import { Knob, NumField, parseNum, Segmented } from '../ui/Knob';
import { ChannelLed } from './ChannelWindow';

/** "C4", "f#3" or a key number → the key. */
export function parseKey(s: string): number | null {
  const m = /^\s*([a-g])([#b]?)(-?\d+)\s*$/i.exec(s);
  if (!m) { const n = parseNum(s); return n == null ? null : clamp(Math.round(n), 0, 127); }
  const pc = { c: 0, d: 2, e: 4, f: 5, g: 7, a: 9, b: 11 }[m[1].toLowerCase() as 'c'];
  return clamp(pc + (m[2] === '#' ? 1 : m[2] ? -1 : 0) + (Number(m[3]) + 1) * 12, 0, 127);
}

export function RackPanel(props: { c: RackChannel; open: (id: Id) => void }) {
  const live = () => (chanById(props.c.id) as RackChannel | undefined) ?? props.c;
  const rack = () => live().rack;
  const [sel, setSel] = createSignal(0);
  const macros = () => macrosOf(rack());
  const drums = () => rack().mode === 'drums';

  const MacroKnob = (p: { i: number }) => {
    let g: Tweak | null = null;
    const target = () => ({ kind: 'stinMacro' as const, owner: props.c.id, index: p.i });
    const m = () => macros()[p.i];
    const at = () => autoDisplay(target()) ?? m().value;
    const name = () => macroName({ name: m().name, index: p.i });
    const ops = (v: number) => macroOps(props.c.id, p.i, v);
    const gest = () => t('b.rack.turn', { name: name() });
    const reset = () => commit(ops(0), gest());
    const rename = (e: MouseEvent) => openRename(e.clientX, e.clientY, m().name ?? '', v => setMacro(live(), p.i, { name: [...v.trim()].slice(0, MACRO_NAME_MAX).join('') }, t('b.rack.rename')), t('b.rack.rename'));
    return (
      <div class={['rkm', { on: sel() === p.i }]} data-macro={p.i} onPointerDown={() => setSel(p.i)}>
        <Knob key={'mc' + props.c.id + ':' + p.i} label="" size="lg" t={at} text={() => Math.round(at() * 100) + '%'} title={name()} color={props.c.color}
          automated={() => isAutomated(target())} overridden={() => isOverridden(target())} locate={() => locateMatches(target())}
          onMenu={(x, y) => paramMenu(x, y, target(), reset, props.c.color)}
          onStart={() => { g = autoTweak(target(), gest(), ops); }} onChange={v => { g?.move(v); say(name() + ' · ' + Math.round(v * 100) + '%'); }}
          onEnd={() => { g?.end(); g = null; }} onReset={reset}
          onWheel={v => autoWheel(target(), 'mc' + props.c.id + ':' + p.i, gest(), v, ops)} />
        <button class="rkm-n" title={t('b.rack.renameTip')} onClick={() => setSel(p.i)} onDblClick={rename}>{name()}</button>
        <span class="rkm-c">{m().maps?.length ? t('b.rack.mapsN', { n: m().maps!.length }) : t('b.rack.mapsNone')}</span>
      </div>
    );
  };

  /** A number of this rack, edited as one undo step per drag. */
  const Num = (p: { label: TranslationKey; value: () => number; text: (v: number) => string; parse: (s: string) => number | null; step: number; lo: () => number; hi: () => number; write: (v: number) => Op | void; width?: number; k: string }) => {
    let g: Gesture | null = null;
    const op = (v: number) => p.write(clamp(v, p.lo(), p.hi()));
    return <NumField label={t(p.label)} value={p.value} text={p.text} width={p.width ?? 74} parse={p.parse}
      drag={(v0, d) => clamp(v0 + d * p.step, p.lo(), p.hi())}
      apply={(v, mode) => {
        if (mode === 'begin') { g = new Gesture(t(p.label)); return; }
        if (mode === 'end') { g?.end(); g = null; return; }
        const o = op(v); if (!o) return;
        if (mode === 'move') g?.update([o]); else if (mode === 'wheel') wheelEdit(p.k, t(p.label), [o]); else commit([o], t(p.label));
      }} />;
  };

  const pctText = (v: number) => Math.round(v * 100) + '%';
  const pctParse = (s: string) => { const n = parseNum(s); return n == null ? null : n / 100; };
  const setMap = (key: string, patch: Partial<MacroMap>) =>
    macroPatch(live(), sel(), { maps: (macros()[sel()].maps ?? []).map(x => (targetKey(x.target) === key ? { ...x, ...patch } : x)) });

  const MapRow = (p: { m: MacroMap }) => {
    const key = () => targetKey(p.m.target);
    const end = (lab: TranslationKey, f: 'min' | 'max') => <Num k={'rkmap' + key() + f} label={lab} width={78} value={() => p.m[f]} text={pctText} parse={pctParse} step={0.005}
      lo={() => 0} hi={() => 1} write={v => setMap(key(), { [f]: Math.round(v * 1000) / 1000 })} />;
    return (
      <div class="rkmap" data-map={key()}>
        <span class="ell" title={targetLabel(S.project, S.catalog, p.m.target)}>{targetLabel(S.project, S.catalog, p.m.target)}</span>
        {end('b.rack.min', 'min')}{end('b.rack.max', 'max')}
        <select class="chip" aria-label={t('b.rack.curve')} title={t('b.rack.curve')} value={p.m.curve ?? 'linear'} onChange={e => { commit([setMap(key(), { curve: e.currentTarget.value as MacroMap['curve'] })], t('b.rack.curve')); }}>
          <For each={CC_CURVES}>{c => <option value={c}>{t(('d.mm.curve.' + c) as TranslationKey)}</option>}</For>
        </select>
        <button class="iconbtn" aria-label={t('b.rack.unmap')} title={t('b.rack.unmap')} onClick={() => unmap(p.m.target)}>×</button>
      </div>
    );
  };

  const ChainRow = (p: { x: RackChain; i: number }) => {
    const ch = () => channels().find(c => c.id === p.x.chan);
    const w = (patch: Partial<RackChain>) => setChain(live(), p.i, patch);
    const key = (s: string) => parseKey(s);
    const k = (f: string) => 'rkc' + props.c.id + ':' + p.i + f;
    const free = (v: number) => !rack().chains.some((x, i) => i !== p.i && x.pad === v);
    return (
      <Show when={ch()}>{c => (
        <div class={['rkchain', { muted: c().mute }]} data-chain={p.x.chan}>
          <ChannelLed channel={c as () => Channel} />
          <button class="cname" title={t('b.rack.openChain')} onClick={() => props.open(p.x.chan)}>
            <span class="cicon" style={{ color: c().color }}><ChannelIcon c={c()} size={11} deviceSize={15} /></span><span class="ell">{c().name}</span>
          </button>
          <Show when={drums()} fallback={<>
            <Num k={k('lo')} label="b.rack.keyLo" value={() => p.x.keyLo} text={noteName} parse={key} step={0.2} lo={() => 0} hi={() => p.x.keyHi} write={v => w({ keyLo: Math.round(v) })} />
            <Num k={k('hi')} label="b.rack.keyHi" value={() => p.x.keyHi} text={noteName} parse={key} step={0.2} lo={() => p.x.keyLo} hi={() => 127} write={v => w({ keyHi: Math.round(v) })} />
            <Num k={k('vl')} label="b.rack.velLo" value={() => p.x.velLo} text={pctText} parse={pctParse} step={0.005} lo={() => 0} hi={() => p.x.velHi} write={v => w({ velLo: Math.round(v * 100) / 100 })} />
            <Num k={k('vh')} label="b.rack.velHi" value={() => p.x.velHi} text={pctText} parse={pctParse} step={0.005} lo={() => p.x.velLo} hi={() => 1} write={v => w({ velHi: Math.round(v * 100) / 100 })} />
            <Num k={k('tr')} label="b.rack.transpose" value={() => p.x.transpose ?? 0} text={v => (v > 0 ? '+' : '') + Math.round(v)} parse={parseNum} step={0.1} lo={() => -48} hi={() => 48} write={v => w({ transpose: Math.round(v) })} />
          </>}>
            <Num k={k('pad')} label="b.rack.pad" value={() => p.x.pad ?? 0} text={v => (p.x.pad == null ? '—' : noteName(v))} parse={key} step={0.2} lo={() => 0} hi={() => 127}
              write={v => { const n = Math.round(v); if (!free(n)) { say(t('b.rack.padTaken', { note: noteName(n) })); return; } return w({ pad: n }); }} width={96} />
          </Show>
          <button class="iconbtn" aria-label={t('b.rack.removeChain')} title={t('b.rack.removeChain')}
            onClick={() => setRack(live(), { chains: rack().chains.filter((_, i) => i !== p.i) }, t('b.rack.removeChain'))}>×</button>
        </div>
      )}</Show>
    );
  };

  const addMenu = (e: MouseEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect(), list = chainChoices();
    openMenu(r.left, r.bottom + 2, list.length
      ? list.map(c => ({ t: 'item' as const, label: c.name, act: () => addChain(live(), c) }))
      : [{ t: 'item', label: t('b.rack.noFree'), disabled: true, act: () => {} }]);
  };

  return (
    <div class="rkx">
      <section class="fsec">
        <header class="fsec-hd"><span class="fsec-t">{t('b.rack.macros')}</span><span class="fsec-s">{t('b.rack.macrosSub')}</span></header>
        <div class="rkms"><For each={macros().map((_, i) => i)}>{i => <MacroKnob i={i} />}</For></div>
        <div class="rkmaps">
          <Show when={macros()[sel()].maps?.length} fallback={<p class="rk-hint">{t('b.rack.mapHint', { macro: macroName({ name: macros()[sel()].name, index: sel() }) })}</p>}>
            <For each={macros()[sel()].maps ?? []} keyed={m => targetKey(m.target)}>{m => <MapRow m={m()} />}</For>
          </Show>
        </div>
      </section>
      <section class="fsec">
        <header class="fsec-hd"><span class="fsec-t">{t('b.rack.chains')}</span><span class="fsec-s">{t(drums() ? 'b.rack.drumsSub' : 'b.rack.layersSub')}</span></header>
        <div class="rk-tools">
          <Segmented options={[t('b.rack.layers'), t('b.rack.drumsMode')]} value={() => (drums() ? 1 : 0)} pick={i => setRackMode(live(), i ? 'drums' : 'layers')} small />
          <button class="chip" onClick={addMenu}>{t('b.rack.addChain')}</button>
          <button class="chip" title={t('b.rack.explodeTip')} onClick={() => explodeRack(live())}>{t('b.rack.explode')}</button>
        </div>
        <Show when={rack().chains.length} fallback={<p class="rk-hint">{t('b.rack.empty')}</p>}>
          <For each={rack().chains.map((_, i) => i)}>{i => <Show when={rack().chains[i]}>{x => <ChainRow x={x()} i={i} />}</Show>}</For>
        </Show>
      </section>
    </div>
  );
}
