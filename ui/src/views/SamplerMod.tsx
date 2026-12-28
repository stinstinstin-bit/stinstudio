// A sampler's Shape page (FL Studio's Channel settings ▸ Instrument, as a musician thinks of it):
// what happens to the sound over each note. Quick sounds on top set everything at once (a pluck, a
// vibrato, a wobble); four lanes — Volume, Filter, Pitch, Pan — each show their movement over a note
// and carry two knobs: Move (the envelope's amount) and Wobble (the LFO's, in time with the song).
// A knob at 0 does nothing: there are no on / off switches. The big view edits the selected lane:
// the volume envelope, the filter's curve and envelope, or the pitch / pan envelope's points.
import { skin } from '../lib/color';
import { T } from '../ui/theme';
import { createMemo, For, Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { createSignal, onCleanup, onMount } from '../lib/reactive';
import { lfoDefault, modEnvDefault, RATES, SAMPLER, type Lfo, type ModEnv, type Op, type SamplerState } from '../api/types';
import { clamp } from '../lib/format';
import { t, type TranslationKey } from '../lib/i18n';
import { attackFromT, attackToT, decayFromT, decayToT, msText, releaseFromT, releaseToT } from '../lib/sampler';
import { commit, Gesture, wheelEdit } from '../state/edit';
import { S } from '../state/store';
import { say } from '../state/ui';
import { track } from '../ui/drag';
import { Knob } from '../ui/Knob';

export type ModTarget = 'vol' | 'flt' | 'pit' | 'pan';
const LANES: { key: ModTarget; label: TranslationKey; color: string; hex: string }[] = [
  { key: 'vol', label: 'b.mod.vol', color: 'var(--curve)', get hex() { return T.curve; } },
  { key: 'flt', label: 'b.mod.filter', color: 'var(--curve)', get hex() { return T.curve; } },
  { key: 'pit', label: 'b.mod.pitch', color: 'var(--curve)', get hex() { return T.curve; } },
  { key: 'pan', label: 'b.mod.pan', color: 'var(--curve)', get hex() { return T.curve; } },
];
const ENV_KEY = { flt: 'filterEnv', pit: 'pitchEnv', pan: 'panEnv' } as const;
const LFO_KEY = { vol: 'volLfo', flt: 'filterLfo', pit: 'pitchLfo', pan: 'panLfo' } as const;
const SHAPES: { label: TranslationKey; path: string }[] = [
  { label: 'b.mod.sine', path: 'M1 5C3-1 6-1 8 5s5 6 7 0' },
  { label: 'b.mod.tri', path: 'M1 9 4.5 1 8 9 11.5 1 15 9' },
  { label: 'b.mod.saw', path: 'M1 1 8 9V1l7 8' },
  { label: 'b.mod.square', path: 'M1 9V1h7v8h7V1' },
];
/** What a Move of ±1 is for each lane (engine `SamplerState`). */
const MOVE_TEXT = {
  flt: (v: number) => v ? (v > 0 ? '+' : '') + Math.round(v * 60) + ' st' : '—',
  pit: (v: number) => v ? (v > 0 ? '+' : '') + Math.round(v * 24 * 10) / 10 + ' st' : '—',
  pan: (v: number) => v ? Math.round(Math.abs(v) * 100) + (v < 0 ? ' L' : ' R') : '—',
};
const WOBBLE_TEXT = {
  vol: (v: number) => v ? Math.round(Math.abs(v) * 100) + ' %' : '—',
  flt: (v: number) => v ? '±' + Math.round(Math.abs(v) * 48) + ' st' : '—',
  pit: (v: number) => v ? '±' + Math.round(Math.abs(v) * 12 * 10) / 10 + ' st' : '—',
  pan: (v: number) => v ? Math.round(Math.abs(v) * 100) + ' %' : '—',
};

const [lane, setLane] = createSignal<ModTarget>('vol');

export const envOf = (s: SamplerState, k: 'flt' | 'pit' | 'pan'): ModEnv => ({ ...modEnvDefault(), ...s[ENV_KEY[k]] });
export const lfoOf = (s: SamplerState, k: ModTarget): Lfo => ({ ...lfoDefault(), ...s[LFO_KEY[k]] });
/** Whether a lane changes the sound (its light, the tab's light). */
export function targetOn(s: SamplerState, k: ModTarget): boolean {
  if (k === 'vol') return s.env || lfoOf(s, 'vol').on;
  return envOf(s, k).on || lfoOf(s, k).on || (k === 'flt' && (s.filterType ?? 0) > 0);
}

/** A quick sound: what it sets, and whether the sampler sounds like it now. */
interface Quick { id: string; label: TranslationKey; tip: TranslationKey; color: string; path: string; lane: ModTarget; patch: Partial<SamplerState>; off: Partial<SamplerState>; on: (s: SamplerState) => boolean }
const env = (p: Partial<ModEnv>): ModEnv => ({ ...modEnvDefault(), on: true, ...p });
const lfo = (p: Partial<Lfo>): Lfo => ({ ...lfoDefault(), on: true, ...p });
export const QUICK: Quick[] = [
  { id: 'pluck', label: 'b.q.pluck', tip: 'b.q.pluckTip', color: 'var(--curve)', path: 'M2 3 6 13h8', lane: 'flt',
    patch: { filterType: 1, cutoff: 400, res: 0.25, filterEnv: env({ decay: 250, sustain: 0, release: 150, amount: 0.55 }) },
    off: { filterType: 0, cutoff: SAMPLER.cutoff.max, res: 0, filterEnv: modEnvDefault() },
    on: s => (s.filterType ?? 0) === 1 && envOf(s, 'flt').on && envOf(s, 'flt').amount > 0 && envOf(s, 'flt').sustain < 0.2 },
  { id: 'swell', label: 'b.q.swell', tip: 'b.q.swellTip', color: 'var(--curve)', path: 'M2 13C8 13 9 3 14 3', lane: 'vol',
    patch: { env: true, delay: 0, attack: 1200, hold: 0, decay: 0, sustain: 1, release: 600 },
    off: { env: false, attack: 0, release: SAMPLER.release.def },
    on: s => s.env && s.attack >= 500 },
  { id: 'punch', label: 'b.q.punch', tip: 'b.q.punchTip', color: 'var(--curve)', path: 'M2 3 4 11h10', lane: 'pit',
    patch: { pitchEnv: env({ decay: 60, sustain: 0, release: 50, amount: 0.35 }) },
    off: { pitchEnv: modEnvDefault() },
    on: s => envOf(s, 'pit').on && envOf(s, 'pit').amount > 0 && envOf(s, 'pit').decay <= 150 },
  { id: 'vibrato', label: 'b.q.vibrato', tip: 'b.q.vibratoTip', color: 'var(--curve)', path: 'M2 8c1.5-3 3-3 4 0s3 3 4 0 3-3 4 0', lane: 'pit',
    patch: { pitchLfo: lfo({ rate: 6, amount: 0.04, delayMs: 300 }) },
    off: { pitchLfo: lfoDefault() },
    on: s => lfoOf(s, 'pit').on && Math.abs(lfoOf(s, 'pit').amount) <= 0.1 },
  { id: 'wobble', label: 'b.q.wobble', tip: 'b.q.wobbleTip', color: 'var(--curve)', path: 'M2 12c2-8 4-8 6 0s4 8 6 0', lane: 'flt',
    patch: { filterType: 1, cutoff: 600, res: 0.4, filterLfo: lfo({ rate: 5, amount: 0.6 }) },
    off: { filterType: 0, cutoff: SAMPLER.cutoff.max, res: 0, filterLfo: lfoDefault() },
    on: s => (s.filterType ?? 0) > 0 && lfoOf(s, 'flt').on && Math.abs(lfoOf(s, 'flt').amount) >= 0.3 },
  { id: 'tremolo', label: 'b.q.tremolo', tip: 'b.q.tremoloTip', color: 'var(--curve)', path: 'M2 6v4M5 4v8M8 6v4M11 4v8M14 6v4', lane: 'vol',
    patch: { volLfo: lfo({ rate: 6, amount: 0.5 }) }, off: { volLfo: lfoDefault() },
    on: s => lfoOf(s, 'vol').on },
  { id: 'autopan', label: 'b.q.autopan', tip: 'b.q.autopanTip', color: 'var(--curve)', path: 'M2 8h12M4 5 2 8l2 3M12 5l2 3-2 3', lane: 'pan',
    patch: { panLfo: lfo({ rate: 4, amount: 0.8 }) }, off: { panLfo: lfoDefault() },
    on: s => lfoOf(s, 'pan').on },
];

const RATE_BEATS_OF = (r: number) => RATES[r]?.beats ?? 1;
function lfoWave(shape: number, ph: number): number {
  const p = ((ph % 1) + 1) % 1;
  return shape === 1 ? 1 - 4 * Math.abs(p - 0.5) : shape === 2 ? 1 - 2 * p : shape === 3 ? (p < 0.5 ? 1 : -1) : Math.sin(p * 2 * Math.PI);
}
/** An attack → hold → decay → sustain envelope at `sec` (seconds), released at `keyUp`. */
function stage(sec: number, keyUp: number, a: number, h: number, d: number, sus: number, r: number, delay: number): number {
  const at = (x: number) => {
    x -= delay; if (x < 0) return 0;
    if (x < a) return a ? x / a : 1; x -= a;
    if (x < h) return 1; x -= h;
    if (x < d) return 1 - (1 - sus) * (d ? x / d : 1);
    return sus;
  };
  if (sec <= keyUp) return at(sec);
  return at(keyUp) * Math.max(0, 1 - (sec - keyUp) / Math.max(0.001, r));
}
/** The lane's value over one note, for the pictures: −1..1 (volume 0..1). */
function laneValue(s: SamplerState, k: ModTarget, sec: number, keyUp: number, spb: number): number {
  const l = lfoOf(s, k), w = l.on && sec * 1000 >= l.delayMs ? lfoWave(l.shape, (sec - l.delayMs / 1000) / (RATE_BEATS_OF(l.rate) * spb)) : 0;
  if (k === 'vol') {
    const e = s.env ? stage(sec, keyUp, s.attack / 1000, s.hold / 1000, s.decay / 1000, s.sustain, s.release / 1000, s.delay / 1000) : (sec > keyUp ? Math.max(0, 1 - (sec - keyUp) / 0.05) : 1);
    return clamp(e * (1 - (l.on ? Math.abs(l.amount) * (0.5 - 0.5 * w) : 0)), 0, 1);
  }
  const e = envOf(s, k), ev = e.on ? stage(sec, keyUp, e.attack / 1000, e.hold / 1000, e.decay / 1000, e.sustain, e.release / 1000, 0) * e.amount : 0;
  return clamp(ev + (l.on ? w * l.amount : 0), -1, 1);
}

export function ModPage(props: { id: string; name: () => string; s: () => SamplerState; put: (patch: Partial<SamplerState>) => Op; volume: () => JSX.Element }) {
  const s = props.s;
  const spb = () => 60 / (S.project.bpm || 120);
  const set = (patch: Partial<SamplerState>, label: TranslationKey, heard?: string) => {
    commit([props.put(patch)], t(label));
    if (heard) say(props.name() + ' · ' + heard);
  };
  /** A header-size knob over a sampler value: one undo step per drag. */
  const knob = (o: { key: string; label: TranslationKey; position: () => number; text: () => string; patch: (v: number) => Partial<SamplerState>; def: number; color?: string; zero?: number }) => {
    let g: Gesture | null = null;
    return <Knob key={props.id + o.key} size="hd" color={skin(o.color)} label={t(o.label)} title={t(o.label === 'b.mod.move' ? 'u.modMove' : 'u.modWobble')} t={o.position} text={o.text} zero={o.zero != null ? () => o.zero! : undefined}
      onStart={() => { g = new Gesture(t(o.label)); }}
      onChange={v => { g?.update([props.put(o.patch(v))]); say(props.name() + ' · ' + t(o.label) + ' ' + o.text()); }}
      onEnd={() => { g?.end(); g = null; }}
      onReset={() => commit([props.put(o.patch(o.def))], t(o.label))}
      onWheel={v => wheelEdit('smp' + props.id + o.key, t(o.label), [props.put(o.patch(v))])} />;
  };
  // Move and Wobble: the amount is the switch (0 = off; the shape is kept for when it comes back)
  const moveAmt = (k: 'flt' | 'pit' | 'pan') => envOf(s(), k).on ? envOf(s(), k).amount : 0;
  const moveKnob = (k: 'flt' | 'pit' | 'pan', color: string) => knob({
    key: 'mv' + k, label: 'b.mod.move', color, zero: 0.5, position: () => moveAmt(k) * 0.5 + 0.5, text: () => MOVE_TEXT[k](moveAmt(k)),
    patch: v => { const a = Math.round((clamp(v, 0, 1) * 2 - 1) * 100) / 100; return { [ENV_KEY[k]]: { ...envOf(s(), k), amount: a || envOf(s(), k).amount, on: a !== 0 } }; }, def: 0.5,
  });
  const lfoAmt = (k: ModTarget) => lfoOf(s(), k).on ? lfoOf(s(), k).amount : 0;
  const wobbleKnob = (k: ModTarget, color: string) => {
    const bip = k !== 'vol';
    return knob({
      key: 'wb' + k, label: 'b.mod.wobble', color, zero: bip ? 0.5 : undefined, position: () => bip ? lfoAmt(k) * 0.5 + 0.5 : Math.abs(lfoAmt(k)), text: () => WOBBLE_TEXT[k](lfoAmt(k)),
      patch: v => { const a = Math.round((bip ? clamp(v, 0, 1) * 2 - 1 : clamp(v, 0, 1)) * 100) / 100; return { [LFO_KEY[k]]: { ...lfoOf(s(), k), amount: a || lfoOf(s(), k).amount, on: a !== 0 } }; },
      def: bip ? 0.5 : 0,
    });
  };

  return (
    <div class="shpage">
      <div class="shquick">
        <span class="shql">{t('b.q.title')}</span>
        <For each={QUICK}>{q => (
          <button class={['shq', { on: q.on(s()) }]} style={{ '--k': skin(q.color) }} title={t(q.tip)} aria-pressed={q.on(s()) ? 'true' : 'false'}
            onClick={() => {
              const on = q.on(s());
              set(on ? q.off : q.patch, q.label, on ? t('b.fn.off') : t(q.label));
              if (!on) setLane(q.lane);
            }}>
            <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true"><path d={q.path} fill="none" stroke={skin(q.color)} stroke-width="1.6" stroke-linecap="round" /></svg>{t(q.label)}
          </button>
        )}</For>
      </div>

      <div class="shbig">
        <Show when={lane() === 'vol'}>{props.volume()}</Show>
        <Show when={lane() === 'flt'}>
          <div class="shsplit">
            <FilterCurve s={s} put={props.put} name={props.name} />
            <EnvGraph k="flt" s={s} put={props.put} color="var(--curve)" />
          </div>
        </Show>
        <Show when={lane() === 'pit'}><EnvGraph k="pit" s={s} put={props.put} color="var(--curve)" /></Show>
        <Show when={lane() === 'pan'}><EnvGraph k="pan" s={s} put={props.put} color="var(--curve)" /></Show>
      </div>

      <div class="shlanes" role="listbox" aria-label={t('b.mod.target')}>
        <div class="shhead"><span /><span>{t('b.mod.overNote')}</span><span>{t('b.mod.move')}</span><span>{t('b.mod.wobble')}</span><span>{t('b.mod.speed')}</span></div>
        <For each={LANES}>{l => (
          <div class={['shlane', { sel: lane() === l.key, live: targetOn(s(), l.key) }]} role="option" aria-selected={lane() === l.key ? 'true' : 'false'} style={{ '--k': skin(l.color) }}
            onClick={e => { if (!(e.target as HTMLElement).closest('.knob, select, button')) setLane(l.key); }}>
            <span class="shnm"><i />{t(l.label)}</span>
            <LaneCurve s={s} k={l.key} hex={l.hex} spb={spb} />
            <Show when={l.key !== 'vol'} fallback={
              <button class={['smptog shenv', { on: s().env }]} aria-pressed={s().env ? 'true' : 'false'} title={t('b.mod.envTip')}
                onClick={() => set({ env: !s().env }, 'b.sm.env', t(s().env ? 'b.sm.envOff' : 'b.sm.envOn'))}>{t('b.mod.env')}</button>
            }>{moveKnob(l.key as 'flt' | 'pit' | 'pan', l.color)}</Show>
            {wobbleKnob(l.key, l.color)}
            <span class={['shrate', { dim: !lfoOf(s(), l.key).on }]}>
              <button class="ib" title={t('b.mod.shape') + ': ' + t(SHAPES[lfoOf(s(), l.key).shape].label) + '\n' + t('h.lfoshape')} aria-label={t('b.mod.shape')}
                onClick={() => { const n = (lfoOf(s(), l.key).shape + 1) % SHAPES.length; set({ [LFO_KEY[l.key]]: { ...lfoOf(s(), l.key), shape: n } }, 'b.mod.shape', t(SHAPES[n].label)); }}>
                <svg width="16" height="10" viewBox="0 0 16 10" aria-hidden="true"><path d={SHAPES[lfoOf(s(), l.key).shape].path} fill="none" stroke="currentColor" stroke-width="1.5" /></svg>
              </button>
              <select title={t('h.rate')} class="sel" value={String(lfoOf(s(), l.key).rate)} aria-label={t('b.mod.speed')}
                onChange={e => set({ [LFO_KEY[l.key]]: { ...lfoOf(s(), l.key), rate: +e.currentTarget.value } }, 'b.mod.speed', RATES[+e.currentTarget.value].label)}>
                <For each={RATES}>{(r, i) => <option value={String(i())}>{r.label}</option>}</For>
              </select>
            </span>
          </div>
        )}</For>
      </div>
    </div>
  );
}

/** A lane's movement over one note, small: the key goes up at the dashed line. */
function LaneCurve(props: { s: () => SamplerState; k: ModTarget; hex: string; spb: () => number }) {
  const W = 200, H = 28, T = 1.6, UP = 1;
  const d = createMemo(() => {
    let p = '';
    const vol = props.k === 'vol', mid = vol ? H - 2 : H / 2, amp = vol ? H - 4 : H / 2 - 2;
    for (let i = 0; i <= 120; i++) {
      const v = laneValue(props.s(), props.k, i / 120 * T, UP, props.spb());
      p += (i ? 'L' : 'M') + (i / 120 * W).toFixed(1) + ' ' + (mid - v * amp).toFixed(1);
    }
    return { p, mid };
  });
  return (
    <svg class="shmini" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden="true">
      <line x1="0" x2={W} y1={d().mid} y2={d().mid} class="shaxis" />
      <line x1={UP / T * W} x2={UP / T * W} y1="0" y2={H} class="shup" />
      <path d={d().p} fill="none" stroke={props.hex} stroke-width="1.6" vector-effect="non-scaling-stroke" opacity={targetOn(props.s(), props.k) ? 1 : 0.35} />
    </svg>
  );
}

/** Watches an element's width. */
function useWidth(el: () => HTMLElement, fallback: number) {
  const [w, setW] = createSignal(fallback);
  onMount(() => { const o = new ResizeObserver(() => setW(el().clientWidth || fallback)); o.observe(el()); setW(el().clientWidth || fallback); onCleanup(() => o.disconnect()); });
  return w;
}

const FILTER_KINDS: { type: number; label: TranslationKey; tip: TranslationKey; path: string }[] = [
  { type: 1, label: 'b.mod.dark', tip: 'b.mod.darkTip', path: 'M2 5h7c3 0 4 6 7 6' },
  { type: 2, label: 'b.mod.band', tip: 'b.mod.bandTip', path: 'M2 11c4 0 4-6 7-6s3 6 7 6' },
  { type: 3, label: 'b.mod.thin', tip: 'b.mod.thinTip', path: 'M2 11c3 0 4-6 7-6h7' },
];
const hzText = (v: number) => v >= 1000 ? (v / 1000).toFixed(v >= 10000 ? 0 : 1) + ' kHz' : Math.round(v) + ' Hz';

/** The filter's response: drag the dot sideways for brightness, up for a resonant peak; Dark / Band / Thin pick its kind. */
function FilterCurve(props: { s: () => SamplerState; put: (patch: Partial<SamplerState>) => Op; name: () => string }) {
  let box!: HTMLDivElement;
  const w = useWidth(() => box, 300);
  const H = 130;
  const ft = () => props.s().filterType ?? 0, cut = () => props.s().cutoff ?? SAMPLER.cutoff.max, res = () => props.s().res ?? 0;
  const x = () => Math.log(cut() / SAMPLER.cutoff.min) / Math.log(SAMPLER.cutoff.max / SAMPLER.cutoff.min);
  const path = createMemo(() => {
    const W = w(), fc = x(), q = res();
    let d = '';
    for (let i = 0; i <= 160; i++) {
      const u = i / 160, r = (u - fc) * 10, pk = ft() ? q * 1.6 * Math.exp(-r * r * 0.9) : 0;
      const g = ft() === 0 ? 0 : ft() === 1 ? (u < fc ? 0 : -(u - fc) * 9) : ft() === 3 ? (u > fc ? 0 : -(fc - u) * 9) : -Math.abs(u - fc) * 7;
      d += (i ? 'L' : 'M') + (u * W).toFixed(1) + ' ' + clamp(H * 0.45 - (g + pk) * 16, 2, H + 4).toFixed(1);
    }
    return d;
  });
  const dot = () => ({ x: x() * w(), y: clamp(H * 0.45 - res() * 26, 8, H - 8) });
  const down = (e: PointerEvent) => {
    if (e.button !== 0 || !ft()) return;
    e.preventDefault();
    const r = box.getBoundingClientRect(), g = new Gesture(t('b.mod.filter'));
    const at = (ev: PointerEvent) => {
      const u = clamp((ev.clientX - r.left) / r.width, 0, 1), hz = Math.round(SAMPLER.cutoff.min * (SAMPLER.cutoff.max / SAMPLER.cutoff.min) ** u);
      const q = Math.round(clamp((H * 0.45 - (ev.clientY - r.top)) / 26, 0, 1) * 100) / 100;
      g.update([props.put({ cutoff: hz, res: q })]);
      say(props.name() + ' · ' + hzText(hz) + ' · ' + t('b.mod.res') + ' ' + Math.round(q * 100) + ' %');
    };
    at(e);
    track(at, () => g.end(), 'grabbing');
  };
  return (
    <div ref={box} class={['shfilter', { live: !!ft() }]} onPointerDown={down}>
      <span class="shcap" style={{ color: 'var(--green)' }}>{t('b.mod.filterCap')}</span>
      <span class="shhint">{ft() ? hzText(cut()) + ' · ' + t('b.mod.res') + ' ' + Math.round(res() * 100) + ' %' : t('b.mod.noFilter')}</span>
      <svg viewBox={`0 0 ${w()} ${H}`} preserveAspectRatio="none" aria-hidden="true">
        <path d={path() + `L${w()} ${H}L0 ${H}Z`} fill="var(--curve)" opacity={ft() ? 0.13 : 0.04} />
        <path d={path()} fill="none" stroke="var(--curve)" stroke-width="2" opacity={ft() ? 1 : 0.35} />
        <Show when={ft()}><circle cx={dot().x} cy={dot().y} r="6" class="shdot" /></Show>
      </svg>
      <div class="shkinds" role="radiogroup" aria-label={t('b.mod.filter')} onPointerDown={e => e.stopPropagation()}>
        <For each={FILTER_KINDS}>{k => (
          <button role="radio" aria-checked={ft() === k.type ? 'true' : 'false'} class={{ on: ft() === k.type }} title={t(k.tip)}
            onClick={() => commit([props.put({ filterType: ft() === k.type ? 0 : k.type })], t('b.mod.filter'))}>
            <svg width="18" height="14" viewBox="0 0 18 14" aria-hidden="true"><path d={k.path} fill="none" stroke="currentColor" stroke-width="1.6" /></svg>{t(k.label)}
          </button>
        )}</For>
      </div>
    </div>
  );
}

/** A filter / pitch / pan envelope over one note, its points dragged: attack ↔, decay ↔ with the sustain ↕, release ↔. */
function EnvGraph(props: { k: 'flt' | 'pit' | 'pan'; s: () => SamplerState; put: (patch: Partial<SamplerState>) => Op; color: string }) {
  let box!: HTMLDivElement;
  const w = useWidth(() => box, 300);
  const H = 130, PAD = 12;
  const e = () => envOf(props.s(), props.k);
  // time on the stages' knob scales, so a drag feels like the knob
  const geo = createMemo(() => {
    const W = w(), seg = (W - 2 * PAD) / 4, ev = e();
    const xa = PAD + attackToT(ev.attack) * seg, xd = xa + decayToT(ev.decay) * seg, xs = PAD + 3 * seg, xr = xs + releaseToT(ev.release) * seg;
    const amt = ev.amount || 0.5, mid = H / 2, y = (v: number) => mid - v * amt * (H / 2 - PAD);
    return { xa, xd, xs, xr, mid, y, seg };
  });
  const drag = (ev: PointerEvent, pt: 'a' | 'd' | 'r') => {
    if (ev.button !== 0) return;
    ev.preventDefault(); ev.stopPropagation();
    const e0 = e(), sx = ev.clientX, sy = ev.clientY, seg = geo().seg, g = new Gesture(t('b.mod.env'));
    track(m => {
      const dt = (m.clientX - sx) / seg, p: Partial<ModEnv> = { on: true, amount: e0.amount || 0.5 };
      if (pt === 'a') p.attack = attackFromT(clamp(attackToT(e0.attack) + dt, 0, 1));
      if (pt === 'r') p.release = releaseFromT(clamp(releaseToT(e0.release) + dt, 0, 1));
      if (pt === 'd') {
        p.decay = decayFromT(clamp(decayToT(e0.decay) + dt, 0, 1));
        const span = (H / 2 - PAD) * (e0.amount || 0.5);
        p.sustain = Math.round(clamp(e0.sustain - (m.clientY - sy) / span, 0, 1) * 100) / 100;
      }
      g.update([props.put({ [ENV_KEY[props.k]]: { ...e0, ...p } })]);
    }, () => g.end(), pt === 'd' ? 'move' : 'ew-resize');
  };
  return (
    <div ref={box} class={['shenvg', { off: !e().on }]}>
      <span class="shcap" style={{ color: skin(props.color) }}>{t('b.mod.overNote')}</span>
      <span class="shhint">{e().on ? msText(e().attack) + ' · ' + msText(e().decay) + ' · ' + Math.round(e().sustain * 100) + ' % · ' + msText(e().release) : t('b.mod.envHint')}</span>
      <svg viewBox={`0 0 ${w()} ${H}`} preserveAspectRatio="none">
        <line x1="0" x2={w()} y1={geo().mid} y2={geo().mid} class="shaxis" />
        <line x1={geo().xs} x2={geo().xs} y1="0" y2={H} class="shup" />
        <text x={geo().xs + 4} y={H - 6} class="shuptext">{t('b.sm.noteOff')}</text>
        <path d={`M${PAD} ${geo().mid}L${geo().xa} ${geo().y(1)}L${geo().xd} ${geo().y(e().sustain)}L${geo().xs} ${geo().y(e().sustain)}L${geo().xr} ${geo().mid}`}
          fill="none" stroke={skin(props.color)} stroke-width="2" opacity={e().on ? 1 : 0.35} />
        <rect x={geo().xa - 5} y={geo().y(1) - 5} width="10" height="10" rx="2" class="shpt" style={{ cursor: 'ew-resize' }} onPointerDown={ev => drag(ev, 'a')} />
        <rect x={geo().xd - 5} y={geo().y(e().sustain) - 5} width="10" height="10" rx="2" class="shpt" style={{ cursor: 'move' }} onPointerDown={ev => drag(ev, 'd')} />
        <rect x={geo().xr - 5} y={geo().mid - 5} width="10" height="10" rx="2" class="shpt" style={{ cursor: 'ew-resize' }} onPointerDown={ev => drag(ev, 'r')} />
      </svg>
    </div>
  );
}
