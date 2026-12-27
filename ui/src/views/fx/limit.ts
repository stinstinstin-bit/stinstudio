// The Limiter's picture: the sound going by as one mirrored wave, the ceiling across it, and what the limiter
// takes off drawn where it takes it. The ceiling is dragged; anywhere else a drag up or down is the gain.
import type { Fx } from '../../api/types';
import type { FxFrame } from '../../api/telemetry';
import { clamp } from '../../lib/format';
import { theme } from '../../ui/theme';
import { MONO11, rgba, T, TeleGate, type Viz } from './common';

/** Room under the wave for the numbers. */
const FOOT = 22;
const HN = 420, TOP_DB = 6, FLOOR_DB = -36;
/** Half height of level `db` (0 at −36 dB, 1 at +6 dB), in amplitude steps that keep the loud part large. */
export const limitH = (db: number) => clamp((db - FLOOR_DB) / (TOP_DB - FLOOR_DB), 0, 1) ** 1.25;
/** The level whose line is `h` (0..1) from the middle: the inverse of `limitH`. */
export const limitDb = (h: number) => FLOOR_DB + clamp(h, 0, 1) ** (1 / 1.25) * (TOP_DB - FLOOR_DB);
const db = (a: number) => (a > 1e-5 ? 20 * Math.log10(a) : -90);

/** Is `y` on the ceiling line (either half) of a display `H` px high? */
export const onCeiling = (y: number, H: number, ceil: number) => Math.abs(Math.abs(y - (H - FOOT) / 2) - limitH(ceil) * ((H - FOOT) / 2 - 6)) < 7;
/** The ceiling a drag to `y` sets, kept to its range and a tenth of a dB. */
export const ceilingAt = (y: number, H: number) => Math.round(clamp(limitDb(Math.abs(y - (H - FOOT) / 2) / ((H - FOOT) / 2 - 6)), -12, 0) * 10) / 10;

export class LimitViz implements Viz {
  cursor = 'ns-resize';
  hover = false;
  private gate = new TeleGate();
  private inp = new Float32Array(HN).fill(-90);
  private gr = new Float32Array(HN);
  private n = 0; private head = 0;
  private now = { in: -90, out: -90, gr: 0, most: 0 };

  update(fx: Fx, a: FxFrame | null): boolean {
    if (!this.gate.fresh(a, HN)) return false;
    const i = db(a!.inPeak) + (fx.params.gain ?? 0);
    this.inp[this.head] = i; this.gr[this.head] = a!.grDb;
    this.head = (this.head + 1) % HN; this.n = Math.min(HN, this.n + 1);
    let most = 0;
    for (let k = 0; k < this.n; k++) most = Math.min(most, this.gr[k]);
    this.now = { in: i, out: db(a!.outPeak), gr: a!.grDb, most };
    return true;
  }

  draw(g: CanvasRenderingContext2D, W: number, H: number, fx: Fx) {
    const ceil = fx.params.ceil ?? -1, mid = (H - FOOT) / 2, half = mid - 6, C = limitH(ceil) * half, y = (d: number) => limitH(d) * half;
    g.fillStyle = T.viz; g.fillRect(0, 0, W, H);
    g.lineWidth = 1; g.font = MONO11; g.textAlign = 'left';
    for (const d of [0, -6, -12, -24]) {
      const v = Math.round(y(d));
      g.fillStyle = T.vizGrid; g.fillRect(0, mid - v, W, 1); g.fillRect(0, mid + v, W, 1);
      g.fillStyle = T.vizLabel; g.fillText(String(d), 6, mid - v + 12);
    }
    if (fx.bypass) g.globalAlpha = 0.45;
    const L = this.n, x0 = 34, cw = (W - x0) / HN, at = (k: number) => (this.head - L + k + HN) % HN, X = (k: number) => x0 + (HN - L + k) * cw;
    // what comes in: the part over the ceiling is what gets squashed, in pink; under it the sound that goes on
    g.fillStyle = rgba(T.curve, 0.85); g.beginPath();
    for (let k = 0; k < L; k++) { const v = y(this.inp[at(k)]); if (v > C) { g.rect(X(k), mid - v, cw + 0.3, v - C); g.rect(X(k), mid + C, cw + 0.3, v - C); } }
    g.fill();
    g.fillStyle = theme.light ? T.ink : T.vizAxis; g.beginPath();
    for (let k = 0; k < L; k++) { const v = Math.min(C, y(this.inp[at(k)])); if (v > 0.2) g.rect(X(k), mid - v, cw + 0.3, v * 2); }
    g.fill();
    g.globalAlpha = 1;
    for (const s of [-1, 1]) { g.fillStyle = T.curve; g.fillRect(0, mid + s * C - (this.hover ? 1.25 : 0.75), W, this.hover ? 2.5 : 1.5); }
    const lab = `${ceil.toFixed(1)} dB`; g.textAlign = 'right';
    const w = g.measureText(lab).width + 14;
    g.fillStyle = T.curve; g.beginPath(); g.roundRect(W - w - 8, mid - C - 9, w, 18, 4); g.fill();
    g.fillStyle = T.onFill; g.fillText(lab, W - 15, mid - C + 4);
    g.fillStyle = T.vizLabel; g.textAlign = 'left';
    const f = (d: number) => (d > -60 ? d.toFixed(1) : '-∞');
    g.fillText(`IN ${f(this.now.in)}   OUT ${f(this.now.out)}   GR ${this.now.gr < -0.05 ? this.now.gr.toFixed(1) : '0.0'}   MAX ${this.now.most < -0.05 ? this.now.most.toFixed(1) : '0.0'} dB`, x0 + 4, H - 6);
  }
}
