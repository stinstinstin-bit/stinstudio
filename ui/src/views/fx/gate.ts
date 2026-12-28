// Gate: the sound going by, dark where it gets through and pink where it is shut out. The line is the level it
// opens at, the dashed one where it closes again. Meters (crates/engine/src/dsp/gate.rs): [0] detector peak dBFS,
// [1] gain dB, [2] state (0 closed, 1 open, 2 hold, 3 closing), [3] 1 = sidechain.
import type { Fx } from '../../api/types';
import type { FxFrame } from '../../api/telemetry';
import { t as tr } from '../../lib/i18n';
import { MONO11, rgba, T, TeleGate, type Viz } from './common';
import { gateCurve } from './gateCurve';
import { drawWave, drawWaveCurve, drawWaveLine, waveGeom, WaveRing, waveY } from './wave';

const LO = -72;
export const GATE_FLOOR = LO;

export class GateViz implements Viz {
  cursor = 'ns-resize';
  hover = false;
  private gate = new TeleGate();
  private ring = new WaveRing();
  private det = LO; private gain = 0; private state = 0; private sc = false;

  update(fx: Fx, a: FxFrame | null): boolean {
    if (!this.gate.fresh(a, this.ring.size)) return false;
    const m = a!.meters;
    this.det = Math.max(LO, m[0] ?? LO);
    this.gain = Math.min(0, m[1] ?? 0);
    this.state = Math.round(m[2] ?? 0);
    this.sc = fx.key != null && (m[3] ?? 0) > 0.5;
    this.ring.push(a!.inPeak > 1e-5 ? 20 * Math.log10(a!.inPeak) : -120, this.gain);
    return true;
  }

  draw(g: CanvasRenderingContext2D, W: number, H: number, fx: Fx) {
    const p = fx.params, thr = p.thr ?? -40, G = waveGeom(W, H);
    g.fillStyle = T.viz; g.fillRect(0, 0, W, H);
    if (fx.bypass) g.globalAlpha = 0.45;
    drawWaveCurve(g, G, GATE_FLOOR, thr, d => gateCurve(p, d), this.det);
    drawWave(g, G, this.ring, GATE_FLOOR, rgba(T.curve, 0.45));
    g.globalAlpha = 1;
    // it closes a little lower than it opens
    const close = waveY(thr - (p.hyst ?? 4), GATE_FLOOR, G);
    g.strokeStyle = rgba(T.curve, 0.8); g.lineWidth = 1; g.setLineDash([4, 4]); g.beginPath();
    for (const s of [-1, 1]) { g.moveTo(G.x0, G.mid + s * close); g.lineTo(W, G.mid + s * close); }
    g.stroke(); g.setLineDash([]);
    drawWaveLine(g, G, thr, GATE_FLOOR, this.hover);
    // lamp: filled while the sound gets through
    const lab = this.state === 1 ? 'c.fx.gate.open' : this.state === 2 || this.state === 3 ? 'c.fx.gate.hold' : 'c.fx.gate.closed';
    g.beginPath(); g.arc(G.x0 + 9, H - 10, 4.5, 0, Math.PI * 2);
    g.fillStyle = fx.bypass || lab === 'c.fx.gate.closed' ? T.vizAxis : lab === 'c.fx.gate.hold' ? rgba(T.curve, 0.5) : T.curve; g.fill();
    g.font = MONO11; g.fillStyle = T.vizLabel;
    g.fillText(tr(lab), G.x0 + 20, H - 6);
    g.fillText((this.sc ? 'SC ' : 'IN ') + (this.det > LO ? this.det.toFixed(1) : '-∞') + ' dB', G.x0 + 104, H - 6);
    g.fillText('GR ' + (this.gain < -0.05 ? (this.gain <= -119 ? '−∞' : this.gain.toFixed(1)) : '0.0') + ' dB', G.x0 + 204, H - 6);
    if ((p.listen ?? 0) >= 0.5) { g.fillStyle = T.curve; g.fillText(tr('c.fx.gate.listen'), G.x0 + 6, 16); }
  }
}
