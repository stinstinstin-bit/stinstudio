// Vocoder live spectral display (crates/engine/src/dsp/vocoder.rs `meters`):
// [0..24) spectral band envelope bars (0..1),
// [24] modulator level, [25] carrier level, [26] unvoiced (V/UV) activity,
// [27] engine (0 = Filterbank, 1 = LPC), [28] output level, [29] freeze,
// [30] dynamics activity, [31] sidechain active.
//
// Interactive: drag inside the spectrum to shift Formant (horizontal, -12..+12 st) and Spectral
// Tilt (vertical, -100..+100 %); double-click resets both to 0.
import type { Fx } from '../../api/types';
import type { FxFrame } from '../../api/telemetry';
import { clamp } from '../../lib/format';
import { t as tr } from '../../lib/i18n';
import { NOTE_NAMES } from '../../lib/pitch';
import { S } from '../../state/store';
import { autoDisplay } from '../../state/automation';
import { audioStatus } from '../../state/audioWatch';
import { MONO9, rgba, T, type Viz } from './common';


const BANDS_OPT = [8, 16, 24, 32];
const SCALES = ['ERB', 'Log', 'Retro'];
const SLOPES = ['12 dB', '18 dB', '24 dB'];
const WAVES = ['Saw', 'Pulse', 'Glottal', 'Chord', 'Noise'];
const F_TICKS = [
  { f: 100, lab: '100' },
  { f: 250, lab: '250' },
  { f: 500, lab: '500' },
  { f: 1000, lab: '1k' },
  { f: 2000, lab: '2k' },
  { f: 4000, lab: '4k' },
  { f: 8000, lab: '8k' },
  { f: 12000, lab: '12k' },
];
const DISPLAY_BANDS = 24;

const hzToErbs = (f: number) => 21.4 * Math.log10(0.00437 * Math.max(1, f) + 1);
const F_MIN = 60;
const F_MAX = 14000;
const erbsToHz = (e: number) => (10 ** (e / 21.4) - 1) / 0.00437;

export interface VocoderGeom {
  x: number;
  y: number;
  w: number;
  h: number;
}

export function vocoderGeom(W: number, H: number): VocoderGeom {
  return { x: 10, y: 24, w: Math.max(40, W - 20), h: Math.max(40, H - 40) };
}

/** Frequencies of the actual meter bins, matching the LPC analysis or prewarped bank. */
export function vocoderFrequencies(engine: number, bands: number, scale: number, rate: number): number[] {
  const sr = Math.max(8000, rate);
  const nyq = sr * 0.45;
  const hi = Math.min(F_MAX, nyq);
  const edge = (t: number) => scale === 0 || engine === 1
    ? erbsToHz(hzToErbs(F_MIN) + (hzToErbs(hi) - hzToErbs(F_MIN)) * t)
    : F_MIN * (hi / F_MIN) ** t;
  if (engine === 1) return Array.from({ length: DISPLAY_BANDS }, (_, i) => edge((i + 0.5) / DISPLAY_BANDS));
  const centers = Array.from({ length: bands }, (_, k) => {
    const low = clamp(edge(k / bands), 20, nyq * 0.98);
    const top = clamp(edge((k + 1) / bands), low + 1, nyq);
    return Math.atan(Math.sqrt(Math.tan(Math.PI * low / sr) * Math.tan(Math.PI * top / sr))) * sr / Math.PI;
  });
  return Array.from({ length: DISPLAY_BANDS }, (_, i) => {
    const pos = i * (bands - 1) / (DISPLAY_BANDS - 1), low = Math.floor(pos);
    return centers[low] + ((centers[low + 1] ?? centers[low]) - centers[low]) * (pos - low);
  });
}

export function onVocoderPlot(x: number, y: number, W: number, H: number): boolean {
  const g = vocoderGeom(W, H);
  return x >= g.x && x <= g.x + g.w && y >= g.y && y <= g.y + g.h;
}

export function vocoderPointToParams(x: number, y: number, W: number, H: number): { formant: number; tilt: number } {
  const g = vocoderGeom(W, H);
  const nx = clamp((x - g.x) / g.w, 0, 1);
  const ny = clamp((y - g.y) / g.h, 0, 1);
  return {
    formant: Math.round(((nx * 2 - 1) * 12) * 10) / 10,
    tilt: Math.round((1 - ny * 2) * 100),
  };
}

export class VocoderViz implements Viz {
  cursor = 'default';
  hover = false;
  drag = false;
  dragParams: { formant: number; tilt: number } | null = null;
  private seq = -1;
  private lastFrame = -Infinity;
  private freqKey = "";
  private frequencies: number[] = [];
  private bars = new Float32Array(DISPLAY_BANDS);
  private peaks = new Float32Array(DISPLAY_BANDS);
  private modLvl = 0;
  private carLvl = 0;
  private vuv = 0;

  update(fx: Fx, a: FxFrame | null, now = performance.now()) {
    const traces = clamp((fx.params.traces ?? 0) / 100, 0, 1);
    const frozen = (fx.params.freeze ?? 0) >= 0.5;
    let moved = false;

    if (a && a.seq !== this.seq) {
      this.seq = a.seq;
      this.lastFrame = now;
      const m = a.meters;
      for (let i = 0; i < DISPLAY_BANDS; i++) {
        const target = clamp(m[i] ?? 0, 0, 1);
        const cur = this.bars[i];
        this.bars[i] = target > cur ? cur + (target - cur) * 0.65 : cur + (target - cur) * (frozen ? 0.08 : 0.25);
        if (this.bars[i] > this.peaks[i]) this.peaks[i] = this.bars[i];
        else this.peaks[i] = Math.max(this.bars[i], this.peaks[i] - (0.012 - traces * 0.008));
      }
      this.modLvl += (clamp(m[24] ?? 0, 0, 1) - this.modLvl) * 0.45;
      this.carLvl += (clamp(m[25] ?? 0, 0, 1) - this.carLvl) * 0.45;
      this.vuv += (clamp(m[26] ?? 0, 0, 1) - this.vuv) * 0.5;
      return true;
    }

    if (a && now - this.lastFrame <= 120) return false;

    // Gentle decay when telemetry stops or becomes stale.
    for (let i = 0; i < DISPLAY_BANDS; i++) {
      if (this.bars[i] > 0.002 || this.peaks[i] > 0.002) {
        this.bars[i] *= 0.88;
        this.peaks[i] *= 0.92;
        if (this.bars[i] < 0.002) this.bars[i] = 0;
        if (this.peaks[i] < 0.002) this.peaks[i] = 0;
        moved = true;
      }
    }
    if (this.modLvl > 0.002 || this.carLvl > 0.002 || this.vuv > 0.002) {
      this.modLvl *= 0.85;
      this.carLvl *= 0.85;
      this.vuv *= 0.82;
      if (this.modLvl < 0.002) this.modLvl = 0;
      if (this.carLvl < 0.002) this.carLvl = 0;
      if (this.vuv < 0.002) this.vuv = 0;
      moved = true;
    }
    return moved;
  }

  draw(g: CanvasRenderingContext2D, W: number, H: number, fx: Fx) {
    const p = fx.params;
    const engine = Math.round(p.engine ?? 0);
    const source = Math.round(p.source ?? 0);
    const wave = Math.round(p.wave ?? 0);
    const note = Math.round(p.note ?? 0);
    const oct = Math.round(p.oct ?? 0);
    const bandIdx = clamp(Math.round(p.bands ?? 2), 0, 3);
    const nBands = BANDS_OPT[bandIdx];
    const scale = clamp(Math.round(p.scale ?? 0), 0, 2);
    const slope = clamp(Math.round(p.slope ?? 0), 0, 2);
    const value = (param: 'formant' | 'tilt') => this.dragParams?.[param] ??
      autoDisplay({ kind: 'fx', fxId: fx.id, param }) ?? p[param] ?? 0;
    const formant = clamp(value('formant'), -12, 12);
    const tilt = clamp(value('tilt'), -100, 100);
    const width = clamp((p.width ?? 50) / 100, 0, 1);
    const traces = clamp((p.traces ?? 0) / 100, 0, 1);
    const frozen = (p.freeze ?? 0) >= 0.5;
    const depth = clamp(p.depth ?? 100, 0, 200);
    const col = fx.bypass ? T.vizLabel : frozen ? T.ink : T.curve;

    const geo = vocoderGeom(W, H);
    const padX = 6, plotW = geo.w - padX * 2, gap = 3;
    const bw = Math.max(2, (plotW - gap * (DISPLAY_BANDS - 1)) / DISPLAY_BANDS);
    const left = geo.x + padX + bw * 0.5;
    const rate = audioStatus()?.actualRate || 48000;
    const key = `${engine}:${nBands}:${scale}:${rate}`;
    if (key !== this.freqKey) {
      this.freqKey = key;
      this.frequencies = vocoderFrequencies(engine, nBands, scale, rate);
    }
    const tickX = (hz: number) => {
      const up = this.frequencies.findIndex(f => f >= hz);
      if (up <= 0) return hz === this.frequencies[0] ? left : null;
      const lo = this.frequencies[up - 1];
      return left + (up - 1 + (hz - lo) / (this.frequencies[up] - lo)) * (bw + gap);
    };
    g.fillStyle = T.viz;
    g.fillRect(0, 0, W, H);

    // Header status strip
    g.font = MONO9;
    g.textBaseline = 'middle';
    const topY = 12;
    const engTag = engine === 1
      ? `LPC-${nBands === 8 ? 12 : nBands === 16 ? 18 : nBands}`
      : `${nBands}B · ${SCALES[scale]} · ${SLOPES[slope]}`;
    g.fillStyle = col;
    g.textAlign = 'left';
    g.fillText(engTag, geo.x, topY);

    // Carrier status pill
    const keyIdx = note === 0 ? (S.project.key ?? 0) : note - 1;
    const noteLabel = `${NOTE_NAMES[keyIdx] ?? 'C'}${3 + oct}`;
    const needsSc = source === 1 || source === 2;
    const scMissing = needsSc && fx.key == null;
    const srcLabel = source === 0
      ? `${WAVES[wave] ?? 'Saw'}${wave === 4 ? '' : ' ' + noteLabel}`
      : source === 1
        ? (fx.key != null ? tr('c.fx.voc.scCarrierOn') : tr('c.fx.voc.scNeeded'))
        : source === 2
          ? (fx.key != null ? tr('c.fx.voc.scModOn') : tr('c.fx.voc.scNeeded'))
          : tr('c.fx.voc.selfMode');
    g.fillStyle = scMissing ? T.amber : T.vizLabel;
    g.fillText('·  ' + srcLabel, geo.x + g.measureText(engTag).width + 8, topY);

    // Right side: V/UV indicator + Mod/Car mini meters
    const rx = geo.x + geo.w;
    g.textAlign = 'right';
    const uvOn = this.vuv > 0.25 && !fx.bypass;
    g.fillStyle = uvOn ? T.amber : rgba(T.vizLabel, 0.55);
    g.fillText('V/UV', rx, topY);
    g.beginPath();
    g.arc(rx - 30, topY, 3, 0, Math.PI * 2);
    g.fillStyle = uvOn ? T.amber : rgba(T.vizLabel, 0.25);
    g.fill();

    // Mini MOD / CAR bars
    const drawMiniBar = (x: number, label: string, val: number, c: string) => {
      g.fillStyle = T.vizLabel;
      g.textAlign = 'right';
      g.fillText(label, x - 34, topY);
      g.fillStyle = rgba(T.vizGrid2, 0.7);
      g.fillRect(x - 30, topY - 2.5, 28, 5);
      g.fillStyle = c;
      g.fillRect(x - 30, topY - 2.5, Math.round(28 * clamp(val, 0, 1)), 5);
    };
    drawMiniBar(rx - 44, 'CAR', this.carLvl, T.pre);
    drawMiniBar(rx - 108, 'MOD', this.modLvl, col);

    // Main plot background
    g.fillStyle = T.vizPanel;
    g.beginPath();
    g.roundRect(geo.x, geo.y, geo.w, geo.h, 4);
    g.fill();

    g.save();
    g.beginPath();
    g.roundRect(geo.x, geo.y, geo.w, geo.h, 4);
    g.clip();

    // Horizontal grid lines
    g.lineWidth = 1;
    for (let k = 1; k <= 3; k++) {
      const yy = Math.round(geo.y + (geo.h * k) / 4) + 0.5;
      g.strokeStyle = k === 2 ? T.vizGrid2 : T.vizGrid;
      g.beginPath();
      g.moveTo(geo.x, yy);
      g.lineTo(geo.x + geo.w, yy);
      g.stroke();
    }

    // Frequency vertical grid lines
    for (const tk of F_TICKS) {
      const x = tickX(tk.f); if (x == null) continue;
      const xx = Math.round(x) + 0.5;
      g.strokeStyle = T.vizGrid;
      g.beginPath();
      g.moveTo(xx, geo.y);
      g.lineTo(xx, geo.y + geo.h);
      g.stroke();
    }

    // Center reference line (Formant = 0, Tilt = 0)
    const cx = geo.x + geo.w * 0.5;
    const cy = geo.y + geo.h * 0.5;
    g.strokeStyle = rgba(T.vizGrid2, 0.65);
    g.setLineDash([3, 3]);
    g.beginPath();
    g.moveTo(cx, geo.y);
    g.lineTo(cx, geo.y + geo.h);
    g.stroke();
    g.setLineDash([]);

    // Draw 24 spectral bands (or continuous LPC curve + bars)
    const base = geo.y + geo.h - 2;
    const maxH = geo.h - 14;

    if (engine === 1) {
      // LPC continuous vocal-tract resonance curve
      g.beginPath();
      for (let i = 0; i < DISPLAY_BANDS; i++) {
        const bx = geo.x + padX + i * (bw + gap) + bw * 0.5;
        const val = Math.max(this.bars[i], 0.04);
        const by = base - val * maxH;
        if (i === 0) g.moveTo(bx, by);
        else g.lineTo(bx, by);
      }
      g.strokeStyle = col;
      g.lineWidth = 1.75;
      g.stroke();
      g.lineTo(geo.x + padX + plotW, base);
      g.lineTo(geo.x + padX, base);
      g.closePath();
      g.fillStyle = rgba(col, 0.14);
      g.fill();
    }

    const segStep = 5;
    const segH = 3;
    const totalSegs = Math.max(4, Math.floor(maxH / segStep));

    for (let i = 0; i < DISPLAY_BANDS; i++) {
      const bx = geo.x + padX + i * (bw + gap);
      const val = this.bars[i];
      const pk = this.peaks[i];
      const odd = (i & 1) === 0;
      const barCol = fx.bypass
        ? T.vizLabel
        : frozen
          ? T.ink
          : engine === 0 && width > 0.05
            ? (odd ? col : T.pre)
            : col;
      const lit = Math.round(val * totalSegs);
      const alpha = engine === 1 ? 0.32 : 0.9;

      // Discrete hardware LED meter segments (unlit track + crisp flat lit segments, no gradients)
      for (let s = 0; s < totalSegs; s++) {
        const sy = base - (s + 1) * segStep + (segStep - segH);
        if (s < lit) {
          g.fillStyle = rgba(barCol, alpha);
        } else {
          g.fillStyle = rgba(T.vizGrid2, 0.35);
        }
        g.fillRect(bx, sy, bw, segH);
      }
      if (pk > 0.01) {
        const ps = clamp(Math.round(pk * totalSegs) - 1, 0, totalSegs - 1);
        const py = base - (ps + 1) * segStep + (segStep - segH);
        g.fillStyle = rgba(barCol, traces > 0.1 ? 1.0 : 0.85);
        g.fillRect(bx, py, bw, segH);
      }
    }

    // Spectral Tilt guide line across the plot
    const tiltRad = (tilt / 100) * 0.32;
    const yL = cy + tiltRad * geo.h;
    const yR = cy - tiltRad * geo.h;
    g.strokeStyle = rgba(col, this.hover || this.drag ? 0.65 : 0.28);
    g.lineWidth = this.hover || this.drag ? 1.5 : 1;
    g.beginPath();
    g.moveTo(geo.x + 4, yL);
    g.lineTo(geo.x + geo.w - 4, yR);
    g.stroke();

    // Interactive Formant × Tilt handle
    const hx = geo.x + ((formant + 12) / 24) * geo.w;
    const hy = geo.y + ((100 - tilt) / 200) * geo.h;
    g.beginPath();
    g.arc(hx, hy, this.drag ? 6.5 : this.hover ? 5.5 : 4, 0, Math.PI * 2);
    g.fillStyle = this.drag || this.hover ? col : rgba(col, 0.75);
    g.fill();
    g.strokeStyle = T.viz;
    g.lineWidth = 1.5;
    g.stroke();

    if (this.hover || this.drag || Math.abs(formant) > 0.05 || Math.abs(tilt) > 0.5) {
      g.font = MONO9;
      g.fillStyle = this.drag || this.hover ? col : rgba(T.vizLabel, 0.9);
      g.textAlign = hx > geo.x + geo.w * 0.65 ? 'right' : 'left';
      const tx = hx + (hx > geo.x + geo.w * 0.65 ? -10 : 10);
      const fmtStr = `${formant >= 0 ? '+' : ''}${formant.toFixed(1)} st · ${tilt >= 0 ? '+' : ''}${Math.round(tilt)}%`;
      g.fillText(fmtStr, tx, clamp(hy - 8, geo.y + 12, geo.y + geo.h - 10));
    }

    // Depth > 100% badge / Freeze banner / Traces shimmer hint
    if (frozen) {
      g.fillStyle = rgba(T.ink, 0.14);
      g.fillRect(geo.x, geo.y, geo.w, geo.h);
      g.font = MONO9;
      g.fillStyle = T.ink;
      g.textAlign = 'center';
      g.fillText('FROZEN', cx, geo.y + 14);
    } else if (scMissing) {
      g.font = MONO9;
      g.fillStyle = T.amber;
      g.textAlign = 'center';
      g.fillText(tr('c.fx.voc.pickScHint'), cx, geo.y + 14);
    } else if (depth > 105) {
      g.font = MONO9;
      g.fillStyle = rgba(col, 0.75);
      g.textAlign = 'right';
      g.fillText(`DEPTH ${Math.round(depth)}%`, geo.x + geo.w - 8, geo.y + 13);
    }

    g.restore();

    // Bottom frequency tick labels
    g.font = MONO9;
    g.fillStyle = T.vizLabel;
    g.textAlign = 'center';
    g.textBaseline = 'top';
    for (const tk of F_TICKS) {
      const xx = tickX(tk.f); if (xx == null) continue;
      if (xx > geo.x + 12 && xx < geo.x + geo.w - 12) {
        g.fillText(tk.lab, xx, geo.y + geo.h + 4);
      }
    }
    g.textAlign = 'left';
    g.textBaseline = 'alphabetic';
  }
}
