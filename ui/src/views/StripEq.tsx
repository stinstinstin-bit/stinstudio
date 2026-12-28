// The mixer insert's built-in EQ (FL's mixer-track EQ) in the Mixer: a response curve on every
// strip (Normal and Wide strips), five small knobs on Wide strips, and the full editor under the
// selected insert's effect chain. The sound is the engine's (`dsp::strip_eq`); values and
// ranges are `lib/stripEq.ts`.
import { skin } from '../lib/color';
import { createMemo, For, Show } from 'solid-js';
import { createSignal } from '../lib/reactive';
import type { FilterSlope, Id, Insert, Op, StripEqParam } from '../api/types';
import { EQ_DEFAULT, EQ_GAIN, EQ_PARAM_IDS, EQ_PARAMS, eqDenorm, eqFlat, eqIsDefault, eqNorm, eqOf, eqResponse, eqValueText, HP_OFF, LP_OFF, SLOPES } from '../lib/stripEq';
import { t as tr, type TranslationKey } from '../lib/i18n';
import * as A from '../state/actions';
import { autoDisplay, autoTweak, autoWheel, captureArmed, isAutomated, isOverridden, noteManualTweak, paramMenu, type Tweak } from '../state/automation';
import { commit } from '../state/edit';
import { S } from '../state/store';
import { openMenu, say } from '../state/ui';
import { lockDrag } from '../ui/drag';
import { MiniKnob } from '../ui/Knob';
import { prefs, setPref } from '../state/prefs';
import { useSize } from './patternShared';

const target = (id: Id, param: StripEqParam) => ({ kind: 'insertEq' as const, id, param });
const label = (p: StripEqParam) => tr(('c.seq.p.' + p) as TranslationKey);
/** Bands and filters in the order the knobs show them, with their colours. */
const COLOR: Record<StripEqParam, string> = { lo: 'var(--amber)', loF: 'var(--amber)', mid: 'var(--green)', midF: 'var(--green)', hi: 'var(--blue)', hiF: 'var(--blue)', hp: 'var(--pan)', lp: 'var(--pan)' };

/** The insert as the project has it (a strip's `m` can be a step behind during a drag). */
const live = (id: Id) => S.project.inserts.find(x => x.id === id);

/** The op that sets the insert's EQ to `patch` over what it has. */
function eqOp(id: Id, patch: Partial<ReturnType<typeof eqOf>>): Op | null {
  const m = live(id); return m ? A.insertOp(id, { eq: { ...eqOf(m), ...patch } }) : null;
}

/** The value shown for a parameter: the automation's while it drives it, else the project's. */
function shown(m: Insert, p: StripEqParam): number {
  return autoDisplay(target(m.id, p)) ?? eqOf(m)[p];
}

/** Drag / wheel / reset / menu of one EQ parameter, as every knob in the app does it. */
function control(m: () => Insert, p: StripEqParam) {
  let g: Tweak | null = null;
  const tg = () => target(m().id, p);
  const mk = (n: number) => { const op = eqOp(m().id, { [p]: round(p, eqDenorm(p, n)) }); return op ? [op] : null; };
  const name = () => tr('c.seq.undo', { p: label(p) });
  const tell = (n: number) => say(m().name + ' · EQ ' + label(p) + ' ' + eqValueText(p, eqDenorm(p, n)));
  const reset = () => { const op = eqOp(m().id, { [p]: EQ_DEFAULT[p] }); if (op) commit([op], name()); };
  return {
    t: () => eqNorm(p, shown(m(), p)),
    text: () => eqValueText(p, shown(m(), p)),
    automated: () => isAutomated(tg()),
    overridden: () => isOverridden(tg()),
    onStart: () => { A.selectInsert(m().id); g = autoTweak(tg(), name(), mk); },
    onChange: (n: number) => { g?.move(n); tell(n); },
    onEnd: () => { g?.end(); g = null; },
    onReset: reset,
    onWheel: (n: number) => { autoWheel(tg(), 'eq' + m().id + p, name(), n, mk); tell(n); },
    onMenu: (x: number, y: number) => paramMenu(x, y, tg(), reset, m().color),
  };
}

/** Gains to a tenth of a dB, frequencies to a hertz (a project file does not fill with noise). */
const round = (p: StripEqParam, x: number) => (p === 'lo' || p === 'mid' || p === 'hi' ? Math.round(x * 10) / 10 : Math.round(x));

const F_MIN = 20, F_MAX = 20000;
/**
 * The EQ's envelope as a bare line (what it will sound like, live with its automation). An EQ
 * left flat draws nothing; one switched off draws faint and dashed.
 */
export function EqCurve(props: { m: Insert; w: number; h: number; range?: number }) {
  const e = createMemo(() => {
    const base = eqOf(props.m);
    return {
      ...base,
      lo: shown(props.m, 'lo'), loF: shown(props.m, 'loF'),
      mid: shown(props.m, 'mid'), midF: shown(props.m, 'midF'),
      hi: shown(props.m, 'hi'), hiF: shown(props.m, 'hiF'),
      hp: shown(props.m, 'hp'), lp: shown(props.m, 'lp'),
    };
  });
  // set = it would change the sound when on (its light is shown by the line's style)
  const flat = createMemo(() => eqFlat({ ...e(), on: true }));
  const path = createMemo(() => {
    if (flat()) return '';
    const eq = { ...e(), on: true }, w = props.w, h = props.h, r = props.range ?? 18, n = Math.max(24, Math.round(w / 3));
    const y = (db: number) => h / 2 - Math.max(-r * 1.4, Math.min(r * 1.4, db)) / r * (h / 2 - 1);
    let d = '';
    for (let i = 0; i <= n; i++) {
      const f = F_MIN * Math.pow(F_MAX / F_MIN, i / n);
      // what it is set to, also while bypassed (the line's style says that it is)
      d += (i ? 'L' : 'M') + (i / n * w).toFixed(1) + ' ' + y(eqResponse(eq, f)).toFixed(1);
    }
    return d;
  });
  return (
    <svg class={['eqcurve', { flat: flat(), off: !e().on }]} width={props.w} height={props.h} viewBox={`0 0 ${props.w} ${props.h}`} preserveAspectRatio="none" aria-hidden="true">
      {/* its 0 dB line, always: every strip's EQ reads as the same small display, set or not */}
      <line x1="0" x2={props.w} y1={props.h / 2} y2={props.h / 2} class="base" />
      <Show when={!flat()}><path d={path()} class="line" /></Show>
    </svg>
  );
}

/** The section's light: lit = the EQ is in the path. */
function EqLed(props: { m: Insert }) {
  const on = () => eqOf(props.m).on;
  return (
    <button class={['eqled', { on: on() }]} aria-pressed={on() ? 'true' : 'false'} aria-label={tr('c.seq.ledLabel')}
      title={tr(on() ? 'c.seq.ledOn' : 'c.seq.ledOff')}
      onPointerDown={e => e.stopPropagation()}
      onClick={e => { e.stopPropagation(); const op = eqOp(props.m.id, { on: !on() }); if (op) commit([op], tr(on() ? 'c.seq.undoOff' : 'c.seq.undoOn')); }}><span /></button>
  );
}

/**
 * The EQ on a strip. Normal width: the curve (click = select the insert and open its EQ under the
 * effect chain). Wide: also a knob per band gain and per filter. Compact strips leave it out.
 */
export function StripEqMini(props: { m: Insert; wide: boolean; w: number }) {
  const open = () => { A.selectInsert(props.m.id); if (!prefs().mixEqOpen) setPref('mixEqOpen', true); };
  return (
    <div class="seq" onPointerDown={e => { if (e.button === 0 && !(e.target as HTMLElement).closest('.miniknob')) open(); }}
      title={tr('c.seq.stripTip')}>
      <div class="seqhd">
        <EqCurve m={props.m} w={props.w} h={24} />
      </div>
      <Show when={props.wide}>
        <div class="seqk">
          <For each={['lo', 'mid', 'hi', 'hp', 'lp'] as StripEqParam[]}>{p => {
            const c = control(() => props.m, p);
            return (
              <span class="seqkn">
                <MiniKnob key={'seq' + props.m.id + p} color={COLOR[p]} title={tr('c.seq.knobTip', { p: label(p), v: c.text() })} t={c.t}
                  automated={c.automated} overridden={c.overridden} onStart={c.onStart} onChange={c.onChange} onEnd={c.onEnd}
                  onReset={c.onReset} onWheel={c.onWheel} onMenu={c.onMenu} />
                <span class="seql">{tr(('c.seq.s.' + p) as TranslationKey)}</span>
              </span>
            );
          }}</For>
        </div>
      </Show>
    </div>
  );
}

/** The handles on the editor's graph: a band moves in frequency and gain, a filter in frequency. */
type Handle = { id: string; f: StripEqParam; g?: StripEqParam; color: string };
const HANDLES: Handle[] = [
  { id: 'hp', f: 'hp', color: COLOR.hp }, { id: 'lo', f: 'loF', g: 'lo', color: COLOR.lo }, { id: 'mid', f: 'midF', g: 'mid', color: COLOR.mid },
  { id: 'hi', f: 'hiF', g: 'hi', color: COLOR.hi }, { id: 'lp', f: 'lp', color: COLOR.lp },
];
/** Graph margins (px): a handle at either end stays whole. */
const GX = 16, GY = 10;

/**
 * The EQ as one graph (FL's mixer-track EQ): drag a band's point sideways for its frequency, up
 * and down for its gain; drag HP / LP sideways (all the way out = off). Shift = fine, Alt+click =
 * default, right-click = automate. Arrow keys move the focused point.
 */
function EqGraph(props: { m: Insert; h: number }) {
  let el!: HTMLDivElement;
  const size = useSize(() => el);
  const w = () => size().w || 296;
  const [hot, setHot] = createSignal<string | null>(null);
  let dragging = false;
  const val = (p: StripEqParam) => shown(props.m, p);
  const span = () => w() - 2 * GX, half = () => props.h / 2 - GY;
  const xOf = (f: number) => GX + Math.log(f / F_MIN) / Math.log(F_MAX / F_MIN) * span();
  const yOf = (db: number) => props.h / 2 - db / EQ_GAIN * half();
  const path = createMemo(() => {
    // the curve it is set to, also while bypassed (the graph is dimmed then)
    const e = { ...eqOf(props.m), ...Object.fromEntries(EQ_PARAM_IDS.map(p => [p, val(p)])), on: true }, n = Math.round(span() / 2);
    let d = '';
    for (let i = 0; i <= n; i++) {
      const f = F_MIN * Math.pow(F_MAX / F_MIN, i / n), db = Math.max(-EQ_GAIN * 1.15, Math.min(EQ_GAIN * 1.15, eqResponse(e, f)));
      d += (i ? 'L' : 'M') + (GX + i / n * span()).toFixed(1) + ' ' + yOf(db).toFixed(1);
    }
    return d;
  });
  const set = (patch: Partial<Record<StripEqParam, number>>) => eqOp(props.m.id, patch);
  const text = (h: Handle) => tr(('c.seq.s.' + h.id) as TranslationKey) + ' ' + eqValueText(h.f, val(h.f)) + (h.g ? ' · ' + eqValueText(h.g, val(h.g)) : '');
  const undoName = (h: Handle) => tr('c.seq.undo', { p: label(h.g ?? h.f) });
  /** A point's automation targets: its frequency, and its gain if it has one. */
  const targets = (h: Handle) => [target(props.m.id, h.f), ...(h.g ? [target(props.m.id, h.g)] : [])];
  /** A value set by hand wins over the point's envelopes while playing, as on every knob. */
  const manual = (h: Handle) => { for (const t of targets(h)) noteManualTweak(t); };
  const reset = (h: Handle) => { manual(h); const op = set({ [h.f]: EQ_DEFAULT[h.f], ...(h.g ? { [h.g]: 0 } : {}) }); if (op) commit([op], undoName(h)); };
  const menu = (x: number, y: number, h: Handle) => openMenu(x, y, [
    { t: 'title', label: label(h.g ?? h.f) },
    ...(h.g ? [{ t: 'item' as const, label: tr('c.seq.autoOf', { p: label(h.g) }), act: () => paramMenu(x, y, target(props.m.id, h.g!), () => reset(h), props.m.color) }] : []),
    { t: 'item', label: tr('c.seq.autoOf', { p: label(h.f) }), act: () => paramMenu(x, y, target(props.m.id, h.f), () => reset(h), props.m.color) },
    { t: 'sep' },
    { t: 'item', label: tr('c.seq.resetPoint'), act: () => reset(h) },
  ], 200);
  /** A point moved by `dx`, `dy` px from its values `f0`, `g0`. */
  const moved = (h: Handle, f0: number, g0: number, dx: number, dy: number) => {
    const fr = EQ_PARAMS[h.f], f = Math.min(fr.max, Math.max(fr.min, f0 * Math.pow(F_MAX / F_MIN, dx / span())));
    const patch: Partial<Record<StripEqParam, number>> = { [h.f]: Math.round(f) };
    if (h.g) patch[h.g] = Math.round(Math.min(EQ_GAIN, Math.max(-EQ_GAIN, g0 - dy / half() * EQ_GAIN)) * 10) / 10;
    return patch;
  };
  const down = (e: PointerEvent, h: Handle) => {
    e.stopPropagation(); e.preventDefault();
    A.selectInsert(props.m.id);
    if (e.button === 2) return menu(e.clientX, e.clientY, h);
    if (e.button === 1 || (e.button === 0 && e.altKey)) return reset(h);
    if (e.button !== 0) return;
    const f0 = val(h.f), g0 = h.g ? val(h.g) : 0;
    // as a knob drag does it: while playing, the drag takes over from the point's envelopes;
    // armed for recording, it writes them instead. The frequency's tweak carries the project
    // write of the whole point (one undo step); a gain adds its own only to record its envelope.
    let patch: Partial<Record<StripEqParam, number>> = {};
    const armed = captureArmed();
    const tf = autoTweak(target(props.m.id, h.f), undoName(h), () => { const op = set(patch); return op ? [op] : null; });
    const gp = h.g;
    const tg = gp ? (armed ? autoTweak(target(props.m.id, gp), undoName(h), () => null) : (noteManualTweak(target(props.m.id, gp)), null)) : null;
    let dx = 0, dy = 0;
    dragging = true; setHot(h.id);
    // the pointer is hidden and held for the drag (a fine drag would leave the point behind), then put back on the point
    lockDrag(e, e.currentTarget as Element, (mx, my) => {
      dx += mx; dy += my;
      patch = moved(h, f0, g0, dx, dy);
      tf.move(eqNorm(h.f, patch[h.f]!));
      if (tg && gp) tg.move(eqNorm(gp, patch[gp]!));
      say(props.m.name + ' · EQ ' + text(h));
    }, () => { tf.end(); tg?.end(); dragging = false; setHot(null); }, {
      cursor: 'grabbing',
      land: () => { const r = el.getBoundingClientRect(), q = pos(h); return { x: r.left + q.x, y: r.top + q.y }; },
    });
  };
  const key = (e: KeyboardEvent, h: Handle) => {
    const step = e.shiftKey ? 1 : 6;
    const d = ({ ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] } as Record<string, number[]>)[e.key];
    if (!d) return;
    e.preventDefault();
    manual(h);
    const op = set(moved(h, val(h.f), h.g ? val(h.g) : 0, d[0], d[1])); if (op) commit([op], undoName(h));
  };
  const pos = (h: Handle) => ({ x: xOf(val(h.f)), y: h.g ? yOf(val(h.g)) : props.h / 2 });
  const hotH = () => HANDLES.find(h => h.id === hot());
  return (
    <div ref={el} class="eqgraph" style={{ height: props.h + 'px' }} onContextMenu={e => e.preventDefault()}>
      <svg width={w()} height={props.h} aria-hidden="true">
        <For each={[100, 1000, 10000]}>{f => <>
          <line x1={xOf(f)} x2={xOf(f)} y1="0" y2={props.h} class="grid" />
          <text x={xOf(f) + 3} y={props.h - 4} class="tick">{f >= 1000 ? f / 1000 + 'k' : f}</text>
        </>}</For>
        <line x1="0" x2={w()} y1={props.h / 2} y2={props.h / 2} class="zero" />
        <path d={path() + `L${GX + span()} ${props.h / 2}L${GX} ${props.h / 2}Z`} class="area" />
        <path d={path()} class="line" />
      </svg>
      <For each={HANDLES}>{h => {
        const flat = () => (h.g ? val(h.g) === 0 : h.f === 'hp' ? val('hp') <= HP_OFF : val('lp') >= LP_OFF);
        const auto = () => isAutomated(target(props.m.id, h.f)) || (!!h.g && isAutomated(target(props.m.id, h.g)));
        return (
          <button class={['eqh', { filt: !h.g, flat: flat(), hot: hot() === h.id, auto: auto() }]} data-h={h.id}
            style={{ left: pos(h).x + 'px', top: pos(h).y + 'px', '--hc': skin(h.color) }} role="slider"
            aria-label={label(h.g ?? h.f)} aria-valuetext={text(h)} title={tr(h.g ? 'c.seq.bandTip' : 'c.seq.filterTip')}
            onPointerDown={e => down(e, h)} onPointerEnter={() => { if (!dragging) setHot(h.id); }} onPointerLeave={() => { if (!dragging) setHot(null); }}
            onKeyDown={e => key(e, h)}>{h.g ? tr(('c.seq.s.' + h.id) as TranslationKey).slice(0, 1) : tr(('c.seq.s.' + h.id) as TranslationKey)}</button>
        );
      }}</For>
      <Show when={hotH()}>{h => <span class="eqreadout">{text(h())}</span>}</Show>
    </div>
  );
}

/** Chain panel heights (px) from which the EQ shows its header, and its graph, however long the chain is (its list then scrolls). */
export const EQ_HEAD_H = 200, EQ_GRAPH_H = 410;
/** Heights (px, styles.css) of the chain panel's header, one effect row (its margin included), the EQ's header, and the least graph with its padding. */
const CHAIN_HD = 28, CHAIN_ROW = 36, EQ_HD = 29, EQ_GRAPH_MIN = 84 + 12;
/**
 * What of the EQ a chain panel `h` px tall shows under `fx` effects: its graph, its header alone,
 * or nothing. A short panel still shows it while the effects and "+ Add effect" stay whole above
 * it (a short chain leaves the room); from `EQ_HEAD_H` / `EQ_GRAPH_H` up it shows whatever the chain.
 */
export function eqRoom(h: number, fx: number): 'graph' | 'head' | 'none' {
  if (h === 0) return 'graph';
  const spare = h - CHAIN_HD - (fx + 1) * CHAIN_ROW - EQ_HD;
  return h >= EQ_GRAPH_H || spare >= EQ_GRAPH_MIN ? 'graph' : h >= EQ_HEAD_H || spare >= 0 ? 'head' : 'none';
}

/** The EQ editor under the selected insert's effects: one tall graph; the light, the filters' slope and Flat in its header. */
export function EqPanel(props: { m: Insert; fxCount: number }) {
  const m = () => props.m;
  // the graph takes what the chain panel can spare: taller in the Mix view, shorter docked
  let el!: HTMLDivElement;
  const size = useSize(() => el?.parentElement ?? undefined);
  // (in a short panel that shows it for a short chain: what the effects leave)
  const graphH = () => { const h = size().h; if (h === 0) return 150; const spare = h - CHAIN_HD - (props.fxCount + 1) * CHAIN_ROW - EQ_HD - 12; return Math.round(Math.max(84, Math.min(260, h >= EQ_GRAPH_H ? h * 0.3 : Math.min(h * 0.3, spare)))); };
  const e = () => eqOf(m());
  // a short chain panel belongs to the effects: under `EQ_HEAD_H` the EQ leaves it, under
  // `EQ_GRAPH_H` it is its header alone (the light and the curve), with no graph to open
  const room = () => eqRoom(size().h, props.fxCount);
  const open = () => prefs().mixEqOpen && room() === 'graph';
  const toggle = () => { if (room() === 'graph') setPref('mixEqOpen', !open()); else say(tr('c.seq.noRoom')); };
  const setSlope = (s: FilterSlope) => { const op = eqOp(m().id, { slope: s }); if (op) commit([op], tr('c.seq.undoSlope')); };
  const filtered = () => e().hp > HP_OFF || e().lp < LP_OFF;
  const reset = () => { const op = A.insertOp(m().id, { eq: { ...EQ_DEFAULT } }); if (op) commit([op], tr('c.seq.undoReset')); };
  return (
    <div ref={el} class={['eqpanel', { closed: !open() }]} style={{ display: room() === 'none' ? 'none' : undefined }}>
      <div class="eqhd" onClick={e => { if (!(e.target as HTMLElement).closest('button')) toggle(); }} title={tr(room() !== 'graph' ? 'c.seq.noRoom' : open() ? 'c.seq.collapse' : 'c.seq.expand')}>
        <span class="chev">{room() !== 'graph' ? '' : open() ? '▾' : '▸'}</span>
        <EqLed m={m()} />
        <span class="eqt">{tr('c.seq.title')}</span>
        <Show when={!open()}><EqCurve m={m()} w={120} h={16} /></Show>
        <div style={{ flex: 1 }} />
        <Show when={open()}>
          <div class="seg2 small eqslope" title={filtered() ? tr('c.seq.slopeTip') : tr('c.seq.slopeIdle')}>
            <For each={SLOPES}>{s => (
              <button class={{ on: e().slope === s.id }} onClick={() => setSlope(s.id)}>{s.db}</button>
            )}</For>
          </div>
          <button class="chainbtn" disabled={eqIsDefault(e())} title={tr('c.seq.resetTip')} onClick={reset}>{tr('c.seq.reset')}</button>
        </Show>
      </div>
      <Show when={open()}>
        <div class={['eqbody', { off: !e().on }]}>
          <EqGraph m={m()} h={graphH()} />
        </div>
      </Show>
    </div>
  );
}
