// Resonator: one-screen physical-modeling instrument panel (no tabs).
// Four musical sections left to right: Exciter (what hits it?) · Resonator (what rings?) ·
// Life (velocity, drift, motion) · Space (ensemble & room), plus a live 24-mode spectrum
// visualizer computed from the same physical ratio tables as `crates/engine/src/resonator.rs`,
// a preset bar (‹ › + dropdown picker), and a one-step undoable Mutate button.
import { createMemo, For, Show } from 'solid-js';
import { createSignal, onCleanup } from '../lib/reactive';
import {
  RES_BRIGHTNESS, RES_DECAY_S, RES_DYNAMICS, RES_ENSEMBLE, RES_EXCITER, RES_GRIT,
  RES_HARDNESS, RES_LIFE, RES_MATERIAL, RES_MOTION, RES_MOTION_TARGET, RES_POSITION,
  RES_SPACE, RES_STRUCTURE, RES_SUSTAIN, type Channel, type ResonatorParam, type ResonatorState,
} from '../api/types';
import { clamp } from '../lib/format';
import { t, type TranslationKey } from '../lib/i18n';
import { decayFromNorm, decayToNorm, modeProfile, mutateResonator, RES_PRESETS, resonatorDefault, type ResonatorPreset } from '../lib/resonator';
import { autoDisplay, autoTweak, autoWheel, isAutomated, isOverridden, paramMenu, type Tweak } from '../state/automation';
import { commit } from '../state/edit';
import { locateMatches } from '../state/locate';
import { chanById, chanOp } from '../state/pattern';
import { say } from '../state/ui';
import { Knob, Segmented } from '../ui/Knob';

type ResChannel = Extract<Channel, { kind: 'resonator' }>;

const C_EXC = 'var(--res-exc)';
const C_RES = 'var(--res-res)';
const C_LIFE = 'var(--res-life)';
const C_SPACE = 'var(--res-space)';

const MAT_TICKS: [number, TranslationKey][] = [
  [0, 'b.res.matString'],
  [25, 'b.res.matWood'],
  [50, 'b.res.matGlass'],
  [75, 'b.res.matMetal'],
  [100, 'b.res.matMembrane'],
];

const decayText = (sec: number) => (sec >= 1 ? sec.toFixed(2) + ' s' : Math.round(sec * 1000) + ' ms');

function materialLabel(pct: number): string {
  const m = clamp(pct, 0, 100) / 25;
  const i0 = Math.min(3, Math.floor(m));
  const f = m - i0;
  const a = t(MAT_TICKS[i0][1]), b = t(MAT_TICKS[i0 + 1][1]);
  if (f < 0.15) return a;
  if (f > 0.85) return b;
  return `${a}/${b}`;
}

/** Live 24-mode frequency/amplitude/decay spectrum computed from the physical ratio tables. */
function ModeSpectrum(props: { material: () => number; structure: () => number; position: () => number; brightness: () => number; decay: () => number }) {
  const bars = createMemo(() => modeProfile(props.material(), props.structure(), props.position(), props.brightness(), props.decay()));
  const W = 316, H = 68, PAD_X = 10, PAD_TOP = 8, PAD_BOT = 14;
  const maxRatio = () => Math.max(12, bars().at(-1)?.ratio ?? 24);
  const xOf = (ratio: number) => {
    const tLog = Math.log(Math.max(1, ratio)) / Math.log(maxRatio());
    return PAD_X + tLog * (W - PAD_X * 2);
  };
  const strikePct = () => Math.round((0.5 - 0.44 * clamp(props.position() / 100, 0, 1)) * 100);
  return (
    <div class="res-spec flcd" title={t('b.res.specTip')}>
      <svg viewBox={`0 0 ${W} ${H}`} width="100%" height={H} aria-label={t('b.res.specLabel')}>
        <line x1={PAD_X} y1={H - PAD_BOT} x2={W - PAD_X} y2={H - PAD_BOT} stroke="var(--lcd-grid)" stroke-width="1" />
        {/* Harmonic octave reference ticks: 1x, 2x, 4x, 8x, 16x */}
        <For each={[1, 2, 4, 8, 16]}>{r => (
          <Show when={r <= maxRatio()}>
            <g>
              <line x1={xOf(r)} y1={PAD_TOP} x2={xOf(r)} y2={H - PAD_BOT} stroke="var(--lcd-grid)" stroke-width="0.7" stroke-dasharray="2 2" />
              <text x={xOf(r)} y={H - 2} text-anchor="middle" fill="var(--lcd-dim)" font-size="10" font-family="var(--mono)">{r}×</text>
            </g>
          </Show>
        )}</For>
        <For each={bars()}>{(b, i) => {
          const x = xOf(b.ratio);
          const h = Math.max(1.5, b.level * (H - PAD_TOP - PAD_BOT - 2));
          const y = H - PAD_BOT - h;
          const op = 0.28 + 0.72 * b.relDecay;
          const fill = i() === 0 ? 'var(--lcd-hi)' : 'var(--lcd-ink)';
          return (
            <g>
              <line x1={x} y1={H - PAD_BOT} x2={x} y2={y} stroke={fill} stroke-opacity={op} stroke-width={i() === 0 ? 2.6 : 1.9} stroke-linecap="round" />
              <Show when={b.level > 0.14}>
                <circle cx={x} cy={y} r={i() === 0 ? 2.2 : 1.4} fill={fill} fill-opacity={op} />
              </Show>
            </g>
          );
        }}</For>
      </svg>
      <div class="flcd-meta">
        <span>{materialLabel(props.material())}</span>
        <span>{t('b.res.specPos', { n: String(strikePct()) })}</span>
      </div>
    </div>
  );
}

export function ResonatorPanel(props: { c: ResChannel }) {
  const live = () => (chanById(props.c.id) ?? props.c) as ResChannel;
  const [browsing, setBrowsing] = createSignal(false);
  const wheelKey = (p: string) => 'res:' + p + ':' + props.c.id;

  const base = () => live().resonator;
  const at = (param: ResonatorParam) => autoDisplay({ kind: 'resonator', chanId: props.c.id, param });
  const k = createMemo(() => {
    const b = base();
    return {
      exciter: at('exciter') ?? b.exciter,
      hardness: at('hardness') ?? b.hardness,
      grit: at('grit') ?? b.grit,
      sustain: at('sustain') ?? b.sustain,
      material: at('material') ?? b.material,
      structure: at('structure') ?? b.structure,
      position: at('position') ?? b.position,
      brightness: at('brightness') ?? b.brightness,
      decay: at('decay') ?? b.decay,
      dynamics: at('dynamics') ?? b.dynamics,
      motion: at('motion') ?? b.motion,
      motionTarget: at('motionTarget') ?? b.motionTarget,
      life: at('life') ?? b.life,
      ensemble: at('ensemble') ?? b.ensemble,
      space: at('space') ?? b.space,
    };
  });

  const writeRes = (next: ResonatorState) => [chanOp(live(), { resonator: next } as Partial<Channel>)];

  const loadPreset = (p: ResonatorPreset) => {
    const next: ResonatorState = { preset: p.name, ...p.state };
    commit(writeRes(next), t('b.res.presetUndo', { name: p.name }));
    say(t('b.res.presetSay', { name: p.name, genre: p.genre }));
  };

  const stepPreset = (delta: number) => {
    const cur = base().preset;
    const i = RES_PRESETS.findIndex(p => p.name === cur);
    const nextIdx = i < 0 ? (delta > 0 ? 0 : RES_PRESETS.length - 1) : (i + delta + RES_PRESETS.length) % RES_PRESETS.length;
    loadPreset(RES_PRESETS[nextIdx]);
  };

  const doMutate = () => {
    const next = mutateResonator(base());
    commit(writeRes(next), t('b.res.mutateUndo'));
    say(t('b.res.mutateSay'));
  };

  const knob = (
    lab: TranslationKey,
    titleKey: TranslationKey,
    tv: () => number,
    text: () => string,
    patch: (v: number) => ResonatorState,
    def: number,
    param: ResonatorParam,
    color: string,
    ends?: [TranslationKey, TranslationKey],
  ) => {
    let g: Tweak | null = null;
    const op = (v: number) => writeRes(patch(v));
    const target = () => ({ kind: 'resonator' as const, chanId: props.c.id, param });
    const reset = () => commit(op(def), t('b.res.gest', { name: t(lab) }));
    return (
      <Knob
        key={wheelKey(param)}
        label={t(lab)}
        title={t('b.res.knobTitle', { title: t(titleKey) })}
        t={tv}
        text={text}
        color={color}
        ends={ends ? [t(ends[0]), t(ends[1])] : undefined}
        automated={() => isAutomated(target())}
        overridden={() => isOverridden(target())}
        locate={() => locateMatches(target())}
        onMenu={(x, y) => paramMenu(x, y, target(), reset, props.c.color)}
        onStart={() => { g = autoTweak(target(), t('b.res.gest', { name: t(lab) }), v => op(v)); }}
        onChange={v => { g?.move(v); say(props.c.name + ' · ' + t(lab).toLowerCase() + ' ' + text()); }}
        onEnd={() => { g?.end(); g = null; }}
        onReset={reset}
        onWheel={v => autoWheel(target(), wheelKey(param), t('b.res.gest', { name: t(lab) }), v, vv => op(vv))}
      />
    );
  };

  const pctKnob = (lab: TranslationKey, tip: TranslationKey, param: Exclude<ResonatorParam, 'exciter' | 'motionTarget' | 'decay'>, def: number, color: string, ends?: [TranslationKey, TranslationKey]) =>
    knob(
      lab,
      tip,
      () => k()[param] / 100,
      () => Math.round(k()[param]) + ' %',
      v => ({ ...base(), preset: null, [param]: Math.round(clamp(v, 0, 1) * 100) }),
      def / 100,
      param,
      color,
      ends,
    );

  const curPreset = () => RES_PRESETS.find(p => p.name === base().preset);
  // a fresh channel has no preset but has not been edited either
  const isInit = () => {
    const b = base(), d = resonatorDefault();
    // the preset is compared nullishly: the engine leaves out a `None` one, so a synced
    // channel has no `preset` key at all where the local default holds null
    return b.preset == null && (Object.keys(d) as (keyof typeof d)[]).every(k => k === 'preset' || b[k] === d[k]);
  };
  const excOptions = () => [t('b.res.excStrike'), t('b.res.excPluck'), t('b.res.excBow'), t('b.res.excDust')];
  const mtOptions = () => [t('b.res.mtPosition'), t('b.res.mtBrightness'), t('b.res.mtShimmer')];

  const targetFor = (param: ResonatorParam) => ({ kind: 'resonator' as const, chanId: props.c.id, param });
  const controlTweak = (param: 'exciter' | 'motionTarget' | 'material', max: number, labelKey: TranslationKey) =>
    autoTweak(targetFor(param), t('b.res.gest', { name: t(labelKey) }),
      norm => writeRes({ ...base(), preset: null, [param]: Math.round(norm * max) }),
      { current: k()[param] / max, paramLabel: t(labelKey), color: props.c.color });
  const pickDiscrete = (param: 'exciter' | 'motionTarget', v: number, labelKey: TranslationKey, valueLabel: string) => {
    const max = param === 'exciter' ? RES_EXCITER.max : RES_MOTION_TARGET.max;
    const g = controlTweak(param, max, labelKey);
    g.move(v / max);
    g.end();
    say(props.c.name + ' · ' + t(labelKey).toLowerCase() + ' ' + valueLabel);
  };

  // an accessor: the window keeps this panel when it switches to another Resonator
  const materialTarget = () => targetFor('material');
  const beginMaterial = () => controlTweak('material', RES_MATERIAL.max, 'b.res.material');
  let materialDrag: Tweak | null = null;
  let stopMaterial: (() => void) | null = null;
  onCleanup(() => stopMaterial?.());
  const materialDown = (e: PointerEvent) => {
    if (e.button !== 0 || !e.isPrimary || stopMaterial) return;
    const w = (e.currentTarget as HTMLInputElement).ownerDocument.defaultView ?? window;
    const release = (ev: PointerEvent) => { if (ev.pointerId === e.pointerId) stop(); };
    const stop = () => {
      w.removeEventListener('pointerup', release);
      w.removeEventListener('pointercancel', release);
      w.removeEventListener('blur', stop);
      materialDrag?.end();
      materialDrag = null;
      stopMaterial = null;
    };
    stopMaterial = stop;
    w.addEventListener('pointerup', release);
    w.addEventListener('pointercancel', release);
    w.addEventListener('blur', stop);
  };
  const setMaterial = (value: number, label: string, drag = false) => {
    const g = drag && stopMaterial ? (materialDrag ??= beginMaterial()) : beginMaterial();
    g.move(value / RES_MATERIAL.max);
    if (g !== materialDrag) g.end();
    say(props.c.name + ' · ' + label);
  };

  return (
    <div class="res-panel face face-console">
      {/* Top bar: preset selector + Mutate */}
      <div class="syn-top res-top">
        <div class="syn-preset">
          <button class="arrow" title={t('b.sp.prev') + '\n' + t('u.presetPrev')} onClick={() => stepPreset(-1)}>‹</button>
          <button
            class={['name', { open: browsing() }]}
            onClick={() => setBrowsing(!browsing())}
            title={t('b.res.choosePreset')}
            aria-expanded={browsing() ? 'true' : 'false'}
          >
            <span class="ell">{base().preset ?? (isInit() ? t('b.res.initSound') : t('b.sp.custom'))}</span>
            <Show when={!isInit()}>
              <span class="cat">{curPreset()?.genre ?? t('b.sp.edited')}</span>
            </Show>
          </button>
          <button class="arrow" title={t('b.sp.next') + '\n' + t('u.presetNext')} onClick={() => stepPreset(1)}>›</button>
        </div>
        <div class="res-subtitle">{t('b.res.subtitle')}</div>
        <button class="res-mutate" title={t('b.res.mutateTip')} onClick={doMutate}>
          {t('b.res.mutate')}
        </button>
      </div>

      {/* Compact inline preset picker when open */}
      <Show when={browsing()}>
        <div class="res-presets">
          <For each={RES_PRESETS}>{p => (
            <button title={t('u.presetPick')}
              class={['res-pitem', { on: base().preset === p.name }]}
              onClick={() => { loadPreset(p); setBrowsing(false); }}
            >
              <span class="res-pname">{p.name}</span>
              <span class="res-pgenre">{p.genre}</span>
            </button>
          )}</For>
        </div>
      </Show>

      {/* One-screen 4-section layout: Exciter | Resonator | Life | Space */}
      <div class="res-grid">
        {/* 1. EXCITER (What hits it?) */}
        <section class="fsec" style={{ '--sec': C_EXC }}>
          <header class="fsec-hd">
            <span class="fsec-t">{t('b.res.secExciter')}</span>
            <span class="fsec-s">{t('b.res.secExciterSub')}</span>
          </header>
          <div class="res-segwrap">
            <Segmented
              options={excOptions()}
              value={() => k().exciter}
              pick={i => pickDiscrete('exciter', i, 'b.res.exciter', excOptions()[i] ?? '')}
              title={t('b.res.exciterTip')}
              color={C_EXC}
              small
              locate={() => locateMatches({ kind: 'resonator', chanId: props.c.id, param: 'exciter' })}
              onMenu={(x, y) => paramMenu(x, y, { kind: 'resonator', chanId: props.c.id, param: 'exciter' },
                () => pickDiscrete('exciter', RES_EXCITER.def, 'b.res.exciter', excOptions()[RES_EXCITER.def]), props.c.color)}
            />
          </div>
          <div class="fknobs">
            {pctKnob('b.res.hardness', 'b.res.hardnessTip', 'hardness', RES_HARDNESS.def, C_EXC, ['b.res.endFelt', 'b.res.endMetal'])}
            {pctKnob('b.res.grit', 'b.res.gritTip', 'grit', RES_GRIT.def, C_EXC)}
            {pctKnob('b.res.sustain', 'b.res.sustainTip', 'sustain', RES_SUSTAIN.def, C_EXC)}
          </div>
        </section>

        {/* 2. RESONATOR (What rings?) */}
        <section class="fsec" style={{ '--sec': C_RES }}>
          <header class="fsec-hd">
            <span class="fsec-t">{t('b.res.secResonator')}</span>
            <span class="fsec-s">{t('b.res.secResonatorSub')}</span>
          </header>
          <ModeSpectrum
            material={() => k().material}
            structure={() => k().structure}
            position={() => k().position}
            brightness={() => k().brightness}
            decay={() => k().decay}
          />
          {/* Continuous Material slider with clickable material anchor tick labels */}
          <div
            class={['res-mat', { auto: isAutomated(materialTarget()), ovr: isOverridden(materialTarget()), 'loc-pulse': locateMatches(materialTarget()) }]}
            title={t('b.res.materialTip')}
            onContextMenu={e => {
              e.preventDefault();
              paramMenu(e.clientX, e.clientY, materialTarget(), () => setMaterial(RES_MATERIAL.def, materialLabel(RES_MATERIAL.def)), props.c.color);
            }}
          >
            <div class="res-mat-hd">
              <span>{t('b.res.material')}</span>
              <span class="res-mat-val">{materialLabel(k().material)} · {Math.round(k().material)}%</span>
            </div>
            <input
              type="range"
              class="res-mat-range"
              min="0"
              max="100"
              step="1"
              value={Math.round(k().material)}
              aria-label={t('b.res.material')}
              onPointerDown={materialDown}
              onInput={e => {
                const v = e.currentTarget.valueAsNumber;
                setMaterial(v, t('b.res.material').toLowerCase() + ' ' + materialLabel(v), true);
              }}
            />
            <div class="res-mat-ticks">
              <For each={MAT_TICKS}>{([val, key]) => (
                <button
                  class={['res-mtick', { on: Math.abs(k().material - val) < 12.5 }]}
                  onClick={() => setMaterial(val, t(key))}
                >{t(key)}</button>
              )}</For>
            </div>
          </div>
          <div class="fknobs fknobs-4">
            {pctKnob('b.res.structure', 'b.res.structureTip', 'structure', RES_STRUCTURE.def, C_RES, ['b.res.endTune', 'b.res.endStretch'])}
            {pctKnob('b.res.position', 'b.res.positionTip', 'position', RES_POSITION.def, C_RES, ['b.res.endCenter', 'b.res.endEdge'])}
            {pctKnob('b.res.brightness', 'b.res.brightnessTip', 'brightness', RES_BRIGHTNESS.def, C_RES)}
            {knob(
              'b.res.decay',
              'b.res.decayTip',
              () => decayToNorm(k().decay),
              () => decayText(k().decay),
              v => ({ ...base(), preset: null, decay: Number(decayFromNorm(v).toFixed(3)) }),
              decayToNorm(RES_DECAY_S.def),
              'decay',
              C_RES,
            )}
          </div>
        </section>

        {/* 3. LIFE */}
        <section class="fsec" style={{ '--sec': C_LIFE }}>
          <header class="fsec-hd">
            <span class="fsec-t">{t('b.res.secLife')}</span>
            <span class="fsec-s">{t('b.res.secLifeSub')}</span>
          </header>
          <div class="fknobs">
            {pctKnob('b.res.dynamics', 'b.res.dynamicsTip', 'dynamics', RES_DYNAMICS.def, C_LIFE)}
            {pctKnob('b.res.motion', 'b.res.motionTip', 'motion', RES_MOTION.def, C_LIFE)}
            {pctKnob('b.res.life', 'b.res.lifeTip', 'life', RES_LIFE.def, C_LIFE)}
          </div>
          <div class="res-segwrap res-mtwrap">
            <Segmented
              label={t('b.res.motionTarget')}
              options={mtOptions()}
              value={() => k().motionTarget}
              pick={i => pickDiscrete('motionTarget', i, 'b.res.motionTarget', mtOptions()[i] ?? '')}
              title={t('b.res.motionTargetTip')}
              color={C_LIFE}
              small
              locate={() => locateMatches({ kind: 'resonator', chanId: props.c.id, param: 'motionTarget' })}
              onMenu={(x, y) => paramMenu(x, y, { kind: 'resonator', chanId: props.c.id, param: 'motionTarget' },
                () => pickDiscrete('motionTarget', RES_MOTION_TARGET.def, 'b.res.motionTarget', mtOptions()[RES_MOTION_TARGET.def]), props.c.color)}
            />
          </div>
        </section>

        {/* 4. SPACE */}
        <section class="fsec" style={{ '--sec': C_SPACE }}>
          <header class="fsec-hd">
            <span class="fsec-t">{t('b.res.secSpace')}</span>
            <span class="fsec-s">{t('b.res.secSpaceSub')}</span>
          </header>
          <div class="fknobs fknobs-col">
            {pctKnob('b.res.ensemble', 'b.res.ensembleTip', 'ensemble', RES_ENSEMBLE.def, C_SPACE)}
            {pctKnob('b.res.space', 'b.res.spaceTip', 'space', RES_SPACE.def, C_SPACE)}
          </div>
        </section>
      </div>
    </div>
  );
}
