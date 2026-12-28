// The Enhancer's picture: the sound as it came in (dark) inside the sound that goes on (pink), so what the
// knob adds is the pink around it. Drag up or down anywhere = the amount.
import { skin } from '../../lib/color';
import type { Fx } from '../../api/types';
import type { FxFrame } from '../../api/telemetry';
import { clamp } from '../../lib/format';
import { t } from '../../lib/i18n';
import { theme } from '../../ui/theme';
import { MONO11, rgba, SANS10, T, TeleGate, type Viz } from './common';

const HN = 300, FLOOR = -42, FOOT = 24;
const db = (a: number) => (a > 1e-5 ? 20 * Math.log10(a) : -90);
/** Height of a level, 0 at −42 dB, 1 at 0 dB. */
export const enhanceH = (d: number) => clamp((d - FLOOR) / -FLOOR, 0, 1) ** 1.4;

export class EnhanceViz implements Viz {
  cursor = 'ns-resize';
  private gate = new TeleGate();
  private before = new Float32Array(HN).fill(-90);
  private after = new Float32Array(HN).fill(-90);
  private n = 0; private head = 0;
  private lift = [0, 0, 0];
  private match = 0;

  update(_fx: Fx, a: FxFrame | null): boolean {
    if (!this.gate.fresh(a, HN)) return false;
    this.before[this.head] = db(a!.inPeak); this.after[this.head] = db(a!.outPeak);
    this.head = (this.head + 1) % HN; this.n = Math.min(HN, this.n + 1);
    for (let b = 0; b < 3; b++) this.lift[b] += ((a!.meters[b] ?? 0) - this.lift[b]) * 0.25;
    this.match = a!.meters[3] ?? 0;
    return true;
  }

  draw(g: CanvasRenderingContext2D, W: number, H: number, fx: Fx) {
    const mid = (H - FOOT) / 2, half = mid - 8, L = this.n, cw = W / HN;
    g.fillStyle = T.viz; g.fillRect(0, 0, W, H);
    g.fillStyle = T.vizGrid;
    for (const d of [0, -6, -12, -24]) { const v = Math.round(enhanceH(d) * half); g.fillRect(0, mid - v, W, 1); g.fillRect(0, mid + v, W, 1); }
    if (fx.bypass) g.globalAlpha = 0.45;
    const wave = (v: Float32Array, color: string) => {
      const y = (k: number) => enhanceH(v[(this.head - L + k + HN) % HN]) * half, x = (k: number) => (HN - L + k + 0.5) * cw;
      if (L < 2) return;
      g.fillStyle = skin(color); g.beginPath(); g.moveTo(x(0), mid - y(0));
      for (let k = 1; k < L; k++) g.lineTo(x(k), mid - y(k));
      for (let k = L - 1; k >= 0; k--) g.lineTo(x(k), mid + y(k));
      g.closePath(); g.fill();
    };
    wave(this.after, rgba(T.curve, 0.9));
    wave(this.before, theme.light ? T.ink : T.vizAxis);
    g.globalAlpha = 1;
    g.font = SANS10; g.fillStyle = T.vizLabel; g.textAlign = 'left';
    const legend = (x: number, color: string, text: string) => { g.fillStyle = skin(color); g.fillRect(x, H - 15, 9, 9); g.fillStyle = T.vizLabel; g.fillText(text, x + 14, H - 7); return x + 26 + g.measureText(text).width; };
    legend(legend(10, theme.light ? T.ink : T.vizAxis, t('c.fx.enh.before')), T.curve, t('c.fx.enh.after'));
    g.textAlign = 'right'; g.font = MONO11;
    const s = (v: number) => (v >= 0 ? '+' : '') + v.toFixed(0);
    const tail = this.match < -0.2 ? `   ${t('c.fx.enh.turned', { db: this.match.toFixed(1) })}` : '';
    g.fillText(`${t('c.fx.enh.low')} ${s(this.lift[0])}  ${t('c.fx.enh.mid')} ${s(this.lift[1])}  ${t('c.fx.enh.high')} ${s(this.lift[2])} dB${tail}`, W - 10, H - 7);
    g.textAlign = 'left';
  }
}
