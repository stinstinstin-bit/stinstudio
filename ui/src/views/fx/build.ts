// Build: the Horizon panel. The build laid out across its bars, left to right, ending at a
// bright drop line: the rise curve (BUILD) over the wave of what came out, one thin lane per
// active module in its colour (where it enters and how it ramps), the gap as a dark stripe
// before the drop and kept tails as a fading glow past it. The background runs from night to
// sunrise as the build climbs. Hand mode shows the BUILD level instead of a timeline; the Wash
// face (Mode Wash) is one tall gauge with the three things it moves (filter, space, width).
// FxWindow wires the pointer: drag a lane's start handle to move that module's entry, drag up
// or down on a lane to set its amount.
import { FAMILY } from '../../lib/color';
import type { Fx } from '../../api/types';
import type { FxFrame } from '../../api/telemetry';
import { clamp } from '../../lib/format';
import { t as tr } from '../../lib/i18n';
import { FXMETA } from '../../ui/icons';
import { MONO10, MONO11, rgba, SANS11, T, type Viz } from './common';

/** The modules with a lane: their knob and entry parameters and their colour (design.md §6). */
export const BUILD_LANES = [
  { id: 'sweep', name: 'Sweep', color: FAMILY.melodic },
  { id: 'space', name: 'Space', color: FAMILY.vocals },
  { id: 'air', name: 'Air', color: FAMILY.fx },
  { id: 'roll', name: 'Roll', color: FAMILY.drums },
  { id: 'pump', name: 'Pump', color: FAMILY.bass },
  { id: 'crush', name: 'Crush', color: FAMILY.melodic },
  { id: 'width', name: 'Width', color: FAMILY.vocals },
  { id: 'pitch', name: 'Pitch', color: FAMILY.fx },
  { id: 'motion', name: 'Motion', color: FAMILY.drums },
] as const;
export type BuildLane = typeof BUILD_LANES[number];

/** The modules the Wash face moves. */
const WASH = new Set(['sweep', 'space', 'width']);
/** Build's modes (dsp::build::params::MODES). */
export const B_BARS = 0, B_HAND = 1, B_WASH = 2, B_TRIGGER = 3;
const LENGTHS = [1, 2, 4, 8, 16, 32];
const GAPS = [0, 0.25, 0.5, 1];
const BINS = 256;

export const buildMode = (fx: Fx) => clamp(Math.round(fx.params.mode ?? 0), 0, 3);
export const buildBars = (fx: Fx) => LENGTHS[clamp(Math.round(fx.params.length ?? 3), 0, 5)];

/** The build's shape over its progress `x` (0..1), as dsp::build::driver::shape draws it. */
export function buildShape(curve: number, x: number) {
  x = clamp(Number.isFinite(x) ? x : 0, 0, 1);
  switch (curve) {
    case 1: return (Math.pow(8, x) - 1) / 7;
    case 2: return x * x * (3 - 2 * x);
    case 3: { if (x < 0.75) return 0.2 * x / 0.75; const u = (x - 0.75) / 0.25; return 0.2 + 0.8 * u * u * (3 - 2 * u); }
    default: return x;
  }
}
const globalCurve = (fx: Fx) => clamp(Math.round(fx.params.curve ?? 1), 0, 3);
/** A module's own curve: 0 follows the build's, 1.. are Linear, Rise, S, Late. */
const laneCurve = (fx: Fx, id: string) => { const c = Math.round(fx.params[id + '_curve'] ?? 0); return c <= 0 ? globalCurve(fx) : clamp(c - 1, 0, 3); };
export const laneEntry = (fx: Fx, id: string) => clamp((fx.params[id + '_in'] ?? 0) / 100, 0, 0.9);
export const laneAmount = (fx: Fx, id: string) => clamp((fx.params[id] ?? 0) / 100, 0, 1);
/** How far a module has gone at build progress `p` (dsp::build::driver::module_progress × knob). */
export function laneAt(fx: Fx, id: string, p: number) {
  const e = laneEntry(fx, id);
  return laneAmount(fx, id) * buildShape(laneCurve(fx, id), (p - e) / (1 - e));
}
/** The lanes drawn: modules turned up, in chain order (only the Wash face's three in Wash mode). */
export const activeLanes = (fx: Fx) => BUILD_LANES.filter(l => laneAmount(fx, l.id) > 0 && (buildMode(fx) !== B_WASH || WASH.has(l.id)));

export function buildGeom(W: number, H: number, lanes: number) {
  const x0 = 14, x1 = W - 54, y0 = 26, laneH = 12, laneGap = 3;
  const lanesH = lanes ? lanes * (laneH + laneGap) + 4 : 0;
  const y1 = H - 18 - lanesH;
  return { x0, x1, y0, y1, w: x1 - x0, h: Math.max(10, y1 - y0), laneY: y1 + 8, laneH, laneGap };
}

/** What a press at (x, y) lands on: a lane's start handle, or a lane's body. */
export function buildHit(fx: Fx, x: number, y: number, W: number, H: number): { lane: BuildLane; part: 'entry' | 'body' } | null {
  const mode = buildMode(fx); if (mode === B_HAND || mode === B_WASH) return null;
  const lanes = activeLanes(fx), G = buildGeom(W, H, lanes.length);
  for (let i = 0; i < lanes.length; i++) {
    const ly = G.laneY + i * (G.laneH + G.laneGap);
    if (y < ly - 2 || y > ly + G.laneH + 2) continue;
    const ex = G.x0 + laneEntry(fx, lanes[i].id) * G.w;
    return { lane: lanes[i], part: Math.abs(x - ex) <= 7 ? 'entry' : 'body' };
  }
  return null;
}

export class BuildViz implements Viz {
  cursor = 'default';
  hover: { lane: string; part: 'entry' | 'body' } | null = null;
  private seen = -1;
  private m = new Float32Array(25);
  private live = false;
  /** the output's peaks over the build's progress, filled in as the playhead passes */
  private wave = new Float32Array(BINS);
  private lastBin = -1;
  private flashAt = -1e9;
  private lastPhase = 0;
  ingest(a: FxFrame, at: number) {
    const ph = a.meters[2], p = a.meters[1];
    if (this.lastPhase >= 1 && this.lastPhase <= 2 && ph === 3) this.flashAt = at;
    this.lastPhase = ph;
    if (!(ph >= 1 && ph <= 2) || !(p >= 0)) { this.lastBin = -1; return; }
    const b = Math.min(BINS - 1, Math.floor(p * BINS));
    if (this.lastBin > b) this.wave.fill(0);
    let k = this.lastBin < 0 || this.lastBin >= b ? b : this.lastBin + 1;
    for (; k <= b; k++) this.wave[k] = a.outPeak;
    this.lastBin = b;
  }
  update(_fx: Fx, a: FxFrame | null, now: number) {
    const flashing = now - this.flashAt < 400;
    if (a && a.seq !== this.seen) {
      this.seen = a.seq;
      let changed = !this.live;
      for (let i = 0; i < this.m.length; i++) if (this.m[i] !== (a.meters[i] ?? 0)) { this.m[i] = a.meters[i] ?? 0; changed = true; }
      this.live = true;
      return changed || flashing;
    }
    if (!a && this.live) { this.live = false; this.m.fill(0); this.lastBin = -1; return true; }
    return flashing;
  }

  draw(g: CanvasRenderingContext2D, W: number, H: number, fx: Fx, _a?: unknown, extra?: { now: number }) {
    const mode = buildMode(fx);
    if (mode === B_WASH || mode === B_HAND) { this.drawGauge(g, W, H, fx, mode === B_WASH); return; }
    const lanes = activeLanes(fx), G = buildGeom(W, H, lanes.length), m = this.m;
    const bars = buildBars(fx), down = Math.round(fx.params.dir ?? 0) === 1;
    const gapBars = down ? 0 : GAPS[clamp(Math.round(fx.params.gap ?? 2), 0, 3)];
    const keep = Math.round(fx.params.tails ?? 0) === 1;
    const xAt = (p: number) => G.x0 + p * G.w;
    // night to sunrise behind the build (deep indigo, magenta, amber at the drop)
    const sky = g.createLinearGradient(G.x0, 0, G.x1, 0);
    sky.addColorStop(0, T.viz); sky.addColorStop(0.55, rgba(T.curve, 0.1)); sky.addColorStop(1, rgba(T.curve, 0.35));
    g.fillStyle = sky; g.fillRect(G.x0, G.y0, G.w, G.h);
    // bars, labelled from the drop back (−8 … −1)
    g.font = MONO10; g.textAlign = 'center';
    for (let b = 0; b <= bars; b++) {
      const x = Math.round(xAt(b / bars)) + 0.5;
      g.strokeStyle = b % 4 === 0 ? T.vizAxis : T.vizGrid2;
      g.beginPath(); g.moveTo(x, G.y0); g.lineTo(x, G.y1); g.stroke();
      if (b < bars && (bars <= 16 || b % 4 === 0)) { g.fillStyle = T.vizLabel; g.fillText(String(b - bars), xAt((b + 0.5) / bars), G.y0 - 6); }
    }
    // the gap before the drop, the tails past it
    if (gapBars > 0) { const gx = xAt(1 - Math.min(gapBars, bars) / bars); g.fillStyle = T.shade; g.fillRect(gx, G.y0, G.x1 - gx, G.h); }
    if (keep) {
      const tg = g.createLinearGradient(G.x1, 0, W - 6, 0);
      tg.addColorStop(0, rgba(T.curve, 0.35)); tg.addColorStop(1, rgba(T.curve, 0));
      g.fillStyle = tg; g.fillRect(G.x1, G.y0, W - 6 - G.x1, G.h);
    }
    // the wave that came out, under the curve; cool to hot as the build climbs
    g.beginPath(); g.moveTo(G.x0, G.y1);
    for (let k = 0; k < BINS; k++) { const v = Math.min(1, this.wave[k]); g.lineTo(xAt((k + 0.5) / BINS), G.y1 - v * G.h * 0.9); }
    g.lineTo(G.x1, G.y1); g.closePath();
    const wg = g.createLinearGradient(G.x0, 0, G.x1, 0);
    wg.addColorStop(0, rgba(T.curve, 0.08)); wg.addColorStop(1, rgba(T.curve, 0.55));
    g.fillStyle = wg; g.fill();
    // the rise curve
    const curve = globalCurve(fx);
    g.save(); g.strokeStyle = T.curve; g.lineWidth = 2;
    g.beginPath();
    for (let i = 0; i <= 120; i++) { const p = i / 120, v = buildShape(curve, p), y = G.y1 - (down ? 1 - v : v) * G.h; if (i) g.lineTo(xAt(p), y); else g.moveTo(xAt(p), y); }
    g.stroke(); g.restore();
    // the drop line (flashes once as the drop passes)
    const flash = extra ? clamp(1 - (extra.now - this.flashAt) / 400, 0, 1) : 0;
    if (flash > 0) { g.fillStyle = rgba(T.curve, 0.2 * flash); g.fillRect(G.x0, G.y0, G.w, G.h); }
    g.strokeStyle = T.curve; g.lineWidth = 2;
    g.beginPath(); g.moveTo(G.x1 + 0.5, G.y0 - 4); g.lineTo(G.x1 + 0.5, H - 6); g.stroke();
    g.font = SANS11; g.textAlign = 'left'; g.fillStyle = T.curve; g.fillText(tr('c.fx.build.drop'), G.x1 + 6, G.y0 + 10);
    // lanes: one per module turned up, ramping from its entry
    lanes.forEach((l, i) => {
      const ly = G.laneY + i * (G.laneH + G.laneGap), lit = this.hover?.lane === l.id;
      g.fillStyle = rgba(l.color, lit ? 0.16 : 0.08); g.fillRect(G.x0, ly, G.w, G.laneH);
      g.beginPath(); g.moveTo(G.x0, ly + G.laneH);
      for (let k = 0; k <= 64; k++) { const p = k / 64, v = laneAt(fx, l.id, p); g.lineTo(xAt(p), ly + G.laneH - v * G.laneH); }
      g.lineTo(G.x1, ly + G.laneH); g.closePath();
      g.fillStyle = rgba(l.color, lit ? 0.75 : 0.55); g.fill();
      const ex = xAt(laneEntry(fx, l.id));
      g.fillStyle = l.color; g.fillRect(ex - 2, ly - 1, 4, G.laneH + 2);
      g.font = SANS11; g.textAlign = 'left'; g.fillStyle = rgba(l.color, 0.95); g.fillText(tr(('c.fx.build.lane.' + l.id) as Parameters<typeof tr>[0]), G.x1 + 6, ly + G.laneH - 2);
    });
    // the playhead and the count to the drop
    const phase = m[2];
    if (this.live && (phase === 1 || phase === 2)) {
      const x = Math.round(xAt(clamp(m[1], 0, 1))) + 0.5;
      g.strokeStyle = T.ink; g.lineWidth = 1; g.beginPath(); g.moveTo(x, G.y0); g.lineTo(x, G.laneY + lanes.length * (G.laneH + G.laneGap)); g.stroke();
      g.fillStyle = T.ink; g.beginPath(); g.arc(x, G.y1 - (down ? 1 - m[0] : m[0]) * G.h, 3.5, 0, Math.PI * 2); g.fill();
    }
    g.font = MONO11; g.textAlign = 'right'; g.fillStyle = T.vizLabel;
    const left = mode === B_TRIGGER ? m[24] : m[9];
    if (this.live && left > 0) g.fillText(tr('c.fx.build.toDrop', { n: Math.ceil(left) }), G.x1 - 4, 14);
    else if (this.live && m[10] >= 0.5) g.fillText(tr('c.fx.build.noDrop'), G.x1 - 4, 14);
    else if (mode === B_TRIGGER) g.fillText(tr('c.fx.build.trigger'), G.x1 - 4, 14);
    g.textAlign = 'left'; g.fillStyle = FXMETA.build.color; g.fillText('BUILD ' + Math.round((this.live ? m[0] : laneAmount(fx, 'build')) * 100) + '%', G.x0, 14);
    this.cursor = this.hover ? (this.hover.part === 'entry' ? 'ew-resize' : 'ns-resize') : 'default';
  }

  /** Hand and Wash: no timeline, one tall gauge of BUILD, and the modules it moves now. */
  private drawGauge(g: CanvasRenderingContext2D, W: number, H: number, fx: Fx, wash: boolean) {
    const v = this.live ? this.m[0] : laneAmount(fx, 'build');
    const gx = 24, gw = 56, gy = 22, gh = H - 40;
    const bg = g.createLinearGradient(0, gy + gh, 0, gy);
    bg.addColorStop(0, T.viz); bg.addColorStop(0.55, rgba(T.curve, 0.1)); bg.addColorStop(1, rgba(T.curve, 0.35));
    g.fillStyle = T.vizPanel; g.fillRect(gx, gy, gw, gh);
    g.fillStyle = bg; g.fillRect(gx, gy + gh * (1 - v), gw, gh * v);
    g.strokeStyle = T.curve; g.lineWidth = 2; g.beginPath(); g.moveTo(gx - 4, gy + gh * (1 - v)); g.lineTo(gx + gw + 4, gy + gh * (1 - v)); g.stroke();
    g.font = MONO11; g.textAlign = 'center'; g.fillStyle = FXMETA.build.color; g.fillText(Math.round(v * 100) + '%', gx + gw / 2, gy - 6);
    // what each module does at this BUILD
    const lanes = activeLanes(fx).filter(l => !wash || WASH.has(l.id)), x0 = gx + gw + 40, x1 = W - 20, rowH = Math.min(26, (gh - 8) / Math.max(1, lanes.length));
    const now = [this.m[3], this.m[4], this.m[5], this.m[6], this.m[19], this.m[16], this.m[7], this.m[17], this.m[20]];
    lanes.forEach((l, i) => {
      const y = gy + 8 + i * rowH, idx = BUILD_LANES.findIndex(b => b.id === l.id);
      const amt = this.live ? clamp(now[idx] ?? 0, 0, 1) : laneAt(fx, l.id, v);
      g.fillStyle = rgba(l.color, 0.12); g.fillRect(x0, y, x1 - x0, rowH - 8);
      g.fillStyle = rgba(l.color, 0.7); g.fillRect(x0, y, (x1 - x0) * amt, rowH - 8);
      g.font = SANS11; g.textAlign = 'left'; g.fillStyle = T.ink; g.fillText(tr(('c.fx.build.lane.' + l.id) as Parameters<typeof tr>[0]), x0 + 6, y + rowH - 12);
    });
    g.font = SANS11; g.textAlign = 'left'; g.fillStyle = T.vizLabel;
    g.fillText(tr(wash ? 'c.fx.build.washFace' : 'c.fx.build.handFace'), x0, H - 10);
  }
}
