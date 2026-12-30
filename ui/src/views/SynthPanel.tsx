// The built-in synth's page in the channel window: a horizontal 2:1 soft-synth studio layout
// with visual 2.5D wavetables, interactive filter and ADSR graphs, drag-and-drop modulation,
// macros, and three tabs (OSC / MOD / FX). Edits are `putChannel` (engine fast path).
import { skin } from '../lib/color';
import { For, Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { createSignal, effect, onCleanup, onMount } from '../lib/reactive';
import { be } from '../api/backend';
import type { AutoTarget, Channel, ParamDef, SynthCatalog } from '../api/types';
import { t, tName } from '../lib/i18n';
import { paramTip } from '../lib/paramHelp';
import { pFmt, pNorm, pVal } from '../lib/presets';
import { catalogFor, clampSynth, filterDb, keepVertex, matrixDests, synthDefaults, synthOf, synthParam, synthValue, withSynthParam, withSynthPreset } from '../lib/synth';
import { autoDisplay, autoTweak, autoWheel, isAutomated, isOverridden, paramMenu, type Tweak } from '../state/automation';
import { locateMatches } from '../state/locate';
import { commit, Gesture } from '../state/edit';
import { chanById, chanOp } from '../state/pattern';
import { prefs } from '../state/prefs';
import { plain, S } from '../state/store';
import { say } from '../state/ui';
import { Knob, Segmented } from '../ui/Knob';
import { SynthBrowser } from './SynthBrowser';
import { rgba, T, themeVersion, font } from '../ui/theme';

/** A synth channel, or a Hybrid (its own page, views/HybridPanel.tsx, builds on these controls). */
export type SynthCh = Channel & { kind: 'synth' | 'hybrid' };
export type Ctx = {
  cat: SynthCatalog; ch: () => SynthCh;
  /** The value a control shows: the automated one while it plays, else the patch's. */
  v: (id: string) => number;
  set: (id: string, x: number, label?: string) => void;
  setMany: (pairs: Record<string, number>, label: string) => void;
  def: (id: string) => ParamDef | undefined;
  /** Driven by an automation clip. */
  auto: (id: string) => boolean;
  /** The automation target of a parameter (capture/override look it up). */
  target: (id: string) => AutoTarget;
  /** The parameter's right-click menu (automate, select its clips, reset to default). */
  menu: (id: string, x: number, y: number) => void;
  /** Route a modulation source onto a parameter via drag-and-drop. */
  routeMod: (srcIdx: number, paramId: string) => void;
  /** Active modulation routings targeting `paramId`. */
  modsFor: (paramId: string) => { src: string; amt: number }[];
  /** The matrix destination a knob is, if this channel's matrix offers it (drag a source onto it). */
  dstOf: (paramId: string) => number | undefined;
};

/** The matrix destinations a channel offers: a synth channel's stop before the Hybrid's own. */
const dstOptions = (all: string[], c: Pick<Channel, 'kind'>) => matrixDests(all, c.kind, S.catalog?.hybrid?.hybridDests);

/** First wavetable (Shape is its position), the saw and square waves (params::WAVES). */
const WT_FIRST = 8, SAW = 2, SQUARE = 3;
const SLOTS = [1, 2, 3, 4, 5, 6, 7, 8];
type Tab = 'osc' | 'mod' | 'fx';
const [lastTab, setLastTab] = createSignal<Tab>('osc');
const [browsing, setBrowsing] = createSignal(false);
const [envPane, setEnvPane] = createSignal<'amp' | 'mod'>('amp');
const [lfoPane, setLfoPane] = createSignal<1 | 2>(1);
/** Modulation source index currently being dragged (null when idle). */
const [dragSrc, setDragSrc] = createSignal<number | null>(null);

/** Maps UI parameter ids to mod-matrix destination indices (`params::DESTS`); from 16 on
 *  (`HybridCatalog.hybridDests`) they are a Hybrid's own. */
const PARAM_TO_DST: Record<string, number> = {
  o1_coarse: 1,
  o2_coarse: 2,
  o1_shape: 3,
  o2_shape: 4,
  o1_level: 5,
  o2_level: 6,
  flt_cutoff: 7,
  flt_res: 8,
  uni_detune: 10,
  flt_drive: 11,
  noise_level: 13,
  o1_wamt: 14,
  o2_wamt: 15,
  smp_level: 16,
  lf_cutoff: 17,
  gr_pos: 18,
  gr_size: 19,
  gr_density: 20,
  hy_balance: 21,
};

/** Which tab holds a parameter (the mappings list's Locate needs the knob mounted before it
 *  can ring): the always-visible strip — voice, glide, output, the macros, a hybrid's sample
 *  layer — owns no tab, so its params return null and the tab stays as it is. */
function tabFor(param: string): Tab | null {
  if (/^mod_/.test(param) || /^l\d+_(rate|rise|wave|sync|mode)$/.test(param) || /^m\d+_/.test(param)) return 'mod';
  if (/^fx_(drive|dim|chorus|cmode|delay|dfb|dtime|reverb|rsize|rtone|air)$/.test(param)) return 'fx';
  if (/^(o\d+_|sub_|noise_|flt_|uni_|an_|amp_|arp_)/.test(param)) return 'osc';
  return null;
}

/** Locate (#416): the tabs mount only their own controls and the preset browser covers the
 *  tabs — point the panel at the tab that holds `param` and close the browser. */
export function showSynthParam(param: string): void {
  setBrowsing(false);
  if (/^amp_/.test(param)) setEnvPane('amp');
  const tab = tabFor(param);
  if (tab) setLastTab(tab);
}
/** The shown tab (test/locate: the opener must land on the tab that holds the parameter). */
export const synthTab = lastTab;
export { dragSrc, setDragSrc };

/** `side`: the channel's own knobs (level, pan, root), drawn in the synth's knob strip. */
export function SynthPanel(props: { c: Channel; side?: JSX.Element }) {
  const cat = () => (S.catalog ? catalogFor(S.catalog, props.c) : undefined);
  return (
    <Show when={cat()} fallback={<div class="note" style={{ padding: '14px' }}>{t('b.sp.unavailable')}</div>}>
      {c => <Panel cat={c()} c={props.c} side={props.side} />}
    </Show>
  );
}

/**
 * The context every control of a synth or Hybrid page reads: values (automated ones while they
 * play), edits as channel ops, menus and drag-to-modulate. `c`: the channel as the page got it.
 */
export function synthCtx(props: { cat: SynthCatalog; c: Channel }): Ctx {
  const ch = () => (chanById(props.c.id) ?? props.c) as SynthCh;
  const target = (id: string) => ({ kind: 'synth' as const, chanId: ch().id, param: id });
  const v = (id: string) => autoDisplay(target(id)) ?? synthValue(props.cat, synthOf(ch())!, id);
  const def = (id: string) => synthParam(props.cat, id);
  const set = (id: string, x: number, label?: string) => {
    const d = def(id); if (!d) return;
    commit([chanOp(withSynthParam(props.cat, ch(), id, clampSynth(d, x)))], label ?? tName(d.label));
  };
  const setMany = (pairs: Record<string, number>, label: string) => {
    let next: Channel = ch();
    for (const [id, x] of Object.entries(pairs)) {
      const d = def(id); if (!d) continue;
      next = withSynthParam(props.cat, next, id, clampSynth(d, x));
    }
    commit([chanOp(next)], label);
  };
  const auto = (id: string) => isAutomated(target(id));
  const menu = (id: string, x: number, y: number) => {
    const d = def(id); if (!d) return;
    paramMenu(x, y, target(id), () => set(id, d.def), ch().color);
  };
  /** The matrix destination of a knob, if this channel's matrix offers it. */
  const dstOf = (paramId: string) => {
    const i = PARAM_TO_DST[paramId];
    return i != null && i < dstOptions(def('m1_dst')?.options ?? [], ch()).length ? i : undefined;
  };
  const routeMod = (srcIdx: number, paramId: string) => {
    const dstIdx = dstOf(paramId);
    if (dstIdx == null) return;
    // Reuse an existing slot with the same (src, dst), else pick the first free slot
    let slot = SLOTS.find(s => Math.round(v(`m${s}_src`)) === srcIdx && Math.round(v(`m${s}_dst`)) === dstIdx);
    if (slot == null) slot = SLOTS.find(s => Math.round(v(`m${s}_src`)) === 0 || v(`m${s}_amt`) === 0);
    if (slot == null) { say(t('b.sp.modFull')); return; }
    const curAmt = Math.round(v(`m${slot}_src`)) === srcIdx && Math.round(v(`m${slot}_dst`)) === dstIdx ? v(`m${slot}_amt`) : 0;
    const nextAmt = Math.max(-100, Math.min(100, Math.round(curAmt + 25)));
    setMany({ [`m${slot}_src`]: srcIdx, [`m${slot}_dst`]: dstIdx, [`m${slot}_amt`]: nextAmt }, t('b.sp.modAmt'));
    const srcName = def('m1_src')?.options?.[srcIdx] ?? '';
    const dstName = def('m1_dst')?.options?.[dstIdx] ?? '';
    say(t('b.sp.modRouted', { src: tName(srcName), dst: tName(dstName) }));
  };
  const modsFor = (paramId: string) => {
    const dstIdx = dstOf(paramId);
    if (dstIdx == null) return [];
    const out: { src: string; amt: number }[] = [];
    for (const s of SLOTS) {
      const srcIdx = Math.round(v(`m${s}_src`));
      const amt = Math.round(v(`m${s}_amt`));
      if (srcIdx === 0 || amt === 0 || Math.round(v(`m${s}_dst`)) !== dstIdx) continue;
      const srcName = def(`m${s}_src`)?.options?.[srcIdx] ?? '';
      if (srcName) out.push({ src: tName(srcName), amt });
    }
    return out;
  };
  return { cat: props.cat, ch, v, set, setMany, def, auto, target, menu, routeMod, modsFor, dstOf };
}

/** A page's preset bar: the shown preset, loading one (a step), stepping through the list,
 *  browsing with an audition per load, and Init. */
export function synthPresets(cat: SynthCatalog, ch: () => SynthCh) {
  const presetName = () => synthOf(ch())!.preset;
  const list = () => cat.presets;
  const load = (name: string) => {
    const done = commit([chanOp(withSynthPreset(cat, ch(), name))], t('b.sp.presetUndo'));
    say(t('b.sp.presetSay', { name: tName(name) }));
    return done;
  };
  const initPatch = () => {
    const c = ch();
    const params = synthDefaults(cat);
    // a Hybrid keeps what its layer plays; its macros are nameless again
    const patch = c.kind === 'hybrid'
      ? { hybrid: { ...plain(c.hybrid), macros: [], preset: null, params } }
      : { synth: { ...keepVertex(c.synth), preset: null, params } };
    commit([chanOp(c, patch as Partial<Channel>)], t('b.sp.init'));
    say(t('b.sp.initSay'));
  };
  const step = (d: number) => {
    if (!list().length) return;
    const i = list().findIndex(p => p.name === presetName());
    load(list()[(i + d + list().length) % list().length].name);
  };
  let latestPreview = 0;
  let previews = Promise.resolve();
  onCleanup(() => { latestPreview++; });
  const browseLoad = (name: string) => {
    const selection = ++latestPreview;
    const id = ch().id;
    const loaded = load(name);
    // Let preset edits continue immediately. Rapid browsing skips superseded renders.
    previews = previews.then(async () => {
      if (selection !== latestPreview || !await loaded || selection !== latestPreview || !prefs().noteAudition) return;
      await be().previewSynthPreset(id, name);
    }).catch(e => console.warn(e));
  };
  return { presetName, list, load, initPatch, step, browseLoad };
}

function Panel(props: { cat: SynthCatalog; c: Channel; side?: JSX.Element }) {
  const ctx = synthCtx(props);
  const ch = ctx.ch;
  const { presetName, list, initPatch, step, browseLoad } = synthPresets(props.cat, ch);
  return (
    <div class={['syn face face-synth', { 'syn-dragging': dragSrc() != null }]}>
      <div class="syn-top">
        <div class="syn-preset">
          <button class="arrow" title={t('b.sp.prev') + '\n' + t('u.presetPrev')} onClick={() => step(-1)}>‹</button>
          <button class={['name', { open: browsing() }]} onClick={() => setBrowsing(!browsing())} title={t('b.sp.choose') + '\n' + t('u.presetList')} aria-expanded={browsing() ? "true" : "false"}>
            <span class="ell">{presetName() ? tName(presetName()!) : t('b.sp.custom')}</span>
            <span class="cat">{tName(list().find(p => p.name === presetName())?.category ?? '') || t('b.sp.edited')}</span>
          </button>
          <button class="arrow" title={t('b.sp.next') + '\n' + t('u.presetNext')} onClick={() => step(1)}>›</button>
          <button class="syn-init" title={t('b.sp.initTip')} onClick={initPatch}>{t('b.sp.init')}</button>
        </div>
        <div class="syn-tabs">
          <For each={[['osc', 'OSC'], ['mod', 'MOD'], ['fx', 'FX']] as [Tab, string][]}>{([id, l]) =>
            <button title={t('u.synthTab')} class={{ on: lastTab() === id && !browsing() }} onClick={() => { setLastTab(id); setBrowsing(false); }}>{l}</button>}</For>
        </div>
        <div class="syn-voice">
          <Choice ctx={ctx} id="v_mode" />
        </div>
      </div>
      {/* Hardware performance strip: draggable Macros + Mod Source pills + Glide / Output / Root */}
      <div class="syn-strip">
        <Macros ctx={ctx} />
        <div class="syn-sgrp syn-dragbar" title={t('b.sp.modDragTip')}>
          <span class="syn-slab">MOD</span>
          <ModChip src={1} label="ENV" color={T.curve} />
          <ModChip src={2} label="LFO 1" color={T.curve} />
          <ModChip src={3} label="LFO 2" color={T.curve} />
          <ModChip src={4} label="VEL" color={T.curve} />
        </div>
        <div class="syn-sgrp push syn-outgrp">
          <K ctx={ctx} id="v_glide" label="Glide" />
          <K ctx={ctx} id="fx_out" label={t('b.sp.output')} />
          <Show when={props.side}>{props.side}</Show>
        </div>
      </div>
      <Show when={!browsing()} fallback={<SynthBrowser cat={props.cat} current={presetName()} load={browseLoad} close={() => setBrowsing(false)} />}>
        <Show when={lastTab() === 'osc'}><OscTab ctx={ctx} /></Show>
        <Show when={lastTab() === 'mod'}><ModTab ctx={ctx} /></Show>
        <Show when={lastTab() === 'fx'}><FxTab ctx={ctx} /></Show>
      </Show>
    </div>
  );
}

/** Draggable modulation source chip: drag onto any modulatable knob to create/bump a matrix slot. */
export function ModChip(props: { src: number; label: string; color: string }) {
  return (
    <span
      class={['syn-mchip', { active: dragSrc() === props.src }]}
      style={{ '--mc': skin(props.color) }}
      draggable="true"
      title={t('b.sp.modDragTip')}
      onDragStart={e => {
        setDragSrc(props.src);
        e.dataTransfer?.setData('text/plain', String(props.src));
        if (e.dataTransfer) e.dataTransfer.effectAllowed = 'link';
      }}
      onDragEnd={() => setDragSrc(null)}
    >{props.label}</span>
  );
}

// ------------------------------------------------------------------ tabs

function OscTab(props: { ctx: Ctx }) {
  const c = props.ctx;
  const eKey = () => envPane();
  const lNum = () => lfoPane();
  return (
    <div class="syn-grid osc">
      <Osc ctx={c} n={1} />
      <Osc ctx={c} n={2} />
      <div class="syn-col-side">
        <Card title={t('b.sp.subNoise')} color={T.curve} class="sub" head={<><Choice ctx={c} id="sub_oct" /><Choice ctx={c} id="noise_mode" select /></>}>
          <div class="syn-kgrid syn-k3">
            <K ctx={c} id="sub_level" label="Sub" color={T.curve} />
            <K ctx={c} id="noise_level" label={t('b.sp.noise')} color={T.curve} />
            <K ctx={c} id="noise_color" label={t('b.sp.colour')} color={T.curve} />
          </div>
        </Card>
        <Card title="Unison" color={T.curve} class="uni" head={<><Choice ctx={c} id="uni_voices" /><Choice ctx={c} id="an_phase" title={t('b.sp.phaseHint')} /></>}>
          <div class="syn-kgrid syn-k5">
            <K ctx={c} id="uni_detune" label="Detune" color={T.curve} />
            <K ctx={c} id="uni_width" label={t('b.sp.width')} color={T.curve} />
            <K ctx={c} id="uni_blend" label={t('b.sp.blend')} color={T.curve} />
            <K ctx={c} id="an_drift" label={t('b.sp.drift')} color={T.curve} hint={t('b.sp.driftHint')} />
            <K ctx={c} id="an_var" label={t('b.sp.variance')} color={T.curve} hint={t('b.sp.varianceHint')} />
          </div>
        </Card>
      </div>

      <Card title={t('b.sp.filter')} color={T.curve} class="flt"
        head={<><Choice ctx={c} id="flt_model" select title={t('b.sp.model') + ': ' + t('b.sp.modelHint')} /><Choice ctx={c} id="flt_type" /></>}>
        <FilterPlot ctx={c} />
        <div class="syn-kgrid syn-k6">
          <K ctx={c} id="flt_cutoff" label="Cutoff" color={T.curve} />
          <K ctx={c} id="flt_res" label={t('b.sp.resonance')} color={T.curve} />
          <K ctx={c} id="flt_drive" label="Drive" color={T.curve} />
          <K ctx={c} id="flt_env" label={t('b.sp.envelope')} color={T.curve} />
          <K ctx={c} id="flt_key" label="Key" color={T.curve} />
          <K ctx={c} id="flt_hpf" label={t('b.sp.hpf')} color={T.curve} hint={t('b.sp.hpfHint')} offAt={20.5} />
        </div>
      </Card>

      <Card title={t('b.sp.envelopes')} color={T.curve} class="amp"
        head={
          <div class="syn-mini-tabs">
            <button title={t('u.envPick')} class={{ on: eKey() === 'amp' }} onClick={() => setEnvPane('amp')}>AMP</button>
            <button title={t('u.envPick')} class={{ on: eKey() === 'mod' }} onClick={() => setEnvPane('mod')}>MOD</button>
          </div>
        }>
        <AdsrPlot ctx={c} k={eKey()} />
        <div class="syn-kgrid syn-k4">
          <K ctx={c} id={eKey() + '_a'} label={t('b.sp.attack')} color={T.curve} />
          <K ctx={c} id={eKey() + '_d'} label={t('b.sp.decay')} color={T.curve} />
          <K ctx={c} id={eKey() + '_s'} label={t('b.sp.sustain')} color={T.curve} />
          <K ctx={c} id={eKey() + '_r'} label={t('b.sp.release')} color={T.curve} />
        </div>
      </Card>

      <Card title={'LFO ' + lNum()} color={T.curve} class="lfo-quick"
        head={
          <>
            <div class="syn-mini-tabs">
              <button title={t('u.lfoPick')} class={{ on: lNum() === 1 }} onClick={() => setLfoPane(1)}>1</button>
              <button title={t('u.lfoPick')} class={{ on: lNum() === 2 }} onClick={() => setLfoPane(2)}>2</button>
            </div>
            <Choice ctx={c} id={`l${lNum()}_wave`} select />
            <Choice ctx={c} id={`l${lNum()}_mode`} select />
          </>
        }>
        <Plot draw={(g, w, h) => drawLfo(g, w, h, c.v(`l${lNum()}_wave`))} deps={() => [c.v(`l${lNum()}_wave`), lNum()]} />
        <div class="syn-kgrid syn-k3 syn-lfo-row">
          <K ctx={c} id={`l${lNum()}_rate`} label={t('b.sp.rate')} color={T.curve} />
          <K ctx={c} id={`l${lNum()}_rise`} label={t('b.sp.rise')} color={T.curve} />
          <Choice ctx={c} id={`l${lNum()}_sync`} />
        </div>
      </Card>

      <div class={['syn-arpbar fsec', { dim: Math.round(c.v('arp_mode')) === 0 }]} style={{ '--sec': T.curve }}>
        <div class="syn-arp-hd">
          <span class="fsec-hd">ARP</span>
          <Choice ctx={c} id="arp_mode" />
        </div>
        <div class="syn-arp-ctl">
          <span class="syn-slab">{t('b.sp.rate')}</span>
          <Choice ctx={c} id="arp_rate" select />
          <span class="syn-slab">{t('b.sp.range')}</span>
          <Choice ctx={c} id="arp_oct" />
          <div class="syn-arp-gate">
            <K ctx={c} id="arp_gate" label={t('b.sp.gate')} color={T.curve} size="sm" />
          </div>
        </div>
      </div>
    </div>
  );
}

export function ModTab(props: { ctx: Ctx }) {
  const c = props.ctx;
  return (
    <div class="syn-grid mod">
      <Card title={t('b.sp.modEnv')} color={T.curve} class="menv">
        <AdsrPlot ctx={c} k="mod" />
        <div class="syn-kgrid syn-k4">
          <K ctx={c} id="mod_a" label={t('b.sp.attack')} color={T.curve} />
          <K ctx={c} id="mod_d" label={t('b.sp.decay')} color={T.curve} />
          <K ctx={c} id="mod_s" label={t('b.sp.sustain')} color={T.curve} />
          <K ctx={c} id="mod_r" label={t('b.sp.release')} color={T.curve} />
        </div>
      </Card>
      <For each={[1, 2]}>{n => (
        <Card title={'LFO ' + n} color={T.curve} class={'lfo' + n}
          head={<><Choice ctx={c} id={`l${n}_wave`} select /><Choice ctx={c} id={`l${n}_mode`} select /></>}>
          <Plot draw={(g, w, h) => drawLfo(g, w, h, c.v(`l${n}_wave`))} deps={() => [c.v(`l${n}_wave`)]} />
          <div class="syn-kgrid syn-k3 syn-lfo-row">
            <K ctx={c} id={`l${n}_rate`} label={t('b.sp.rate')} color={T.curve} />
            <K ctx={c} id={`l${n}_rise`} label={t('b.sp.rise')} color={T.curve} />
            <Choice ctx={c} id={`l${n}_sync`} />
          </div>
        </Card>
      )}</For>
      <Card title={t('b.sp.matrix')} color={T.curve} class="matrix">
        <div class="syn-mgrid">
          <For each={SLOTS}>{n => (
            <div class={['syn-mrow', { off: c.v(`m${n}_src`) === 0 }]}>
              <span class="slot">{n}</span>
              <Choice ctx={c} id={`m${n}_src`} bare />
              <span class="to">→</span>
              <Choice ctx={c} id={`m${n}_dst`} bare />
              <AmtBar ctx={c} id={`m${n}_amt`} />
            </div>
          )}</For>
        </div>
      </Card>
    </div>
  );
}

export function FxTab(props: { ctx: Ctx }) {
  const c = props.ctx;
  return (
    <div class="syn-grid fx">
      <Card title="Drive" color={T.curve}>
        <div class="syn-kgrid syn-k1"><K ctx={c} id="fx_drive" label={t('b.sp.overdrive')} color={T.curve} /></div>
      </Card>
      <Card title={t('b.sp.dimension')} color={T.curve}>
        <div class="syn-kgrid syn-k1"><K ctx={c} id="fx_dim" label={t('b.sp.amount')} color={T.curve} hint={t('b.sp.dimHint')} /></div>
      </Card>
      <Card title="Chorus" color={T.curve} head={<Choice ctx={c} id="fx_cmode" select title={t('b.sp.chorusHint')} />}>
        <div class="syn-kgrid syn-k1"><K ctx={c} id="fx_chorus" label={t('b.sp.amount')} color={T.curve} /></div>
      </Card>
      <Card title="Delay" color={T.curve} head={<Choice ctx={c} id="fx_dtime" select />}>
        <div class="syn-kgrid syn-k2">
          <K ctx={c} id="fx_delay" label={t('b.sp.amount')} color={T.curve} />
          <K ctx={c} id="fx_dfb" label={t('b.sp.feedback')} color={T.curve} />
        </div>
      </Card>
      <Card title="Reverb" color={T.curve}>
        <div class="syn-kgrid syn-k3">
          <K ctx={c} id="fx_reverb" label={t('b.sp.amount')} color={T.curve} />
          <K ctx={c} id="fx_rsize" label={t('b.sp.size')} color={T.curve} />
          <K ctx={c} id="fx_rtone" label={t('b.sp.tone')} color={T.curve} />
        </div>
      </Card>
      <Card title={t('b.sp.toneOut')} color={T.curve}>
        <div class="syn-kgrid syn-k2">
          <K ctx={c} id="fx_air" label={t('b.sp.air')} color={T.curve} hint={t('b.sp.airHint')} />
          <K ctx={c} id="fx_out" label={t('b.sp.output')} color={T.curve} />
        </div>
      </Card>
    </div>
  );
}

export function Osc(props: { ctx: Ctx; n: 1 | 2 }) {
  const c = props.ctx, p = 'o' + props.n + '_';
  const indep = () => props.n === 2 && Math.round(c.v('o2_uni')) > 0;
  return (
    <Card title={t('b.sp.osc', { n: props.n })} color={T.curve} class={'osc' + props.n}
      head={
        <>
          <Choice ctx={c} id={p + 'wave'} bare />
          <Choice ctx={c} id={p + 'warp'} select />
          <Show when={props.n === 2}><Choice ctx={c} id="o2_uni" select title="Osc 2 unison" /></Show>
        </>
      }
      dim={c.v(p + 'level') <= 0}>
      <Plot draw={(g, w, h) => drawOsc(g, w, h, c, props.n)}
        deps={() => [c.v(p + 'wave'), c.v(p + 'shape'), c.v(p + 'level'), c.v(p + 'warp'), c.v(p + 'wamt'), c.v('o1_coarse'), c.v('o2_coarse'), c.v('o2_fine'), c.v('o1_wave'), c.v('o2_wave'), c.v('uni_voices'), c.v('uni_detune'), c.v('o2_uni'), c.v('o2_detune')]} />
      <div class={['syn-kgrid', props.n === 1 ? 'syn-k5' : indep() ? 'syn-k7' : 'syn-k6']}>
        <K ctx={c} id={p + 'level'} label={t('b.sp.level')} color={T.curve} />
        <K ctx={c} id={p + 'shape'} label={c.v(p + 'wave') >= WT_FIRST ? t('b.sp.position') : t('b.sp.shape')} color={T.curve} />
        <K ctx={c} id={p + 'coarse'} label={t('b.sp.coarse')} color={T.curve} />
        <Show when={props.n === 2}><K ctx={c} id="o2_fine" label="Fine" color={T.curve} /></Show>
        <K ctx={c} id={p + 'pan'} label={t('b.sp.pan')} color={T.curve} />
        <Show when={indep()}><K ctx={c} id="o2_detune" label="Detune" color={T.curve} /></Show>
        <div class={{ 'syn-off': c.v(p + 'warp') === 0 }} title={c.v(p + 'warp') === 0 ? t('b.sp.warpOff') : undefined}>
          <K ctx={c} id={p + 'wamt'} label={t('b.sp.warp')} color={T.curve} />
        </div>
      </div>
    </Card>
  );
}

// ------------------------------------------------------------------ interactive plots

export function FilterPlot(props: { ctx: Ctx }) {
  const c = props.ctx;
  const onPointerDown = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const el = e.currentTarget as HTMLElement;
    const r = el.getBoundingClientRect();
    const cutDef = c.def('flt_cutoff')!;
    const resDef = c.def('flt_res')!;
    if (e.detail === 2) {
      c.setMany({ flt_cutoff: cutDef.def, flt_res: resDef.def }, t('b.sp.filter'));
      return;
    }
    const gCut = autoTweak(c.target('flt_cutoff'), 'Cutoff', tn => [chanOp(withSynthParam(c.cat, c.ch(), 'flt_cutoff', pVal(cutDef, tn)))], { color: T.curve });
    const gRes = autoTweak(c.target('flt_res'), t('b.sp.resonance'), tn => [chanOp(withSynthParam(c.cat, c.ch(), 'flt_res', pVal(resDef, tn)))], { color: T.curve });
    const apply = (cx: number, cy: number) => {
      const nx = Math.max(0, Math.min(1, (cx - r.left) / r.width));
      const ny = Math.max(0, Math.min(1, 1 - (cy - r.top) / r.height));
      const fc = clampSynth(cutDef, Math.round(20 * Math.pow(1000, nx)));
      const res = clampSynth(resDef, Math.round(ny * 100));
      gCut.move(pNorm(cutDef, fc));
      gRes.move(pNorm(resDef, res));
      say(`Cutoff ${pFmt(cutDef, fc)} · ${t('b.sp.resonance')} ${res}%`);
    };
    apply(e.clientX, e.clientY);
    const mv = (ev: PointerEvent) => apply(ev.clientX, ev.clientY);
    const up = () => { gCut.end(); gRes.end(); window.removeEventListener('pointermove', mv); window.removeEventListener('pointerup', up); };
    window.addEventListener('pointermove', mv);
    window.addEventListener('pointerup', up);
  };
  return (
    <Plot
      class="syn-plot-drag"
      title={t('b.sp.fltDragTip')}
      onPointerDown={onPointerDown}
      draw={(g, w, h) => drawFilter(g, w, h, c)}
      deps={() => [c.v('flt_model'), c.v('flt_type'), c.v('flt_cutoff'), c.v('flt_res'), c.v('flt_hpf')]}
    />
  );
}

export function AdsrPlot(props: { ctx: Ctx; k: 'amp' | 'mod' | 'la' }) {
  const c = props.ctx;
  const onPointerDown = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const el = e.currentTarget as HTMLElement;
    const r = el.getBoundingClientRect();
    const k = props.k;
    const aDef = c.def(k + '_a')!, dDef = c.def(k + '_d')!, sDef = c.def(k + '_s')!, rDef = c.def(k + '_r')!;
    const w = r.width, h = r.height;
    const lw = (ms: number) => Math.log10(1 + ms);
    const hold = 1.4;
    const a0 = c.v(k + '_a'), d0 = c.v(k + '_d'), s0 = c.v(k + '_s') / 100, r0 = c.v(k + '_r');
    const tot = lw(a0) + lw(d0) + hold + lw(r0);
    const sx = (w - 8) / tot, x0 = 4, top = 8, bot = h - 6, y = (lv: number) => bot - lv * (bot - top);
    const xa = x0 + lw(a0) * sx, xd = xa + lw(d0) * sx, xs = xd + hold * sx, xr = xs + lw(r0) * sx;
    const lx = e.clientX - r.left, ly = e.clientY - r.top;
    const pts: Array<['a' | 'ds' | 'r', number, number]> = [['a', xa, y(1)], ['ds', xd, y(s0)], ['r', xr, y(0)]];
    const picked = pts.reduce((best, cur) => (Math.hypot(cur[1] - lx, cur[2] - ly) < Math.hypot(best[1] - lx, best[2] - ly) ? cur : best))[0];
    const startX = e.clientX, startY = e.clientY;
    const mk = (id: string, def: ParamDef, lab: string) =>
      autoTweak(c.target(id), lab, tn => [chanOp(withSynthParam(c.cat, c.ch(), id, pVal(def, tn)))], { color: T.curve });
    const gA = picked === 'a' ? mk(k + '_a', aDef, t('b.sp.attack')) : null;
    const gD = picked === 'ds' ? mk(k + '_d', dDef, t('b.sp.decay')) : null;
    const gS = picked === 'ds' ? mk(k + '_s', sDef, t('b.sp.sustain')) : null;
    const gR = picked === 'r' ? mk(k + '_r', rDef, t('b.sp.release')) : null;
    const mv = (ev: PointerEvent) => {
      const dx = (ev.clientX - startX) / (w * 0.45);
      const dy = (startY - ev.clientY) / (bot - top);
      if (gA) {
        const na = clampSynth(aDef, a0 * Math.pow(10, dx * 2));
        gA.move(pNorm(aDef, na));
        say(`${t('b.sp.attack')} ${pFmt(aDef, na)}`);
      } else if (gD && gS) {
        const nd = clampSynth(dDef, d0 * Math.pow(10, dx * 2));
        const ns = clampSynth(sDef, (s0 + dy) * 100);
        gD.move(pNorm(dDef, nd));
        gS.move(pNorm(sDef, ns));
        say(`${t('b.sp.decay')} ${pFmt(dDef, nd)} · ${t('b.sp.sustain')} ${Math.round(ns)}%`);
      } else if (gR) {
        const nr = clampSynth(rDef, r0 * Math.pow(10, dx * 2));
        gR.move(pNorm(rDef, nr));
        say(`${t('b.sp.release')} ${pFmt(rDef, nr)}`);
      }
    };
    const up = () => { gA?.end(); gD?.end(); gS?.end(); gR?.end(); window.removeEventListener('pointermove', mv); window.removeEventListener('pointerup', up); };
    window.addEventListener('pointermove', mv);
    window.addEventListener('pointerup', up);
  };
  return (
    <Plot
      class="syn-plot-drag"
      title={t('b.sp.envDragTip')}
      onPointerDown={onPointerDown}
      draw={(g, w, h) => drawAdsr(g, w, h, c, props.k)}
      deps={() => [c.v(props.k + '_a'), c.v(props.k + '_d'), c.v(props.k + '_s'), c.v(props.k + '_r'), props.k]}
    />
  );
}

// ------------------------------------------------------------------ building blocks

export function Card(props: { title: string; color: string; class?: string; head?: JSX.Element; dim?: boolean; children: JSX.Element }) {
  return (
    <section class={['fsec syn-card ' + (props.class ?? ''), { dim: !!props.dim }]} style={{ '--sec': skin(props.color), '--sc': skin(props.color) }}>
      <header class="fsec-hd syn-chd"><span class="fsec-t">{props.title}</span><div class="syn-chd-ctl">{props.head}</div></header>
      {props.children}
    </section>
  );
}

export function K(props: { ctx: Ctx; id: string; label: string; color?: string; size?: 'sm' | 'md' | 'lg' | 'hd'; hint?: string; offAt?: number; ends?: [string, string] }) {
  const d = () => props.ctx.def(props.id);
  const fmt = (p: ParamDef, v: number) => (props.offAt != null && v <= props.offAt ? t('b.sp.off') : pFmt(p, v));
  let g: Tweak | null = null;
  const staticOps = (p: ParamDef, t: number) => [chanOp(withSynthParam(props.ctx.cat, props.ctx.ch(), props.id, pVal(p, t)))];
  const modulatable = () => props.ctx.dstOf(props.id) != null;
  const [over, setOver] = createSignal(false);
  const mods = () => (modulatable() ? props.ctx.modsFor(props.id) : []);
  const modLine = () => {
    const m = mods();
    return m.length ? '\nMod: ' + m.map(x => `${x.src} (${x.amt > 0 ? '+' : ''}${x.amt}%)`).join(', ') : '';
  };
  return (
    <Show when={d()}>{p => (
      <div
        class={['syn-kwrap', { modulatable: modulatable(), modulated: mods().length > 0, dropover: over() }]}
        onDragOver={e => { if (modulatable()) { e.preventDefault(); setOver(true); } }}
        onDragLeave={() => setOver(false)}
        onDrop={e => {
          setOver(false);
          // Read destination availability at event time, not as a reactive expression
          // while attaching listeners (which can also leave a stale handler).
          if (!modulatable()) return;
          e.preventDefault();
          const src = dragSrc() ?? Number(e.dataTransfer?.getData('text/plain'));
          if (src > 0) props.ctx.routeMod(src, props.id);
          setDragSrc(null);
        }}
      >
        <Knob key={'syn' + props.id} label={props.label} size={props.size ?? 'sm'} color={skin(props.color)} ends={props.ends}
          t={() => pNorm(p(), props.ctx.v(props.id))} text={() => fmt(p(), props.ctx.v(props.id))}
          zero={() => (p().min < 0 && p().max > 0 && !p().log ? pNorm(p(), 0) : 0)}
          title={paramTip('synth', props.id, tName(p().label), [props.hint, t('d.ui.knob.tip')].filter(Boolean).join('\n')) + modLine()}
          onStart={() => { g = autoTweak(props.ctx.target(props.id), props.label, t => staticOps(p(), t), { color: props.color }); }}
          onChange={t => { g?.move(t); say(props.label + ' ' + fmt(p(), pVal(p(), t))); }}
          onEnd={() => { g?.end(); g = null; }}
          onReset={() => props.ctx.set(props.id, p().def, props.label)}
          automated={() => props.ctx.auto(props.id)}
          overridden={() => isOverridden(props.ctx.target(props.id))}
          locate={() => locateMatches(props.ctx.target(props.id))}
          onMenu={(x, y) => props.ctx.menu(props.id, x, y)}
          onWheel={t => autoWheel(props.ctx.target(props.id), 'syn' + props.id, props.label, t, t2 => staticOps(p(), t2), { color: props.color })} />
        <Show when={mods().length > 0}><span class="syn-moddot" aria-hidden="true" /></Show>
      </div>
    )}</Show>
  );
}

export function Choice(props: { ctx: Ctx; id: string; bare?: boolean; select?: boolean; title?: string; labels?: string[] }) {
  const d = () => props.ctx.def(props.id);
  const title = () => paramTip('synth', props.id, tName(d()!.label), props.title);
  // a synth channel's matrix does not offer the Hybrid's own destinations
  const shown = () => { const o = d()?.options; return o && /^m\d+_dst$/.test(props.id) ? dstOptions(o, props.ctx.ch()) : o; };
  const label = (o: string, i: number) => props.labels?.[i] ?? tName(o);
  return (
    <Show when={shown()}>{opts => (
      <Show when={opts().length <= 5 && !props.select} fallback={
        <select class={['sel syn-sel', { auto: props.ctx.auto(props.id), 'loc-pulse': locateMatches(props.ctx.target(props.id)) }]} title={title()} value={String(Math.round(props.ctx.v(props.id)))} onChange={e => props.ctx.set(props.id, +e.currentTarget.value)}
          onContextMenu={e => { e.preventDefault(); e.stopPropagation(); props.ctx.menu(props.id, e.clientX, e.clientY); }}>
          <For each={opts()}>{(o, i) => <option value={String(i())}>{label(o, i())}</option>}</For>
        </select>}>
        <Segmented small options={opts().map((o, i) => label(o, i))} value={() => Math.round(props.ctx.v(props.id))} pick={i => props.ctx.set(props.id, i)} title={title()}
          onMenu={(x, y) => props.ctx.menu(props.id, x, y)} locate={() => locateMatches(props.ctx.target(props.id))} />
      </Show>
    )}</Show>
  );
}

/** Bipolar amount as a horizontal bar from the centre (drag ↔, 2× klik = 0). */
export function AmtBar(props: { ctx: Ctx; id: string }) {
  const v = () => props.ctx.v(props.id);
  const down = (e: PointerEvent) => {
    if (e.button !== 0) return; e.preventDefault();
    const el = e.currentTarget as HTMLElement, r = el.getBoundingClientRect();
    if (e.detail === 2) { props.ctx.set(props.id, 0, t('b.sp.modAmt')); return; }
    const g = new Gesture(t('b.sp.modAmt'));
    const at = (x: number) => { const amt = Math.max(-1, Math.min(1, ((x - r.left) / r.width) * 2 - 1)); g.update([chanOp(withSynthParam(props.ctx.cat, props.ctx.ch(), props.id, Math.round(amt * 100)))]); say(t('b.sp.amtSay', { n: Math.round(amt * 100) })); };
    at(e.clientX);
    const mv = (ev: PointerEvent) => at(ev.clientX);
    const up = () => { g.end(); window.removeEventListener('pointermove', mv); window.removeEventListener('pointerup', up); };
    window.addEventListener('pointermove', mv); window.addEventListener('pointerup', up);
  };
  return (
    <div class={['syn-amt', { auto: props.ctx.auto(props.id), 'loc-pulse': locateMatches(props.ctx.target(props.id)) }]} onPointerDown={down} title={t('b.sp.amtTitle')}
      onContextMenu={e => { e.preventDefault(); e.stopPropagation(); props.ctx.menu(props.id, e.clientX, e.clientY); }}>
      <div class="fill" style={{ left: (v() < 0 ? 50 + v() / 2 : 50) + '%', width: Math.abs(v()) / 2 + '%' }} />
      <span>{(v() > 0 ? '+' : '') + Math.round(v())}%</span>
    </div>
  );
}

/** The four macros, on every tab. Each is named after what the matrix routes it to and can be
 *  dragged onto any modulatable knob to create a routing. */
function Macros(props: { ctx: Ctx }) {
  const c = props.ctx;
  const targets = (n: number) => {
    const src = 8 + n, out: string[] = [];
    for (const s of SLOTS) {
      if (Math.round(c.v(`m${s}_src`)) !== src || c.v(`m${s}_amt`) === 0) continue;
      const name = c.def(`m${s}_dst`)?.options?.[Math.round(c.v(`m${s}_dst`))];
      if (name && !out.includes(tName(name))) out.push(tName(name));
    }
    return out;
  };
  return (
    <div class="syn-macros">
      <span class="t">{t('b.sp.macros')}</span>
      <For each={[1, 2, 3, 4]}>{n => {
        const tg = () => targets(n);
        return (
          <div class={['syn-macro', { free: !tg().length }]} title={tg().length ? `Macro ${n} → ${tg().join(', ')}` : t('b.sp.macroFree', { n })}>
            <ModChip src={8 + n} label={`M${n}`} color={T.curve} />
            <K ctx={c} id={`macro${n}`} label={tg().length ? tg()[0] + (tg().length > 1 ? ` +${tg().length - 1}` : '') : `Macro ${n}`} color={T.curve} />
          </div>
        );
      }}</For>
    </div>
  );
}

/** A canvas that redraws when its deps or the theme change. */
export function Plot(props: {
  draw: (g: CanvasRenderingContext2D, w: number, h: number) => void;
  deps: () => unknown[];
  class?: string;
  title?: string;
  onPointerDown?: (e: PointerEvent) => void;
}) {
  let cv!: HTMLCanvasElement;
  const paint = () => {
    const w = cv.clientWidth, h = cv.clientHeight; if (!w || !h) return;
    const dpr = window.devicePixelRatio || 1;
    if (cv.width !== Math.round(w * dpr) || cv.height !== Math.round(h * dpr)) { cv.width = Math.round(w * dpr); cv.height = Math.round(h * dpr); }
    const g = cv.getContext('2d')!;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.lineJoin = g.lineCap = 'round';
    g.clearRect(0, 0, w, h);
    props.draw(g, w, h);
  };
  onMount(() => { const ro = new ResizeObserver(paint); ro.observe(cv); onCleanup(() => ro.disconnect()); });
  effect(() => { props.deps(); themeVersion(); paint(); });
  return (
    <div class="flcd syn-lcd">
      <canvas ref={cv} class={['syn-plot', props.class]} title={props.title} onPointerDown={props.onPointerDown} />
    </div>
  );
}

// ------------------------------------------------------------------ drawings

export function grid(g: CanvasRenderingContext2D, w: number, h: number, cols = 8, rows = 4) {
  const c = { bg: T.viz, grid: T.vizGrid, label: T.vizLabel };
  g.fillStyle = c.bg; g.fillRect(0, 0, w, h);
  g.strokeStyle = c.grid; g.lineWidth = 1; g.beginPath();
  for (let i = 1; i < cols; i++) { const x = Math.round(i * w / cols) + 0.5; g.moveTo(x, 0); g.lineTo(x, h); }
  for (let i = 1; i < rows; i++) { const y = Math.round(i * h / rows) + 0.5; g.moveTo(0, y); g.lineTo(w, y); }
  g.stroke();
}

/** Wave `w` at shape/position `s` ∈ [0,1], phase x ∈ [0,1): the engine's own tables (`catalog.waves`),
 * frames crossfaded like the oscillator; Square is a pulse of width 0.5 − 0.45·s made of two saws. */
function tableAt(waves: number[][][], w: number, s: number, x: number): number {
  const read = (f: number[], ph: number) => { const n = f.length, y = (ph - Math.floor(ph)) * n, i = Math.floor(y) % n, fr = y - Math.floor(y); return f[i] + (f[(i + 1) % n] - f[i]) * fr; };
  if (w === SQUARE) { const saw = waves[SAW]?.[0]; return saw ? (read(saw, x) - read(saw, x + 0.5 - 0.45 * s)) * 0.5 : 0; }
  const fr = waves[w]; if (!fr?.length) return 0;
  const pos = s * (fr.length - 1), f0 = Math.min(fr.length - 1, Math.floor(pos)), k = pos - f0;
  const a = read(fr[f0], x);
  return k > 1e-4 ? a + (read(fr[Math.min(fr.length - 1, f0 + 1)], x) - a) * k : a;
}

/** A warp's table phase and gain at phase x (mirrors `voice::warp_phase`); `m` is the FM modulator. */
function warpAt(mode: number, a: number, x: number, m: number): [number, number] {
  const frac = (v: number) => v - Math.floor(v);
  switch (mode) {
    case 1: { const e = Math.min(x, 1 - x), win = 0.035, s = Math.sin(Math.min(1, e / win) * Math.PI / 2);
      return [frac(x * (1 + 7 * a)), e < win ? 1 - Math.min(1, a * 6) * (1 - s * s) : 1]; }
    case 2: { const y = 2 * x - 1; return [0.5 + 0.5 * ((1 - a) * y + a * y * y * y), 1]; }
    case 3: { const b = 0.95 * a / (Math.PI * 2), q1 = frac(x + b * Math.sin(Math.PI * 2 * x)); return [frac(q1 + b * Math.sin(Math.PI * 2 * q1)), 1]; }
    case 4: return [frac(x + a * m), 1];
    default: return [x, 1];
  }
}

function drawOsc(g: CanvasRenderingContext2D, w: number, h: number, c: Ctx, n: 1 | 2) {
  grid(g, w, h);
  const p = 'o' + n + '_', wave = Math.round(c.v(p + 'wave')), s = c.v(p + 'shape') / 100, lvl = c.v(p + 'level') / 100;
  const o2u = Math.round(c.v('o2_uni'));
  const voices = n === 2 && o2u > 0 ? ([1, 3, 5, 7][o2u - 1] ?? 1) : ([1, 3, 5, 7][Math.round(c.v('uni_voices'))] ?? 1);
  const det = (n === 2 && o2u > 0 ? c.v('o2_detune') : c.v('uni_detune')) / 100;
  const mid = h / 2, amp = (h / 2 - 7) * Math.max(0.18, lvl);
  const waves = c.cat.waves ?? [];
  const mode = Math.round(c.v(p + 'warp')), wa = c.v(p + 'wamt') / 100;
  const o = n === 1 ? 'o2_' : 'o1_', ratio = Math.pow(2, ((n === 1 ? 1 : -1) * (c.v('o2_coarse') + c.v('o2_fine') / 100 - c.v('o1_coarse'))) / 12);
  const ow = Math.round(c.v(o + 'wave')), os = c.v(o + 'shape') / 100;
  const at = (x: number) => {
    const [q, gain] = warpAt(mode, wa, x, mode === 4 ? tableAt(waves, ow, os, x * ratio) : 0);
    return tableAt(waves, wave, s, q) * gain;
  };
  // 2.5D stacked wavetable frames behind the active position
  const fr = wave === SQUARE ? 0 : (waves[wave]?.length ?? 0);
  if (fr > 2) {
    for (let f = 0; f < fr; f++) {
      const tPos = f / (fr - 1);
      const dy = (tPos - s) * 14;
      const dx = (tPos - s) * 8;
      g.beginPath();
      for (let i = 0; i <= w; i += 2) {
        const y = mid + dy - tableAt(waves, wave, tPos, (i / w * 2) % 1) * amp * 0.72;
        i ? g.lineTo(i + dx, y) : g.moveTo(i + dx, y);
      }
      g.strokeStyle = rgba(T.curve, 0.08 + (1 - Math.abs(tPos - s)) * 0.08);
      g.lineWidth = 1;
      g.stroke();
    }
  }
  const path = (phase: number) => {
    g.beginPath();
    for (let i = 0; i <= w; i++) { const x = ((i / w) * 2 + phase) % 1; const y = mid - at(x) * amp; i ? g.lineTo(i, y) : g.moveTo(i, y); }
  };
  for (let k = 1; k < voices; k++) { path(((k * 0.618) % 1) * det * 0.5); g.strokeStyle = rgba(T.curve, 0.2); g.lineWidth = 1.4; g.stroke(); }
  path(0);
  g.lineTo(w, mid); g.lineTo(0, mid); g.closePath();
  g.fillStyle = rgba(T.curve, 0.14); g.fill();
  path(0); g.strokeStyle = T.curve; g.lineWidth = 2; g.shadowColor = rgba(T.curve, 0.6); g.shadowBlur = 6; g.stroke(); g.shadowBlur = 0;
}

function drawFilter(g: CanvasRenderingContext2D, w: number, h: number, c: Ctx) {
  grid(g, w, h, 8, 4);
  const model = Math.round(c.v('flt_model')), type = Math.round(c.v('flt_type')), fc = c.v('flt_cutoff'), res = c.v('flt_res') / 100, hpf = c.v('flt_hpf');
  const top = 18, bot = -36, ydb = (db: number) => (top - Math.max(bot, Math.min(top, db))) / (top - bot) * h;
  const fx = (f: number) => Math.log(f / 20) / Math.log(1000) * w;
  g.font = font('11px'); g.fillStyle = T.vizLabel;
  for (const f of [100, 1000, 10000]) g.fillText(f >= 1000 ? f / 1000 + 'k' : String(f), fx(f) + 3, h - 4);
  g.beginPath();
  for (let i = 0; i <= w; i++) {
    const db = filterDb(model, type, fc, res, hpf, 20 * Math.pow(1000, i / w));
    i ? g.lineTo(i, ydb(db)) : g.moveTo(i, ydb(db));
  }
  g.strokeStyle = T.curve; g.lineWidth = 2; g.shadowColor = rgba(T.curve, 0.6); g.shadowBlur = 6; g.stroke(); g.shadowBlur = 0;
  g.lineTo(w, h); g.lineTo(0, h); g.closePath(); g.fillStyle = rgba(T.curve, 0.14); g.fill();
  const cx = fx(fc), cy = ydb(filterDb(model, type, fc, res, hpf, fc));
  g.fillStyle = rgba(T.curve, 0.25); g.beginPath(); g.arc(cx, cy, 8, 0, Math.PI * 2); g.fill();
  g.fillStyle = T.curve; g.beginPath(); g.arc(cx, cy, 4, 0, Math.PI * 2); g.fill();
  if (hpf > 20.5) { g.fillStyle = rgba(T.curve, 0.6); g.beginPath(); g.arc(fx(hpf), ydb(0), 3, 0, Math.PI * 2); g.fill(); }
}

function drawAdsr(g: CanvasRenderingContext2D, w: number, h: number, c: Ctx, k: 'amp' | 'mod' | 'la') {
  grid(g, w, h, 8, 4);
  const a = c.v(k + '_a'), d = c.v(k + '_d'), s = c.v(k + '_s') / 100, r = c.v(k + '_r');
  const lw = (t: number) => Math.log10(1 + t);
  const hold = 1.4, tot = lw(a) + lw(d) + hold + lw(r);
  const sx = (w - 8) / tot, x0 = 4, top = 8, bot = h - 6, y = (lv: number) => bot - lv * (bot - top);
  const xa = x0 + lw(a) * sx, xd = xa + lw(d) * sx, xs = xd + hold * sx, xr = xs + lw(r) * sx;
  g.beginPath(); g.moveTo(x0, y(0));
  for (let i = 1; i <= 24; i++) { const t = i / 24; g.lineTo(x0 + (xa - x0) * t, y(1 - Math.pow(1 - t, 2.2))); }
  for (let i = 1; i <= 24; i++) { const t = i / 24; g.lineTo(xa + (xd - xa) * t, y(s + (1 - s) * Math.pow(1 - t, 3))); }
  g.lineTo(xs, y(s));
  for (let i = 1; i <= 24; i++) { const t = i / 24; g.lineTo(xs + (xr - xs) * t, y(s * Math.pow(1 - t, 3))); }
  g.strokeStyle = T.curve; g.lineWidth = 2; g.shadowColor = rgba(T.curve, 0.6); g.shadowBlur = 6; g.stroke(); g.shadowBlur = 0;
  g.lineTo(xr, bot); g.lineTo(x0, bot); g.closePath(); g.fillStyle = rgba(T.curve, 0.14); g.fill();
  for (const [px, py] of [[xa, y(1)], [xd, y(s)], [xs, y(s)], [xr, y(0)]]) {
    g.fillStyle = rgba(T.curve, 0.25); g.beginPath(); g.arc(px, py, 6.5, 0, Math.PI * 2); g.fill();
    g.fillStyle = T.curve; g.beginPath(); g.arc(px, py, 3.5, 0, Math.PI * 2); g.fill();
  }
  g.font = font('11px'); g.fillStyle = T.vizLabel;
  g.fillText('A', (x0 + xa) / 2 - 3, h - 2); g.fillText('D', (xa + xd) / 2 - 3, h - 2); g.fillText('S', (xd + xs) / 2 - 3, h - 2); g.fillText('R', (xs + xr) / 2 - 3, h - 2);
}

export function drawLfo(g: CanvasRenderingContext2D, w: number, h: number, wave: number) {
  grid(g, w, h, 8, 2);
  const mid = h / 2, amp = h / 2 - 8, wv = Math.round(wave);
  const hold = [0.6, -0.3, 0.9, -0.7, 0.2, -0.9, 0.5, 0.1];
  g.beginPath();
  for (let i = 0; i <= w; i++) {
    const pos = (i / w) * 2, x = pos % 1, cyc = Math.floor(pos);
    let y: number;
    if (wv === 0) y = Math.sin(Math.PI * 2 * x);
    else if (wv === 1) y = 1 - 4 * Math.abs(x - 0.5);
    else if (wv === 2) y = 1 - 2 * x;
    else if (wv === 3) y = x < 0.5 ? 1 : -1;
    else if (wv === 4) y = hold[(cyc * 4 + Math.floor(x * 4)) % hold.length];
    else {
      // Wander: smoothstep interpolation between random targets
      const seg = pos * 3, idx = Math.floor(seg), f = seg - idx, sm = f * f * (3 - 2 * f);
      const a = hold[idx % hold.length], b = hold[(idx + 1) % hold.length];
      y = a + (b - a) * sm;
    }
    const py = mid - y * amp; i ? g.lineTo(i, py) : g.moveTo(i, py);
  }
  g.strokeStyle = T.curve; g.lineWidth = 2; g.shadowColor = rgba(T.curve, 0.6); g.shadowBlur = 6; g.stroke(); g.shadowBlur = 0;
}
