// Compressor: the sound going by, pink where it is held back; the line is the threshold, the square the ratio.
import type { Fx } from '../../api/types';
import type { FxFrame } from '../../api/telemetry';
import { MONO11, rgba, T, TeleGate, type Viz } from './common';
import { drawWave, drawWaveCurve, drawWaveLine, waveGeom, WaveRing } from './wave';

export const COMP_FLOOR = -60;

export class DynViz implements Viz {
  cursor = 'ns-resize';
  hover = false;
  private gate = new TeleGate();
  private ring = new WaveRing();
  private inDb = -90; private outDb = -90; private gr = 0;
  /** The detector hears a sidechain: the dot is its level, labelled SC. */
  private sc = false;

  update(fx: Fx, a: FxFrame | null): boolean {
    if (!this.gate.fresh(a, this.ring.size)) return false;
    const db = (x: number) => (x > 1e-5 ? 20 * Math.log10(x) : -90);
    this.sc = fx.key != null && a!.meters[1] > 0.5;
    this.inDb = this.sc ? Math.max(-90, a!.meters[0]) : db(a!.inPeak);
    this.outDb = db(a!.outPeak);
    this.gr = a!.grDb;
    this.ring.push(db(a!.inPeak), Math.min(0, this.gr));
    return true;
  }

  draw(g: CanvasRenderingContext2D, W: number, H: number, fx: Fx) {
    const { thr, ratio, gain } = fx.params, G = waveGeom(W, H);
    g.fillStyle = T.viz; g.fillRect(0, 0, W, H);
    if (fx.bypass) g.globalAlpha = 0.45;
    drawWaveCurve(g, G, COMP_FLOOR, thr, d => (d < thr ? d : thr + (d - thr) / Math.max(1, ratio)) + gain, this.inDb);
    drawWave(g, G, this.ring, COMP_FLOOR, rgba(T.curve, 0.85));
    g.globalAlpha = 1;
    drawWaveLine(g, G, thr, COMP_FLOOR, this.hover);
    g.font = MONO11; g.fillStyle = T.vizLabel;
    const f = (d: number) => (d > -90 ? d.toFixed(1) : '-∞');
    g.fillText(`${this.sc ? 'SC' : 'IN'} ${f(this.inDb)} dB`, G.x0 + 4, H - 6);
    g.fillText(`OUT ${f(this.outDb)} dB`, G.x0 + 104, H - 6);
    g.fillText(`GR ${this.gr < -0.05 ? this.gr.toFixed(1) : '0.0'} dB`, G.x0 + 212, H - 6);
  }
}
