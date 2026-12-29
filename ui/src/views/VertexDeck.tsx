// Vertex's main screen: three oscillators at a time with their live waveforms, the filters with
// their measured curves, envelopes, LFOs and macros on one page, and the matrix and effects on
// theirs. The waveforms and filter curves come from the engine (`vertexView`): it renders the patch,
// so the picture is right in every oscillator mode and filter type. Envelopes and LFOs are drags:
// their tab dropped on a knob routes them to it.
import { skin } from '../lib/color';
import { createMemo, For, Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { be } from '../api/backend';
import type { Channel, VertexCatalog, VertexState, VertexView } from '../api/types';
import { createSignal, effect, onCleanup, onMount } from '../lib/reactive';
import { t, tName } from '../lib/i18n';
import { paramTip } from '../lib/paramHelp';
import { vertexIndex, vertexRoutes, vertexSlots, vertexValue, withVertexLayerParams, type VertexLayer, type VertexRoute } from '../lib/vertex';
import { commit } from '../state/edit';
import { chanOp } from '../state/pattern';
import { say } from '../state/ui';
import { addFrameTask } from '../ui/frameLoop';
import { font, rgba, T, theme, themeVersion } from '../ui/theme';
import { dragMod, layerOf, setDragMod, VKnob, VSelect } from './VertexControls';
import { grid, Plot } from './SynthPanel';

type G = CanvasRenderingContext2D;
type Set = (id: string, x: number, label: string) => void;
interface Ctx { ch: () => Channel; cat: VertexCatalog; set: Set; layer: () => VertexLayer; v: (id: string) => number; view: () => VertexView | null; names: () => string[]; state: () => VertexState; routes: () => VertexRoute[] }

const OSCS = ['a', 'b', 'c', 'd', 'e', 'f'];
/** What each oscillator mode is played with: its choice, and the knobs that act in it (row, name). */
const MODES: { pick?: string; knobs: [string, string][]; warps?: boolean }[] = [
  { pick: 'table', knobs: [['pos', 'WT pos'], ['pos_spread', 'Spread']], warps: true },
  { pick: 'wave', knobs: [['pw', 'Width'], ['sync', 'Sync']], warps: true },
  { pick: 'alg', knobs: [['fm_fb', 'Feedback'], ['op2_level', 'Op 2'], ['op2_ratio', 'Ratio 2']], warps: true },
  { pick: 'source', knobs: [['pos', 'Start'], ['m1', 'Slice'], ['m2', 'Loop'], ['m3', 'X-fade']] },
  { knobs: [] },
  { pick: 'source', knobs: [['pos', 'Scan'], ['m1', 'Density'], ['m2', 'Size'], ['m3', 'Spray'], ['warp1_amt', 'Pitch']] },
  { pick: 'table', knobs: [['pos', 'Scan'], ['m1', 'Smear'], ['m2', 'Noise'], ['m3', 'Formant'], ['warp1_amt', 'Shift']] },
  { pick: 'phys_model', knobs: [['pos', 'Strike'], ['m1', 'Decay'], ['m2', 'Structure'], ['m3', 'Hardness'], ['warp1_amt', 'Bright']] },
  { pick: 'spectrum', knobs: [['pos', 'Bright'], ['m1', 'Tilt'], ['m2', 'Place'], ['m3', 'Stretch'], ['warp1_amt', 'Odd/even']] },
  { pick: 'shape_model', knobs: [['pos', 'Shape'], ['warp1_amt', 'Character']] },
  { knobs: [['pos', 'Ring'], ['warp1_amt', 'Drive'], ['m1', 'Width']] },
];
/** The type row of each filter family. */
const FAMILY = ['ctype', 'model', 'morph_type', 'comb_type', 'formant_type', 'char_type', 'cluster_type', 'eq_type', null];
const SRC = { env1: 1, amp: 7, lfo1: 8, macro1: 31 };

/** The engine's drawing of the channel, asked for again after each change: one request at a time,
 *  the last state always drawn. */
export function vertexViewOf(chanId: () => number, layer: () => VertexLayer, state: () => unknown) {
  const [view, setView] = createSignal<VertexView | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined, busy = false, again = false, gone = false;
  const ask = async () => {
    if (busy) { again = true; return; }
    busy = true; again = false;
    const id = chanId(), l = layer();
    try {
      const r = await be().vertexView(id, l === 'b');
      if (!gone && id === chanId() && l === layer()) setView(r);
    } catch { /* the channel left Vertex meanwhile: nothing to draw */ }
    busy = false;
    if (again && !gone) void ask();
  };
  effect(() => { state(); chanId(); layer(); clearTimeout(timer); timer = setTimeout(() => void ask(), 40); });
  onCleanup(() => { gone = true; clearTimeout(timer); });
  return view;
}

function glow(g: G, color: string, width = 1.75) { g.strokeStyle = skin(color); g.lineWidth = width; g.lineJoin = g.lineCap = 'round'; g.stroke(); }
/** The fill under a curve: the accent, strong at the line and gone at the bottom. */
function under(g: G, h: number) { const q = g.createLinearGradient(0, 0, 0, h); q.addColorStop(0, rgba(T.curve, 0.42)); q.addColorStop(1, rgba(T.curve, 0.03)); g.fillStyle = q; g.fill(); }

type Rgb = [number, number, number];
const rgbOf = (hex: string): Rgb => { const n = parseInt(hex.slice(1, 7), 16); return [n >> 16 & 255, n >> 8 & 255, n & 255]; };
const blend = (a: Rgb, b: Rgb, t: number): Rgb => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
const css = (c: Rgb) => `rgb(${Math.round(c[0])},${Math.round(c[1])},${Math.round(c[2])})`;

/**
 * The channel's real wavetable as one lit surface: every frame the engine sent, smoothed into rows, shaded by
 * height and slope, fine lines on top, the frame at `pos` bright. The colors all come from the accent.
 */
interface Row { x: number; y: number; z: number }
const ROWS = 72;
/** The table's rows in the box, front (first frame) to back. */
function tableRows(w: number, h: number, frames: number[][]): Row[][] {
  const  COLS = Math.min(140, Math.max(48, Math.round(w / 3))), F = frames.length;
  let peak = 0.05;
  for (const f of frames) for (const v of f) peak = Math.max(peak, Math.abs(v));
  const top = 30, bottom = h - 12, amp = Math.min(h * 0.19, 46);
  const rows: Row[][] = [];
  for (let i = 0; i < ROWS; i++) {
    const m = i / (ROWS - 1), k = m * (F - 1), a = frames[Math.floor(k)], b = frames[Math.min(F - 1, Math.floor(k) + 1)], mix = k - Math.floor(k);
    const sc = 1 - 0.36 * m, ww = (w - 28) * sc, x0 = (w - ww) / 2, y0 = bottom - amp - (bottom - top - amp * 1.75) * (1 - (1 - m) ** 1.4), A = amp * sc;
    const row = [];
    for (let q = 0; q <= COLS; q++) {
      const u = q / COLS, at = (f: number[]) => { const s = u * f.length, n = Math.floor(s); return f[n % f.length] + (f[(n + 1) % f.length] - f[n % f.length]) * (s - n); };
      const e = Math.min(1, u * 12, (1 - u) * 12), z = (at(a) * (1 - mix) + at(b) * mix) / peak * e * e * (3 - 2 * e);
      row.push({ x: x0 + u * ww, y: y0 - A * z, z });
    }
    rows.push(row);
  }
  return rows;
}

/** The lit surface under the bright frame: drawn again only when the table, the box or the theme changes. */
function drawSurface(g: G, rows: Row[][]) {
  const COLS = rows[0].length - 1;
  const acc = rgbOf(T.curve), deep = blend(acc, rgbOf(T.viz), theme.light ? 0.44 : 0.17), crest = blend(acc, [255, 255, 255], 0.76), haze = blend(acc, rgbOf(T.viz), theme.light ? 0.6 : 0.72);
  const line = (r: { x: number; y: number }[]) => { g.beginPath(); r.forEach((p, q) => (q ? g.lineTo(p.x, p.y) : g.moveTo(p.x, p.y))); };
  g.save(); g.lineJoin = g.lineCap = 'round';
  for (let i = ROWS - 2; i >= 0; i--) {
    const a = rows[i], b = rows[i + 1], m = i / (ROWS - 1);
    for (let q = 0; q < COLS; q++) {
      const l = a[Math.max(0, q - 2)], r = a[Math.min(COLS, q + 3)];
      const lit = Math.max(0, Math.min(1, 0.46 + (a[q].z + a[q + 1].z) * 0.13 + (r.z - l.z) * 0.62 + (a[q].z - b[q].z) * 4.5));
      const c = blend(lit < 0.55 ? blend(deep, acc, (lit / 0.55) ** 1.15) : blend(acc, crest, ((lit - 0.55) / 0.45) ** 1.9), haze, 0.42 * m ** 1.5);
      g.fillStyle = g.strokeStyle = css(c); g.lineWidth = 0.8;
      g.beginPath(); g.moveTo(a[q].x, a[q].y); g.lineTo(a[q + 1].x, a[q + 1].y); g.lineTo(b[q + 1].x, b[q + 1].y); g.lineTo(b[q].x, b[q].y); g.closePath(); g.fill(); g.stroke();
    }
    // a row's line goes on once the strip before it is painted; where the surface folds over, it stays hidden
    if ((i + 1) % 2 === 0 && i + 1 < ROWS - 1) {
      let on = false; g.beginPath();
      b.forEach((p, q) => { if (p.y < a[q].y + 0.15) { if (on) g.lineTo(p.x, p.y); else g.moveTo(p.x, p.y); on = true; } else on = false; });
      g.globalAlpha = 0.55 * (1 - 0.55 * m); g.strokeStyle = css(crest); g.lineWidth = 0.75; g.stroke(); g.globalAlpha = 1;
    }
  }
  line(rows[0]); g.strokeStyle = T.curve; g.lineWidth = 1.5; g.stroke();
  g.restore();
}

/** The frame being played, bright on the surface; where the table in front hides it, faint. */
function drawFrame(g: G, rows: Row[][], pos: number) {
  const at = Math.max(0, Math.min(1, pos)) * (ROWS - 1), i = Math.min(ROWS - 2, Math.floor(at)), m = at - i, COLS = rows[0].length - 1;
  const r = rows[i].map((p, q) => ({ x: p.x + (rows[i + 1][q].x - p.x) * m, y: p.y + (rows[i + 1][q].y - p.y) * m }));
  const hidden = r.map(p => {
    for (let k = i - 1; k >= 0; k -= 2) {
      const f = rows[k], u = (p.x - f[0].x) / (f[COLS].x - f[0].x) * COLS;
      if (f[Math.max(0, Math.min(COLS, Math.round(u)))].y < p.y - 1) return true;
    }
    return false;
  });
  const run = (want: boolean) => {
    let on = false; g.beginPath();
    r.forEach((p, q) => { if (hidden[q] === want) { if (on) g.lineTo(p.x, p.y); else g.moveTo(q ? r[q - 1].x : p.x, q ? r[q - 1].y : p.y); g.lineTo(p.x, p.y); on = true; } else on = false; });
  };
  g.save(); g.lineJoin = g.lineCap = 'round';
  run(true); g.globalAlpha = 0.3; g.strokeStyle = css([255, 255, 255]); g.lineWidth = 1.5; g.stroke();
  run(false); g.globalAlpha = 0.45; g.strokeStyle = css(blend(rgbOf(T.curve), [0, 0, 0], 0.65)); g.lineWidth = 6; g.stroke();
  g.globalAlpha = 1; g.strokeStyle = css([255, 255, 255]); g.lineWidth = 2.5; g.stroke();
  g.fillStyle = T.curve;
  for (const p of [r[0], r[COLS]]) { g.beginPath(); g.arc(p.x, p.y, 3.25, 0, Math.PI * 2); g.fill(); }
  g.restore();
}

function drawTable(g: G, w: number, h: number, frames: number[][], pos: number) {
  const rows = tableRows(w, h, frames);
  drawSurface(g, rows); drawFrame(g, rows, pos);
}

/** Osc display: the wavetable as a surface, or the wave being played. */
export function drawOsc(g: G, w: number, h: number, wave: number[], frames: number[][], pos: number, table3d: boolean) {
  if (wave.length && table3d && frames.length > 1) return drawTable(g, w, h, frames, pos);
  grid(g, w, h, 8, 4);
  if (!wave.length) return;
  const mid = h / 2, amp = h / 2 - 8;
  g.beginPath();
  for (let i = 0; i <= wave.length; i++) { const x = w * i / wave.length, y = mid - wave[i % wave.length] * amp; i ? g.lineTo(x, y) : g.moveTo(x, y); }
  glow(g, T.curve);
  g.lineTo(w, mid); g.lineTo(0, mid); g.closePath(); under(g, h);
}

/** Filter curves in dB over 20 Hz – 20 kHz: the one shown lit, the other faint. */
export function drawCurves(g: G, w: number, h: number, curves: number[][], shown: number) {
  grid(g, w, h, 8, 4);
  const top = 24, bot = -48, y = (db: number) => (top - Math.max(bot, Math.min(top, db))) / (top - bot) * h;
  g.font = font('500 11px'); g.fillStyle = T.vizLabel;
  for (const f of [100, 1000, 10000]) g.fillText(f >= 1000 ? f / 1000 + 'k' : String(f), Math.log(f / 20) / Math.log(1000) * w + 3, h - 4);
  for (const k of [1 - shown, shown]) {
    const c = curves[k]; if (!c?.length) continue;
    g.beginPath();
    c.forEach((db, i) => { const x = w * i / (c.length - 1); i ? g.lineTo(x, y(db)) : g.moveTo(x, y(db)); });
    if (k !== shown) { g.strokeStyle = rgba(T.curve, 0.3); g.lineWidth = 1; g.stroke(); continue; }
    glow(g, T.curve);
    g.lineTo(w, h); g.lineTo(0, h); g.closePath(); under(g, h);
  }
}

/** A curved segment's progress at `t` (0..1): curve −1..1, 0 straight. */
const bend = (t: number, c: number) => (Math.abs(c) < 0.01 ? t : (1 - Math.exp(-c * 5 * t)) / (1 - Math.exp(-c * 5)));

function drawEnv(g: G, w: number, h: number, at: (row: string) => number) {
  grid(g, w, h, 8, 4);
  const lw = (ms: number) => Math.log10(1 + ms), s = at('sustain') / 100;
  const parts: [number, number, number, number][] = [
    [lw(at('delay')), 0, 0, 0], [lw(at('attack')), 0, 1, at('acurve') / 100], [lw(at('hold')), 1, 1, 0],
    [lw(at('decay')), 1, s, at('dcurve') / 100], [1.4, s, s, 0], [lw(at('release')), s, 0, at('rcurve') / 100]];
  const sx = (w - 8) / parts.reduce((n, p) => n + p[0], 0), y = (v: number) => h - 6 - v * (h - 14);
  let x = 4;
  const dots: [number, number][] = [];
  g.beginPath(); g.moveTo(x, y(0));
  for (const [len, a, b, c] of parts) {
    if (len <= 0) continue;
    for (let i = 1; i <= 24; i++) g.lineTo(x + len * sx * i / 24, y(a + (b - a) * bend(i / 24, c)));
    x += len * sx; dots.push([x, y(b)]);
  }
  glow(g, T.curve);
  g.closePath(); under(g, h);
  g.fillStyle = T.curve;
  for (const [px, py] of dots) { g.beginPath(); g.arc(px, py, 3, 0, Math.PI * 2); g.fill(); }
}

/** Two cycles of an LFO shape (the random ones as an example of their kind). */
function drawLfoShape(g: G, w: number, h: number, shape: number, phase: number) {
  grid(g, w, h, 8, 2);
  const rnd = [0.6, -0.3, 0.9, -0.7, 0.2, -0.9, 0.5, 0.1], mid = h / 2, amp = h / 2 - 8;
  g.beginPath();
  for (let i = 0; i <= w; i++) {
    const p = i / w * 2 + phase / 360, x = p % 1, seg = p * 3, n = Math.floor(seg), f = seg - n, sm = f * f * (3 - 2 * f), a = rnd[n % 8], b = rnd[(n + 1) % 8];
    const y = shape === 0 ? Math.sin(Math.PI * 2 * x) : shape === 1 ? 1 - 4 * Math.abs(((x + 0.25) % 1) - 0.5) : shape === 2 ? 2 * x - 1 : shape === 3 ? 1 - 2 * x : shape === 4 ? (x < 0.5 ? 1 : -1) : shape === 5 ? a : a + (b - a) * sm;
    i ? g.lineTo(i, mid - y * amp) : g.moveTo(i, mid - y * amp);
  }
  glow(g, T.curve);
}

const knob = (c: Ctx, id: string, label: string, color: string, size: 'sm' | 'lg' = 'sm') => {
  const d = vertexIndex(c.cat).rows.get(id);
  return d ? <VKnob ch={c.ch} cat={c.cat} d={d} label={tName(label)} size={size} set={c.set} layer={c.layer} color={color} state={c.state} routes={c.routes} /> : null;
};
const select = (c: Ctx, id: string) => {
  const d = vertexIndex(c.cat).rows.get(id);
  return d ? <VSelect class="syn-sel" ch={c.ch} cat={c.cat} d={d} set={c.set} layer={c.layer} state={c.state} /> : null;
};

/** A section's power button, named by the section. */
function Power(props: { c: Ctx; id: string; label: string; turnOn?: () => void }) {
  const on = () => props.c.v(props.id) > 0.5;
  return <button class={['vd-pow', { on: on() }]} aria-pressed={on() ? 'true' : 'false'} title={t('c.vertex.power', { name: props.label })} onClick={() => (!on() && props.turnOn ? props.turnOn() : props.c.set(props.id, on() ? 0 : 1, props.label))}>{props.label}</button>;
}

/** A modulation source: a tab (or a macro's handle) that can be dragged onto a knob. */
function Source(props: { src: number; label: string; color: string; on?: boolean; pick?: () => void }) {
  return (
    <button class={['vd-src', { on: !!props.on, active: dragMod() === props.src }]} style={{ '--mc': skin(props.color) }} draggable="true" title={t('b.sp.modDragTip')} data-src={props.src}
      onClick={() => props.pick?.()}
      onDragStart={e => { setDragMod(props.src); e.dataTransfer?.setData('text/plain', props.label); if (e.dataTransfer) e.dataTransfer.effectAllowed = 'link'; }}
      onDragEnd={() => setDragMod(null)}>{props.label}</button>
  );
}

/**
 * The picked oscillator's sound, large: the first thing you see in Vertex. While notes play, the bright frame moves
 * where the engine's newest voice really is in the table (envelopes, LFOs and macros included).
 */
function Hero(props: { c: Ctx; k: number }) {
  const seen = () => props.c.view()?.oscs[props.k], n = () => seen()?.frames.length ?? 0;
  const mode = () => MODES[props.c.v(`osc${OSCS[props.k]}_mode`)] ?? MODES[0];
  const table = () => { const p = mode().pick, r = p ? `osc${OSCS[props.k]}_${p}` : null; return r ? tName(vertexIndex(props.c.cat).rows.get(r)?.options?.[props.c.v(r)] ?? '') : ''; };
  const [live, setLive] = createSignal<number | null>(null);
  const pos = () => live() ?? seen()?.pos ?? 0;
  let cv!: HTMLCanvasElement, rows: Row[][] | null = null, surface: HTMLCanvasElement | null = null, key = '', from: unknown = null;
  const paint = () => {
    const w = cv.clientWidth, h = cv.clientHeight, o = seen(); if (!w || !h) return;
    const dpr = window.devicePixelRatio || 1, W = Math.round(w * dpr), H = Math.round(h * dpr), g = cv.getContext('2d')!;
    if (cv.width !== W || cv.height !== H) { cv.width = W; cv.height = H; }
    g.setTransform(dpr, 0, 0, dpr, 0, 0); g.clearRect(0, 0, w, h);
    if (!o || o.frames.length < 2) { rows = null; drawOsc(g, w, h, o?.wave ?? [], [], 0, false); return; }
    const k = `${W}x${H}:${theme.epoch}`;
    if (!rows || !surface || key !== k || from !== o.frames) {
      rows = tableRows(w, h, o.frames); key = k; from = o.frames;
      surface ??= document.createElement('canvas'); surface.width = W; surface.height = H;
      const s = surface.getContext('2d')!; s.setTransform(dpr, 0, 0, dpr, 0, 0); drawSurface(s, rows);
    }
    g.drawImage(surface, 0, 0, w, h);
    drawFrame(g, rows, pos());
  };
  onMount(() => { const ro = new ResizeObserver(paint); ro.observe(cv); onCleanup(() => ro.disconnect()); });
  effect(() => { seen(); pos(); props.k; themeVersion(); paint(); });
  // asked for about 30 times a second while the window is open, one question at a time
  let busy = false, last = 0, gone = false;
  const stop = addFrameTask(t => {
    if (busy || t - last < 32 || document.hidden || !cv?.isConnected || cv.closest('.workcol.away')) return;
    last = t; busy = true;
    be().vertexLive(props.c.ch().id).then(p => { if (!gone) setLive(p?.[props.k] ?? null); }, () => { if (!gone) setLive(null); }).finally(() => { busy = false; });
  });
  onCleanup(() => { gone = true; stop(); });
  return (
    <div class="vd-hero flcd">
      <div class="vd-hero-info">
        <span class="vd-heroname">{`Osc ${OSCS[props.k].toUpperCase()}`}<b>{table()}</b></span>
        <Show when={n() > 1}><span class="vd-heropos">{Math.round(pos() * 100)}%</span></Show>
      </div>
      <canvas ref={cv} class="vd-big" title={t('c.vertex.waveTip')} />
    </div>
  );
}

function Osc(props: { c: Ctx; k: number; shown: boolean; show: () => void }) {
  const c = props.c, id = (r: string) => `osc${OSCS[props.k]}_${r}`, name = () => `Osc ${OSCS[props.k].toUpperCase()}`;
  const mode = () => MODES[c.v(id('mode'))] ?? MODES[0];
  const on = () => c.v(id('on')) > 0.5;
  // an oscillator switched on is heard: B to F rest at level 0
  const turnOn = () => commit([chanOp(withVertexLayerParams(c.ch(), c.layer(), { [id('on')]: 1, ...(c.v(id('level')) > 0 ? {} : { [id('level')]: 75 }) }))], name());
  const seen = () => c.view()?.oscs[props.k];
  return (
    <section class={['syn-card vd-osc', { dim: !on(), shown: props.shown }]} onPointerDown={() => { if (on()) props.show(); }} aria-label={name()} style={{ '--sec': T.curve }}>
      <div class="syn-chd"><Power c={c} id={id('on')} label={name()} turnOn={turnOn} />{select(c, id('mode'))}</div>
      <div class="vd-pickrow">
        <Show when={mode().pick} keyed fallback={<span class="mut">{tName(vertexIndex(c.cat).rows.get(id('mode'))?.options?.[c.v(id('mode'))] ?? '')}</span>}>{p => select(c, id(p))}</Show>
      </div>
      <Plot class="vd-wave" title={on() ? t('c.vertex.waveTip') : t('c.vertex.waveOff')} deps={() => [seen()]} onPointerDown={() => props.show()}
        draw={(g, w, h) => drawOsc(g, w, h, seen()?.wave ?? [], [], 0, false)} />
      <div class="vd-knobs">
        <For each={mode().knobs}>{([r, l]) => knob(c, id(r), l, T.curve)}</For>
        {knob(c, id('unison'), 'Unison', T.curve)}{knob(c, id('detune'), 'Detune', T.curve)}{knob(c, id('blend'), 'Blend', T.curve)}
        {knob(c, id('phase'), 'Phase', T.curve)}{knob(c, id('rand'), 'Rand', T.curve)}
        <Show when={mode().warps}>{knob(c, id('warp1_amt'), 'Warp 1', T.curve)}{knob(c, id('warp2_amt'), 'Warp 2', T.curve)}</Show>
      </div>
      <Show when={mode().warps}>
        <div class="vd-pickrow">{select(c, id('warp1'))}{select(c, id('warp2'))}</div>
      </Show>
      <div class="vd-knobs vd-tune">
        {knob(c, id('oct'), 'Oct', T.curve)}{knob(c, id('semi'), 'Semi', T.curve)}{knob(c, id('fine'), 'Fine', T.curve)}{knob(c, id('pan'), 'Pan', T.curve)}{knob(c, id('level'), 'Level', T.curve)}
      </div>
      <div class="vd-pickrow">{select(c, id('route'))}</div>
    </section>
  );
}

function Filters(props: { c: Ctx }) {
  const c = props.c, [n, setN] = createSignal(0), id = (r: string) => `f${n() + 1}_${r}`;
  const type = () => FAMILY[c.v(id('family'))] ?? null;
  return (
    <section class={['syn-card vd-flt', { dim: c.v(id('on')) < 0.5 }]} aria-label={tName('Filter')} style={{ '--sec': T.curve }}>
      <div class="syn-chd">
        <Show when={n() + 1} keyed>{k => <Power c={c} id={`f${k}_on`} label={`Filter ${k}`} />}</Show>
        <div class="syn-mini-tabs"><For each={[0, 1]}>{k => <button title={t('u.filterPick')} class={{ on: n() === k }} aria-label={`Filter ${k + 1}`} onClick={() => setN(k)}>{k + 1}</button>}</For></div>
      </div>
      <Show when={n() + 1} keyed>{k => <>
        <div class="vd-pickrow">{select(c, `f${k}_family`)}<Show when={type()} keyed>{r => select(c, `f${k}_${r}`)}</Show></div>
        <div class="vd-pickrow"><Show when={c.v(`f${k}_family`) === 0}>{select(c, `f${k}_slope`)}</Show><Show when={c.v(`f${k}_family`) === 1}>{select(c, `f${k}_amode`)}</Show></div>
        <Plot class="vd-wave" title={t('c.vertex.curveTip')} deps={() => [c.view(), n()]} draw={(g, w, h) => drawCurves(g, w, h, c.view()?.filters ?? [], n())} />
        <div class="vd-knobs vd-tone">
          {knob(c, `f${k}_cutoff`, 'Cutoff', T.curve, 'lg')}{knob(c, `f${k}_res`, 'Res', T.curve, 'lg')}{knob(c, `f${k}_drive`, 'Drive', T.curve, 'lg')}
          {knob(c, `f${k}_mix`, 'Mix', T.curve)}{knob(c, `f${k}_pan`, 'Pan', T.curve)}{knob(c, `f${k}_keytrack`, 'Key', T.curve)}
        </div>
      </>}</Show>
      <div class="vd-pickrow">{select(c, 'filter_route')}</div>
      <div class="vd-mixer">
        <Power c={c} id="sub_on" label="Sub" />{select(c, 'sub_wave')}{knob(c, 'sub_level', 'Level', T.curve)}
        <Power c={c} id="noise_on" label="Noise" />{select(c, 'noise_type')}{knob(c, 'noise_level', 'Level', T.curve)}
      </div>
    </section>
  );
}

function Mods(props: { c: Ctx }) {
  const c = props.c, [env, setEnv] = createSignal('amp'), [lfo, setLfo] = createSignal(1);
  const envs = ['amp', 'env1', 'env2', 'env3', 'env4', 'env5', 'env6'];
  const ROWS = ['delay', 'attack', 'hold', 'decay', 'sustain', 'release', 'acurve', 'dcurve', 'rcurve'];
  return (
    <div class="vd-mods">
      <section class="syn-card" aria-label={tName('Envelope')} style={{ '--sec': T.curve }}>
        <div class="vd-srcs"><For each={envs}>{(e, i) => <Source src={i() ? SRC.env1 + i() - 1 : SRC.amp} label={i() ? `Env ${i()}` : 'Amp'} color={T.curve} on={env() === e} pick={() => setEnv(e)} />}</For></div>
        <Plot title={tName('Envelope')} deps={() => [env(), ...ROWS.map(r => c.v(`${env()}_${r}`))]} draw={(g, w, h) => drawEnv(g, w, h, r => c.v(`${env()}_${r}`))} />
        <Show when={env()} keyed>{e => <div class="vd-knobs vd-6">
          {knob(c, `${e}_delay`, 'Delay', T.curve)}{knob(c, `${e}_attack`, 'Attack', T.curve)}{knob(c, `${e}_hold`, 'Hold', T.curve)}
          {knob(c, `${e}_decay`, 'Decay', T.curve)}{knob(c, `${e}_sustain`, 'Sustain', T.curve)}{knob(c, `${e}_release`, 'Release', T.curve)}
        </div>}</Show>
      </section>
      <section class="syn-card" aria-label="LFO" style={{ '--sec': T.curve }}>
        <div class="vd-srcs"><For each={Array.from({ length: 12 }, (_, i) => i + 1)}>{n => <Source src={SRC.lfo1 + n - 1} label={`LFO ${n}`} color={T.curve} on={lfo() === n} pick={() => setLfo(n)} />}</For></div>
        <Plot title="LFO" deps={() => [c.v(`lfo${lfo()}_shape`), c.v(`lfo${lfo()}_phase`)]} draw={(g, w, h) => drawLfoShape(g, w, h, c.v(`lfo${lfo()}_shape`), c.v(`lfo${lfo()}_phase`))} />
        <Show when={lfo()} keyed>{n => <>
          <div class="vd-pickrow">{select(c, `lfo${n}_shape`)}{select(c, `lfo${n}_sync`)}{select(c, `lfo${n}_mode`)}</div>
          <div class="vd-knobs vd-6">{knob(c, `lfo${n}_rate`, 'Rate', T.curve)}{knob(c, `lfo${n}_phase`, 'Phase', T.curve)}{knob(c, `lfo${n}_fade`, 'Rise', T.curve)}{knob(c, `lfo${n}_smooth`, 'Smooth', T.curve)}</div>
        </>}</Show>
      </section>
    </div>
  );
}

function Matrix(props: { c: Ctx }) {
  const c = props.c, routes = createMemo(() => c.routes().map(r => r.slot)), max = vertexSlots(c.cat);
  const [extra, setExtra] = createSignal<number[]>([]);
  const slots = () => [...new Set([...routes(), ...extra()])].sort((a, b) => a - b);
  const add = () => { for (let n = 1; n <= max; n++) if (!slots().includes(n)) { setExtra(x => [...x, n]); return; } say(t('b.sp.modFull')); };
  const drop = (n: number) => {
    setExtra(x => x.filter(k => k !== n));
    commit([chanOp(withVertexLayerParams(c.ch(), c.layer(), { [`m${n}_src`]: 0, [`m${n}_dst`]: 0, [`m${n}_amt`]: 0, [`m${n}_aux`]: 0, [`m${n}_pol`]: 0 }))], t('c.vertex.routeOff', { n }));
  };
  return (
    <div class="syn-card vd-matrix" style={{ '--sec': T.curve }}>
      <div class="vd-mrow vd-mhead"><span>#</span><span>{tName('Source')}</span><span>{tName('Amount')}</span><span>{tName('Destination')}</span><span>{tName('Scaled by')}</span><span>{tName('Polarity')}</span><span /></div>
      <For each={slots()}>{n => (
        <div class="vd-mrow"><span>{n}</span>{select(c, `m${n}_src`)}{knob(c, `m${n}_amt`, '', T.curve)}{select(c, `m${n}_dst`)}{select(c, `m${n}_aux`)}{select(c, `m${n}_pol`)}
          <button class="smallbtn" title={t('c.vertex.routeOff', { n })} aria-label={t('c.vertex.routeOff', { n })} onClick={() => drop(n)}>×</button></div>
      )}</For>
      <button title={t('u.routeAdd')} class="smallbtn" onClick={add}>{t('c.vertex.routeAdd')}</button>
    </div>
  );
}

function Effects(props: { c: Ctx }) {
  const c = props.c;
  const box = (name: string, body: JSX.Element) => <section class="syn-card" aria-label={name} style={{ '--sec': T.curve }}><div class="syn-chd"><b>{tName(name)}</b></div><div class="vd-knobs">{body}</div></section>;
  return (
    <>
      <div class="vd-pickrow"><Power c={c} id="bus_on" label="Effects" /></div>
      <div class={['syn-grid fx vd-fx', { dim: c.v('bus_on') < 0.5 }]}>
        {box('Drive', <>{knob(c, 'bus_drive', 'Drive', T.curve)}{knob(c, 'bus_dim', 'Dimension', T.curve)}</>)}
        {box('Chorus', <>{knob(c, 'bus_chorus', 'Mix', T.curve)}{select(c, 'bus_ctype')}</>)}
        {box('Delay', <>{knob(c, 'bus_delay', 'Mix', T.curve)}{knob(c, 'bus_dfb', 'Feedback', T.curve)}{select(c, 'bus_dtime')}</>)}
        {box('Reverb', <>{knob(c, 'bus_reverb', 'Mix', T.curve)}{knob(c, 'bus_rsize', 'Decay', T.curve)}{knob(c, 'bus_rtone', 'Tone', T.curve)}</>)}
        {box('Output', <>{knob(c, 'bus_air', 'Air', T.curve)}{knob(c, 'bus_width', 'Width', T.curve)}{knob(c, 'trim', 'Trim', T.curve)}</>)}
      </div>
    </>
  );
}

export function VertexDeck(props: { ch: () => Channel; cat: VertexCatalog; set: Set; layer: () => VertexLayer; names: () => string[] }) {
  const by = vertexIndex(props.cat).rows;
  const state = createMemo(() => layerOf(props));
  const v = (id: string) => { const d = by.get(id); return d ? vertexValue(state(), d) : 0; };
  const view = vertexViewOf(() => props.ch().id, () => props.layer(), () => JSON.stringify(state()));
  const routes = createMemo(() => vertexRoutes(props.cat, state()));
  const c: Ctx = { ch: props.ch, cat: props.cat, set: (id, x, l) => props.set(id, x, l), layer: () => props.layer(), v, view, names: () => props.names(), state, routes };
  const [tab, setTab] = createSignal<'osc' | 'mtx' | 'fx'>('osc');
  const [bank, setBank] = createSignal(0);
  const [shown, setShown] = createSignal(0);
  const TABS = [['osc', 'OSC'], ['mtx', 'MATRIX'], ['fx', 'FX']] as const;
  return (
    <div class={['vdeck', { 'syn-dragging': dragMod() != null }]}>
      <div class="vd-top">
        <div class="syn-tabs" role="tablist"><For each={TABS}>{([k, l]) => <button title={t('u.synthTab')} role="tab" aria-selected={tab() === k ? 'true' : 'false'} class={{ on: tab() === k }} onClick={() => setTab(k)}>{l}</button>}</For></div>
        <Show when={tab() === 'osc'}>
          <div class="syn-mini-tabs" title={t('c.vertex.bankTip')}><For each={['A B C', 'D E F']}>{(l, i) => <button class={{ on: bank() === i() }} aria-pressed={bank() === i() ? "true" : "false"} onClick={() => { setBank(i()); setShown(i() * 3); }}>{l}</button>}</For></div>
        </Show>
        <span class="vd-gap" />
        {select(c, 'voicing')}{knob(c, 'voices', 'Voices', T.curve)}{knob(c, 'glide', 'Glide', T.curve)}
      </div>
      <Show when={tab() === 'osc'}>
        <Hero c={c} k={shown()} />
        <div class="vd-main"><For each={bank() ? [3, 4, 5] : [0, 1, 2]}>{k => <Osc c={c} k={k} shown={shown() === k} show={() => setShown(k)} />}</For><Filters c={c} /></div>
        <Mods c={c} />
      </Show>
      <Show when={tab() === 'mtx'}><Matrix c={c} /></Show>
      <Show when={tab() === 'fx'}><Effects c={c} /></Show>
      <div class="vd-macros">
        <For each={props.cat.face.faces[0] ?? []}>{(id, i) => (
          <div class="vd-macro" title={paramTip('vertex', id, tName(by.get(id)?.label ?? ''))}>
            <Source src={SRC.macro1 + i()} label={`M${i() + 1}`} color={T.curve} />{knob(c, id, props.names()[i()] ?? by.get(id)?.label ?? '', T.curve)}
          </div>
        )}</For>
      </div>
    </div>
  );
}
