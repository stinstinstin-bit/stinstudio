// Pump: one cycle of the ducking curve (Kickstart-style). The gain the effect applies (curve ×
// Mix) over one Length, the dot riding it while playing, the current reduction in dB, and what
// went in and came out over the cycle (peaks per slice, filled in as the playhead passes). The
// shaded part is the curve's slope: drag it left/right to fit the duck to the kick (FxWindow
// wires the pointer handlers).
import type { Fx, PumpCurve } from '../../api/types';
import type { FxFrame } from '../../api/telemetry';
import { clamp } from '../../lib/format';
import { t as tr } from '../../lib/i18n';
import { kneeAt, pumpGain } from '../../lib/pump';
import { S } from '../../state/store';
import { FXMETA } from '../../ui/icons';
import { MONO11, rgba, SANS11, T, type Viz } from './common';

const BINS = 192;
/** How long the trigger lamp glows, ms. */
const FLASH_MS = 160;

export function pumpCurve(fx: Fx): PumpCurve | null {
  const cs = S.catalog?.pump; if (!cs?.length) return null;
  return cs[clamp(Math.round(fx.params.curve ?? 0), 0, cs.length - 1)];
}
export const pumpSlope = (fx: Fx) => clamp((fx.params.slope ?? 0) / 100, -1, 1);
export const pumpMix = (fx: Fx) => clamp((fx.params.mix ?? 80) / 100, 0, 1);

export function pumpGeom(W: number, H: number) {
  const x0 = 12, x1 = W - 12, y0 = 30, y1 = H - 12;
  return { x0, x1, y0, y1, w: x1 - x0, h: y1 - y0 };
}

export class PumpViz implements Viz {
  cursor = 'ew-resize';
  hover = false;
  private phase = -1;
  private gain = 1;
  private gainHi = 1;
  /** source level dBFS (Audio), the trigger count and when it last moved (flash) */
  private level = -120;
  private trigs = 0;
  private flashAt = -1e9;
  private seen = -1;
  /** peaks per slice of the cycle: input and output */
  private pin = new Float32Array(BINS);
  private pout = new Float32Array(BINS);
  private pkey = new Float32Array(BINS);
  private lastBin = -1;
  ingest(a: FxFrame) {
    const ph = a.meters[0];
    if (!(ph >= 0)) { this.lastBin = -1; return; }
    const b = Math.min(BINS - 1, Math.floor(ph * BINS));
    // fill every slice the playhead crossed since the last frame (wrapping at the cycle end)
    let k = this.lastBin < 0 || this.lastBin === b ? b : (this.lastBin + 1) % BINS;
    for (let n = 0; n < BINS; n++) {
      this.pin[k] = a.inPeak; this.pout[k] = a.outPeak; this.pkey[k] = a.meters[3] > -119 ? Math.pow(10, a.meters[3] / 20) : 0;
      if (k === b) break;
      k = (k + 1) % BINS;
    }
    this.lastBin = b;
  }
  update(_fx: Fx, a: FxFrame | null, now: number) {
    const flashing = now - this.flashAt < FLASH_MS + 40;
    if (a && a.seq !== this.seen) {
      this.seen = a.seq;
      const m = a.meters;
      if (m[4] !== this.trigs) { if (m[4] > this.trigs) this.flashAt = now; this.trigs = m[4]; }
      if (m[0] !== this.phase || m[1] !== this.gain || m[2] !== this.gainHi || m[3] !== this.level) {
        this.phase = m[0]; this.gain = m[1]; this.gainHi = m[2]; this.level = m[3];
        return true;
      }
      return flashing;
    }
    if (!a && this.phase !== -1) { this.phase = -1; this.gain = 1; this.gainHi = 1; this.level = -120; return true; }
    return flashing;
  }

  draw(g: CanvasRenderingContext2D, W: number, H: number, fx: Fx, _a?: unknown, extra?: { now: number }) {
    const G = pumpGeom(W, H), col = FXMETA.pump.color, c = pumpCurve(fx);
    const trig = Math.round(fx.params.trig ?? 0), split = (fx.params.split ?? 0) >= 0.5;
    const lo = split ? clamp((fx.params.lo ?? 100) / 100, 0, 1) : 1, hi = split ? clamp((fx.params.hi ?? 0) / 100, 0, 1) : 1;
    g.fillStyle = T.viz; g.fillRect(0, 0, W, H);
    if (!c) return;
    const slope = pumpSlope(fx), mix = pumpMix(fx), X = (p: number) => G.x0 + p * G.w, Y = (v: number) => G.y1 - v * G.h;
    // the slope: the part Slope moves (drag it)
    const kx = X(kneeAt(c.knee, slope));
    g.fillStyle = rgba(col, this.hover ? 0.1 : 0.05); g.fillRect(G.x0, G.y0, kx - G.x0, G.h);
    g.strokeStyle = rgba(col, this.hover ? 0.6 : 0.25); g.setLineDash([3, 3]);
    g.beginPath(); g.moveTo(Math.round(kx) + 0.5, G.y0); g.lineTo(Math.round(kx) + 0.5, G.y1); g.stroke(); g.setLineDash([]);
    // what went in (grey), came out (orange) and the source (the kick, yellow) over the cycle, as
    // mirrored envelopes, filled in as the playhead passes
    const mid = (G.y0 + G.y1) / 2, amp = G.h / 2 - 2;
    const env = (v: Float32Array, fill: string | null, stroke: string | null) => {
      g.beginPath();
      for (let k = 0; k < BINS; k++) { const x = G.x0 + (k + 0.5) / BINS * G.w, y = mid - Math.min(1, v[k]) * amp; k ? g.lineTo(x, y) : g.moveTo(x, y); }
      for (let k = BINS - 1; k >= 0; k--) g.lineTo(G.x0 + (k + 0.5) / BINS * G.w, mid + Math.min(1, v[k]) * amp);
      g.closePath();
      if (fill) { g.fillStyle = fill; g.fill(); }
      if (stroke) { g.strokeStyle = stroke; g.lineWidth = 1; g.stroke(); }
    };
    env(this.pin, rgba(T.vizLabel, 0.14), null);
    env(this.pout, rgba(col, 0.3), null);
    if (this.pkey.some(x => x > 0.003)) env(this.pkey, null, rgba(T.pre, 0.7));
    // the gain curve (with Split: the low band's, and the high band's thin and dashed)
    const n = Math.max(64, Math.round(G.w));
    const curve = (amt: number) => { g.beginPath(); for (let i = 0; i <= n; i++) { const p = i / n, y = Y(pumpGain(c, p, slope, mix * amt)); i ? g.lineTo(X(p), y) : g.moveTo(X(p), y); } };
    if (split && hi > 0) {
      curve(hi); g.strokeStyle = rgba(fx.bypass ? T.vizLabel : col, 0.55); g.setLineDash([5, 4]); g.lineWidth = 1.5; g.stroke(); g.setLineDash([]);
      g.font = MONO11; g.fillStyle = rgba(col, 0.7); g.textAlign = 'right';
      g.fillText(tr('c.fx.pump.highBand') + ' ' + Math.round(hi * 100) + '%', G.x1 - 16, G.y1 - 6); g.textAlign = 'left';
    }
    curve(lo); g.strokeStyle = fx.bypass ? T.vizLabel : col; g.lineWidth = 2.5; g.stroke(); g.lineWidth = 1;
    // Audio: the source's level against the threshold, a flash on each trigger
    if (trig === 1) {
      const thr = fx.params.thr ?? -24, mx = G.x1 - 6, dbY = (db: number) => G.y1 - clamp((db + 60) / 60, 0, 1) * G.h;
      g.fillStyle = T.vizPanel; g.fillRect(mx - 3, G.y0, 6, G.h);
      const lv = dbY(this.level); g.fillStyle = this.level >= thr ? col : T.vizLabel; g.fillRect(mx - 3, lv, 6, G.y1 - lv);
      g.strokeStyle = T.ink; g.beginPath(); g.moveTo(mx - 6, Math.round(dbY(thr)) + 0.5); g.lineTo(mx + 6, Math.round(dbY(thr)) + 0.5); g.stroke();
    }
    if (trig > 0 && extra && extra.now - this.flashAt < FLASH_MS) {
      g.fillStyle = rgba(col, 1 - (extra.now - this.flashAt) / FLASH_MS); g.beginPath(); g.arc(G.x0 + 6, G.y0 + 6, 4, 0, Math.PI * 2); g.fill();
    }
    // header: curve name, current reduction
    g.font = SANS11; g.fillStyle = T.vizLabel; g.textAlign = 'left';
    g.fillText(c.name, G.x0, 19);
    g.textAlign = 'right';
    if (this.phase >= 0) {
      const db = 20 * Math.log10(Math.max(1e-4, this.gain));
      g.font = MONO11; g.fillStyle = col; g.fillText((db < -0.05 ? db.toFixed(1) : '0.0') + ' dB', G.x1, 19);
      const px = X(clamp(this.phase, 0, 1)), py = Y(pumpGain(c, this.phase, slope, mix * lo));
      g.fillStyle = T.playhead; g.beginPath(); g.arc(px, py, 4.5, 0, Math.PI * 2); g.fill();
    } else {
      // idle: why nothing moves
      const why = trig === 0 ? 'c.fx.pump.stopped' : trig === 2 && fx.key == null ? 'c.fx.pump.noSource' : 'c.fx.pump.waiting';
      g.fillStyle = T.vizLabel; g.fillText(tr(why), G.x1, 19);
    }
    g.textAlign = 'left';
  }
}
