// The picture the Compressor and the Gate share with the Limiter: the sound going by as one mirrored wave, dark
// where it goes on and pink where it was taken off, with the threshold as a line across it that can be dragged.
// Left of it a small square shows what each level becomes.
import { skin } from '../../lib/color';
import { clamp } from '../../lib/format';
import { theme } from '../../ui/theme';
import { MONO11, rgba, T } from './common';

export const FOOT = 22;
const POW = 1.25;
export interface WaveGeom { box: number; x0: number; w: number; mid: number; half: number }
export const waveGeom = (W: number, H: number): WaveGeom => {
  const box = Math.round(Math.min(H - FOOT, W * 0.3)), x0 = box + 10;
  return { box, x0, w: W - x0, mid: (H - FOOT) / 2, half: (H - FOOT) / 2 - 6 };
};
/** Half height of a level in px; `floor` is the level of the middle line. */
export const waveY = (db: number, floor: number, G: WaveGeom) => clamp((db - floor) / -floor, 0, 1) ** POW * G.half;
const waveDb = (y: number, floor: number, G: WaveGeom) => floor - clamp(y / G.half, 0, 1) ** (1 / POW) * floor;
/** The level after the line at `db` was grabbed at `y0` and dragged to `y1`; below the middle the lower line is held. */
export const waveDrag = (db: number, y0: number, y1: number, floor: number, G: WaveGeom, fine = 1) =>
  waveDb(waveY(db, floor, G) + (y0 > G.mid ? y1 - y0 : y0 - y1) * fine, floor, G);
export const onWaveLine = (y: number, db: number, floor: number, G: WaveGeom) => Math.abs(Math.abs(y - G.mid) - waveY(db, floor, G)) < 7;

/** The last `size` levels of the sound (dB) and of what the effect takes off (dB, 0 or less). */
export class WaveRing {
  readonly level: Float32Array; readonly gain: Float32Array;
  n = 0; private head = 0;
  constructor(readonly size = 420) { this.level = new Float32Array(size).fill(-120); this.gain = new Float32Array(size); }
  push(level: number, gain: number) {
    this.level[this.head] = level; this.gain[this.head] = gain;
    this.head = (this.head + 1) % this.size; this.n = Math.min(this.size, this.n + 1);
  }
  at(k: number) { return (this.head - this.n + k + this.size) % this.size; }
}

/** Grid, wave: `lost` colors the part taken off. */
export function drawWave(g: CanvasRenderingContext2D, G: WaveGeom, r: WaveRing, floor: number, lost: string) {
  g.lineWidth = 1; g.font = MONO11; g.textAlign = 'left'; g.fillStyle = T.vizGrid;
  for (const d of [0, -12, -24, -48]) { const v = Math.round(waveY(d, floor, G)); g.fillRect(G.x0, G.mid - v, G.w, 1); g.fillRect(G.x0, G.mid + v, G.w, 1); }
  if (r.n < 2) return;
  const cw = G.w / r.size, part = (color: string, from: (i: number) => number, to: (i: number) => number) => {
    g.fillStyle = skin(color); g.beginPath();
    for (let k = 0; k < r.n; k++) {
      const i = r.at(k), a = from(i), b = to(i), x = G.x0 + (r.size - r.n + k) * cw;
      if (b - a < 0.2) continue;
      g.rect(x, G.mid - b, cw + 0.3, b - a); g.rect(x, G.mid + a, cw + 0.3, b - a);
    }
    g.fill();
  };
  const now = (i: number) => waveY(r.level[i], floor, G), kept = (i: number) => waveY(r.level[i] + r.gain[i], floor, G);
  part(lost, kept, now);
  part(theme.light ? T.ink : T.vizAxis, () => 0, i => Math.min(now(i), kept(i)));
}

/** The threshold: a line above and below the middle, with its level on a tag. */
export function drawWaveLine(g: CanvasRenderingContext2D, G: WaveGeom, db: number, floor: number, hover: boolean) {
  const v = waveY(db, floor, G), th = hover ? 2.5 : 1.5, lab = `${db.toFixed(1)} dB`;
  g.fillStyle = T.curve;
  for (const s of [-1, 1]) g.fillRect(G.x0, G.mid + s * v - th / 2, G.w, th);
  g.font = MONO11; g.textAlign = 'right';
  const w = g.measureText(lab).width + 14, y = Math.max(10, G.mid - v), x = G.x0 + G.w - 8;
  g.beginPath(); g.roundRect(x - w, y - 9, w, 18, 4); g.fill();
  g.fillStyle = T.onFill; g.fillText(lab, x - 7, y + 4); g.textAlign = 'left';
}

/** What each level becomes, and where the sound is on it now. */
export function drawWaveCurve(g: CanvasRenderingContext2D, G: WaveGeom, floor: number, thr: number, curve: (db: number) => number, now: number) {
  const S = G.box, u = (d: number) => clamp((d - floor) / -floor, 0, 1) * S, y = (d: number) => S - u(Number.isFinite(d) ? d : floor);
  g.lineWidth = 1; g.fillStyle = T.vizGrid;
  for (let d = -48; d < 0; d += 12) { const q = Math.round(u(d)); g.fillRect(q, 0, 1, S); g.fillRect(0, S - q, S, 1); }
  g.fillStyle = T.vizAxis; g.fillRect(S, 0, 1, S);
  g.strokeStyle = T.vizGrid2; g.beginPath(); g.moveTo(0, S); g.lineTo(S, 0); g.stroke();
  g.fillStyle = rgba(T.curve, 0.1); g.fillRect(u(thr), 0, S - u(thr), S);
  g.beginPath();
  for (let i = 0; i <= 144; i++) { const d = floor - i / 144 * floor; i ? g.lineTo(u(d), y(curve(d))) : g.moveTo(u(d), y(curve(d))); }
  g.strokeStyle = T.curve; g.lineWidth = 2.5; g.stroke();
  if (now > floor) { g.beginPath(); g.arc(u(now), y(curve(now)), 5.5, 0, Math.PI * 2); g.fillStyle = theme.light ? T.ink : T.fgHi; g.fill(); }
}
