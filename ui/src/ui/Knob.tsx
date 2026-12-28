import { resetAccent } from './editMotion';
import { createUniqueId, For, Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { createSignal } from '../lib/reactive';
import { clamp } from '../lib/format';
import { t } from '../lib/i18n';
import { KNOB_TRAVEL, knobDblPress, knobDrag, lockDrag } from './drag';

export interface KnobProps {
  /** Normalised position 0..1. */
  t: () => number;
  /** Where the value arc starts (0 = left end, 0.5 = centre for bipolar params). */
  zero?: () => number;
  text: () => string;
  label: string;
  title?: string;
  key: string;
  onStart: () => void;
  onChange: (t: number) => void;
  onEnd: () => void;
  onReset: () => void;
  /** Wheel: a step of ±0.02 (fine: ±0.004) in normalised units. */
  onWheel: (t: number) => void;
  /** Right-click (automation / reset menu). */
  onMenu?: (x: number, y: number) => void;
  /** Labels under the two ends of the travel (e.g. "robot" / "natural"). */
  ends?: [string, string];
  /** Automated by a playlist clip: shows a marker; `t`/`text` then show the automated value. */
  automated?: () => boolean;
  /** A manual tweak overrode the envelope while playing (grey marker; "Re-enable automation" in the menu). */
  overridden?: () => boolean;
  /** The MIDI mappings list is locating this very control: it rings for a moment (state/locate.ts). */
  locate?: () => boolean;
  /** The section's color, for callers that share one description with their switches. The arc itself is always the
   *  accent: there is one knob in the app. */
  color?: string;
  /** Size tier: `xl` 104 px for the one knob of a one-knob effect, `lg` 56 px for an effect's one or two main controls, `md` 44 px standard, `sm` 30 px trims,
   *  `hd` a 30 px dial with its label and value beside it, for window headers. */
  size?: KnobSize;
  /** Reserve a fixed number of monospaced value characters in a window header. */
  headerValueChars?: number;
}

/**
 * The knob's body, in SVG: a gripped edge, a lit cap and a pointer line that reaches the rim (look/CHOSEN.md).
 * `r` is the body's radius around (c, c); the colors come from the theme.
 */
function KnobBody(p: { c: number; r: number; angle: () => number }) {
  const id = 'kc' + createUniqueId();
  const cap = p.r * 0.76, grip = p.r * 0.87, n = Math.max(20, Math.round(p.r * 2.6)), step = 2 * Math.PI * grip / n;
  return (
    <>
      <defs><linearGradient id={id} x1="0" y1="0" x2="0" y2="1"><stop offset="0" style={{ 'stop-color': 'var(--knob-cap)' }} /><stop offset="1" style={{ 'stop-color': 'var(--knob-cap2)' }} /></linearGradient></defs>
      <circle cx={p.c} cy={p.c + p.r * 0.14} r={p.r} style={{ fill: 'var(--knob-shadow)' }} />
      <circle cx={p.c} cy={p.c} r={p.r - 0.6} style={{ fill: 'var(--knob-side)', stroke: 'var(--knob-edge)', 'stroke-width': p.r > 12 ? '1.4px' : '1.1px' }} />
      <circle cx={p.c} cy={p.c} r={grip} fill="none" style={{ stroke: 'var(--knob-grip)', 'stroke-width': p.r * 0.13 + 'px', 'stroke-dasharray': `${step * 0.36}px ${step * 0.64}px` }} />
      <circle cx={p.c} cy={p.c} r={cap} fill={`url(#${id})`} />
      <line x1={p.c} x2={p.c} y1={p.c - p.r + 1.4} y2={p.c - p.r * 0.42} transform={`rotate(${p.angle()} ${p.c} ${p.c})`} style={{ stroke: 'var(--knob-ptr)', 'stroke-width': Math.max(1.8, p.r * 0.155) + 'px' }} />
    </>
  );
}

export type KnobSize = 'xl' | 'lg' | 'md' | 'sm' | 'hd';
const DIM: Record<KnobSize, { s: number; stroke: number; body: number }> = {
  xl: { s: 104, stroke: 4, body: 42 },
  lg: { s: 56, stroke: 2.5, body: 22 },
  md: { s: 44, stroke: 2.25, body: 16.5 },
  sm: { s: 30, stroke: 2, body: 10.5 },
  hd: { s: 30, stroke: 2, body: 10.5 },
};

/**
 * Press on a knob: left = drag up/down from where it is (FL Studio), double click, Alt+left or
 * middle = the default, right = its menu. Two quick nudges are not a double click
 * (`knobDblPress`). The drag hides the pointer and gives it back where it pressed.
 */
function knobDown(e: PointerEvent, p: Pick<KnobProps, 't' | 'key' | 'onStart' | 'onChange' | 'onEnd' | 'onReset' | 'onMenu'>) {
  e.stopPropagation();
  if (e.button === 2) { e.preventDefault(); p.onMenu?.(e.clientX, e.clientY); return; }
  const reset = () => { p.onReset(); resetAccent(e.currentTarget as HTMLElement); };
  if (e.button === 1 || (e.button === 0 && e.altKey)) { e.preventDefault(); reset(); return; }
  if (e.button !== 0) return;
  e.preventDefault();
  if (knobDblPress('knob:' + p.key)) { reset(); return; }
  let value = clamp(p.t(), 0, 1);
  p.onStart();
  knobDrag(e, e.currentTarget as Element, dy => {
    const next = clamp(value + dy / KNOB_TRAVEL, 0, 1);
    if (next === value) return;
    value = next;
    p.onChange(value);
  }, () => p.onEnd(), 'knob:' + p.key);
}

/** The browser's own menu stays shut on a knob; a knob with a menu of its own (opened on the
 * press, `knobDown`) also keeps the event from a row or panel around it, whose menu would
 * otherwise replace the knob's (a Channel Rack row opens the channel menu on `contextmenu`). */
function knobContextMenu(e: MouseEvent, p: Pick<KnobProps, 'onMenu'>) {
  e.preventDefault();
  if (p.onMenu) e.stopPropagation();
}

/** Knob in five size tiers (see `KnobSize`): drag ↕ (Ctrl or Shift = fine), wheel, double click, Alt+click or middle click = default, right-click = menu. */
export function Knob(p: KnobProps) {
  const d = () => DIM[p.size ?? 'md'];
  const geo = () => { const s = d().s, r = s / 2 - d().stroke / 2 - 1.5; return { s, c: s / 2, r, L: 2 * Math.PI * r * 0.75, C: 2 * Math.PI * r }; };
  const arc = () => {
    const t = clamp(p.t(), 0, 1), z = p.zero ? p.zero() : 0, g = geo();
    return { dash: Math.abs(t - z) * g.L + 'px ' + g.C + 'px', off: -Math.min(t, z) * g.L + 'px', angle: -135 + t * 270 };
  };
  const down = (e: PointerEvent) => knobDown(e, p);
  const wheel = (e: WheelEvent) => {
    const d = e.deltaY || e.deltaX; if (!d) return;
    e.preventDefault(); e.stopPropagation();
    p.onWheel(clamp(p.t() + (d < 0 ? 1 : -1) * 0.02 * (e.shiftKey ? 0.2 : 1), 0, 1));
  };
  return (
    <div class={['knob ' + (p.size ?? 'md'), { auto: !!p.automated?.(), ovr: !!p.overridden?.(), 'loc-pulse': !!p.locate?.() }]}
      title={p.title ?? t('d.ui.knob.tip')}
      onPointerDown={e => { if (p.size === 'hd') down(e); }}
      onWheel={e => { if (p.size === 'hd') wheel(e); }}
      onContextMenu={e => { if (p.size === 'hd') knobContextMenu(e, p); }}>
      <div class="dial" style={{ width: geo().s + 'px', height: geo().s + 'px' }} onPointerDown={down} onWheel={wheel} onContextMenu={e => knobContextMenu(e, p)}
        title={p.title ?? t('d.ui.knob.tip')}>
        <svg width={geo().s} height={geo().s} viewBox={`0 0 ${geo().s} ${geo().s}`} style={{ position: 'absolute', inset: 0 }}>
          <circle cx={geo().c} cy={geo().c} r={geo().r} fill="none" transform={`rotate(135 ${geo().c} ${geo().c})`} style={{ stroke: 'var(--knob-track)', 'stroke-width': d().stroke + 'px', 'stroke-linecap': 'round', 'stroke-dasharray': `${geo().L}px ${geo().C}px` }} />
          <circle cx={geo().c} cy={geo().c} r={geo().r} fill="none" transform={`rotate(135 ${geo().c} ${geo().c})`} style={{ stroke: 'var(--accent)', 'stroke-width': d().stroke + 'px', 'stroke-linecap': 'round', 'stroke-dasharray': arc().dash, 'stroke-dashoffset': arc().off }} />
          <KnobBody c={geo().c} r={d().body} angle={() => arc().angle} />
        </svg>
        <Show when={p.automated?.()}><span class="autodot" title={t('d.ui.knob.auto')} /></Show>
        <Show when={!p.automated?.() && p.overridden?.()}><span class="autodot ovr" title={t('d.ui.knob.autoOvr')} /></Show>
      </div>
      <Show when={p.ends}>{e => <div class="ends"><span>{e()[0]}</span><span>{e()[1]}</span></div>}</Show>
      <span class="val" style={p.size === 'hd' && p.headerValueChars ? { width: `${p.headerValueChars}ch` } : undefined}>{p.text()}</span>
      <span class="lab">{p.label}</span>
    </div>
  );
}

/** Compact knob for dense rows (mixer slots, window headers): the same gestures as `Knob`. */
export function MiniKnob(p: { size?: number; t: () => number; key: string; title: string; color?: string; onStart: () => void; onChange: (t: number) => void; onEnd: () => void; onReset: () => void; onWheel: (t: number) => void; onMenu?: (x: number, y: number) => void; automated?: () => boolean; overridden?: () => boolean; locate?: () => boolean }) {
  const s = p.size ?? 22, c = s / 2, stroke = s >= 26 ? 2 : 1.75, R = c - stroke / 2 - 0.5, cap = R - stroke / 2 - 1.25;
  const L = 2 * Math.PI * R * 0.75, C = 2 * Math.PI * R;
  const down = (e: PointerEvent) => knobDown(e, p);
  const wheel = (e: WheelEvent) => {
    const d = e.deltaY || e.deltaX; if (!d) return;
    e.preventDefault(); e.stopPropagation();
    p.onWheel(clamp(p.t() + (d < 0 ? 1 : -1) * 0.03 * (e.shiftKey ? 0.2 : 1), 0, 1));
  };
  const t = () => clamp(p.t(), 0, 1);
  return (
    <span class={['miniknob', { auto: !!p.automated?.(), ovr: !!p.overridden?.(), 'loc-pulse': !!p.locate?.() }]}
      style={p.size ? { width: s + 'px', height: s + 'px' } : undefined}
      title={p.title} onPointerDown={down} onWheel={wheel} onContextMenu={e => knobContextMenu(e, p)} onClick={e => e.stopPropagation()}>
      <svg width={s} height={s} viewBox={`0 0 ${s} ${s}`}>
        <circle cx={c} cy={c} r={R} fill="none" transform={`rotate(135 ${c} ${c})`} style={{ stroke: 'var(--knob-track)', 'stroke-width': stroke + 'px', 'stroke-linecap': 'round', 'stroke-dasharray': `${L}px ${C}px` }} />
        <circle cx={c} cy={c} r={R} fill="none" transform={`rotate(135 ${c} ${c})`} style={{ stroke: 'var(--accent)', 'stroke-width': stroke + 'px', 'stroke-linecap': 'round', 'stroke-dasharray': `${t() * L}px ${C}px` }} />
        <KnobBody c={c} r={cap} angle={() => -135 + t() * 270} />
      </svg>
    </span>
  );
}

/** Segmented choice (catalog `options`): one button per option. */
export function Segmented(p: { options: string[]; value: () => number; pick: (i: number) => void; title?: string; label?: string; danger?: number; small?: boolean; color?: string; onMenu?: (x: number, y: number) => void; locate?: () => boolean }) {
  return (
    <div class={['segp', { 'loc-pulse': !!p.locate?.() }]} title={p.title} onContextMenu={e => { e.preventDefault(); p.onMenu?.(e.clientX, e.clientY); }}>
      <Show when={p.label}><span class="lab">{p.label}</span></Show>
      <div class={['seg2', { small: !!p.small }]}>
        <For each={p.options}>{(o, i) => (
          <button class={{ on: Math.round(p.value()) === i(), danger: p.danger === i(), tinted: !!p.color && p.danger !== i() }}
            style={p.color ? { '--seg-c': p.color } : {}}
            onClick={() => p.pick(i())}>{o}</button>
        )}</For>
      </div>
    </div>
  );
}

/**
 * A number you can drag (↕, Shift = fine), wheel, or double-click to type. `drag` maps a start
 * value and pixel delta to a value; `apply` receives begin/move/end for drags and 'set' for typed values.
 */
export function NumField(p: {
  label: string; value: () => number; text: (v: number) => string; drag: (v0: number, dpx: number) => number;
  parse: (s: string) => number | null; apply: (v: number, mode: 'begin' | 'move' | 'end' | 'set' | 'wheel') => void;
  disabled?: () => boolean; title?: string; color?: string; onMenu?: (x: number, y: number) => void; width?: number;
  /** Enter or Escape ended a keyboard edit (after the focus came back): the owner can chase
   *  the focus across a list rebuild the commit is about to cause. */
  onKeyboardEnd?: () => void;
}): JSX.Element {
  const [edit, setEdit] = createSignal(false);
  let input!: HTMLInputElement;
  let box!: HTMLDivElement;
  let finished = false;
  // the typed edit: double-click, or Enter / Space on the focused field — the input commits
  // on Enter and blur, cancels on Escape, so the value is reachable without a pointer
  const begin = () => { setEdit(true); finished = false; setTimeout(() => { input?.focus(); input?.select(); }, 0); };
  const down = (e: PointerEvent) => {
    if (p.disabled?.()) return;
    if (e.button === 2) { e.preventDefault(); e.stopPropagation(); p.onMenu?.(e.clientX, e.clientY); return; }
    if (e.button !== 0 || edit()) return;
    e.preventDefault(); e.stopPropagation();
    if (knobDblPress('nf' + p.label)) { begin(); return; }
    const v0 = p.value();
    let started = false, d = 0;
    // as a knob: the pointer is hidden and held where it pressed
    lockDrag(e, box, (dx, dy) => {
      d += dx - dy;
      if (!started) { if (Math.abs(d) < 2) return; started = true; p.apply(v0, 'begin'); }
      p.apply(p.drag(v0, d), 'move');
    }, () => { if (started) p.apply(p.value(), 'end'); }, { key: 'nf' + p.label });
  };
  const wheel = (e: WheelEvent) => {
    if (p.disabled?.()) return;
    const d = e.deltaY || e.deltaX; if (!d) return;
    e.preventDefault(); e.stopPropagation();
    p.apply(p.drag(p.value(), (d < 0 ? 1 : -1) * (e.shiftKey ? 1 : 5)), 'wheel');
  };
  const done = (ok: boolean, viaKey = false) => {
    if (finished) return; // the removal blur of a just-finished edit must not commit (or cancel) again
    finished = true;
    if (ok) { const v = p.parse(input.value); if (v != null && isFinite(v)) p.apply(v, 'set'); }
    setEdit(false);
    // a keyboard edit ends on the keyboard: the field takes the focus back, so the next
    // Enter / arrows reach it instead of tabbing from the top of the page (blur commits as before)
    if (viaKey) { box.focus(); p.onKeyboardEnd?.(); }
  };
  return (
    <div ref={box} class={['numf', { dis: !!p.disabled?.() }]} title={p.title ?? t('d.ui.num.tip')} style={p.width ? { width: p.width + 'px' } : {}}
      tabindex={p.disabled?.() ? undefined : 0} aria-label={p.label}
      onKeyDown={e => { if (edit() || p.disabled?.()) return; if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); e.stopPropagation(); begin(); } }}
      onPointerDown={down} onWheel={wheel} onContextMenu={e => e.preventDefault()}>
      <span class="lab">{p.label}</span>
      <Show when={edit()} fallback={<span class="v" style={p.color ? { color: p.color } : {}}>{p.disabled?.() ? '—' : p.text(p.value())}</span>}>
        <input ref={input} value={p.text(p.value()).replace(/[^\d.,+\-k]/gi, '')} onKeyDown={e => { e.stopPropagation(); if (e.key === 'Enter') done(true, true); if (e.key === 'Escape') done(false, true); }}
          onBlur={() => done(true)} onPointerDown={e => e.stopPropagation()} />
      </Show>
    </div>
  );
}

/** "1.2k", "1200 Hz", "-3,5" → number. */
export function parseNum(s: string): number | null {
  const m = s.trim().replace(',', '.').match(/^([+-]?\d*\.?\d+)\s*(k)?/i);
  if (!m) return null;
  return parseFloat(m[1]) * (m[2] ? 1000 : 1);
}
